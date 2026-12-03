"""What two networks' late boards are made of, head to head in board school lobbies.

A and B take four seats each in N lobbies that end on turn `--turn` under a flat damage cap
(`GameSpec.final_turn`, `GameSpec.damage_cap`), as `ladder versus --final-turn` plays them. The boards
as that turn's shopping ended are read back from the replays, and for each side the script prints the
median board, how much of it the largest minion holds, and the minions most often on the boards: the
share of boards that hold the card, the copies on a board that holds it, and the median stats of the
boards with it. No card is named anywhere in the play.

`--comps NAME` reads the comps of a human board set that lists core cards (`data/human_boards/NAME.json`,
`hspulse-2026-11-30`) and prints, for each comp, the share of each side's boards that hold every one of
its core cards and the core cards a board holds on average. It reads the boards only: a network that
came to a published comp did so with no card named in its training.

    python lateboards.py A.pt B.pt SEED N OUT.json [--turn 16] [--damage-cap 1] [--workers 4] [--top 20]
                         [--comps hspulse-2026-11-30]
"""

import json
import os
import random
import statistics as st
import sys
import tempfile
from collections import Counter, defaultdict

import seaglass
from seaglass_rl.ladder import AGENT, RIVAL, checkpoint_options
from seaglass_rl import yardstick
from seaglass_rl.play import GameSpec, HIGH_TIER, LobbyConfig, Player


def last_boards(replay: bytes, turn: int) -> dict[int, list]:
    """{player: board} as `turn`'s shopping ended (just before its first combat)."""
    with tempfile.NamedTemporaryFile(suffix=".replay.pb", delete=False) as f:
        f.write(replay)
        path = f.name
    try:
        tl = seaglass.Timeline.load(path)
        first = next((i for i in range(len(tl)) if tl[i].kind in ("combat", "ghost_combat") and tl[i].turn == turn), None)
        if first is None:
            return {}
        out = {}
        for p in range(tl.num_players):
            try:
                o = tl.player_at(first - 1, p).observe()
            except Exception:
                continue
            out[p] = list(o.board)
        return out
    finally:
        os.unlink(path)


def card(unit) -> str:
    """The unit's card, a golden copy under the card's own name."""
    return unit.name.removeprefix("Golden ")


def published_comps(name: str) -> list[dict]:
    """The comps of a human board set that list core cards: [{"comp", "core", "avg_place"}]."""
    return [
        {"comp": b["comp"], "core": list(b["core"]), "avg_place": b.get("avg_place")}
        for b in yardstick.load(name)["boards"]
        if b.get("core")
    ]


def comp_summary(boards: list[list], comps: list[dict]) -> list[dict]:
    """For each comp: the share of the boards with every core card, and the core cards held of a board."""
    held = [{card(u) for u in b} for b in boards]
    out = []
    for c in comps:
        got = [sum(k in h for k in c["core"]) for h in held]
        out.append(
            {
                "comp": c["comp"],
                "core": c["core"],
                "avg_place": c["avg_place"],
                "all": st.mean(g == len(c["core"]) for g in got),
                "held": st.mean(got),
                "cards": {k: st.mean(k in h for h in held) for k in c["core"]},
            }
        )
    return out


def side_summary(boards: list[list], top: int) -> dict:
    stats = [sum(u.attack + u.health for u in b) for b in boards]
    largest = [max((u.attack + u.health for u in b), default=0) / s for b, s in zip(boards, stats) if s > 0]
    held, copies, golden, with_card = Counter(), Counter(), Counter(), defaultdict(list)
    for b, s in zip(boards, stats):
        names = Counter(card(u) for u in b)
        for name, c in names.items():
            held[name] += 1
            copies[name] += c
            with_card[name].append(s)
        for u in b:
            golden[card(u)] += bool(u.is_golden)
    tiers = {card(u): u.tavern_tier for b in boards for u in b}
    cards = [
        {
            "card": name,
            "tier": tiers[name],
            "boards": n / len(boards),
            "copies": copies[name] / n,
            "golden": golden[name] / copies[name],
            "median_stats": st.median(with_card[name]),
        }
        for name, n in held.most_common(top)
    ]
    return {
        "boards": len(boards),
        "median_stats": st.median(stats),
        "mean_stats": st.mean(stats),
        "p90_stats": sorted(stats)[int(0.9 * (len(stats) - 1))],
        "minions": st.mean(len(b) for b in boards),
        "high": st.mean(sum(u.tavern_tier >= HIGH_TIER for u in b) for b in boards),
        "golden": st.mean(sum(bool(u.is_golden) for u in b) for b in boards),
        "largest_share": st.median(largest),
        "cards": cards,
        "held": {name: n / len(boards) for name, n in held.items()},
    }


def main(argv) -> None:
    a, b, seed0, n, out = argv[0], argv[1], int(argv[2]), int(argv[3]), argv[4]
    opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
    turn, cap, top = int(opt("--turn", 16)), int(opt("--damage-cap", 1)), int(opt("--top", 20))
    comps = published_comps(opt("--comps", "")) if "--comps" in argv else []
    opts = checkpoint_options(a)
    opts.keep_replays = True
    rng = random.Random(seed0)
    specs = []
    for g in range(n):
        seats = [AGENT] * 4 + [RIVAL] * 4
        rng.shuffle(seats)
        specs.append(GameSpec(seed=seed0 + g, controllers=seats, final_turn=turn, damage_cap=cap))
    player = Player(int(opt("--workers", 4)))
    try:
        results = player.play(LobbyConfig(), specs, {AGENT: a, RIVAL: b}, opts, record=(), seed=seed0)
    finally:
        player.close()
    seats_of = {s.seed: s.controllers for s in specs}
    boards = {AGENT: [], RIVAL: []}
    places = {AGENT: [], RIVAL: []}
    for r in results:
        for p, board in last_boards(r.replay, turn).items():
            boards[seats_of[r.seed][p]].append(board)
        for u, c in enumerate(seats_of[r.seed]):
            places[c].append(r.placements[u])
    res = {
        "a": a,
        "b": b,
        "lobbies": n,
        "seed": seed0,
        "turn": turn,
        "damage_cap": cap,
        "place": {"a": st.mean(places[AGENT]), "b": st.mean(places[RIVAL])},
        "sides": {"a": side_summary(boards[AGENT], top), "b": side_summary(boards[RIVAL], top)},
    }
    if comps:
        res["comps_set"] = opt("--comps", "")
        res["comps"] = {"a": comp_summary(boards[AGENT], comps), "b": comp_summary(boards[RIVAL], comps)}
    with open(out, "w") as f:
        json.dump(res, f, indent=1)
    print(report(res))


def report(res: dict) -> str:
    lines = [f"{res['lobbies']} board school lobbies | last turn {res['turn']} | flat damage cap {res['damage_cap']} | seed {res['seed']}"]
    for side in "ab":
        s = res["sides"][side]
        other = res["sides"]["b" if side == "a" else "a"]["held"]
        lines.append(
            f"{side}: {res[side]} | place {res['place'][side]:.2f} | {s['boards']} boards | stats median {s['median_stats']:,.0f}"
            f" mean {s['mean_stats']:,.0f} top tenth from {s['p90_stats']:,.0f} | {s['minions']:.1f} minions, {s['high']:.1f} of Tier {HIGH_TIER}+,"
            f" {s['golden']:.1f} golden | the largest minion holds {s['largest_share']:.0%} of the board"
        )
        lines.append("  card (Tier) | boards with it | on the other side's boards | copies | golden | median stats of the boards with it")
        for c in s["cards"]:
            lines.append(
                f"  {c['card']} ({c['tier']}) | {c['boards']:.0%} | {other.get(c['card'], 0.0):.0%} | {c['copies']:.2f} | {c['golden']:.0%} | {c['median_stats']:,.0f}"
            )
    if res.get("comps"):
        lines.append(
            f"the published comps of {res['comps_set']}, by their core cards"
            " | boards with every core card (a, b) | core cards a board holds (a, b) | each core card's boards (a, b)"
        )
        rows = sorted(zip(res["comps"]["a"], res["comps"]["b"]), key=lambda ab: -max(ab[0]["all"], ab[1]["all"]))
        for ca, cb in rows:
            each = ", ".join(f"{k} {ca['cards'][k]:.1%} {cb['cards'][k]:.1%}" for k in ca["core"])
            lines.append(
                f"  {ca['comp']} ({len(ca['core'])} core) | {ca['all']:.1%} {cb['all']:.1%}"
                f" | {ca['held']:.2f} {cb['held']:.2f} | {each}"
            )
    return "\n".join(lines)


if __name__ == "__main__":
    if sys.argv[1] == "--report":
        print(report(json.load(open(sys.argv[2]))))
    else:
        main(sys.argv[1:])
