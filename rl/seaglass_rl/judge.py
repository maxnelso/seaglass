"""A learned judge for the search: how much stronger a board will be some turns on.

    python -m seaglass_rl.judge generate --model NET --lobbies 4000 --out DATA --workers 6
    python -m seaglass_rl.judge train --init NET --data DATA --out NET_WITH_JUDGE --horizon 2
    # the search of one turn, its lines scored by the strength measured now plus the judge's growth
    python -m seaglass_rl.ladder versus NET_WITH_JUDGE NET_WITH_JUDGE --search-a --search-value judge

The search scored by measured strength some turns on (`SearchSpec.value = "strength"` with `ahead`)
plays every line through shops that nobody has seen yet, and a candidate gets a handful of lines, so
most of what separates the candidates is the shops their lines drew (`scripts/review/repeats.py`).
The judge is the average over those futures, learned. It is a second network of the model's own
architecture with one output: read at the end of a turn, how many times stronger (log2) the seat's
board will be `horizon` turns on than it is now. The strength now is measured exactly at search time
(`strength.py`), so the judge only has to learn the growth.

`generate` plays Solo lobbies of eight seats of the checkpoint under its own move rules, with no
search, and keeps the last decision of each seat's turn (the state the turn ends in) with the measured
strength of the board then and `--horizons` turns later (`PlayOptions.aux_strength`). One `.npz` shard
per `--chunk` lobbies, plus `meta.json`.

`train` starts the judge from the checkpoint's own weights (its critic head is new) and fits the
growth over `--horizon` turns by a Huber loss, on the rows whose seat is alive then. Whole games are
held out, and every epoch reports on them the error next to two plain predictors (the mean growth,
and the mean growth of the row's turn) as the share of the variance explained. The output is the
checkpoint itself, untouched, with the judge in `extra["judge"]`: `checkpoint.load` hangs it on the
model as `model.judge`, and the search asks it for a line's growth (`SearchSpec.value = "judge"`).

A seat that is knocked out before the horizon has no growth and its rows are left out, so the judge
says what a board becomes if the seat lives. Staying alive is the business of the strength now.

    python -m seaglass_rl.judge lines --model NET --lobbies 200 --out LINES --seed 9500000
    python -m seaglass_rl.judge train --init NET --data LINES --out NET_WITH_JUDGE --within

Turn ends of ordinary games differ from each other in everything at once, and the search asks the
judge about states that differ in one move. `lines` makes data of that kind. It plays ordinary lobbies
and, at a share `--rate` of the seats' shopping decisions, copies the seat's Tavern and runs the
look-ahead search on the copy with its lines traced (`SearchSpec.trace`): each line gives the state
its first turn ended in, the strength measured then, and the strength measured `--ahead` turns on.
Nothing is played from the copies. It runs in one process: start several on different seeds and
give `train` their directories, comma-separated. `train --within` fits the same growth with the loss
taken inside each decision (a line's growth against the mean of its decision's lines, plus a tenth
of the plain loss to keep the level), and reports on held-out lobbies how well the strength now plus
the judge's growth orders the lines of one decision, next to the strength now alone.
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import math
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import numpy as np
import torch
import torch.nn.functional as F

from . import checkpoint, features, packing, search
from .actions import ACTION_SPACE_SIZE, END_TURN_INDEX
from .device import add_device_arg, default_threads, default_workers, pick_device
from .distill import load_data, split_games
from .ladder import _commit_info, _engine_fingerprint, checkpoint_options
from .play import GameSpec, LobbyConfig, Player, play_games
from .search import SearchSpec

AGENT = "agent"
_PACKED_KEYS = ("player_vec", "slot_card_ids", "mask_bits")


# -- Generating -----------------------------------------------------------------------------------


def _shard_arrays(results: list[Any], seed: int) -> dict[str, np.ndarray] | None:
    """The last decision of every seat's turn in `results`, with its strengths, as one shard."""
    parts: list[dict[str, np.ndarray]] = []
    for r in sorted(results, key=lambda r: r.seed):
        for t in r.trajectories:
            rows = np.flatnonzero(t["turn_end"] & (t["aux_turn"] > 0) & t["aux_mask"][:, 0])
            if len(rows) == 0:
                continue
            ptr, idx, val = packing.pack_rows(packing.unpack_rows(t["num_ptr"], t["num_idx"], t["num_val"], rows))
            part = {k: t[k][rows] for k in _PACKED_KEYS}
            part["turn"] = t["aux_turn"][rows].astype(np.int16)
            part["now"] = t["aux_target"][rows, 0].astype(np.float32)
            part["ahead"] = t["aux_target"][rows, 1:].astype(np.float32)
            part["ahead_ok"] = t["aux_mask"][rows, 1:]
            part["place"] = np.full(len(rows), int(t["place"]), dtype=np.int8)
            part["game"] = np.full(len(rows), r.seed - seed, dtype=np.int32)
            part["_packed"] = (ptr, idx, val)  # type: ignore[assignment]
            parts.append(part)
    if not parts:
        return None
    out = {k: np.concatenate([p[k] for p in parts]) for k in parts[0] if k != "_packed"}
    out["num_ptr"], out["num_idx"], out["num_val"] = packing.concat_packed([p["_packed"] for p in parts])  # type: ignore[misc]
    return out


def generate(
    model_path: str,
    out_dir: str | Path,
    lobbies: int,
    workers: int = 0,
    seed: int = 9_400_000,
    chunk: int = 100,
    horizons: tuple[int, ...] = (2, 4),
    config: LobbyConfig | None = None,
    player: Player | None = None,
) -> dict[str, Any]:
    """Play `lobbies` Solo lobbies of the checkpoint and write each seat's turn ends to `out_dir` (see
    the module docstring). Returns the meta (also saved as `meta.json`)."""
    config = config or LobbyConfig()
    if config.duos:
        raise ValueError("the judge's data is from Solo lobbies")
    if not horizons or any(h < 1 for h in horizons):
        raise ValueError("horizons are turns ahead: at least one, each 1 or more")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    options = dataclasses.replace(
        checkpoint_options(model_path), aux_strength=True, aux_horizons=(0, *horizons), pack=True
    )
    own = player is None
    player = player or Player(workers)
    t0 = time.time()
    rows = 0
    shards = []
    try:
        for ci, start in enumerate(range(0, lobbies, max(1, chunk))):
            specs = [
                GameSpec(seed=seed + g, controllers=[AGENT] * config.units)
                for g in range(start, min(lobbies, start + max(1, chunk)))
            ]
            results = player.play(config, specs, {AGENT: model_path}, options, record=(AGENT,), seed=seed + start)
            shard = _shard_arrays(results, seed)
            del results
            if shard is None:
                continue
            name = f"shard_{ci:05d}.npz"
            np.savez_compressed(out / name, **shard)
            shards.append(name)
            rows += len(shard["now"])
            print(
                f"chunk {ci + 1}: lobbies {start}-{start + len(specs) - 1} | {len(shard['now'])} turn ends | {time.time() - t0:.0f}s",
                flush=True,
            )
    finally:
        if own:
            player.close()
    commit, dirty = _commit_info()
    meta = {
        "model": str(model_path),
        "lobbies": lobbies,
        "seed": seed,
        "chunk": chunk,
        "horizons": list(horizons),
        "shards": shards,
        "rows": rows,
        "commit": commit,
        "dirty": dirty,
        "engine": _engine_fingerprint(),
        "created": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "seconds": round(time.time() - t0, 1),
    }
    (out / "meta.json").write_text(json.dumps(meta, indent=2))
    print(f"{rows} turn ends from {lobbies} lobbies in {time.time() - t0:.0f}s", flush=True)
    return meta


def generate_lines(
    model_path: str,
    out_dir: str | Path,
    lobbies: int,
    seed: int = 9_500_000,
    rate: float = 0.15,
    min_turn: int = 3,
    ahead: int = 2,
    top_m: int = 8,
    sims: int = 32,
    chunk: int = 10,
    config: LobbyConfig | None = None,
) -> dict[str, Any]:
    """Play `lobbies` Solo lobbies of the checkpoint and trace the look-ahead search's lines at a
    share `rate` of the shopping decisions from turn `min_turn` on (see the module docstring). One
    row per line: the state its first turn ended in, `now` and `ahead` (log2 of the strength then
    and `ahead` turns on; `ahead_ok` is False for a line knocked out on the way), its `decision`
    (unique in the directory), its `cand`idate action and its `turn`."""
    config = config or LobbyConfig()
    if config.duos:
        raise ValueError("the judge's data is from Solo lobbies")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    model, _ = checkpoint.load(model_path)
    opts = checkpoint_options(model_path)
    spec = SearchSpec(
        top_m=top_m, sims=sims, temperature=0.0, gumbel_noise=True, horizon="next_end", ahead=ahead, value="strength", trace=True
    )
    rust = features.rust_encoder() if opts.rust_encoder else None
    only_end = np.zeros((1, ACTION_SPACE_SIZE), dtype=np.bool_)
    only_end[0, END_TURN_INDEX] = True
    end_bits = packing.pack_mask(only_end)[0]
    pick = np.random.default_rng(seed)
    t0 = time.time()
    rows = decisions = 0
    shards: list[str] = []
    parts: list[dict[str, np.ndarray]] = []

    def flush() -> None:
        nonlocal parts
        if not parts:
            return
        shard = {k: np.concatenate([p[k] for p in parts]) for k in parts[0] if k != "_packed"}
        shard["num_ptr"], shard["num_idx"], shard["num_val"] = packing.concat_packed([p["_packed"] for p in parts])  # type: ignore[misc]
        name = f"shard_{len(shards):05d}.npz"
        np.savez_compressed(out / name, **shard)
        shards.append(name)
        parts = []

    for g in range(lobbies):
        taken: list[tuple] = []

        def on_decision(_g: int, p: int, game: Any, mask: np.ndarray) -> None:
            if game.turn >= min_turn and int(mask.sum()) >= 2 and pick.random() < rate:
                tavern = game.belief_tavern(p, len(taken))
                taken.append((game.turn, tavern, game.context(p), features.fast_encode_tavern(rust, tavern, game.context(p), False), mask.copy()))

        play_games(config, [GameSpec(seed=seed + g, controllers=[AGENT] * config.units)], {AGENT: model}, opts, record=(), on_decision=on_decision)
        coros = [
            search.search_coroutine(
                AGENT,
                search.TavernRoot(tavern, ctx),  # type: ignore[arg-type]
                0,
                opts,
                spec,
                np.random.default_rng([seed + g, k]),
                search.decision_seed(seed + g, k),
                root=(enc, mask),
                curve=opts.forced_curve,
            )
            for k, (_, tavern, ctx, enc, mask) in enumerate(taken)
        ]
        for k, res in enumerate(search.run_searches({AGENT: model}, coros)):
            trace = res.trace or []
            if not trace:
                continue
            n = len(trace)
            last = np.array([0.0 if x[3] is None else np.log2(max(1.0, x[3])) for x in trace], dtype=np.float32)
            part = {
                "player_vec": np.stack([x[1][0] for x in trace]).astype(np.float32),
                "slot_card_ids": np.stack([x[1][1] for x in trace]).astype(np.uint16),
                "mask_bits": np.repeat(end_bits[None], n, axis=0),
                "turn": np.full(n, taken[k][0], dtype=np.int16),
                "now": np.array([np.log2(max(1.0, x[2])) for x in trace], dtype=np.float32),
                "ahead": last[:, None],
                "ahead_ok": np.array([[x[3] is not None] for x in trace], dtype=np.bool_),
                "cand": np.array([x[0] for x in trace], dtype=np.int16),
                "decision": np.full(n, g * 4096 + k, dtype=np.int64),
                "game": np.full(n, g, dtype=np.int32),
                "_packed": packing.pack_rows(np.stack([x[1][2] for x in trace])),  # type: ignore[dict-item]
            }
            parts.append(part)
            rows += n
            decisions += 1
        if (g + 1) % max(1, chunk) == 0 or g + 1 == lobbies:
            flush()
            print(f"lobby {g + 1}/{lobbies}: {decisions} decisions, {rows} lines | {time.time() - t0:.0f}s", flush=True)
    commit, dirty = _commit_info()
    meta = {
        "model": str(model_path),
        "kind": "lines",
        "lobbies": lobbies,
        "seed": seed,
        "rate": rate,
        "min_turn": min_turn,
        "horizons": [ahead],
        "search": dataclasses.asdict(spec),
        "shards": shards,
        "rows": rows,
        "decisions": decisions,
        "commit": commit,
        "dirty": dirty,
        "engine": _engine_fingerprint(),
        "created": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "seconds": round(time.time() - t0, 1),
    }
    (out / "meta.json").write_text(json.dumps(meta, indent=2))
    print(f"{rows} lines of {decisions} decisions from {lobbies} lobbies in {time.time() - t0:.0f}s", flush=True)
    return meta


# -- Training -------------------------------------------------------------------------------------


def judge_from(model: torch.nn.Module, seed: int = 0) -> torch.nn.Module:
    """A judge for `model`: its architecture with a scalar critic, started from its weights (the
    critic's last layer, whose shape changes, is new)."""
    cfg = dict(model.config)
    cfg.update(value_places=0, aux_heads=0)
    torch.manual_seed(seed)
    judge = checkpoint.model_from_config(cfg)
    own = judge.state_dict()
    state = {k: v for k, v in model.state_dict().items() if k in own and v.shape == own[k].shape}
    judge.load_state_dict(state, strict=False)
    return judge


def _batch(data: dict[str, np.ndarray], idx: np.ndarray, device: torch.device) -> tuple[torch.Tensor, ...]:
    feats = packing.unpack_rows(data["num_ptr"], data["num_idx"], data["num_val"], idx)
    mask = packing.unpack_mask(data["mask_bits"], idx)
    return (
        torch.from_numpy(data["player_vec"][idx]).to(device),
        torch.from_numpy(data["slot_card_ids"][idx].astype(np.int64)).to(device),
        torch.from_numpy(feats).to(device),
        torch.from_numpy(mask).to(device),
    )


@torch.no_grad()
def predict(judge: torch.nn.Module, data: dict[str, np.ndarray], rows: np.ndarray, minibatch: int, device: torch.device) -> np.ndarray:
    was = judge.training
    judge.eval()
    out = [judge(*_batch(data, rows[i : i + minibatch], device))[1].float().cpu().numpy() for i in range(0, len(rows), minibatch)]
    judge.train(was)
    return np.concatenate(out) if out else np.zeros(0, dtype=np.float32)


def _explained(target: np.ndarray, pred: np.ndarray) -> float:
    var = float(np.var(target))
    return 1.0 - float(np.mean((target - pred) ** 2)) / var if var > 0 else 0.0


def _schedule(opt: torch.optim.Optimizer, steps: int) -> torch.optim.lr_scheduler.LambdaLR:
    """A tenth of the steps warming up from 0, then a cosine down to 0."""
    warm = max(1, steps // 10)

    def scale(i: int) -> float:
        if i < warm:
            return (i + 1) / warm
        return 0.5 * (1.0 + math.cos(math.pi * min(1.0, (i - warm) / max(1, steps - warm))))

    return torch.optim.lr_scheduler.LambdaLR(opt, scale)


def decision_ids(data: dict[str, np.ndarray]) -> np.ndarray:
    """Each row's decision, unique over several `lines` directories (`load_data` offsets their games)."""
    return data["game"].astype(np.int64) * 4096 + data["decision"].astype(np.int64) % 4096


def _center(x: np.ndarray, group: np.ndarray) -> np.ndarray:
    """`x` minus the mean of its group (`group`: an index 0..G-1 per row)."""
    sums = np.bincount(group, weights=x)
    return x - (sums / np.maximum(1, np.bincount(group)))[group]


def within_report(now: np.ndarray, ahead: np.ndarray, growth_pred: np.ndarray, decision: np.ndarray) -> dict[str, float]:
    """How well a judge orders the lines of one decision. Everything is taken against the mean of
    the line's decision: the correlation of the strength `ahead` with the strength `now` alone
    (`now`), with `now` plus the predicted growth (`judge`), and with their best mix (`mix`, the
    weights `w_now` and `w_growth` by least squares on these same rows)."""
    _, group = np.unique(decision, return_inverse=True)
    n, a, g = (_center(v.astype(np.float64), group) for v in (now, ahead, growth_pred))
    corr = lambda x: float(np.corrcoef(x, a)[0, 1]) if x.std() > 0 and a.std() > 0 else 0.0
    w = np.linalg.lstsq(np.stack([n, g], axis=1), a, rcond=None)[0]
    return {
        "now": corr(n),
        "judge": corr(n + g),
        "mix": corr(w[0] * n + w[1] * g),
        "w_now": float(w[0]),
        "w_growth": float(w[1]),
        "sd_now": float(n.std()),
        "sd_growth": float(g.std()),
    }


def _train_within(
    judge: torch.nn.Module,
    data: dict[str, np.ndarray],
    column: int,
    epochs: int,
    lr: float,
    minibatch: int,
    holdout: float,
    seed: int,
    min_turn: int,
    level: float = 0.1,
) -> list[dict[str, float]]:
    """`train` on line data, with the loss inside each decision (see the module docstring)."""
    device = next(judge.parameters()).device
    growth = (data["ahead"][:, column] - data["now"]).astype(np.float32)
    dec = decision_ids(data)
    ok = data["ahead_ok"][:, column] & (data["turn"] >= min_turn)
    train_idx, val_idx = split_games(data["game"], holdout, seed)
    train_idx, val_idx = train_idx[ok[train_idx]], val_idx[ok[val_idx]]
    if len(train_idx) == 0 or len(val_idx) == 0:
        raise ValueError("no rows to train on, or none held out")
    # Whole decisions go into a batch together: the rows sorted by decision, cut where one ends.
    train_idx = train_idx[np.argsort(dec[train_idx], kind="stable")]
    cuts = np.flatnonzero(np.diff(dec[train_idx])) + 1
    groups = np.split(train_idx, cuts)
    steps = max(1, epochs * max(1, len(train_idx) // minibatch))
    opt = torch.optim.Adam(judge.parameters(), lr=lr)
    sched = _schedule(opt, steps)
    rng = np.random.default_rng(seed)
    history: list[dict[str, float]] = []
    t0 = time.time()

    def report(epoch: int) -> None:
        pred = predict(judge, data, val_idx, 4096, device)
        row = {"epoch": epoch, **within_report(data["now"][val_idx], data["ahead"][val_idx, column], pred, dec[val_idx])}
        row["rmse"] = float(np.sqrt(np.mean((growth[val_idx] - pred) ** 2)))
        row["seconds"] = round(time.time() - t0, 1)
        history.append(row)
        print(
            f"epoch {epoch}/{epochs} | inside a decision, held-out: the strength ahead follows the strength now {row['now']:.3f},"
            f" now plus the judge's growth {row['judge']:.3f}, their best mix {row['mix']:.3f}"
            f" ({row['w_now']:.2f} now + {row['w_growth']:.2f} growth) | growth sd {row['sd_growth']:.3f} | rmse {row['rmse']:.3f} | {row['seconds']:.0f}s",
            flush=True,
        )

    print(
        f"{len(train_idx)} lines of {len(groups)} decisions to train on, {len(val_idx)} lines held out"
        f" | growth mean {float(growth[train_idx].mean()):+.3f}, sd {float(growth[train_idx].std()):.3f} log2",
        flush=True,
    )
    report(0)
    for epoch in range(1, epochs + 1):
        judge.train()
        order = rng.permutation(len(groups))
        at = 0
        while at < len(order):
            take, rows = [], 0
            while at < len(order) and (rows < minibatch or not take):
                take.append(groups[order[at]])
                rows += len(take[-1])
                at += 1
            idx = np.concatenate(take)
            group = torch.from_numpy(np.repeat(np.arange(len(take)), [len(t) for t in take])).to(device)
            pred = judge(*_batch(data, idx, device))[1]
            target = torch.from_numpy(growth[idx]).to(device)
            count = torch.zeros(len(take), device=device).index_add_(0, group, torch.ones_like(pred))
            mean = lambda x: (torch.zeros(len(take), device=device).index_add_(0, group, x) / count)[group]
            inside = F.huber_loss(pred - mean(pred), target - mean(target), delta=1.0)
            loss = inside + level * F.huber_loss(pred, target, delta=1.0)
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(judge.parameters(), 1.0)
            opt.step()
            sched.step()
        judge.eval()
        report(epoch)
    return history


def train(
    judge: torch.nn.Module,
    data: dict[str, np.ndarray],
    column: int,
    epochs: int = 8,
    lr: float = 3e-4,
    minibatch: int = 1024,
    holdout: float = 0.05,
    seed: int = 0,
    min_turn: int = 1,
    within: bool = False,
) -> list[dict[str, float]]:
    """Fit `judge`'s value to the growth of `data`'s column `column` (see the module docstring), in
    place. Returns one entry per epoch (epoch 0 is before training) with the held-out numbers: the
    root-mean-square error in log2, and the variance explained next to the mean growth (`r2`) and next
    to the mean growth of each turn (`r2_turn`). With `within` (line data): the loss inside each
    decision, and `within_report`'s numbers."""
    if within:
        if "decision" not in data:
            raise ValueError("--within is for line data (`judge lines`)")
        return _train_within(judge, data, column, epochs, lr, minibatch, holdout, seed, min_turn)
    device = next(judge.parameters()).device
    growth = (data["ahead"][:, column] - data["now"]).astype(np.float32)
    # A board that measures nothing (empty, or weaker than seven 1/1 minions) counts as strength 1,
    # log2 0, as the search counts it: its growth is the log2 of what it becomes.
    ok = data["ahead_ok"][:, column] & (data["turn"] >= min_turn)
    train_idx, val_idx = split_games(data["game"], holdout, seed)
    train_idx, val_idx = train_idx[ok[train_idx]], val_idx[ok[val_idx]]
    if len(train_idx) == 0 or len(val_idx) == 0:
        raise ValueError("no rows to train on, or none held out")
    # The plain predictors, from the training rows.
    mean = float(growth[train_idx].mean())
    turns = data["turn"].astype(np.int64)
    by_turn = np.full(int(turns.max()) + 1, mean, dtype=np.float32)
    for t in np.unique(turns[train_idx]):
        by_turn[t] = growth[train_idx][turns[train_idx] == t].mean()
    target_val = growth[val_idx]
    base_turn = by_turn[turns[val_idx]]
    r2_of_turn = _explained(target_val, base_turn)
    opt = torch.optim.Adam(judge.parameters(), lr=lr)
    steps = max(1, epochs * ((len(train_idx) + minibatch - 1) // minibatch))
    sched = _schedule(opt, steps)
    rng = np.random.default_rng(seed)
    history: list[dict[str, float]] = []
    t0 = time.time()

    def report(epoch: int) -> None:
        pred = predict(judge, data, val_idx, 4096, device)
        resid = target_val - pred
        row = {
            "epoch": epoch,
            "rmse": float(np.sqrt(np.mean(resid**2))),
            "r2": _explained(target_val, pred),
            "r2_turn": 1.0 - float(np.mean(resid**2)) / max(1e-12, float(np.mean((target_val - base_turn) ** 2))),
            "seconds": round(time.time() - t0, 1),
        }
        history.append(row)
        print(
            f"epoch {epoch}/{epochs} | held-out rmse {row['rmse']:.3f} log2 | explained {row['r2']:.1%} of the growth's variance"
            f" (the turn alone {r2_of_turn:.1%}) | {row['r2_turn']:.1%} of what the turn leaves | {row['seconds']:.0f}s",
            flush=True,
        )

    print(
        f"{len(train_idx)} rows to train on, {len(val_idx)} held out | growth mean {mean:+.3f}, sd {float(growth[train_idx].std()):.3f} log2",
        flush=True,
    )
    report(0)
    for epoch in range(1, epochs + 1):
        judge.train()
        order = rng.permutation(train_idx)
        for start in range(0, len(order), minibatch):
            idx = np.sort(order[start : start + minibatch])
            pred = judge(*_batch(data, idx, device))[1]
            loss = F.huber_loss(pred, torch.from_numpy(growth[idx]).to(device), delta=1.0)
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(judge.parameters(), 1.0)
            opt.step()
            sched.step()
        judge.eval()
        report(epoch)
    return history


def run_train(
    init_path: str,
    data_dir: str,
    out: str,
    horizon: int = 2,
    epochs: int = 8,
    lr: float = 3e-4,
    minibatch: int = 1024,
    holdout: float = 0.05,
    device: str | None = None,
    seed: int = 0,
    min_turn: int = 1,
    within: bool = False,
) -> list[dict[str, float]]:
    """Train a judge for `init_path` on `data_dir` and save the checkpoint with it to `out`. If
    `init_path` has a judge already, that one is trained on."""
    model, ckpt = checkpoint.load(init_path)
    meta_path = Path(str(data_dir).split(",")[0]) / "meta.json"
    meta = json.loads(meta_path.read_text()) if meta_path.exists() else {}
    horizons = list(meta.get("horizons") or (2, 4))
    if horizon not in horizons:
        raise ValueError(f"the data holds the horizons {horizons}, not {horizon}")
    data = load_data(data_dir)
    dev = pick_device(device)
    judge = getattr(model, "judge", None)
    if judge is None:
        judge = judge_from(model, seed)
    judge = judge.to(dev)
    print(f"{len(data['now'])} rows, {len(np.unique(data['game']))} games | horizon {horizon} turns", flush=True)
    history = train(judge, data, horizons.index(horizon), epochs, lr, minibatch, holdout, seed, min_turn, within)
    extra = dict(ckpt.get("extra") or {})
    extra["judge"] = {
        "config": dict(judge.config),
        "state": {k: v.detach().cpu() for k, v in judge.state_dict().items()},
        "horizon": horizon,
        "data": str(data_dir),
        "data_meta": {k: v for k, v in meta.items() if k != "shards"},
        "epochs": epochs,
        "lr": lr,
        "minibatch": minibatch,
        "holdout": holdout,
        "min_turn": min_turn,
        "within": within,
        "history": history,
        "metrics": history[-1] if history else {},
    }
    checkpoint.save(out, model, iteration=int(ckpt.get("iteration", 0)), args=dict(ckpt.get("args") or {}), extra=extra)
    print(f"saved {out}", flush=True)
    return history


def main(argv: list[str] | None = None) -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    g = sub.add_parser("generate", help="play lobbies and record each seat's turn ends with their strengths")
    g.add_argument("--model", required=True)
    g.add_argument("--lobbies", type=int, required=True)
    g.add_argument("--out", required=True)
    g.add_argument("--workers", type=int, default=default_workers())
    g.add_argument("--seed", type=int, default=9_400_000)
    g.add_argument("--chunk", type=int, default=100, help="lobbies per shard")
    g.add_argument("--horizons", default="2,4", help="turns ahead whose strength is recorded (comma-separated)")
    n = sub.add_parser("lines", help="trace the look-ahead search's lines at decisions of ordinary lobbies (one process)")
    n.add_argument("--model", required=True)
    n.add_argument("--lobbies", type=int, required=True)
    n.add_argument("--out", required=True)
    n.add_argument("--seed", type=int, default=9_500_000)
    n.add_argument("--rate", type=float, default=0.15, help="the share of shopping decisions whose lines are traced")
    n.add_argument("--min-turn", type=int, default=3)
    n.add_argument("--ahead", type=int, default=2, help="the turns after this one that a line plays")
    n.add_argument("--search-m", type=int, default=8)
    n.add_argument("--search-sims", type=int, default=32)
    n.add_argument("--chunk", type=int, default=10, help="lobbies per shard")
    t = sub.add_parser("train", help="fit a judge to the growth and save the checkpoint with it")
    t.add_argument("--init", required=True, help="the checkpoint the judge is for (it is saved unchanged, with the judge)")
    t.add_argument("--data", required=True, help="a data directory, or several, comma-separated")
    t.add_argument("--out", required=True)
    t.add_argument("--horizon", type=int, default=2, help="the turns ahead the judge predicts (one of the data's horizons)")
    t.add_argument("--epochs", type=int, default=8)
    t.add_argument("--lr", type=float, default=3e-4)
    t.add_argument("--minibatch", type=int, default=1024)
    t.add_argument("--holdout", type=float, default=0.05)
    t.add_argument("--min-turn", type=int, default=1, help="leave out the turn ends before this turn")
    t.add_argument("--within", action="store_true", help="line data: the loss inside each decision")
    t.add_argument("--threads", type=int, default=default_threads())
    t.add_argument("--seed", type=int, default=0)
    add_device_arg(t)
    args = p.parse_args(argv)
    if args.cmd == "generate":
        horizons = tuple(int(x) for x in args.horizons.split(",") if x.strip())
        generate(args.model, args.out, args.lobbies, args.workers, args.seed, args.chunk, horizons)
    elif args.cmd == "lines":
        generate_lines(
            args.model, args.out, args.lobbies, args.seed, args.rate, args.min_turn, args.ahead, args.search_m,
            args.search_sims, args.chunk,
        )
    else:
        torch.set_num_threads(args.threads)
        run_train(
            args.init, args.data, args.out, args.horizon, args.epochs, args.lr, args.minibatch, args.holdout,
            args.device, args.seed, args.min_turn, args.within,
        )


if __name__ == "__main__":
    main()
