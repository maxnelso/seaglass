"""Rate any agent on a fixed ladder of rule bots, and compare two ratings.

    python -m seaglass_rl.ladder rate runs/solo/latest.pt                 # fast ladder, 500 lobbies
    python -m seaglass_rl.ladder rate 9kgamerbot --out results/9k.json
    python -m seaglass_rl.ladder rate runs/solo/latest.pt --ladder slow   # adds a SovereignBot seat; slow
    python -m seaglass_rl.ladder compare results/a.json results/b.json
    python -m seaglass_rl.ladder rate runs/solo/latest.pt --search       # search inside the turn (search.py)
    python -m seaglass_rl.ladder versus a.pt b.pt --search-a --games 200  # head to head, 4 seats each
    # two searches head to head: a's lines scored by its judge, b's by the strength as the turn ends
    python -m seaglass_rl.ladder versus j.pt j.pt --search-a --search-b --search-value judge --search-b-set value=strength
    python -m seaglass_rl.ladder versus a.pt b.pt --greedy-a --greedy-b  # both take their most likely action
    python -m seaglass_rl.ladder versus a.pt b.pt --final-turn 16 --damage-cap 1  # which builds the stronger board by turn 16
    python -m seaglass_rl.ladder versus a.pt a.pt --position-a on        # what a board's order by search is worth

The agent takes 2 of the 8 seats of every Solo lobby. The other 6 are the ladder's anchors, rule
bots that must not change between runs. The seeds are fixed, and the seat shuffle does not depend on
the agent, so every agent rated on the same ladder and seed plays the same lobbies in the same
seats. That makes comparisons paired.

Average place: 4.5 is level with the field, lower is better. The standard errors are clustered by
lobby, since the agent's two seats in a lobby are not independent. A difference inside 2 standard
errors is noise. Results record the commit and a fingerprint of the engine build.

`versus` plays two agents against each other instead: each takes 4 of the 8 seats of every Solo lobby
(seats shuffled with the seed alone). It is the most sensitive check of one agent against another, for
example the same checkpoint with and without search. 4.5 is level.

Besides placement, a result reports the agent's behavior by turn (Tavern Tier, Gold left, actions)
and its probe score by turn (`probe.py`): the win rate of its end-of-turn board against reference
boards from the same turn.

Placement and the probe are relative to the field. The human yardstick (`yardstick.py`) is the
absolute mark: the win rate of the agent's boards on turns 10 to 16 against a fixed set of human
winner boards, at the published stats and at a tenth of them. A result also reports the style
behind the number: the board's total stats and its Tier 5 and 6 minions by turn, and the minion
types of the agent's last boards.

A checkpoint trained on a forced leveling curve (`curriculum.py`, `train_lobby --force-curve`) is
rated on that curve (`--force-curve checkpoint`, the default). `--force-curve off` rates it with no
curve, which is the only rating that says whether it levels by itself.
"""

from __future__ import annotations

import argparse
import dataclasses
import hashlib
import json
import math
import os
import random
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import numpy as np

from .curriculum import label as curve_label
from .curriculum import parse_curve
from .device import default_workers
from .positioning import PositionSpec
from .play import BOTS, GameSpec, LobbyConfig, Player, PlayOptions
from .probe import ProbeSpec, library_for, library_summary
from .search import SearchSpec
from .yardstick import YardstickSpec

AGENT = "agent"
KINDS = (
    "buy",
    "sell",
    "refresh",
    "upgrade_tavern",
    "play",
    "reposition",
    "toggle_freeze",
    "hero_power",
    "choose_discover",
    "forced_upgrade",
)
TIER_TURNS = (3, 5, 7, 9, 11)
# The turns of the yardstick's headline numbers (`format_summary`); the gate is `HUMAN_GATE_TURN`.
HUMAN_TURNS = (10, 12, 14)
HUMAN_GATE_TURN = 13


@dataclasses.dataclass(frozen=True)
class Ladder:
    """The agent's seats and the anchors that fill the rest."""

    name: str
    anchors: tuple[str, ...]  # the anchor seats (bot names from `play.BOTS`)
    agent_seats: int = 2
    games: int = 500
    seed: int = 5_000_000


LADDERS = {
    "fast": Ladder(
        "fast",
        ("9kgamerbot", "9kgamerbot", "9kgamerbot-tempo", "9kgamerbot-tempo", "heuristic", "heuristic"),
        games=500,
        seed=5_000_000,
    ),
    "slow": Ladder(
        "slow",
        ("sovereign", "9kgamerbot", "9kgamerbot", "9kgamerbot-tempo", "9kgamerbot-tempo", "heuristic"),
        games=100,
        seed=6_000_000,
    ),
}


def ladder_specs(
    ladder: Ladder, games: int, seed: int, agent_controller: str, probe: bool
) -> list[tuple[GameSpec, tuple[int, ...]]]:
    """The ladder's games, each with the agent's units. The seating is shuffled with the `AGENT`
    token, before the agent's controller is put in, so it never depends on the agent."""
    if ladder.agent_seats + len(ladder.anchors) != 8:
        raise ValueError(f"a ladder fills 8 seats, got {ladder.agent_seats} + {len(ladder.anchors)}")
    for a in ladder.anchors:
        if a not in BOTS:
            raise ValueError(f"anchor {a!r} is not a bot")
    rng = random.Random(seed)
    out = []
    for g in range(games):
        seats = [AGENT] * ladder.agent_seats + list(ladder.anchors)
        rng.shuffle(seats)
        agent_units = tuple(u for u, s in enumerate(seats) if s == AGENT)
        controllers = [agent_controller if s == AGENT else s for s in seats]
        spec = GameSpec(seed=seed + g, controllers=controllers, probe_units=agent_units if probe else ())
        out.append((spec, agent_units))
    return out


def _saved_step_cap(args: dict) -> int | None:
    """A checkpoint's saved step cap: 30 if missing (saved before the turn timer), else None or an int."""
    if "max_steps_per_turn" not in args:
        return 30
    cap = args["max_steps_per_turn"]
    return None if cap is None else int(cap)


def saved_curve(args: dict) -> tuple[tuple[int, int], ...] | None:
    """The forced curve a checkpoint is rated on: the one it was trained on when every model seat
    was forced (`--force-share` 1), else none. A checkpoint trained with only some seats forced has
    to level by itself, so it is rated with no curve."""
    if float(args.get("force_share", 1.0) or 0.0) < 1.0:
        return None
    return parse_curve(args.get("force_curve"))


def checkpoint_options(agent: Any) -> PlayOptions:
    """The move rules a checkpoint was trained with (`train_lobby.play_options`: the step cap, the
    end-of-turn step, Reposition, Freeze, pruning, the forced curve), so it is rated under the same
    rules. Defaults for a bot, a `(config, state_dict)` pair, or a checkpoint saved without its
    training arguments."""
    if not isinstance(agent, str) or agent in BOTS or not os.path.isfile(agent):
        return PlayOptions()
    from . import checkpoint

    _, ckpt = checkpoint.load(agent)
    a = ckpt.get("args") or {}
    return PlayOptions(
        max_steps_per_turn=_saved_step_cap(a),
        positioning_phase=not a.get("no_positioning_phase", False),
        allow_reposition=not a.get("no_reposition", False),
        allow_freeze=not a.get("no_freeze", False),
        shop_reorder=bool(a.get("shop_reorder", False)),
        prune_dominated=bool(a.get("prune", False)),
        auto_position=PositionSpec() if a.get("auto_position", False) else None,
        forced_curve=saved_curve(a),
    )


# -- Rating ---------------------------------------------------------------------------------------


def _git(*args: str) -> str | None:
    try:
        out = subprocess.run(
            ["git", *args],
            cwd=Path(__file__).resolve().parent,
            capture_output=True,
            text=True,
            timeout=20,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    return out.stdout if out.returncode == 0 else None


def _commit_info() -> tuple[str | None, bool | None]:
    head = _git("rev-parse", "HEAD")
    status = _git("status", "--porcelain", "--untracked-files=no")
    return (head.strip() if head else None), (bool(status.strip()) if status is not None else None)


# The source files of the ladder's anchor bots. They are pinned (Stage 5: `bots/` is frozen as a
# reference), so a change to any of them shows up as a different `anchors` fingerprint.
_ANCHOR_SOURCES = (
    "rl/seaglass_rl/bots.py",
    "rl/seaglass_rl/gamerbot.py",
    "bots/seaglass_bots/sovereign_search.py",
    "bots/seaglass_bots/sovereign_evaluator.py",
    "bots/seaglass_bots/sovereign_knowledge.py",
    "bots/seaglass_bots/sovereign_belief.py",
    "bots/seaglass_bots/sovereign_model.py",
    "bots/seaglass_bots/sovereign_positioning.py",
)


def _anchors_fingerprint() -> str | None:
    """The first 12 hex characters of the sha256 of the anchor bots' sources (`_ANCHOR_SOURCES`)."""
    root = Path(__file__).resolve().parents[2]
    h = hashlib.sha256()
    try:
        for rel in _ANCHOR_SOURCES:
            h.update(rel.encode())
            h.update((root / rel).read_bytes())
    except OSError:
        return None
    return h.hexdigest()[:12]


def _engine_fingerprint() -> str | None:
    """The first 12 hex characters of the sha256 of the compiled engine extension."""
    try:
        import seaglass

        path = None
        try:
            import importlib

            path = getattr(importlib.import_module("seaglass.seaglass"), "__file__", None)
        except ImportError:
            pass
        if path is None:
            found = sorted(Path(seaglass.__file__).resolve().parent.glob("*.so")) + sorted(
                Path(seaglass.__file__).resolve().parent.glob("*.pyd")
            )
            path = str(found[0]) if found else None
        if path is None:
            return None
        h = hashlib.sha256()
        with open(path, "rb") as f:
            for block in iter(lambda: f.read(1 << 20), b""):
                h.update(block)
        return h.hexdigest()[:12]
    except Exception:
        return None


def _place_stats(per_lobby: list[list[int]]) -> dict[str, Any]:
    """Place statistics over seats, with the standard error clustered by lobby."""
    flat = np.asarray([p for lobby in per_lobby for p in lobby], dtype=np.float64)
    means = np.asarray([np.mean(lobby) for lobby in per_lobby], dtype=np.float64)
    n = len(means)
    stderr = float(means.std(ddof=1) / math.sqrt(n)) if n > 1 else 0.0
    return {
        "seat_games": int(len(flat)),
        "avg_place": float(flat.mean()),
        "stderr": stderr,
        "top4": float((flat <= 4).mean()),
        "first": float((flat == 1).mean()),
        "places": {k: int((flat == k).sum()) for k in range(1, 9)},
    }


def _turn_table(seats: list[list[Any]], with_probe: bool) -> dict[int, dict[str, Any]]:
    """Per-turn means over a group's seats; `seats` is one list of `TurnStat` per seat-game. The
    board's total stats are heavy-tailed, so they are reported as a median."""
    by_turn: dict[int, list[Any]] = {}
    for stats in seats:
        for s in stats:
            by_turn.setdefault(s.turn, []).append(s)
    n_seats = len(seats)
    table: dict[int, dict[str, Any]] = {}
    for turn in range(1, max(by_turn, default=0) + 1):
        rows = by_turn.get(turn, [])
        n = len(rows)
        if not n:
            continue
        kinds = {k: float(np.mean([r.actions.get(k, 0) for r in rows])) for k in KINDS}
        entry: dict[str, Any] = {
            "n": n,
            "alive": n / n_seats,
            "tier": float(np.mean([r.tier for r in rows])),
            "gold_left": float(np.mean([r.gold_left for r in rows])),
            "health": float(np.mean([r.health for r in rows])),
            "board": float(np.mean([r.board for r in rows])),
            "actions": float(np.mean([sum(r.actions.values()) for r in rows])),
            "kinds": kinds,
            "stats": float(np.median([r.stats for r in rows])),
            "high": float(np.mean([r.high for r in rows])),
        }
        if with_probe:
            vals = [r.probe for r in rows if r.probe is not None]
            if vals:
                entry["probe"] = float(np.mean(vals))
                entry["probe_se"] = float(np.std(vals) / math.sqrt(len(vals)))
            human = [r.yardstick for r in rows if r.yardstick is not None]
            if human:
                # One mean per scale of the yardstick (`meta.yardstick.scales`).
                entry["human"] = [float(x) for x in np.mean(np.asarray(human, dtype=np.float64), axis=0)]
                entry["human_n"] = len(human)
        table[turn] = entry
    return table


def _behavior(seats: list[list[Any]], table: dict[int, dict[str, Any]]) -> dict[str, Any]:
    rows = [s for stats in seats for s in stats]
    # The minion type of each seat's last board (`play.board_type`; "none": no type has 4 minions).
    last = [stats[-1].type or "none" for stats in seats if stats]
    types = {t: last.count(t) / len(last) for t in sorted(set(last), key=lambda t: (-last.count(t), t))}
    return {
        "tier_at": {t: table[t]["tier"] if t in table else None for t in TIER_TURNS},
        "gold_left": float(np.mean([r.gold_left for r in rows])) if rows else None,
        "actions_per_turn": float(np.mean([sum(r.actions.values()) for r in rows])) if rows else None,
        "final_types": types,
    }


def rate(
    agent: Any,
    ladder: str = "fast",
    games: int | None = None,
    seed: int | None = None,
    config: LobbyConfig | None = None,
    player: Player | None = None,
    options: PlayOptions | None = None,
    probe: ProbeSpec | None = ProbeSpec(),
    workers: int | None = None,
    replay_dir: str | None = None,
    max_replays: int = 4,
    search: SearchSpec | None = None,
    yardstick: YardstickSpec | None = YardstickSpec(),
) -> dict[str, Any]:
    """Rate `agent` (a bot name, a checkpoint path or a `(model_config, state_dict)` pair) on the
    named ladder. Returns a JSON-serializable result (see the module docstring and `format_report`).
    With `search`, the agent's model seats search inside their turns (`search.py`); a bot can't.
    With `yardstick`, the agent's boards are also scored against human winner boards
    (`yardstick.py`). `options.forced_curve` puts the agent's model seats on a forced curve."""
    lad = LADDERS[ladder]
    config = config or LobbyConfig()
    if config.duos or config.players != 8:
        raise ValueError("the ladders are 8-player Solo lobbies")
    games = lad.games if games is None else games
    seed = lad.seed if seed is None else seed
    sources: dict[str, Any] = {}
    if isinstance(agent, str) and agent in BOTS:
        if search is not None:
            raise ValueError(f"{agent!r} is a bot: only a model can search")
        controller, agent_label = agent, agent
    else:
        controller = AGENT
        sources[AGENT] = agent
        agent_label = "<state_dict>" if isinstance(agent, (tuple, list)) else str(agent)
    pairs = ladder_specs(lad, games, seed, controller, probe is not None or yardstick is not None)
    specs = [s for s, _ in pairs]
    agent_units = {s.seed: u for s, u in pairs}
    options = dataclasses.replace(options or PlayOptions(), turn_stats=True, probe=probe, yardstick=yardstick)
    if replay_dir:
        options = dataclasses.replace(options, keep_replays=True)
    if search is not None:
        options = dataclasses.replace(options, search=search, search_controllers=(AGENT,))

    t0 = time.time()
    own_player = player is None
    if player is None:
        player = Player(workers if workers is not None else default_workers())
    try:
        results = player.play(config, specs, sources, options, record=(), seed=seed)
    finally:
        if own_player:
            player.close()
    by_seed = {r.seed: r for r in results}
    results = [by_seed[s.seed] for s in specs]
    if replay_dir:
        for r in results[:max_replays]:
            r.save_replay(os.path.join(replay_dir, f"solo_{r.seed}.replay.pb"))

    # Group the seats: the agent's, and each anchor's (in a Solo lobby, a unit is a player).
    places: dict[str, list[list[int]]] = {}
    seat_stats: dict[str, list[list[Any]]] = {}
    for r in results:
        mine = agent_units[r.seed]
        lobby: dict[str, list[int]] = {}
        for u in range(config.units):
            group = AGENT if u in mine else r.controllers[u]
            lobby.setdefault(group, []).append(int(r.placements[u]))
            seat_stats.setdefault(group, []).append(r.turn_stats[u])
        for group, ps in lobby.items():
            places.setdefault(group, []).append(ps)
    commit, dirty = _commit_info()
    by_turn: dict[str, Any] = {}
    behavior: dict[str, Any] = {}
    for group, seats in seat_stats.items():
        table = _turn_table(seats, with_probe=group == AGENT)
        by_turn[group] = table
        behavior[group] = _behavior(seats, table)
    anchors = sorted(g for g in places if g != AGENT)
    return {
        "meta": {
            "ladder": lad.name,
            "anchors": list(lad.anchors),
            "agent_seats": lad.agent_seats,
            "games": games,
            "seed": seed,
            "agent": agent_label,
            "commit": commit,
            "dirty": dirty,
            "engine": _engine_fingerprint(),
            "anchors_fingerprint": _anchors_fingerprint(),
            "config": dataclasses.asdict(config),
            "search": dataclasses.asdict(search) if search is not None else None,
            "probe": dataclasses.asdict(probe) if probe is not None else None,
            "probe_library": library_summary(library_for(probe, config)) if probe is not None else None,
            "yardstick": dataclasses.asdict(yardstick) if yardstick is not None else None,
            "forced_curve": curve_label(options.forced_curve) if options.forced_curve and controller == AGENT else None,
            "created": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "seconds": round(time.time() - t0, 1),
        },
        "agent": _place_stats(places[AGENT]),
        "anchors": {a: _place_stats(places[a]) for a in anchors},
        "by_turn": {AGENT: by_turn[AGENT], **{a: by_turn[a] for a in anchors}},
        "behavior": {AGENT: behavior[AGENT], **{a: behavior[a] for a in anchors}},
        "lobbies": [{"seed": r.seed, "agent_places": [int(r.placements[u]) for u in agent_units[r.seed]]} for r in results],
    }


# -- Reports --------------------------------------------------------------------------------------


def _turns(table: dict[Any, Any]) -> dict[int, dict[str, Any]]:
    """A by-turn table with int keys (JSON turns them into strings)."""
    return {int(k): v for k, v in table.items()}


def _line(name: str, s: dict[str, Any]) -> str:
    return (
        f"{name}: avg place {s['avg_place']:.2f} ± {2 * s['stderr']:.2f} (2σ) | top 4 {s['top4']:.0%} | "
        f"1st {s['first']:.0%} | {s['seat_games']} seat-games"
    )


def _mean(entries: list[dict[str, Any]], key: str) -> float:
    w = sum(e["n"] for e in entries)
    return sum(e[key] * e["n"] for e in entries) / w if w else float("nan")


def _search_label(s: dict[str, Any]) -> str:
    horizon = s.get("horizon", "end")
    if horizon == "next_end":
        horizon = f"{s.get('ahead', 1)} turn(s) on"
    where = "" if horizon == "end" and s.get("value", "critic") == "critic" else f" scored by {s.get('value', 'critic')} at {horizon}"
    scale = f" c_scale={s['c_scale']:g}" if s.get("c_scale", 1.0) != 1.0 else ""
    accept = f" accept={s['accept']}" if s.get("accept", "all") != "all" else ""
    return f"search m={s['top_m']} sims={s['sims']} T={s['temperature']}" + (" gumbel" if s["gumbel_noise"] else "") + where + scale + accept


def _human_labels(meta: dict[str, Any]) -> list[str]:
    """The column labels of the yardstick's scales: "human" at the published stats, else "h@10%"."""
    spec = meta.get("yardstick") or {}
    return ["human" if s == 1 else f"h@{s:.0%}" for s in spec.get("scales", ())]


def format_report(res: dict[str, Any]) -> str:
    meta = res["meta"]
    commit = (meta["commit"] or "?")[:8] + (" (dirty)" if meta.get("dirty") else "")
    lines = [
        f"{meta['ladder']} ladder | {meta['agent']} | {meta['games']} lobbies | seed {meta['seed']} | "
        f"commit {commit} | engine {meta['engine'] or '?'} | {meta['seconds']:.0f}s"
        + (f" | {_search_label(meta['search'])}" if meta.get("search") else "")
        + (f" | forced curve: {meta['forced_curve']}" if meta.get("forced_curve") else ""),
        _line("agent", res["agent"]),
    ]
    for name, s in res["anchors"].items():
        lines.append(_line("  " + name, s))
    tables = {k: _turns(v) for k, v in res["by_turn"].items()}
    agent = tables[AGENT]
    anchors = [t for k, t in tables.items() if k != AGENT]
    has_probe = any("probe" in e for e in agent.values())
    has_style = any("stats" in e for e in agent.values())
    humans = _human_labels(meta) if any("human" in e for e in agent.values()) else []
    lines.append(
        "turn alive  tier  gold health board  acts buys rolls lvls"
        + ("   stats  t5+" if has_style else "")
        + ("  probe" if has_probe else "")
        + "".join(f" {h:>6}" for h in humans)
        + "  | anchors' tier"
    )

    def row(label: str, entries: list[dict[str, Any]], anc: list[dict[str, Any]]) -> str:
        n_all = sum(e["n"] for e in entries)
        probes = [e for e in entries if "probe" in e]
        probe = ""
        if has_probe:
            probe = f"  {_mean(probes, 'probe'):5.2f}" if probes else "      -"
        style = ""
        if has_style:
            styled = [e for e in entries if "stats" in e]
            style = f" {_mean(styled, 'stats'):7,.0f} {_mean(styled, 'high'):4.1f}" if styled else "       -    -"
        human = ""
        scored = [e for e in entries if "human" in e]
        for i in range(len(humans)):
            w = sum(e["human_n"] for e in scored)
            human += f" {sum(e['human'][i] * e['human_n'] for e in scored) / w:6.1%}" if w else "      -"
        alive = max(e["alive"] for e in entries)
        kinds = lambda k: sum(e["kinds"].get(k, 0.0) * e["n"] for e in entries) / n_all  # noqa: E731
        return (
            f"{label:>4} {alive:4.0%} {_mean(entries, 'tier'):5.1f} {_mean(entries, 'gold_left'):5.1f} "
            f"{_mean(entries, 'health'):6.1f} {_mean(entries, 'board'):5.1f} {_mean(entries, 'actions'):5.1f} "
            f"{kinds('buy'):4.1f} {kinds('refresh'):5.1f} {kinds('upgrade_tavern'):4.1f}{style}{probe}{human}  | "
            + (f"{_mean(anc, 'tier'):.1f}" if anc else "-")
        )

    shown = [t for t in sorted(agent) if t <= 15]
    for t in shown:
        lines.append(row(str(t), [agent[t]], [a[t] for a in anchors if t in a]))
    later = [t for t in sorted(agent) if t > 15]
    if later:
        lines.append(
            row("16+", [agent[t] for t in later], [a[t] for a in anchors for t in a if t > 15])
        )
    if has_style:
        lines.append("stats: the board's total Attack + Health (median) | t5+: Tier 5 and 6 minions on the board | lvls: the agent's own upgrades")
    if humans:
        spec = meta["yardstick"]
        lines.append(
            f"human: win rate against the {spec['name']} winner boards (yardstick.py), at the published stats"
            + (f" and at {', '.join(f'{s:.0%}' for s in spec['scales'] if s != 1)} of them" if len(humans) > 1 else "")
        )
    types = (res.get("behavior", {}).get(AGENT) or {}).get("final_types")
    if types:
        lines.append("last boards by minion type: " + " | ".join(f"{t} {share:.0%}" for t, share in types.items()))
    return "\n".join(lines)


def human_summary(res: dict[str, Any]) -> dict[str, Any] | None:
    """The yardstick's headline numbers of a rating: the win rate at the published stats on the gate
    turn (`HUMAN_GATE_TURN`) and on `HUMAN_TURNS`, and the same at each other scale. None when the
    rating has no yardstick or the agent's games ended before its turns."""
    spec = res["meta"].get("yardstick")
    table = _turns(res["by_turn"][AGENT])
    if not spec or not any("human" in e for e in table.values()):
        return None
    out: dict[str, Any] = {"name": spec["name"], "scales": list(spec["scales"]), "gate_turn": HUMAN_GATE_TURN, "by_turn": {}}
    for t in sorted({HUMAN_GATE_TURN, *HUMAN_TURNS}):
        if t in table and "human" in table[t]:
            out["by_turn"][t] = table[t]["human"]
    gate = out["by_turn"].get(HUMAN_GATE_TURN)
    out["gate"] = gate[0] if gate else None
    return out


def format_summary(res: dict[str, Any]) -> str:
    meta, a = res["meta"], res["agent"]
    parts = [
        f"{meta['ladder']} ladder: avg place {a['avg_place']:.2f} ± {2 * a['stderr']:.2f} (2σ)",
        f"top 4 {a['top4']:.0%}",
        f"1st {a['first']:.0%}",
    ]
    table = _turns(res["by_turn"][AGENT])
    probes = [f"T{t} {table[t]['probe']:.2f}" for t in (4, 7, 10) if t in table and "probe" in table[t]]
    if probes:
        parts.append("probe " + " ".join(probes))
    tiers = [f"T{t} {table[t]['tier']:.1f}" for t in (7, 10, 13) if t in table]
    if tiers:
        parts.append("tier " + " ".join(tiers) + (f" (forced: {meta['forced_curve']})" if meta.get("forced_curve") else ""))
    human = human_summary(res)
    if human and human["by_turn"]:
        labels = _human_labels(meta)
        t = HUMAN_GATE_TURN if HUMAN_GATE_TURN in human["by_turn"] else max(human["by_turn"])
        parts.append(f"vs humans T{t} " + " ".join(f"{lab} {v:.1%}" for lab, v in zip(labels, human["by_turn"][t])))
    parts.append(f"{meta['games']} lobbies")
    return " | ".join(parts)


# -- Head to head ---------------------------------------------------------------------------------

RIVAL = "rival"
# The move rules of `PlayOptions`: one set per game, so `versus` needs both agents to share them.
_RULES = ("max_steps_per_turn", "positioning_phase", "allow_reposition", "allow_freeze", "shop_reorder", "prune_dominated", "auto_position")


def versus(
    a: Any,
    b: Any,
    games: int = 200,
    seed: int = 7_000_000,
    config: LobbyConfig | None = None,
    player: Player | None = None,
    options_a: PlayOptions | None = None,
    options_b: PlayOptions | None = None,
    search_a: SearchSpec | None = None,
    search_b: SearchSpec | None = None,
    probe: ProbeSpec | None = None,
    workers: int | None = None,
    yardstick: YardstickSpec | None = None,
    greedy_a: bool = False,
    greedy_b: bool = False,
    final_turn: int | None = None,
    damage_cap: int | None = None,
    position_a: PositionSpec | None = None,
    position_b: PositionSpec | None = None,
    seats_a: int = 4,
) -> dict[str, Any]:
    """Agents `a` and `b` (checkpoint paths or `(model_config, state_dict)` pairs; they may be the
    same checkpoint, with only one searching) take 4 seats each in `games` 8-seat Solo lobbies, the
    seats shuffled with `random.Random(seed)` alone. Returns a JSON-serializable result: `a`'s and
    `b`'s place statistics (4.5 is level; the standard error is clustered by lobby, and since the
    places of a lobby sum to 36, `b`'s mean is `9 - a`'s and the two errors are the same) and the
    places by lobby.

    With `seats_a` other than 4, `a` takes that many seats of each lobby and `b` the rest: what a
    style is worth as the lobby around it changes, from one seat of `a` among seven of `b` to the
    reverse. 4.5 is still level for either side's seats.

    One `PlayOptions` governs a game, so both agents must play under the same move rules
    (`checkpoint_options` of each, or `options_a`/`options_b`): anything else raises `ValueError`.
    Each side that searches does so under its own `SearchSpec` (`search_a`, `search_b`), so two
    searches, or two judges of one search, can meet head to head.
    With `greedy_a` or `greedy_b` that side's seats take the network's most likely action where they do
    not search, and the other side samples as in training.

    The forced curve is per side: each agent's seats are forced as its own options say
    (`forced_curve`), so a network trained on a curve can meet one trained without. If both are
    forced, the curves must be the same. With `yardstick`, both sides' boards are scored against the
    human winner boards and the result has both sides' tables by turn (`by_turn`).

    With `final_turn` every lobby is a board school lobby (`GameSpec.final_turn`): it ends with that
    turn's combats and the units alive then are placed by their boards, so the places say which
    side builds the stronger board by that turn. `damage_cap` is the lobbies' flat damage cap
    (`GameSpec.damage_cap`); with 1 nobody is knocked out on the way. The result then has each
    side's median board stats on the last turn (`final_stats`).

    With `position_a` or `position_b` that side's boards are ordered by search with the combat
    simulator as each of its turns ends (`positioning.py`), whatever its checkpoint was trained
    with, and the other side's are not: what a board's order alone is worth."""
    config = config or LobbyConfig()
    if config.duos or config.players != 8:
        raise ValueError("versus plays 8-player Solo lobbies")
    if not 1 <= seats_a <= 7:
        raise ValueError("a takes 1 to 7 of a lobby's 8 seats")
    for x in (a, b):
        if isinstance(x, str) and x in BOTS:
            raise ValueError(f"{x!r} is a bot: versus compares two models")
    opts_a = options_a or checkpoint_options(a)
    opts_b = options_b or checkpoint_options(b)
    positions = {c: s for c, s in ((AGENT, position_a), (RIVAL, position_b)) if s is not None}
    if len(set(positions.values())) > 1:
        raise ValueError("both sides order their boards by search: they must do so under the same spec")
    if positions:
        # The order is the environment's on the sides that asked for it, whatever the checkpoints say.
        opts_a = dataclasses.replace(opts_a, auto_position=None)
        opts_b = dataclasses.replace(opts_b, auto_position=None)
    diff = [r for r in _RULES if getattr(opts_a, r) != getattr(opts_b, r)]
    if diff:
        raise ValueError(f"a and b play under different move rules ({', '.join(diff)}); versus needs equal rules")
    spec = search_a or search_b
    search_by = ((RIVAL, search_b),) if search_a is not None and search_b is not None and search_b != search_a else ()
    controllers = tuple(c for c, s in ((AGENT, search_a), (RIVAL, search_b)) if s is not None)
    curves = {c: tuple(o.forced_curve) for c, o in ((AGENT, opts_a), (RIVAL, opts_b)) if o.forced_curve}
    if len(set(curves.values())) > 1:
        raise ValueError("both sides are on a forced curve: they must be on the same one")
    options = dataclasses.replace(
        opts_a,
        search=spec,
        search_controllers=controllers,
        search_by=search_by,
        forced_curve=next(iter(curves.values()), None),
        forced_controllers=tuple(curves) or None,
        greedy_controllers=tuple(c for c, on in ((AGENT, greedy_a), (RIVAL, greedy_b)) if on),
    )
    if positions:
        options = dataclasses.replace(
            options, auto_position=next(iter(positions.values())), auto_position_controllers=tuple(positions)
        )
    if probe is not None or yardstick is not None:
        options = dataclasses.replace(options, turn_stats=True, probe=probe, yardstick=yardstick)
    rng = random.Random(seed)
    specs, a_units = [], {}
    for g in range(games):
        seats = [AGENT] * seats_a + [RIVAL] * (8 - seats_a)
        rng.shuffle(seats)
        units = tuple(u for u, s in enumerate(seats) if s == AGENT)
        # The probe scores a's boards; the yardstick scores both sides'.
        scored = tuple(range(8)) if yardstick is not None else units if probe is not None else ()
        specs.append(
            GameSpec(seed=seed + g, controllers=seats, probe_units=scored, final_turn=final_turn, damage_cap=damage_cap)
        )
        a_units[seed + g] = units
    sources = {AGENT: a, RIVAL: b}
    label = lambda x: "<state_dict>" if isinstance(x, (tuple, list)) else str(x)  # noqa: E731

    t0 = time.time()
    own_player = player is None
    if player is None:
        player = Player(workers if workers is not None else default_workers())
    try:
        results = player.play(config, specs, sources, options, record=(), seed=seed)
    finally:
        if own_player:
            player.close()
    by_seed = {r.seed: r for r in results}
    results = [by_seed[s.seed] for s in specs]
    places: dict[str, list[list[int]]] = {AGENT: [], RIVAL: []}
    lobbies = []
    for r in results:
        mine = a_units[r.seed]
        pa = [int(r.placements[u]) for u in range(config.units) if u in mine]
        pb = [int(r.placements[u]) for u in range(config.units) if u not in mine]
        places[AGENT].append(pa)
        places[RIVAL].append(pb)
        lobbies.append({"seed": r.seed, "a_places": pa, "b_places": pb})
    commit, dirty = _commit_info()
    out: dict[str, Any] = {
        "meta": {
            "games": games,
            "seed": seed,
            "seats_a": seats_a,
            "a": label(a),
            "b": label(b),
            "search_a": dataclasses.asdict(search_a) if search_a is not None else None,
            "search_b": dataclasses.asdict(search_b) if search_b is not None else None,
            "greedy_a": greedy_a,
            "greedy_b": greedy_b,
            "final_turn": final_turn,
            "damage_cap": damage_cap,
            "position_a": dataclasses.asdict(position_a) if position_a is not None else None,
            "position_b": dataclasses.asdict(position_b) if position_b is not None else None,
            "rules": {r: str(getattr(options, r)) for r in _RULES},
            "forced_a": curve_label(curves[AGENT]) if AGENT in curves else None,
            "forced_b": curve_label(curves[RIVAL]) if RIVAL in curves else None,
            "yardstick": dataclasses.asdict(yardstick) if yardstick is not None else None,
            "commit": commit,
            "dirty": dirty,
            "engine": _engine_fingerprint(),
            "anchors_fingerprint": _anchors_fingerprint(),
            "config": dataclasses.asdict(config),
            "created": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "seconds": round(time.time() - t0, 1),
        },
        "a": _place_stats(places[AGENT]),
        "b": _place_stats(places[RIVAL]),
        "lobbies": lobbies,
    }
    if final_turn is not None:
        # The boards of the seats alive on the last turn; under a cap above 1 not every seat is.
        final: dict[str, list[int]] = {"a": [], "b": []}
        for r in results:
            for u, x in enumerate(r.final_stats):
                if x is not None:
                    final["a" if u in a_units[r.seed] else "b"].append(int(x))
        out["final_stats"] = {
            k: {
                "boards": len(v),
                "alive": len(v) / ((seats_a if k == "a" else 8 - seats_a) * games),
                "median": float(np.median(v)) if v else None,
                "mean": float(np.mean(v)) if v else None,
            }
            for k, v in final.items()
        }
    if probe is not None or yardstick is not None:
        seats = {AGENT: [], RIVAL: []}
        for r in results:
            for u in range(config.units):
                seats[AGENT if u in a_units[r.seed] else RIVAL].append(r.turn_stats[u])
        out["by_turn"] = {"a": _turn_table(seats[AGENT], True), "b": _turn_table(seats[RIVAL], True)}
        out["behavior"] = {k: _behavior(seats[g], out["by_turn"][k]) for k, g in (("a", AGENT), ("b", RIVAL))}
    return out


def format_versus(res: dict[str, Any]) -> str:
    meta = res["meta"]
    commit = (meta["commit"] or "?")[:8] + (" (dirty)" if meta.get("dirty") else "")

    def name(side: str) -> str:
        s = meta[f"search_{side}"]
        forced = meta.get(f"forced_{side}")
        greedy = " [most likely action]" if meta.get(f"greedy_{side}") else ""
        pos = meta.get(f"position_{side}")
        order = f" [board order by search: {pos['max_evals']} orders, {pos['sims']} fights against {pos['max_opponents']} boards]" if pos else ""
        return f"{meta[side]}" + (f" [{_search_label(s)}]" if s else "") + greedy + order + (f" [forced curve: {forced}]" if forced else "")

    seats_a = meta.get("seats_a", 4)
    seats = "4 seats each" if seats_a == 4 else f"{seats_a} of the 8 seats are a's, {8 - seats_a} b's"
    lines = [
        f"versus | {meta['games']} lobbies, {seats} | seed {meta['seed']} | commit {commit} | "
        f"engine {meta['engine'] or '?'} | {meta['seconds']:.0f}s",
        "  " + _line("a", res["a"]) + f"  <- {name('a')}",
        "  " + _line("b", res["b"]) + f"  <- {name('b')}",
        f"a - 4.5: {res['a']['avg_place'] - 4.5:+.2f} ± {2 * res['a']['stderr']:.2f} (2σ); negative: a is better",
    ]
    last = meta.get("final_turn")
    if last is not None:
        cap = meta.get("damage_cap")
        lines.insert(
            1,
            f"  board school lobbies: the last turn is {last}, placed by a round robin of the boards"
            + (f", flat damage cap {cap}" if cap is not None else ""),
        )
        fs = res.get("final_stats") or {}
        if all(fs.get(k, {}).get("median") is not None for k in ("a", "b")):
            lines.append(
                f"  board stats as turn {last}'s shopping ends, median (mean): a {fs['a']['median']:,.0f} "
                f"({fs['a']['mean']:,.0f}) | b {fs['b']['median']:,.0f} ({fs['b']['mean']:,.0f})"
            )
            if any(fs[k].get("alive", 1.0) < 1.0 for k in ("a", "b")):
                lines.append(f"  seats alive on turn {last}: a {fs['a']['alive']:.1%} | b {fs['b']['alive']:.1%}")
    if "by_turn" in res:
        labels = _human_labels(meta)
        for side in ("a", "b"):
            table = _turns(res["by_turn"][side])
            cells = []
            for t in sorted({7, 10, 13} | ({last} if last is not None else set())):
                if t not in table:
                    continue
                e = table[t]
                cell = f"T{t} tier {e['tier']:.1f}"
                if "stats" in e:
                    cell += f", stats {e['stats']:,.0f}, t5+ {e['high']:.1f}"
                if "human" in e:
                    cell += ", " + " ".join(f"{lab} {v:.1%}" for lab, v in zip(labels, e["human"]))
                cells.append(cell)
            types = (res.get("behavior", {}).get(side) or {}).get("final_types") or {}
            top = " | last boards: " + ", ".join(f"{t} {share:.0%}" for t, share in list(types.items())[:4]) if types else ""
            lines.append(f"  {side}: " + " | ".join(cells) + top)
    return "\n".join(lines)


# -- Comparing ------------------------------------------------------------------------------------


def compare(a: dict[str, Any], b: dict[str, Any]) -> dict[str, Any]:
    """The difference in average place, `a - b` (negative: `a` is better). Both must be ratings on
    the same ladder."""
    ma, mb = a["meta"], b["meta"]
    if ma["ladder"] != mb["ladder"] or list(ma["anchors"]) != list(mb["anchors"]):
        raise ValueError("the results are from different ladders")
    diff = a["agent"]["avg_place"] - b["agent"]["avg_place"]
    se = math.sqrt(a["agent"]["stderr"] ** 2 + b["agent"]["stderr"] ** 2)
    out: dict[str, Any] = {
        "ladder": ma["ladder"],
        "a": {"agent": ma["agent"], "avg_place": a["agent"]["avg_place"], "stderr": a["agent"]["stderr"]},
        "b": {"agent": mb["agent"], "avg_place": b["agent"]["avg_place"], "stderr": b["agent"]["stderr"]},
        "diff": diff,
        "se": se,
        "agree": abs(diff) <= 2 * se,
        "paired": None,
    }
    seeds_a = [lob["seed"] for lob in a["lobbies"]]
    seeds_b = [lob["seed"] for lob in b["lobbies"]]
    if ma["seed"] == mb["seed"] and seeds_a == seeds_b and seeds_a:
        d = np.asarray(
            [np.mean(x["agent_places"]) - np.mean(y["agent_places"]) for x, y in zip(a["lobbies"], b["lobbies"])]
        )
        n = len(d)
        pse = float(d.std(ddof=1) / math.sqrt(n)) if n > 1 else 0.0
        out["paired"] = {
            "lobbies": n,
            "diff": float(d.mean()),
            "se": pse,
            "z": float(d.mean() / pse) if pse > 0 else None,
        }
    warnings = []
    for key in ("commit", "dirty", "engine", "anchors_fingerprint"):
        if ma.get(key) != mb.get(key):
            warnings.append(f"{key} differs: {ma.get(key)} vs {mb.get(key)}")
    if ma.get("config") != mb.get("config"):
        warnings.append("lobby configs differ")
    out["warnings"] = warnings
    return out


def format_compare(c: dict[str, Any]) -> str:
    lines = [
        f"{c['ladder']} ladder",
        f"a: {c['a']['agent']}: {c['a']['avg_place']:.2f} ± {2 * c['a']['stderr']:.2f} (2σ)",
        f"b: {c['b']['agent']}: {c['b']['avg_place']:.2f} ± {2 * c['b']['stderr']:.2f} (2σ)",
        f"a - b: {c['diff']:+.2f} ± {2 * c['se']:.2f} (2σ) | "
        + ("within noise (agree)" if c["agree"] else "outside 2σ (differ)"),
    ]
    p = c.get("paired")
    if p:
        z = f"{p['z']:+.1f}" if p["z"] is not None else "n/a"
        lines.append(f"paired over {p['lobbies']} lobbies: {p['diff']:+.2f} ± {2 * p['se']:.2f} (2σ), z {z}")
    lines += [f"warning: {w}" for w in c["warnings"]]
    return "\n".join(lines)


# -- Command line ---------------------------------------------------------------------------------


def _position_spec(text: str | None) -> PositionSpec | None:
    """`versus --position-a/-b`: None, `on` (the default spec) or `orders,fights,boards`."""
    if text is None or text == "off":
        return None
    if text == "on":
        return PositionSpec()
    try:
        orders, fights, boards = (int(x) for x in text.split(","))
    except ValueError:
        raise SystemExit(f"not a positioning spec: {text!r} (on, or ORDERS,FIGHTS,BOARDS)")
    return PositionSpec(max_evals=orders, sims=fights, max_opponents=boards)


def _search_args(parser: argparse.ArgumentParser) -> None:
    defaults = SearchSpec()
    parser.add_argument("--search-m", type=int, default=defaults.top_m, help="root actions tried (top_m)")
    parser.add_argument("--search-sims", type=int, default=defaults.sims, help="lines per decision")
    parser.add_argument(
        "--search-temperature", type=float, default=defaults.temperature, help="the policy's temperature inside lines"
    )
    parser.add_argument(
        "--search-ahead",
        type=int,
        default=0,
        help="the turns after this one that a line plays before it is scored (0: scored as this turn ends)",
    )
    parser.add_argument(
        "--search-value",
        choices=("critic", "strength", "judge"),
        default=defaults.value,
        help="what scores a line: the critic, the measured strength of its last board (strength.py), or the strength "
        "the checkpoint's judge expects some turns on, from the strength as this turn ends and the state (judge.py; "
        "not with --search-ahead)",
    )
    parser.add_argument(
        "--search-judge-weight", type=float, default=defaults.judge_weight, help="the weight of the judge's network next to the strength now"
    )
    parser.add_argument(
        "--search-c-scale",
        type=float,
        default=defaults.c_scale,
        help="how far a candidate's score moves the pick from the policy's own order (SearchSpec.c_scale)",
    )


def spec_with(spec: SearchSpec, changes: str) -> SearchSpec:
    """`spec` with some fields replaced: `changes` is "field=value,field=value"."""
    new: dict[str, Any] = {}
    for item in filter(None, (x.strip() for x in changes.split(","))):
        name, _, raw = item.partition("=")
        if not hasattr(spec, name):
            raise ValueError(f"SearchSpec has no field {name!r}")
        now = getattr(spec, name)
        new[name] = raw.lower() in ("1", "true", "yes") if isinstance(now, bool) else type(now)(raw)
    return dataclasses.replace(spec, **new)


def _search_spec(args: argparse.Namespace) -> SearchSpec:
    return SearchSpec(
        top_m=args.search_m,
        sims=args.search_sims,
        temperature=args.search_temperature,
        horizon="next_end" if args.search_ahead else "end",
        ahead=max(1, args.search_ahead),
        value=args.search_value,
        judge_weight=args.search_judge_weight,
        c_scale=args.search_c_scale,
    )


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("rate", help="rate an agent on a ladder")
    r.add_argument("agent", help="a checkpoint, or a bot name")
    r.add_argument("--ladder", choices=sorted(LADDERS), default="fast")
    r.add_argument("--games", type=int, default=None, help="default: the ladder's own size")
    r.add_argument("--seed", type=int, default=None, help="default: the ladder's own seed")
    r.add_argument("--workers", type=int, default=default_workers(), help="default: $SEAGLASS_WORKERS, else half the cores")
    r.add_argument(
        "--auto-position",
        choices=("checkpoint", "on", "off"),
        default="checkpoint",
        help="order the model's board by search (positioning.py): as the checkpoint was trained, or override",
    )
    r.add_argument("--no-probe", action="store_true")
    r.add_argument("--no-yardstick", action="store_true", help="skip the fights against human winner boards (yardstick.py)")
    r.add_argument("--yardstick", default=YardstickSpec().name, metavar="NAME", help="the set of human boards: data/human_boards/NAME.json")
    r.add_argument(
        "--force-curve",
        default="checkpoint",
        metavar="checkpoint|off|CURVE",
        help="the forced leveling curve of the agent's seats (curriculum.py): as the checkpoint was trained "
        "(default), none, or a named curve or turn:tier,... list",
    )
    r.add_argument("--deterministic", action="store_true", help="take the most likely action")
    r.add_argument(
        "--max-steps-per-turn",
        type=int,
        default=None,
        help="default: the checkpoint's training setting (30 for checkpoints saved before the turn timer)",
    )
    r.add_argument("--out", default=None, metavar="FILE.json", help="write the full result here")
    r.add_argument("--json", action="store_true", help="print the full result as JSON")
    r.add_argument("--replays", default=None, metavar="DIR", help="save a few games as replays in DIR")
    r.add_argument("--search", action="store_true", help="the agent searches inside its turns (search.py)")
    _search_args(r)
    v = sub.add_parser("versus", help="two checkpoints head to head, 4 seats each")
    v.add_argument("a", help="a checkpoint")
    v.add_argument("b", help="a checkpoint (may be the same as a)")
    v.add_argument("--games", type=int, default=200)
    v.add_argument("--seed", type=int, default=7_000_000)
    v.add_argument("--workers", type=int, default=default_workers(), help="default: $SEAGLASS_WORKERS, else half the cores")
    v.add_argument("--search-a", action="store_true", help="a searches inside its turns")
    v.add_argument("--search-b", action="store_true", help="b searches inside its turns")
    _search_args(v)
    v.add_argument(
        "--search-b-set",
        default="",
        metavar="FIELD=VALUE,...",
        help="with --search-b: the fields of SearchSpec in which b's search differs from a's, for example value=strength "
        "(a's judge against the strength as the turn ends) or c_scale=2",
    )
    for side in ("a", "b"):
        v.add_argument(
            f"--force-{side}",
            default="checkpoint",
            metavar="checkpoint|off|CURVE",
            help=f"the forced leveling curve of {side}'s seats (curriculum.py): as trained (default), none, or a curve",
        )
    v.add_argument(
        "--max-steps-per-turn",
        type=int,
        default=None,
        help="one step cap for both sides (default: each checkpoint's own, which must then be equal)",
    )
    v.add_argument("--greedy-a", action="store_true", help="a takes its network's most likely action where it does not search")
    v.add_argument("--greedy-b", action="store_true", help="b takes its network's most likely action where it does not search")
    v.add_argument("--no-yardstick", action="store_true", help="skip the fights against human winner boards and the tables by turn")
    v.add_argument("--yardstick", default=YardstickSpec().name, metavar="NAME", help="the set of human boards: data/human_boards/NAME.json")
    for side in ("a", "b"):
        v.add_argument(
            f"--position-{side}",
            default=None,
            metavar="on|ORDERS,FIGHTS,BOARDS",
            help=f"order {side}'s boards by search with the combat simulator as each of its turns ends (positioning.py), "
            "the other side's not: on, or the orders tried a turn, the fights for each against each opponent board, and "
            "the opponent boards (on is 16,2,4)",
        )
    v.add_argument(
        "--final-turn",
        type=int,
        default=None,
        metavar="TURN",
        help="board school lobbies (curriculum.py): every lobby ends with this turn's combats and is placed by a round "
        "robin of the boards, so the places say which side builds the stronger board by that turn",
    )
    v.add_argument(
        "--damage-cap",
        type=int,
        default=None,
        help="a flat damage cap in every lobby (with --final-turn, 1 keeps every seat in to the last turn)",
    )
    v.add_argument(
        "--seats-a",
        type=int,
        default=4,
        metavar="N",
        help="a takes N of each lobby's 8 seats and b the rest (default 4): what a's play is worth as the lobby "
        "around it changes; 4.5 is level for either side's seats",
    )
    v.add_argument("--out", default=None, metavar="FILE.json", help="write the full result here")
    v.add_argument("--json", action="store_true", help="print the full result as JSON")
    c = sub.add_parser("compare", help="compare two result files")
    c.add_argument("a")
    c.add_argument("b")
    c.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    if args.cmd == "rate":
        opts = dataclasses.replace(
            checkpoint_options(args.agent),
            deterministic=args.deterministic,
            **({} if args.auto_position == "checkpoint" else {"auto_position": PositionSpec() if args.auto_position == "on" else None}),
            **({"max_steps_per_turn": args.max_steps_per_turn} if args.max_steps_per_turn else {}),
            **({} if args.force_curve == "checkpoint" else {"forced_curve": parse_curve(args.force_curve)}),
        )
        res = rate(
            args.agent,
            ladder=args.ladder,
            games=args.games,
            seed=args.seed,
            options=opts,
            probe=None if args.no_probe else ProbeSpec(),
            workers=args.workers,
            replay_dir=args.replays,
            search=_search_spec(args) if args.search else None,
            yardstick=None if args.no_yardstick else YardstickSpec(name=args.yardstick),
        )
        if args.out:
            os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
            with open(args.out, "w", encoding="utf-8") as f:
                json.dump(res, f, indent=1)
        print(json.dumps(res) if args.json else format_report(res))
    elif args.cmd == "versus":
        spec = _search_spec(args)

        def side_options(agent: str, force: str) -> PlayOptions:
            return dataclasses.replace(
                checkpoint_options(agent),
                **({"max_steps_per_turn": args.max_steps_per_turn} if args.max_steps_per_turn else {}),
                **({} if force == "checkpoint" else {"forced_curve": parse_curve(force)}),
            )

        res = versus(
            args.a,
            args.b,
            games=args.games,
            seed=args.seed,
            options_a=side_options(args.a, args.force_a),
            options_b=side_options(args.b, args.force_b),
            search_a=spec if args.search_a else None,
            search_b=spec_with(spec, args.search_b_set) if args.search_b else None,
            workers=args.workers,
            yardstick=None if args.no_yardstick else YardstickSpec(name=args.yardstick),
            greedy_a=args.greedy_a,
            greedy_b=args.greedy_b,
            final_turn=args.final_turn,
            damage_cap=args.damage_cap,
            position_a=_position_spec(args.position_a),
            position_b=_position_spec(args.position_b),
            seats_a=args.seats_a,
        )
        if args.out:
            os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
            with open(args.out, "w", encoding="utf-8") as f:
                json.dump(res, f, indent=1)
        print(json.dumps(res) if args.json else format_versus(res))
    else:
        loaded = []
        for path in (args.a, args.b):
            with open(path, encoding="utf-8") as f:
                loaded.append(json.load(f))
        out = compare(*loaded)
        print(json.dumps(out) if args.json else format_compare(out))


if __name__ == "__main__":
    main()
