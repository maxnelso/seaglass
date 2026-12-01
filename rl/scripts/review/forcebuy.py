"""What a card is worth to a network that never buys it, under the network's own play.

A measurement: the cards are named here to ask one question of one network. Four seats of each of N
board school lobbies play NET with a card bonus on the named cards (`EntityTransformer(card_bonus=True)`):
`--bonus` (default 25, which buys the card whenever it is on offer and affordable) on buying and
playing them and against selling them. The other four seats play NET as it is. The boards as the last
turn's shopping ended are read back from the replays, and the script prints each side's place and
median board, how often the named cards were bought, played and sold, the share of boards that hold
them, and for each `--partners` card the boards that hold it: on the side with the bonus, with and
without a named card, and on the plain side.

If the side made to buy the card places ahead, the card is a gain the network cannot find by itself:
its policy gives the purchase too small a chance to sample (`buyprobs.py`).

    python forcebuy.py NET.pt SEED N OUT.json --cards "Drakkari Enchanter" [--partners "Utility Drone,Resourceful Robot"]
                       [--bonus 25] [--turn 16] [--damage-cap 1] [--workers 4]
    python forcebuy.py --report OUT.json
"""

import json
import os
import random
import statistics as st
import sys
import tempfile
from collections import Counter

import seaglass
import torch
from lateboards import card, last_boards

from seaglass_rl import checkpoint
from seaglass_rl.features import CARD_ID_TO_IDX
from seaglass_rl.ladder import AGENT, RIVAL, checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig, Player
from seaglass_rl.transformer import with_card_bonus


def med(xs):
    return st.median(xs) if xs else None


def main(argv) -> None:
    net, seed0, n, out = argv[0], int(argv[1]), int(argv[2]), argv[3]
    opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
    cards = [c.strip() for c in opt("--cards", "").split(",") if c.strip()]
    partners = [c.strip() for c in opt("--partners", "").split(",") if c.strip()]
    bonus, turn, cap = float(opt("--bonus", 25)), int(opt("--turn", 16)), int(opt("--damage-cap", 1))
    by_name = {t.name: t for t in seaglass.catalog()}
    unknown = [c for c in cards + partners if c not in by_name]
    if not cards or unknown:
        raise SystemExit(f"--cards names the minions to buy (unknown: {unknown})")
    model, ckpt = checkpoint.load(net)
    model = with_card_bonus(model)
    with torch.no_grad():
        for c in cards:
            model.card_bonus[CARD_ID_TO_IDX[by_name[c].card_id]] = bonus
    with tempfile.TemporaryDirectory() as tmp:
        boosted = os.path.join(tmp, "boosted.pt")
        checkpoint.save(boosted, model, iteration=int(ckpt.get("iteration", 0)), args=ckpt.get("args"), extra=ckpt.get("extra"))
        opts = checkpoint_options(net)
        opts.keep_replays = True
        rng = random.Random(seed0)
        specs = []
        for g in range(n):
            seats = [AGENT] * 4 + [RIVAL] * 4
            rng.shuffle(seats)
            specs.append(GameSpec(seed=seed0 + g, controllers=seats, final_turn=turn, damage_cap=cap))
        player = Player(int(opt("--workers", 4)))
        try:
            results = player.play(LobbyConfig(), specs, {AGENT: boosted, RIVAL: net}, opts, record=(), seed=seed0)
        finally:
            player.close()
    seats_of = {s.seed: s.controllers for s in specs}
    boards = {AGENT: [], RIVAL: []}
    places = {AGENT: [], RIVAL: []}
    events = {AGENT: Counter(), RIVAL: Counter()}
    ids = {by_name[c].card_id for c in cards}
    lobby_place = []
    for r in results:
        for p, board in last_boards(r.replay, turn).items():
            boards[seats_of[r.seed][p]].append(board)
        mine = [r.placements[u] for u, c in enumerate(seats_of[r.seed]) if c == AGENT]
        lobby_place.append(st.mean(mine))
        for u, c in enumerate(seats_of[r.seed]):
            places[c].append(r.placements[u])
        with tempfile.NamedTemporaryFile(suffix=".replay.pb", delete=False) as f:
            f.write(r.replay)
        try:
            tl = seaglass.Timeline.load(f.name)
            for i in range(len(tl)):
                e = tl[i]
                if e.kind == "act" and e.card_id in ids:
                    events[seats_of[r.seed][e.player]][repr(e.action).split(" ")[0]] += 1
        finally:
            os.unlink(f.name)
    res = {
        "net": net, "cards": cards, "partners": partners, "bonus": bonus, "lobbies": n, "seed": seed0, "turn": turn, "damage_cap": cap,
        # The four seats of a lobby share its luck: the error is taken over lobbies.
        "place_2se": 2 * st.pstdev(lobby_place) / len(lobby_place) ** 0.5,
        "sides": {},
    }  # fmt: skip
    for side, key in ((AGENT, "bonus"), (RIVAL, "plain")):
        names = [Counter(card(u) for u in b) for b in boards[side]]
        stats = [sum(u.attack + u.health for u in b) for b in boards[side]]
        named = [any(c in nm for c in cards) for nm in names]
        s = {
            "place": st.mean(places[side]),
            "boards": len(stats),
            "median_stats": med(stats),
            "mean_stats": st.mean(stats),
            "actions": dict(events[side]),
            "held": {c: st.mean(c in nm for nm in names) for c in cards + partners},
            "with_card": {"boards": sum(named), "median": med([x for x, y in zip(stats, named) if y])},
            "partners": {},
        }
        for p in partners:
            have = [(x, y) for nm, x, y in zip(names, stats, named) if p in nm]
            s["partners"][p] = {
                "boards": len(have),
                "median": med([x for x, _ in have]),
                "with_card": sum(y for _, y in have),
                "median_with_card": med([x for x, y in have if y]),
                "median_without_card": med([x for x, y in have if not y]),
            }
        res["sides"][key] = s
    with open(out, "w") as f:
        json.dump(res, f, indent=1)
    print(report(res))


def report(res: dict) -> str:
    num = lambda x: "none" if x is None else f"{x:,.0f}"  # noqa: E731
    lines = [
        f"{res['lobbies']} board school lobbies | last turn {res['turn']} | flat damage cap {res['damage_cap']} | seed {res['seed']} | {res['net']}",
        f"four seats with a bonus of {res['bonus']:g} on buying and playing {', '.join(res['cards'])} and against selling, four seats without",
    ]
    for key in ("bonus", "plain"):
        s = res["sides"][key]
        lines.append(
            f"{key}: place {s['place']:.2f} ± {res['place_2se']:.2f} (2σ over lobbies) | board stats median {num(s['median_stats'])}"
            f" mean {num(s['mean_stats'])} | {s['with_card']['boards']} of {s['boards']} boards hold a named card (median {num(s['with_card']['median'])})"
        )
        lines.append("  actions on the named cards: " + (", ".join(f"{k} {v}" for k, v in sorted(s["actions"].items())) or "none"))
        lines.append("  boards with: " + " | ".join(f"{c} {v:.1%}" for c, v in s["held"].items()))
        for p, d in s["partners"].items():
            lines.append(
                f"  boards with {p}: {d['boards']}, median {num(d['median'])} | with a named card {d['with_card']}, median"
                f" {num(d['median_with_card'])} | without, median {num(d['median_without_card'])}"
            )
    return "\n".join(lines)


if __name__ == "__main__":
    if sys.argv[1] == "--report":
        print(report(json.load(open(sys.argv[2]))))
    else:
        main(sys.argv[1:])
