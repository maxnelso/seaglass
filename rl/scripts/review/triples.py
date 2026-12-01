"""When two networks cash in their triples, head to head in board school lobbies or the game.

A golden minion played from the hand gives a Triple Reward, and the reward Discovers a minion of the
Tavern Tier above the player's own. So the turn a player plays it on decides what it is worth: a
reward held to Tavern Tier 5 finds a Tier 6 minion. A and B take four seats each in N lobbies, as
`lateboards.py` plays them (`--turn 0` plays the game as it is). The replays are read back, and for
each side the script prints the rewards played a seat, the Tavern Tier they were played at, and the
golden minions and rewards a seat holds in its hand over a turn's combat, turn by turn.

    python triples.py A.pt B.pt SEED N OUT.json [--turn 16] [--damage-cap 1] [--workers 4]
"""

import json
import os
import random
import re
import statistics as st
import sys
import tempfile
from collections import Counter, defaultdict

import seaglass
from seaglass_rl.ladder import AGENT, RIVAL, checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig, Player

REWARD = "Triple Reward"
HAND_INDEX = re.compile(r"hand_index: (\d+)")
TURNS = range(3, 14)


def read(replay: bytes, seats: list[str], reward_id: list[int | None]) -> dict[str, dict]:
    """{side: {"plays": [(turn, Tavern Tier)], "held": {turn: [cards held by each seat alive]}}}."""
    with tempfile.NamedTemporaryFile(suffix=".replay.pb", delete=False) as f:
        f.write(replay)
        path = f.name
    out = {c: {"plays": [], "held": defaultdict(list)} for c in (AGENT, RIVAL)}
    try:
        tl = seaglass.Timeline.load(path)
        seen = set()
        for i in range(len(tl)):
            e = tl[i]
            if e.kind in ("combat", "ghost_combat") and e.turn not in seen:
                # The first combat of a turn: the frame before it is the hands as its shopping ended.
                seen.add(e.turn)
                if e.turn in TURNS:
                    for p in range(tl.num_players):
                        try:
                            o = tl.player_at(i - 1, p).observe()
                        except Exception:
                            continue
                        if o.health <= 0:
                            continue
                        held = sum(1 for c in o.hand if c.name == REWARD or (c.is_golden and not c.is_spell))
                        out[seats[p]]["held"][e.turn].append(held)
            if e.kind != "act" or not repr(e.action).startswith("Play"):
                continue
            if reward_id[0] is not None and e.card_id != reward_id[0]:
                continue
            before = tl.player_at(i - 1, e.player).observe()
            m = HAND_INDEX.search(repr(e.action))
            if m is None or int(m.group(1)) >= len(before.hand) or before.hand[int(m.group(1))].name != REWARD:
                continue
            reward_id[0] = e.card_id
            out[seats[e.player]]["plays"].append((e.turn, before.tavern_tier))
        return out
    finally:
        os.unlink(path)


def side_summary(plays: list[tuple[int, int]], held: dict[int, list[int]], seat_games: int) -> dict:
    tiers = Counter(t for _, t in plays)
    return {
        "seat_games": seat_games,
        "rewards": len(plays) / seat_games,
        "by_tier": {str(t): tiers[t] / seat_games for t in range(1, 7)},
        "share_by_tier": {str(t): tiers[t] / max(1, len(plays)) for t in range(1, 7)},
        "before_turn_8": sum(1 for turn, _ in plays if turn < 8) / seat_games,
        "median_turn": st.median(turn for turn, _ in plays) if plays else None,
        "held": {str(t): st.mean(held[t]) for t in TURNS if held.get(t)},
        "holding": {str(t): st.mean(h > 0 for h in held[t]) for t in TURNS if held.get(t)},
    }


def main(argv) -> None:
    a, b, seed0, n, out = argv[0], argv[1], int(argv[2]), int(argv[3]), argv[4]
    opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
    turn, cap = int(opt("--turn", 16)), int(opt("--damage-cap", 1))
    opts = checkpoint_options(a)
    opts.keep_replays = True
    rng = random.Random(seed0)
    specs = []
    for g in range(n):
        seats = [AGENT] * 4 + [RIVAL] * 4
        rng.shuffle(seats)
        school = {"final_turn": turn, "damage_cap": cap} if turn else {}
        specs.append(GameSpec(seed=seed0 + g, controllers=seats, **school))
    player = Player(int(opt("--workers", 4)))
    try:
        results = player.play(LobbyConfig(), specs, {AGENT: a, RIVAL: b}, opts, record=(), seed=seed0)
    finally:
        player.close()
    seats_of = {s.seed: s.controllers for s in specs}
    plays = {AGENT: [], RIVAL: []}
    held = {AGENT: defaultdict(list), RIVAL: defaultdict(list)}
    reward_id: list[int | None] = [None]
    for r in results:
        for side, got in read(r.replay, seats_of[r.seed], reward_id).items():
            plays[side].extend(got["plays"])
            for t, xs in got["held"].items():
                held[side][t].extend(xs)
    res = {
        "a": a,
        "b": b,
        "lobbies": n,
        "seed": seed0,
        "turn": turn,
        "damage_cap": cap if turn else None,
        "sides": {"a": side_summary(plays[AGENT], held[AGENT], 4 * n), "b": side_summary(plays[RIVAL], held[RIVAL], 4 * n)},
    }
    with open(out, "w") as f:
        json.dump(res, f, indent=1)
    print(report(res))


def report(res: dict) -> str:
    where = f"board school lobbies | last turn {res['turn']} | flat damage cap {res['damage_cap']}" if res["turn"] else "lobbies of the game as it is"
    lines = [f"{res['lobbies']} {where} | seed {res['seed']}"]
    for side in "ab":
        s = res["sides"][side]
        lines.append(
            f"{side}: {res[side]} | {s['rewards']:.2f} Triple Rewards played a seat ({s['before_turn_8']:.2f} before turn 8)"
            f" | the median one on turn {s['median_turn']}"
        )
        lines.append(
            "  played at Tavern Tier (a seat; share): "
            + " | ".join(f"{t}: {s['by_tier'][t]:.2f} ({s['share_by_tier'][t]:.0%})" for t in "23456")
        )
        lines.append("  golden minions and rewards in hand over the turn's combat, a seat alive: " + " | ".join(f"T{t} {v:.2f}" for t, v in s["held"].items()))
        lines.append("  seats holding at least one: " + " | ".join(f"T{t} {v:.0%}" for t, v in s["holding"].items()))
    return "\n".join(lines)


if __name__ == "__main__":
    if sys.argv[1] == "--report":
        print(report(json.load(open(sys.argv[2]))))
    else:
        main(sys.argv[1:])
