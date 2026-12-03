"""A learned judge for the search: how strong a board will be some turns on.

    python -m seaglass_rl.judge lines --model NET --lobbies 200 --out LINES --seed 9500000
    python -m seaglass_rl.judge train --init NET --data LINES --out NET_WITH_JUDGE --within
    # the search of one turn, its lines scored by the strength the judge expects two turns on
    python -m seaglass_rl.ladder versus NET_WITH_JUDGE NET_WITH_JUDGE --search-a --search-value judge

The search scored by measured strength some turns on (`SearchSpec.value = "strength"` with `ahead`)
plays every line through shops that nobody has seen yet, and a candidate gets a handful of lines, so
most of what separates the candidates is the shops their lines drew (`scripts/review/repeats.py`).
The judge is the average over those futures, learned (`model.Judge`). Read as a turn ends, it says
how strong (log2) the seat's board will be `horizon` turns on:

    level of the turn + share of the turn * the strength now + the network's value of the state

The strength now is measured exactly at search time (`strength.py`), so it is not left to the
network. The share is how much of a difference in strength now is still there at the horizon, one
number a turn. The network is a second one of the model's own architecture with one output, started
from the model's weights, and learns what the strength now does not say.

`lines` makes the data. It plays Solo lobbies of eight seats of the checkpoint under its own move
rules and, at a share `--rate` of the seats' shopping decisions, copies the seat's Tavern and runs
the look-ahead search on the copy with its lines traced (`SearchSpec.trace`): each line gives the
state its first turn ended in, the strength measured then, and the strength measured `--ahead` turns
on. Nothing is played from the copies. It runs in one process: start several on different seeds and
give `train` their directories, comma-separated.

`train --within` fits the judge with the loss taken inside each decision (a line's strength ahead
against the mean of its decision's lines, plus a tenth of the plain loss to keep the level): the
search only ever compares the lines of one decision. The levels and shares start from a least-squares
fit on the training rows. Whole lobbies are held out, and every epoch reports on them how well the
judge orders the lines of one decision next to the strength now alone. The output is the checkpoint
itself, untouched, with the judge in `extra["judge"]`: `checkpoint.load` hangs it on the model as
`model.judge`, and the search asks it about a line (`SearchSpec.value = "judge"`).

    python -m seaglass_rl.ladder versus NET_WITH_JUDGE NET_WITH_JUDGE --search-a --search-b --search-value judge --search-b-set value=strength

The test in lobbies: four seats whose search is scored by the judge against four whose search is
scored by the strength as the turn ends, which is what the judge has to beat.

    python -m seaglass_rl.judge train --init NET_WITH_JUDGE --data LINES --out NET_WITH_JUDGE_4 --within --bootstrap

A longer horizon without longer lines: `lines` also keeps the state each line's last turn ended in,
and with `--bootstrap` the init checkpoint's own judge scores that state. Those scores are the
targets, so a judge of two turns trained again on lines of two turns looks four turns on, with the
luck of the last two averaged out by the first judge.

    python -m seaglass_rl.judge check --model NET_WITH_JUDGE_4 --data LINES_OF_FOUR_TURNS

`check` prints, for line data the judge has not seen, how well it orders the lines of each decision
against the strength they measured, next to the strength now alone. This is how a bootstrapped judge
is tested: its targets were another judge's scores, and lines played four turns hold the real ones.

A line that is knocked out before the horizon is left out, so the judge says what a board becomes if
the seat lives. The search counts a knocked-out line itself.

    python -m seaglass_rl.judge place --data DATA --model NET_WITH_JUDGE --out NET_WITH_JUDGE_AND_TEMPO

The judge says nothing of the turns before its horizon, and a seat low on Health may not see it.
`place` fits, on the turn ends of ordinary lobbies (`generate`, below), what a seat's final place owes
to its strength now (through the Health it keeps and the risk of being knocked out before the
horizon) and to its strength at the horizon, by turn and Health band (`place_fit`). The share of the
first is saved as the judge's `tempo`, and the search then scores a line by that share of its
strength now and the rest of the judge's prediction (`Judge.scoring`). Without `--model` it prints
the fit.

    python -m seaglass_rl.judge place --data DATA --model NET_WITH_JUDGE --far NET_WITH_JUDGE_4 --out NET_WITH_BOTH

With `--far`, a checkpoint whose judge looks further (the bootstrapped one above), the fit has three
terms: the strength now, at the judge's horizon and at the far judge's. A healthy seat early in the
game will be there at the far horizon, and most of what its place owes to its board is owed to the
board then. The far judge is saved with the judge, and the judge's prediction is mixed with the far
judge's by the fitted share for the seat's turn and Health (`Judge.far_share`). `train` starts again
from the prediction alone: it drops the tables and the far judge.

    python -m seaglass_rl.judge generate --model NET --lobbies 4000 --out DATA --workers 6
    python -m seaglass_rl.judge train --init NET --data DATA --out NET_WITH_JUDGE --horizon 2

The first data tried: `generate` plays the lobbies with no search and keeps the last decision of each
seat's turn (the state the turn ends in) with the measured strength of the board then and
`--horizons` turns later (`PlayOptions.aux_strength`), and `train` without `--within` fits the same
judge to them by a plain Huber loss. Turn ends of ordinary games differ from each other in everything
at once (a stronger seat is as much stronger two turns on), and the search asks about states that
differ in one move, where most of a lead in strength now is gone two turns on. A judge trained this
way keeps the wrong share of the strength now.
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
from .model import Judge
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
    future_plans: int = 0,
) -> dict[str, Any]:
    """Play `lobbies` Solo lobbies of the checkpoint and trace the look-ahead search's lines at a
    share `rate` of the shopping decisions from turn `min_turn` on (see the module docstring). One
    row per line: the state its first turn ended in, `now` and `ahead` (log2 of the strength then
    and `ahead` turns on; `ahead_ok` is False for a line knocked out on the way), the state its last
    turn ended in (`last_*`), its `decision` (unique in the directory), its `cand`idate action and
    its `turn`. With `future_plans` the turns after a line's first are played as the best of that
    many whole-turn plans by the checkpoint's own judge (`SearchSpec.future_plans`): the lines for a
    judge of the next round."""
    config = config or LobbyConfig()
    if config.duos:
        raise ValueError("the judge's data is from Solo lobbies")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    model, _ = checkpoint.load(model_path)
    if future_plans > 1 and getattr(model, "judge", None) is None:
        raise ValueError("the plans of a line's later turns are scored by the checkpoint's judge, and this checkpoint has none")
    opts = checkpoint_options(model_path)
    spec = SearchSpec(
        top_m=top_m, sims=sims, temperature=0.0, gumbel_noise=True, horizon="next_end", ahead=ahead, value="strength", trace=True,
        future_plans=future_plans,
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
        shard = {k: np.concatenate([p[k] for p in parts]) for k in parts[0] if not k.startswith("_")}
        for pre, key in (("", "_packed"), ("last_", "_last_packed")):
            shard[pre + "num_ptr"], shard[pre + "num_idx"], shard[pre + "num_val"] = packing.concat_packed([p[key] for p in parts])  # type: ignore[misc]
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
            # The state a line's last turn ended in (zeros for a line knocked out on the way).
            none = tuple(np.zeros_like(part) for part in trace[0][1])
            ends = [x[4] if x[4] is not None else none for x in trace]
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
                "last_player_vec": np.stack([e[0] for e in ends]).astype(np.float32),
                "last_slot_card_ids": np.stack([e[1] for e in ends]).astype(np.uint16),
                "_packed": packing.pack_rows(np.stack([x[1][2] for x in trace])),  # type: ignore[dict-item]
                "_last_packed": packing.pack_rows(np.stack([e[2] for e in ends])),  # type: ignore[dict-item]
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


def judge_from(model: torch.nn.Module, seed: int = 0) -> Judge:
    """A judge for `model`: a network of its architecture with a scalar critic, started from its
    weights (the critic's last layer, whose shape changes, is new), with every turn's share of the
    strength now at 1 and its level at 0."""
    cfg = dict(model.config)
    cfg.update(value_places=0, aux_heads=0)
    torch.manual_seed(seed)
    net = checkpoint.model_from_config(cfg)
    own = net.state_dict()
    state = {k: v for k, v in model.state_dict().items() if k in own and v.shape == own[k].shape}
    net.load_state_dict(state, strict=False)
    return Judge(net)


def save_with(out: str, model: torch.nn.Module, ckpt: dict[str, Any], judge: Judge, **about: Any) -> None:
    """Save the checkpoint `(model, ckpt)` unchanged to `out`, with `judge` in `extra["judge"]`."""
    extra = dict(ckpt.get("extra") or {})
    extra["judge"] = {"config": dict(judge.config), "state": {k: v.detach().cpu() for k, v in judge.state_dict().items()}, **about}
    checkpoint.save(out, model, iteration=int(ckpt.get("iteration", 0)), args=dict(ckpt.get("args") or {}), extra=extra)
    print(f"saved {out}", flush=True)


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
def predict(judge: Judge, data: dict[str, np.ndarray], rows: np.ndarray, minibatch: int, device: torch.device) -> np.ndarray:
    """The strength (log2) the judge expects at its horizon for `rows` of `data`."""
    was = judge.training
    judge.eval()
    out = []
    for i in range(0, len(rows), minibatch):
        idx = rows[i : i + minibatch]
        share, rest = judge(*_batch(data, idx, device))
        out.append(share.float().cpu().numpy() * data["now"][idx] + rest.float().cpu().numpy())
    judge.train(was)
    return np.concatenate(out).astype(np.float32) if out else np.zeros(0, dtype=np.float32)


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


def _optimizer(judge: Judge, lr: float) -> torch.optim.Optimizer:
    """Adam; the per-turn numbers, which few rows of a batch touch, step ten times as far."""
    return torch.optim.Adam(
        [{"params": list(judge.net.parameters()), "lr": lr}, {"params": [judge.now_weight, judge.level], "lr": 10.0 * lr}]
    )


def decision_ids(data: dict[str, np.ndarray]) -> np.ndarray:
    """Each row's decision, unique over several `lines` directories (`load_data` offsets their games)."""
    return data["game"].astype(np.int64) * 4096 + data["decision"].astype(np.int64) % 4096


def _center(x: np.ndarray, group: np.ndarray) -> np.ndarray:
    """`x` minus the mean of its group (`group`: an index 0..G-1 per row)."""
    sums = np.bincount(group, weights=x)
    return x - (sums / np.maximum(1, np.bincount(group)))[group]


def fit_now(
    now: np.ndarray, ahead: np.ndarray, turn: np.ndarray, decision: np.ndarray | None = None, floor: int = 200
) -> tuple[np.ndarray, np.ndarray]:
    """The least-squares start of a judge's per-turn numbers, `(share, level)` with `Judge.TURNS`
    entries each (the last for every later turn): the slope of the strength `ahead` on the strength
    `now` among the rows of a turn, and the mean of what that leaves. With `decision`, the slope is
    taken inside each decision (both against the mean of the decision's rows). A turn with fewer than
    `floor` rows gets the slope of all rows."""
    t = np.clip(turn.astype(np.int64), 0, Judge.TURNS - 1)
    group = np.unique(t if decision is None else decision, return_inverse=True)[1]
    n, a = _center(now.astype(np.float64), group), _center(ahead.astype(np.float64), group)
    slope = lambda m: float(n[m] @ a[m]) / max(1e-9, float(n[m] @ n[m]))
    share = np.full(Judge.TURNS, slope(np.ones(len(n), dtype=bool)))
    level = np.zeros(Judge.TURNS)
    for k in range(Judge.TURNS):
        m = t == k
        if int(m.sum()) >= floor:
            share[k] = slope(m)
        if m.any():
            level[k] = float(np.mean(ahead[m] - share[k] * now[m]))
    return share.astype(np.float32), level.astype(np.float32)


def _start(judge: Judge, share: np.ndarray, level: np.ndarray) -> None:
    with torch.no_grad():
        judge.now_weight.copy_(torch.from_numpy(share))
        judge.level.copy_(torch.from_numpy(level))


def within_report(now: np.ndarray, ahead: np.ndarray, pred: np.ndarray, decision: np.ndarray) -> dict[str, float]:
    """How well a judge orders the lines of one decision. Everything is taken against the mean of
    the line's decision: the correlation of the strength `ahead` with the strength `now` (`now`),
    with the judge's `pred`iction (`judge`), and with their best mix (`mix`, the weights `w_now` and
    `w_judge` by least squares on these same rows: 0 and 1 for a judge that uses the strength now as
    it should). `r2` is the share of the variance of the strength ahead that the judge explains, and
    `sd_now`, `sd_judge` and `sd_ahead` are the spreads inside a decision."""
    _, group = np.unique(decision, return_inverse=True)
    n, a, j = (_center(v.astype(np.float64), group) for v in (now, ahead, pred))
    corr = lambda x: float(np.corrcoef(x, a)[0, 1]) if x.std() > 0 and a.std() > 0 else 0.0
    w = np.linalg.lstsq(np.stack([n, j], axis=1), a, rcond=None)[0]
    return {
        "now": corr(n),
        "judge": corr(j),
        "mix": corr(w[0] * n + w[1] * j),
        "w_now": float(w[0]),
        "w_judge": float(w[1]),
        "r2": 1.0 - float(np.mean((a - j) ** 2)) / max(1e-12, float(np.mean(a**2))),
        "sd_now": float(n.std()),
        "sd_judge": float(j.std()),
        "sd_ahead": float(a.std()),
    }


def bootstrapped(judge: Judge, data: dict[str, np.ndarray], column: int, device: torch.device) -> dict[str, np.ndarray]:
    """Line `data` with one column of strength ahead: what `judge` expects of the state each line's
    last turn ended in, which is that judge's horizon further on than the line played."""
    if "last_player_vec" not in data:
        raise ValueError("this line data holds no last states (it was made before they were traced)")
    last = {"player_vec": data["last_player_vec"], "slot_card_ids": data["last_slot_card_ids"], "mask_bits": data["mask_bits"]}
    last.update({k: data["last_" + k] for k in ("num_ptr", "num_idx", "num_val")})
    last["now"] = data["ahead"][:, column]
    rows = np.flatnonzero(data["ahead_ok"][:, column])
    ahead = np.zeros((len(data["now"]), 1), dtype=np.float32)
    ahead[rows, 0] = predict(judge, last, rows, 4096, device)
    return {**data, "ahead": ahead, "ahead_ok": data["ahead_ok"][:, [column]]}


TURN_BANDS = ((3, 4), (5, 6), (7, 8), (9, 10), (11, 12), (13, 99))


def within_by_turn(now: np.ndarray, ahead: np.ndarray, pred: np.ndarray, decision: np.ndarray, turn: np.ndarray) -> list[dict[str, float]]:
    """`within_report` for the rows of each of `TURN_BANDS` (those with at least 50 rows)."""
    out = []
    for lo, hi in TURN_BANDS:
        m = (turn >= lo) & (turn <= hi)
        if int(m.sum()) >= 50:
            out.append({"from": lo, "to": hi, "rows": int(m.sum()), **within_report(now[m], ahead[m], pred[m], decision[m])})
    return out


def _train_within(
    judge: Judge,
    data: dict[str, np.ndarray],
    column: int,
    epochs: int,
    lr: float,
    minibatch: int,
    holdout: float,
    seed: int,
    min_turn: int,
    start: bool,
    level: float = 0.1,
) -> list[dict[str, Any]]:
    """`train` on line data, with the loss inside each decision (see the module docstring)."""
    device = next(judge.parameters()).device
    now = data["now"].astype(np.float32)
    ahead = data["ahead"][:, column].astype(np.float32)
    turns = data["turn"].astype(np.int64)
    dec = decision_ids(data)
    ok = data["ahead_ok"][:, column] & (data["turn"] >= min_turn)
    train_idx, val_idx = split_games(data["game"], holdout, seed)
    train_idx, val_idx = train_idx[ok[train_idx]], val_idx[ok[val_idx]]
    if len(train_idx) == 0 or len(val_idx) == 0:
        raise ValueError("no rows to train on, or none held out")
    if start:
        _start(judge, *fit_now(now[train_idx], ahead[train_idx], turns[train_idx], dec[train_idx]))
    # Whole decisions go into a batch together: the rows sorted by decision, cut where one ends.
    train_idx = train_idx[np.argsort(dec[train_idx], kind="stable")]
    cuts = np.flatnonzero(np.diff(dec[train_idx])) + 1
    groups = np.split(train_idx, cuts)
    steps = max(1, epochs * max(1, len(train_idx) // minibatch))
    opt = _optimizer(judge, lr)
    sched = _schedule(opt, steps)
    rng = np.random.default_rng(seed)
    history: list[dict[str, Any]] = []
    t0 = time.time()

    def report(epoch: int) -> None:
        pred = predict(judge, data, val_idx, 4096, device)
        row: dict[str, Any] = {"epoch": epoch, **within_report(now[val_idx], ahead[val_idx], pred, dec[val_idx])}
        row["rmse"] = float(np.sqrt(np.mean((ahead[val_idx] - pred) ** 2)))
        row["seconds"] = round(time.time() - t0, 1)
        if epoch == epochs:
            row["by_turn"] = within_by_turn(now[val_idx], ahead[val_idx], pred, dec[val_idx], turns[val_idx])
            row["now_weight"] = [round(float(x), 4) for x in judge.now_weight.detach().cpu()]
        history.append(row)
        _print_within(row, f"epoch {epoch}/{epochs} | held-out rmse {row['rmse']:.3f} | {row['seconds']:.0f}s")

    print(f"{len(train_idx)} lines of {len(groups)} decisions to train on, {len(val_idx)} lines held out", flush=True)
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
            share, rest = judge(*_batch(data, idx, device))
            pred = share * torch.from_numpy(now[idx]).to(device) + rest
            target = torch.from_numpy(ahead[idx]).to(device)
            count = torch.zeros(len(take), device=device).index_add_(0, group, torch.ones_like(target))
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
    judge: Judge,
    data: dict[str, np.ndarray],
    column: int,
    epochs: int = 8,
    lr: float = 3e-4,
    minibatch: int = 1024,
    holdout: float = 0.05,
    seed: int = 0,
    min_turn: int = 1,
    within: bool = False,
    start: bool = True,
) -> list[dict[str, Any]]:
    """Fit `judge` to the strength in `data`'s column `column` (see the module docstring), in place.
    With `start`, its per-turn numbers first take their least-squares values on the training rows
    (`fit_now`). Returns one entry per epoch (epoch 0 is before training) with the held-out numbers.
    With `within` (line data): the loss inside each decision, and `within_report`'s numbers.
    Without: the root-mean-square error in log2, and the share explained of the variance of the
    growth (the strength then over the strength now), next to its mean (`r2`) and next to the mean
    growth of each turn (`r2_turn`)."""
    if within:
        if "decision" not in data:
            raise ValueError("--within is for line data (`judge lines`)")
        return _train_within(judge, data, column, epochs, lr, minibatch, holdout, seed, min_turn, start)
    device = next(judge.parameters()).device
    # A board that measures nothing (empty, or weaker than seven 1/1 minions) counts as strength 1,
    # log2 0, as the search counts it.
    now = data["now"].astype(np.float32)
    ahead = data["ahead"][:, column].astype(np.float32)
    growth = ahead - now
    ok = data["ahead_ok"][:, column] & (data["turn"] >= min_turn)
    train_idx, val_idx = split_games(data["game"], holdout, seed)
    train_idx, val_idx = train_idx[ok[train_idx]], val_idx[ok[val_idx]]
    if len(train_idx) == 0 or len(val_idx) == 0:
        raise ValueError("no rows to train on, or none held out")
    turns = data["turn"].astype(np.int64)
    if start:
        _start(judge, *fit_now(now[train_idx], ahead[train_idx], turns[train_idx]))
    # The plain predictors of the growth, from the training rows.
    mean = float(growth[train_idx].mean())
    by_turn = np.full(int(turns.max()) + 1, mean, dtype=np.float32)
    for t in np.unique(turns[train_idx]):
        by_turn[t] = growth[train_idx][turns[train_idx] == t].mean()
    target_val = growth[val_idx]
    base_turn = by_turn[turns[val_idx]]
    r2_of_turn = _explained(target_val, base_turn)
    opt = _optimizer(judge, lr)
    steps = max(1, epochs * ((len(train_idx) + minibatch - 1) // minibatch))
    sched = _schedule(opt, steps)
    rng = np.random.default_rng(seed)
    history: list[dict[str, Any]] = []
    t0 = time.time()

    def report(epoch: int) -> None:
        resid = ahead[val_idx] - predict(judge, data, val_idx, 4096, device)
        row = {
            "epoch": epoch,
            "rmse": float(np.sqrt(np.mean(resid**2))),
            "r2": 1.0 - float(np.mean(resid**2)) / max(1e-12, float(np.var(target_val))),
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
        for at in range(0, len(order), minibatch):
            idx = np.sort(order[at : at + minibatch])
            share, rest = judge(*_batch(data, idx, device))
            pred = share * torch.from_numpy(now[idx]).to(device) + rest
            loss = F.huber_loss(pred, torch.from_numpy(ahead[idx]).to(device), delta=1.0)
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(judge.parameters(), 1.0)
            opt.step()
            sched.step()
        judge.eval()
        report(epoch)
    return history


def _print_within(row: dict[str, Any], head: str) -> None:
    print(
        f"{head} | inside a decision: the strength ahead follows the strength now {row['now']:.3f},"
        f" the judge {row['judge']:.3f}, their best mix {row['mix']:.3f} ({row['w_now']:+.2f} now, {row['w_judge']:+.2f} judge)"
        f" | spread: now {row['sd_now']:.3f}, judge {row['sd_judge']:.3f}, ahead {row['sd_ahead']:.3f}",
        flush=True,
    )
    for band in row.get("by_turn", ()):
        print(
            f"  turns {band['from']}-{band['to'] if band['to'] < 99 else 'on'}: now {band['now']:.3f}, the judge {band['judge']:.3f},"
            f" best mix {band['mix']:.3f} | {band['rows']} lines",
            flush=True,
        )


def check(model_path: str, data_dir: str, horizon: int | None = None, device: str | None = None) -> dict[str, Any]:
    """How the judge of `model_path` orders the lines of each decision in the line data `data_dir`,
    against the strength the lines measured `horizon` turns on (default: the data's last horizon).
    The data should be lobbies the judge was not trained on. The judge's own horizon may be another
    one: a judge of four turns bootstrapped from lines of two is checked on lines of four."""
    model, ckpt = checkpoint.load(model_path)
    judge = getattr(model, "judge", None)
    if judge is None:
        raise ValueError("this checkpoint has no judge")
    meta_path = Path(str(data_dir).split(",")[0]) / "meta.json"
    horizons = list((json.loads(meta_path.read_text()) if meta_path.exists() else {}).get("horizons") or (2,))
    column = horizons.index(horizon) if horizon is not None else len(horizons) - 1
    data = load_data(data_dir)
    if "decision" not in data:
        raise ValueError("check is for line data (`judge lines`)")
    dev = pick_device(device)
    rows = np.flatnonzero(data["ahead_ok"][:, column])
    pred = predict(judge.to(dev), data, rows, 4096, dev)
    now, ahead, dec = data["now"][rows], data["ahead"][rows, column], decision_ids(data)[rows]
    out: dict[str, Any] = {"lines": len(rows), "decisions": len(np.unique(dec)), "horizon": horizons[column], **within_report(now, ahead, pred, dec)}
    out["by_turn"] = within_by_turn(now, ahead, pred, dec, data["turn"][rows].astype(np.int64))
    own = (ckpt.get("extra") or {}).get("judge", {}).get("horizon")
    _print_within(out, f"a judge of {own} turns on {len(rows)} lines of {out['decisions']} decisions, strength {horizons[column]} turns on")
    return out


def _least_squares(columns: list[np.ndarray], y: np.ndarray) -> np.ndarray:
    """The coefficients of `y` on `columns` (each centered) and a constant."""
    x = np.column_stack([*[c - c.mean() for c in columns], np.ones(len(y))])
    return np.linalg.lstsq(x, y, rcond=None)[0]


def _ends_worth(place: np.ndarray, ends: tuple[tuple[np.ndarray, float | None], ...], columns: list[np.ndarray], at: int) -> float:
    """What `columns[at]` is worth in places through the way a seat's game goes: over `ends` (a mask
    of the seats that end that way, and the place it means, or None for their mean place), the slope
    of the end on the column, next to the other columns, times that place."""
    n, out = len(place), 0.0
    for end, worth in ends:
        if 30 <= int(end.sum()) <= n - 30:
            slope = _least_squares(columns, end.astype(np.float64))[at]
            out += float(slope) * (float(place[end].mean()) if worth is None else worth)
    return out


def _fill(table: np.ndarray) -> np.ndarray:
    """A cell with no fit takes the nearest Health band of its turn, and a turn with none the nearest turn."""
    for t in range(len(table)):
        known = np.flatnonzero(~np.isnan(table[t]))
        if len(known):
            for b in np.flatnonzero(np.isnan(table[t])):
                table[t, b] = table[t, known[np.argmin(np.abs(known - b))]]
    known = np.flatnonzero(~np.isnan(table[:, 0]))
    for t in np.flatnonzero(np.isnan(table[:, 0])):
        table[t] = table[known[np.argmin(np.abs(known - t))]]
    return table.astype(np.float32)


def place_fit(data: dict[str, np.ndarray], column: int = 0, floor: int = 600, far_column: int | None = None) -> dict[str, Any]:
    """What a seat's final place owes to its strength now and to its strength at the horizon, by turn
    and Health band, between the seats of ordinary lobbies (turn-end data, `generate`).

    A seat's board as a turn ends counts twice. It fights the combats before the horizon: a weaker
    board loses more Health in them and is more often knocked out before the horizon, and a seat
    knocked out takes a late place. And it is what the board at the horizon grows from, which the
    judge predicts. A seat is knocked out before the horizon, or wins its lobby before it, or is alive
    there, and its expected place is the sum over the three. For the seats of one turn and Health band:

        worth of the strength now = slope of (knocked out) on it * mean place of those knocked out
                                    + slope of (won) on it * 1
                                    + slope of (alive at the horizon) on it * mean place of those alive
                                    + share alive at the horizon * slope of place on the strength now
        worth of the strength at the horizon = share alive at the horizon * slope of place on it

    with the two slopes of place taken together, among the seats alive at the horizon, next to
    Health. Both worths are places per doubling of strength, negative when a stronger board places
    better. `tempo` is the first as a share of their sum, clipped to 0..1: the share of a line's score
    that should be its strength now (`Judge.tempo`).

    With `far_column`, a second and later horizon, the seats alive at the first one go on in the same
    way: knocked out before the far horizon, or winning before it, or alive there. The strength now
    and the strength at the first horizon are each worth what they change of that, and the strength
    at the far horizon its slope among the seats alive there (the three slopes of place together).
    `tempo` is then the strength now's share of the three, and `far_share` the far horizon's share of
    the other two (`Judge.far_share`). A cell with too few seats alive at the far horizon is fitted
    with the first horizon alone.

    A cell with fewer than `floor` seats takes the nearest Health band of its turn, and a turn with
    no seats the nearest turn."""
    turn = np.clip(data["turn"].astype(np.int64), 0, Judge.TURNS - 1)
    place = data["place"].astype(np.float64)
    now = data["now"].astype(np.float64)
    ahead = data["ahead"][:, column].astype(np.float64)
    alive = data["ahead_ok"][:, column].astype(bool)
    two = far_column is not None
    far = data["ahead"][:, far_column].astype(np.float64) if two else ahead
    alive_far = alive & data["ahead_ok"][:, far_column].astype(bool) if two else alive
    health = data["player_vec"][:, 1].astype(np.float64) * 30.0 + data["player_vec"][:, 2].astype(np.float64) * 10.0
    band = np.searchsorted(np.asarray(Judge.HEALTH), health, side="left")
    bands = len(Judge.HEALTH) + 1
    tempo = np.full((Judge.TURNS, bands), np.nan)
    far_share = np.full((Judge.TURNS, bands), np.nan)
    cells = []

    def ends(rows: np.ndarray, there: np.ndarray) -> tuple[tuple[np.ndarray, float | None], ...]:
        """The three ways the seats `rows` go before a horizon: knocked out, the lobby won, alive `there`."""
        return (~there[rows] & (place[rows] > 1.0), None), (~there[rows] & (place[rows] <= 1.0), 1.0), (there[rows], None)

    for t in range(Judge.TURNS):
        for b in range(bands):
            m = (turn == t) & (band == b)
            n = int(m.sum())
            if n < floor:
                continue
            k, k2 = m & alive, m & alive_far
            w = [_ends_worth(place[m], ends(m, alive), [now[m], health[m]], 0), 0.0, 0.0]
            if two and int(k2.sum()) >= floor // 3:
                at = [now[k], ahead[k], health[k]]
                share = float(k.sum()) / n
                w[0] += share * _ends_worth(place[k], ends(k, alive_far), at, 0)
                w[1] += share * _ends_worth(place[k], ends(k, alive_far), at, 1)
                c = _least_squares([now[k2], ahead[k2], far[k2], health[k2]], place[k2])
                for i in range(3):
                    w[i] += float(c[i]) * float(k2.sum()) / n
            elif int(k.sum()) >= floor // 3:
                c = _least_squares([now[k], ahead[k], health[k]], place[k])
                w[0] += float(c[0]) * float(k.sum()) / n
                w[1] += float(c[1]) * float(k.sum()) / n
            good = [min(x, 0.0) for x in w]  # a worth of the wrong sign counts for nothing
            if sum(good) >= 0.0:
                continue
            tempo[t, b] = good[0] / sum(good)
            far_share[t, b] = good[2] / (good[1] + good[2]) + 0.0 if good[1] + good[2] < 0.0 else 0.0
            cells.append(
                {
                    "turn": t,
                    "band": b,
                    "seats": n,
                    "out": float((~alive[m] & (place[m] > 1.0)).mean()),
                    "now": w[0],
                    "ahead": w[1],
                    "far": w[2],
                    "tempo": float(tempo[t, b]),
                    "far_share": float(far_share[t, b]),
                }
            )
    if not cells:
        raise ValueError(f"no turn and Health band holds {floor} seats")
    return {"tempo": _fill(tempo), "far_share": _fill(far_share), "cells": cells}


def run_place(
    data_dir: str,
    model_path: str | None = None,
    out: str | None = None,
    horizon: int | None = None,
    floor: int = 600,
    far_path: str | None = None,
) -> dict[str, Any]:
    """`place_fit` on the turn-end data `data_dir`, printed. With `model_path` and `out`, the
    checkpoint is saved to `out` with the fit as its judge's `tempo` (the horizon is then the
    judge's own unless `horizon` is given). With `far_path`, a checkpoint whose judge has a longer
    horizon, that judge is saved with it as its far judge, with the fit's `far_share`."""
    meta_path = Path(str(data_dir).split(",")[0]) / "meta.json"
    horizons = list((json.loads(meta_path.read_text()) if meta_path.exists() else {}).get("horizons") or (2, 4))
    model = ckpt = far_judge = far_horizon = None
    if model_path:
        model, ckpt = checkpoint.load(model_path)
        if getattr(model, "judge", None) is None:
            raise ValueError("this checkpoint has no judge")
        horizon = horizon or int(ckpt["extra"]["judge"].get("horizon") or horizons[0])
    horizon = horizon or horizons[0]
    if far_path:
        if model is None:
            raise ValueError("--far goes with --model: the far judge is saved with that checkpoint's judge")
        far_model, far_ckpt = checkpoint.load(far_path)
        far_judge = getattr(far_model, "judge", None)
        if far_judge is None:
            raise ValueError("the far checkpoint has no judge")
        far_horizon = int(far_ckpt["extra"]["judge"].get("horizon") or 0)
        if far_horizon <= horizon:
            raise ValueError(f"the far judge looks {far_horizon} turns on, no further than the judge's {horizon}")
    for h in (horizon, far_horizon):
        if h is not None and h not in horizons:
            raise ValueError(f"the data holds the horizons {horizons}, not {h}")
    data = load_data(data_dir)
    if "place" not in data:
        raise ValueError("place is for turn-end data (`judge generate`)")
    fit = place_fit(data, horizons.index(horizon), floor, horizons.index(far_horizon) if far_horizon else None)
    names = [f"Health to {int(h)}" for h in Judge.HEALTH] + [f"Health above {int(Judge.HEALTH[-1])}"]
    print(
        f"{len(data['turn'])} turn ends of {len(np.unique(data['game']))} lobbies | horizon {horizon} turns"
        + (f", far horizon {far_horizon} turns" if far_horizon else "")
        + " | each cell: seats, knocked out before the horizon, places a doubling of strength now is worth, places a "
        "doubling at the horizon is worth, "
        + ("places a doubling at the far horizon is worth, " if far_horizon else "")
        + "the share of the score for the strength now"
        + (", the far judge's share of the rest" if far_horizon else ""),
        flush=True,
    )
    by = {(c["turn"], c["band"]): c for c in fit["cells"]}
    for t in range(Judge.TURNS):
        if not any((t, b) in by for b in range(len(names))):
            continue
        row = []
        for b, name in enumerate(names):
            c = by.get((t, b))
            if c is None:
                row.append(f"{name}: ({fit['tempo'][t, b]:.2f}" + (f", {fit['far_share'][t, b]:.2f})" if far_horizon else ")"))
            elif far_horizon:
                row.append(
                    f"{name}: {c['seats']}, {c['out']:.0%}, {c['now']:+.2f}, {c['ahead']:+.2f}, {c['far']:+.2f}, "
                    f"{c['tempo']:.2f}, {c['far_share']:.2f}"
                )
            else:
                row.append(f"{name}: {c['seats']}, {c['out']:.0%}, {c['now']:+.2f}, {c['ahead']:+.2f}, {c['tempo']:.2f}")
        print(f"  turn {t}{' on' if t == Judge.TURNS - 1 else ''} | " + " | ".join(row), flush=True)
    if model is not None and out:
        judge = model.judge
        judge.tempo.copy_(torch.from_numpy(fit["tempo"]))
        judge.far_share.zero_()
        judge.far = None
        about = {k: v for k, v in ckpt["extra"]["judge"].items() if k not in ("config", "state", "far")}
        about["tempo"] = {"data": str(data_dir), "horizon": horizon, "cells": fit["cells"]}
        if far_judge is not None:
            # The far judge is its prediction alone: the tables are this judge's.
            far_judge.far = None
            far_judge.tempo.zero_()
            far_judge.far_share.zero_()
            judge.far = far_judge
            judge.far_share.copy_(torch.from_numpy(fit["far_share"]))
            about["tempo"]["far_horizon"] = far_horizon
            about["far"] = {"init": str(far_path), "horizon": far_horizon}
        save_with(out, model, ckpt, judge, **about)
    return fit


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
    bootstrap: bool = False,
) -> list[dict[str, Any]]:
    """Train a judge for `init_path` on `data_dir` and save the checkpoint with it to `out`. If
    `init_path` has a judge already, that one is trained on. With `bootstrap` (line data), that
    judge first scores the state each line's last turn ended in, and those scores are the targets:
    the judge that comes out looks its own horizon further than the lines played."""
    model, ckpt = checkpoint.load(init_path)
    meta_path = Path(str(data_dir).split(",")[0]) / "meta.json"
    meta = json.loads(meta_path.read_text()) if meta_path.exists() else {}
    horizons = list(meta.get("horizons") or (2, 4))
    if horizon not in horizons:
        raise ValueError(f"the data holds the horizons {horizons}, not {horizon}")
    data = load_data(data_dir)
    dev = pick_device(device)
    judge = getattr(model, "judge", None)
    new = judge is None
    if new:
        judge = judge_from(model, seed)
    else:
        # What is trained is the prediction: the tables and the far judge of `place` are left behind.
        judge.far = None
        judge.tempo.zero_()
        judge.far_share.zero_()
    judge = judge.to(dev)
    column, played = horizons.index(horizon), horizon
    if bootstrap:
        if new:
            raise ValueError("--bootstrap: the init checkpoint has no judge to score the lines' last states")
        data, column = bootstrapped(judge, data, column, dev), 0
        horizon += int(ckpt["extra"]["judge"]["horizon"])
    print(f"{len(data['now'])} rows, {len(np.unique(data['game']))} games | horizon {horizon} turns", flush=True)
    # A judge with a new horizon takes its per-turn numbers afresh.
    history = train(judge, data, column, epochs, lr, minibatch, holdout, seed, min_turn, within, start=new or bootstrap)
    save_with(
        out,
        model,
        ckpt,
        judge,
        horizon=horizon,
        played=played,
        data=str(data_dir),
        data_meta={k: v for k, v in meta.items() if k != "shards"},
        epochs=epochs,
        lr=lr,
        minibatch=minibatch,
        holdout=holdout,
        min_turn=min_turn,
        within=within,
        history=history,
        metrics=history[-1] if history else {},
    )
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
    n.add_argument(
        "--future-plans", type=int, default=0,
        help="play a line's later turns as the best of this many whole-turn plans by the checkpoint's judge (0: the policy plays them)",
    )
    t = sub.add_parser("train", help="fit a judge to the strength some turns on and save the checkpoint with it")
    t.add_argument("--init", required=True, help="the checkpoint the judge is for (it is saved unchanged, with the judge)")
    t.add_argument("--data", required=True, help="a data directory, or several, comma-separated")
    t.add_argument("--out", required=True)
    t.add_argument("--horizon", type=int, default=2, help="the turns ahead the judge predicts (one of the data's horizons)")
    t.add_argument("--epochs", type=int, default=8)
    t.add_argument("--lr", type=float, default=3e-4)
    t.add_argument("--minibatch", type=int, default=1024)
    t.add_argument("--holdout", type=float, default=0.05)
    t.add_argument("--min-turn", type=int, default=1, help="leave out the turn ends before this turn")
    t.add_argument("--within", action="store_true", help="line data (`lines`): the loss inside each decision")
    t.add_argument(
        "--bootstrap",
        action="store_true",
        help="line data: the targets are what the init checkpoint's own judge expects of each line's last state, so "
        "the new judge looks that judge's horizon further than the lines played",
    )
    t.add_argument("--threads", type=int, default=default_threads())
    t.add_argument("--seed", type=int, default=0)
    add_device_arg(t)
    c = sub.add_parser("check", help="how a checkpoint's judge orders the lines of each decision in line data it has not seen")
    c.add_argument("--model", required=True)
    c.add_argument("--data", required=True, help="a `lines` directory, or several, comma-separated")
    c.add_argument("--horizon", type=int, default=None, help="the turns ahead to check against (default: the data's last)")
    add_device_arg(c)
    pl = sub.add_parser("place", help="fit the share of a line's score that is its strength now, by turn and Health, to final places")
    pl.add_argument("--data", required=True, help="a `generate` directory (turn ends with final places), or several")
    pl.add_argument("--model", default=None, help="a checkpoint with a judge, to save with the fit as its judge's tempo")
    pl.add_argument("--out", default=None)
    pl.add_argument("--horizon", type=int, default=None, help="the turns ahead (default: the judge's own, or the data's first)")
    pl.add_argument("--floor", type=int, default=600, help="the seats a turn and Health band needs for a fit of its own")
    pl.add_argument(
        "--far",
        default=None,
        help="a checkpoint whose judge has a longer horizon, to save as the far judge with its share of the prediction",
    )
    args = p.parse_args(argv)
    if args.cmd == "check":
        check(args.model, args.data, args.horizon, args.device)
    elif args.cmd == "place":
        run_place(args.data, args.model, args.out, args.horizon, args.floor, args.far)
    elif args.cmd == "generate":
        horizons = tuple(int(x) for x in args.horizons.split(",") if x.strip())
        generate(args.model, args.out, args.lobbies, args.workers, args.seed, args.chunk, horizons)
    elif args.cmd == "lines":
        generate_lines(
            args.model, args.out, args.lobbies, args.seed, args.rate, args.min_turn, args.ahead, args.search_m,
            args.search_sims, args.chunk, future_plans=args.future_plans,
        )
    else:
        torch.set_num_threads(args.threads)
        run_train(
            args.init, args.data, args.out, args.horizon, args.epochs, args.lr, args.minibatch, args.holdout,
            args.device, args.seed, args.min_turn, args.within, args.bootstrap,
        )


if __name__ == "__main__":
    main()
