"""What a solver builds when the shop holds every card.

Eight seats of the net (NET) play five-type lobbies. At the start of turn `--turn` (default 8) two
living seats' Taverns are copied as the seat knows them, and each copy is played to the end of turn
`--until` (default 13) by each of these players, on the same seeds. Nothing but the first is learned
and no card is named.

    net      the net itself, sampling as in the lobby, from the real shops (`solver.net_turn`)
    real     the projection's stand-in (`project.greedy_turn`): the move that leaves the most stats,
             from the real shops
    open     the same greed with an open shop: besides the real shop, any minion of the lobby's
             types at or under the seat's Tavern Tier can be bought (`--copies` of one card a turn,
             default 1; `--tiers N` opens every Tier up to N whatever the seat's own), and a move is
             judged by the board's stats as the turn would end, so end-of-turn effects count
    solver   the open player, and before each turn's shopping one piece chosen by projection: every
             card of the open shop is bought and played on a copy, the open player plays that turn
             and `--ahead` more (default 2) on `--samples` seeds (default 2), and the card whose
             board is strongest then is bought for real and never sold (at most `--pieces` of them,
             default 5). A board's strength counts there as at most `CLIP` times its stats, since a
             Venomous board beats any sparring board

    endturn  the stand-in with real shops only, but judging a move as the open player does (by the
             board's stats as the turn would end): the open player with nothing in its open shop
    offered  the endturn player, and before each turn's shopping one piece chosen as the solver
             chooses it, from every card of the open shop, but with the turns after it played from
             the real shops: what a real seat should take if the card were offered once
    netoffered  the net, and before each turn's shopping one piece chosen the same way from every
             card of the open shop, with the turns after it played by the net from the real shops
             (its most likely action, to cut the noise of the choice). The piece is bought and
             played for the net, which may sell it later

After each turn the board's strength is measured and it fights a sparring board, as in `project.py`.
The open shop is not the game: it is the solver with no shop luck, the pieces it would pick if every
one were on offer, and the board that greedy play then makes of them.

    NET=ckpt python openshop.py SEED0 N OUT.json [--turn 8] [--until 13] [--ahead 2] [--samples 2] [--pieces 5] [--copies 1] [--tiers 0] [--steps 40] [--boards 2] [--arms net,real,open,solver,endturn,offered,netoffered]
    python openshop.py --summary A.json [B.json ...]

The summary joins the files' boards by lobby seed and seat: an arm is taken from the first file that
has it for a board, so runs of other arms on the same seeds read as one table.
"""

import dataclasses
import json
import math
import os
import sys
import time
from collections import Counter

import numpy as np
import project
import seaglass
from project import (
    MAX_ROLLS,
    MAX_STEPS,
    A,
    _after,
    _step,
    can_roll,
    greedy_turn,
    plans,
    take_upgrade,
)
from solver import net_turn

from seaglass_rl import checkpoint, curriculum, features, play, search
from seaglass_rl.actions import action_from_index
from seaglass_rl.ladder import checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig
from seaglass_rl.strength import fight_sparring, stats, strength

DEAD = 0.0
MIN_TIER = 0  # `--tiers N`: the open shop holds minions up to Tier N whatever the seat's own Tier
CLIP = 2  # a board's strength counts as at most this many times its stats: a Venomous board beats any sparring board
SHORT = 12  # open-shop cards the open player still looks at after a turn's first look


def _smallest_sellable(board, protect=()):
    """`project._smallest`, but never a minion that cannot be sold yet (a locked one)."""
    own = [i for i, u in enumerate(board) if u.name not in protect and not u.locked]
    return min(own, key=lambda i: board[i].attack + board[i].health) if own else None


project._smallest = _smallest_sellable  # `plans` and `offer` sell through it


def lobby_pool(tribes):
    lobby = set(tribes)
    return [c for c in seaglass.catalog("full") if c.tavern_tier <= 6 and (c.tribe in ("none", "all") or lobby.intersection(c.tribe.split("_")))]


def settle(t) -> bool:
    """Take any pending Discover or offer, each time the choice that leaves the most stats."""
    for _ in range(6):
        choices = [a for a in t.legal_actions() if a.kind.startswith("choose_")]
        if not choices:
            return True
        best = None
        for k, a in enumerate(choices):
            c = _after(t, [a])
            if c is not None:
                s = stats(c.observe().board)
                if best is None or s > best[0]:
                    best = (s, a)
        if best is None or not _step(t, [best[1]]):
            return False
    return False


def offer(t, unit, protect=()) -> bool:
    """`project.offer`, but a sale's own Discover is taken first (some minions give one when sold)."""
    obs = t.observe()
    if obs.discover_pending:
        return False
    if len(obs.board) >= 7:
        i = _smallest_sellable(obs.board, protect)
        if i is None or not _step(t, [A.sell(i)]) or not settle(t):
            return False
        if len(t.observe().board) >= 7:
            return False
    t.push_shop(unit)
    if not _step(t, [A.buy(len(t.observe().shop) - 1)]):
        return False
    hand = t.observe().hand
    mine = [i for i, u in enumerate(hand) if u.name == unit.name]
    if not mine:
        return False
    plays = [(stats(c.observe().board), k, a) for k, a in enumerate(t.legal_actions()) if a.kind == "play" and a.args[0] == mine[-1] and (c := _after(t, [a])) is not None]
    return bool(plays) and _step(t, [max(plays, key=lambda p: (p[0], -p[1]))[2]])


def end_stats(t) -> int:
    """The board's stats as the turn would end now (end-of-turn effects in), on a copy."""
    c = t.copy()
    if _step(c, [A.end_turn()]):
        return stats(c.observe().board)
    return stats(t.observe().board)


def open_turn(t, curve, pool, protect=(), copies=1, counts=None) -> None:
    """The open player's shopping on `t` (it does not end the turn)."""
    take_upgrade(t, curve)
    bought = Counter()
    rolls = 0
    short = None
    for _ in range(MAX_STEPS):
        now = end_stats(t)
        options, forced = plans(t, protect)
        cands = []
        for _s, acts in options:
            c = _after(t, acts)
            if c is not None:
                cands.append((end_stats(c), 0, acts, None))
        if forced:
            best = max(cands, key=lambda p: p[0], default=None)
            if best is None or not _step(t, best[2]):
                break
            continue
        obs = t.observe()
        if obs.gold >= obs.minion_cost + (0 if len(obs.board) < 7 else -1):
            tried = []
            for k, card in enumerate(pool if short is None else short):
                if card.tavern_tier <= max(obs.tavern_tier, MIN_TIER) and bought[card.name] < copies:
                    c = t.copy()
                    if offer(c, card.instantiate(), protect):
                        tried.append((end_stats(c), -1 - k, None, card))
            if short is None:  # the turn's first look at the whole shop: later looks keep its best
                short = [p[3] for p in sorted(tried, key=lambda p: (p[0], p[1]), reverse=True)[:SHORT]]
            cands.extend(tried)
        best = max(cands, key=lambda p: (p[0], p[1]), default=None)
        if best is None or best[0] <= now:
            if rolls < MAX_ROLLS and can_roll(t) and _step(t, [A.refresh()]):
                rolls += 1
                continue
            break
        if best[3] is not None:
            if not offer(t, best[3].instantiate(), protect):
                break
            bought[best[3].name] += 1
            if counts is not None:
                counts[best[3].name] += 1
        elif not _step(t, best[2]):
            break


def finish(t, k, ahead, seed):
    """End the turn, measure, fight the sparring board and start the next turn. (stats, strength) or None if dead."""
    _step(t, [A.end_turn()])
    obs = t.observe()
    x = strength(t, obs.tavern_tier, seed + 97 * k)
    out = (stats(obs.board), 14 * x)
    alive = True
    if k < ahead:
        alive = fight_sparring(t, x, obs.tavern_tier, seed + 97 * k + 1)
        if alive:
            t.start_turn()
    return out, alive


def run_open(t, turns, curve, pool, seed, protect=(), copies=1, first_done=False):
    """Play `turns` + 1 turn ends with the open player. `first_done`: this turn's upgrade is taken already."""
    out = []
    for k in range(turns + 1):
        open_turn(t, curve, pool, protect, copies)
        res, alive = finish(t, k, turns, seed)
        out.append(res)
        if not alive:
            break
    return out


def run_net(t, turns, curve, seed, net):
    """`run_open` with the net as the player, from the real shops."""
    model, opts, ctx = net
    rng = np.random.default_rng(seed)
    out = []
    for k in range(turns + 1):
        net_turn(model, opts, ctx, t, curve, None, rng, seed + 7919 * k)
        res, alive = finish(t, k, turns, seed)
        out.append(res)
        if not alive:
            break
    return out


def net_choices(net, t, rng) -> None:
    """The net takes any pending Discover or offer itself (a trinket as the turn starts)."""
    model, opts, ctx = net
    rust = features.rust_encoder() if opts.rust_encoder else None
    reposition, freeze = search.shopping_flags(opts)
    for _ in range(6):
        if not any(a.kind.startswith("choose_") for a in t.legal_actions()):
            return
        mask = features.fast_mask_tavern(rust, t, reposition, freeze, opts.prune_dominated)
        if not mask.any():
            return
        logits, _ = search._forward(model, [features.fast_encode_tavern(rust, t, ctx, False)], [mask])
        try:
            t.step(action_from_index(int(search._sample(logits, 0.0 if opts.deterministic else 1.0, rng)[0])))
        except ValueError:
            return


def pick_piece(t, pool, protect, seed, ahead, samples, play_on):
    """The open-shop card whose purchase now leaves the strongest board `ahead` turns on, with every
    candidate's mean log2 strength then (None: no purchase). A seat knocked out on the way counts as
    strength 1. `play_on(copy, protect, seed)` plays this turn and `ahead` more after the purchase and
    returns each turn's (stats, strength)."""
    obs = t.observe()
    scores = {}
    for card in [None] + [c for c in pool if c.tavern_tier <= max(obs.tavern_tier, MIN_TIER) and c.name not in protect]:
        vals = []
        for j in range(samples):
            c = t.copy()
            c.reseed(seed + j)
            prot = protect
            if card is not None:
                if not offer(c, card.instantiate(), protect):
                    break
                prot = protect + (card.name,)
            out = play_on(c, prot, seed + j)
            vals.append(math.log2(max(1, min(out[-1][1], CLIP * out[-1][0]))) if len(out) == ahead + 1 else DEAD)
        if len(vals) == samples:
            scores[card.name if card else ""] = sum(vals) / samples
    best = max(scores, key=scores.get)
    return (next(c for c in pool if c.name == best) if best else None), scores


def board_of(t):
    return [{"name": u.name, "attack": u.attack, "health": u.health, "golden": bool(u.is_golden), "tier": u.tavern_tier} for u in t.observe().board]


def play_arm(arm, tavern, turns, curve, pool, seed, ahead, samples, pieces, copies, net=None):
    t = tavern.copy()
    t.reseed(seed)
    protect: tuple[str, ...] = ()
    out, picks, bought = [], [], Counter()
    rng = np.random.default_rng(seed)

    def piece(k, play_on):
        """Choose this turn's piece, buy it and play it."""
        nonlocal protect
        if len(protect) >= pieces:
            return
        card, scores = pick_piece(t, pool, protect, seed + 1000 * (k + 1), ahead, samples, play_on)
        top = sorted(scores.items(), key=lambda kv: -kv[1])[:5]
        picks.append({"turn": t.observe().turn, "pick": card.name if card else "", "none": scores.get(""), "top": top})
        if card is not None and offer(t, card.instantiate(), protect):
            protect = protect + (card.name,)

    for k in range(turns + 1):
        if arm in ("net", "netoffered"):
            model, opts, ctx = net
            if arm == "netoffered":
                net_choices(net, t, rng)
                take_upgrade(t, curve)
                likely = (model, dataclasses.replace(opts, deterministic=True), ctx)
                piece(k, lambda c, prot, s, likely=likely: run_net(c, ahead, curve, s, likely))
            net_turn(model, opts, ctx, t, curve, None, rng, seed + 7919 * k)
        elif arm == "real":
            greedy_turn(t, curve)
        else:
            shop = pool if arm in ("open", "solver") else []  # the open shop of this arm's own turns
            take_upgrade(t, curve)
            settle(t)  # a trinket or a Discover offered as the turn starts comes before any purchase
            if arm in ("solver", "offered"):
                piece(k, lambda c, prot, s, shop=shop: run_open(c, ahead, curve, shop, s, prot, copies))
            open_turn(t, curve, shop, protect, copies, bought)
        res, alive = finish(t, k, turns, seed)
        out.append(res)
        if not alive:
            break
    return {"turns": out, "board": board_of(t), "picks": picks, "bought": dict(bought), "tier": t.observe().tavern_tier}


def run(argv):
    seed0, n, outp = int(argv[0]), int(argv[1]), argv[2]
    args = argv[3:]
    opt = lambda name, default: args[args.index(name) + 1] if name in args else default
    turn, until = int(opt("--turn", 8)), int(opt("--until", 13))
    ahead, samples, pieces, copies = (int(opt("--ahead", 2)), int(opt("--samples", 2)), int(opt("--pieces", 5)), int(opt("--copies", 1)))
    arms = opt("--arms", "real,open,solver").split(",")
    per_lobby = int(opt("--boards", 2))
    global MIN_TIER, MAX_STEPS
    MIN_TIER = int(opt("--tiers", 0))
    MAX_STEPS = project.MAX_STEPS = int(opt("--steps", project.MAX_STEPS))  # the stand-in's and the open player's
    net = os.environ["NET"]
    model, _ = checkpoint.load(net)
    opts = checkpoint_options(net)
    opts.school_buys = "own"
    config = LobbyConfig()
    taken, seen = [], set()

    def capture(mask, seat, obs, _limit):
        game = seat.game
        if game.phase == "turn" and game.turn == turn and seat.player not in seen and len(taken) < per_lobby:
            seen.add(seat.player)
            taken.append((seat.player, game.belief_tavern(seat.player, len(taken)), list(game.tribes), game.context(seat.player)))

    play.limit_buys = capture
    rows = []
    for g in range(n):
        seed = seed0 + g
        taken.clear()
        seen.clear()
        play.play_games(config, [GameSpec(seed=seed, controllers=["agent"] * 8, tribes=config.tribes)], {"agent": model}, opts, record=())
        for player, tavern, lobby, ctx in taken:
            pool = lobby_pool(lobby)
            base = seed * 1009 + player * 101
            row = {"seed": seed, "player": player, "lobby": lobby, "start": board_of(tavern), "start_stats": stats(tavern.observe().board), "arms": {}}
            for arm in arms:
                t0 = time.time()
                row["arms"][arm] = play_arm(arm, tavern, until - turn, opts.forced_curve, pool, base, ahead, samples, pieces, copies, (model, opts, ctx))
                row["arms"][arm]["seconds"] = time.time() - t0
            rows.append(row)
            meta = {"net": os.path.basename(net), "turn": turn, "until": until, "ahead": ahead, "samples": samples, "pieces": pieces, "copies": copies}
            meta |= {"tiers": MIN_TIER, "steps": project.MAX_STEPS, "curve": curriculum.label(opts.forced_curve), "rows": rows}
            with open(outp, "w") as f:
                json.dump(meta, f)
            last = {a: (r["turns"][-1] if len(r["turns"]) == until - turn + 1 else "dead") for a, r in row["arms"].items()}
            print(f"lobby {g + 1}/{n} seat {player}: start {row['start_stats']} | " + " | ".join(f"{a} {v} ({row['arms'][a]['seconds']:.0f}s)" for a, v in last.items()), flush=True)


ORDER = ("net", "netoffered", "real", "endturn", "offered", "open", "solver")


def summary(paths) -> None:
    by_board, meta = {}, None
    for path in paths:
        with open(path) as f:
            m = json.load(f)
        meta = meta or m
        for r in m["rows"]:
            row = by_board.setdefault((r["seed"], r["player"]), r)
            for a, v in r["arms"].items():
                row["arms"].setdefault(a, v)
    arms = [a for a in ORDER if any(a in r["arms"] for r in by_board.values())]
    rows = [r for r in by_board.values() if all(a in r["arms"] for a in arms)]  # boards that every file has
    turns = meta["until"] - meta["turn"] + 1
    full = [r for r in rows if all(len(r["arms"][a]["turns"]) == turns for a in arms)]

    def capped(v):
        return min(v[1], CLIP * v[0])

    print(
        f"{len(rows)} boards from the start of turn {meta['turn']} ({len(full)} alive to turn {meta['until']} in every arm) | "
        f"start stats: median {np.median([r['start_stats'] for r in rows]):.0f} | open shop: Tiers to {meta.get('tiers') or "the seat's own"}, "
        f"{meta['copies']} of a card a turn | pieces chosen {meta['ahead']} turns on, {meta['samples']} seeds"
    )
    for a in arms:
        print(f"  {a}: knocked out by the sparring fights {sum(len(r['arms'][a]['turns']) < turns for r in rows)}")
    print("turn | " + " | ".join(f"{a}: median stats, median strength (at most {CLIP} times the stats)" for a in arms))
    for k in range(turns):
        cells = []
        for a in arms:
            vs = [r["arms"][a]["turns"][k] for r in full]
            cells.append(f"{np.median([v[0] for v in vs]):,.0f}, {np.median([capped(v) for v in vs]):,.0f}")
        print(f"  {meta['turn'] + k} | " + " | ".join(cells))

    def ratio(a, b, k, strength_):
        xs = []
        for r in full:
            va, vb = r["arms"][a]["turns"][k], r["arms"][b]["turns"][k]
            x, y = (capped(va), capped(vb)) if strength_ else (va[0], vb[0])
            xs.append(math.log2(max(1, x) / max(1, y)))
        m, se = np.mean(xs), 2 * np.std(xs) / math.sqrt(len(xs))
        return f"{2**m:.2f} ({2 ** (m - se):.2f} to {2 ** (m + se):.2f})"

    marks = (0, turns // 2, turns - 1)
    pairs = (("netoffered", "net"), ("real", "net"), ("endturn", "real"), ("offered", "endturn"), ("offered", "net"), ("open", "real"), ("open", "net"))
    pairs += (("solver", "open"), ("solver", "real"), ("solver", "net"), ("solver", "offered"))
    for a, b in pairs:
        if a in arms and b in arms:
            print(
                f"{a} over {b} on turns {', '.join(str(meta['turn'] + k) for k in marks)}, geometric mean (2 standard errors) | "
                f"stats: {', '.join(ratio(a, b, k, False) for k in marks)} | strength: {', '.join(ratio(a, b, k, True) for k in marks)}"
            )
    for a in arms:
        st = sorted((r["arms"][a]["turns"][-1][0] for r in full), reverse=True)
        print(f"  {a}: final stats, top five {st[:5]} | above 5,000: {np.mean([x > 5000 for x in st]):.0%} | above 10,000: {np.mean([x > 10000 for x in st]):.0%}")
    for a in [x for x in arms if x in ("solver", "offered", "netoffered")]:
        picks, by_turn, n, none = Counter(), {}, 0, 0
        for r in rows:
            for p in r["arms"][a]["picks"]:
                n += 1
                if p["pick"]:
                    picks[p["pick"]] += 1
                    by_turn.setdefault(p["turn"], Counter())[p["pick"]] += 1
                else:
                    none += 1
        print(f"{a}'s pieces: {n} choices, {none} of them no piece | most chosen: " + ", ".join(f"{k} {v}" for k, v in picks.most_common(25)))
        for t in sorted(by_turn):
            print(f"  turn {t}: " + ", ".join(f"{k} {v}" for k, v in by_turn[t].most_common(8)))
    for a in arms:
        on = Counter()
        for r in full:
            on.update({u["name"].replace("Golden ", "") for u in r["arms"][a]["board"]})
        print(f"  {a}: boards of turn {meta['until']} with the card: " + ", ".join(f"{k} {v}" for k, v in on.most_common(14)))
        bought = Counter()
        for r in rows:
            bought.update(r["arms"][a].get("bought", {}))
        if bought:
            print(f"  {a}: bought from the open shop: " + ", ".join(f"{k} {v}" for k, v in bought.most_common(14)))
    for last in [a for a in arms if a in ("solver", "offered", "netoffered")] or arms[-1:]:
        for r in sorted(full, key=lambda r: -r["arms"][last]["turns"][-1][0])[:4]:
            v = r["arms"][last]
            others = ", ".join(f"{a} {r['arms'][a]['turns'][-1][0]:,}" for a in arms if a != last)
            print(
                f"{last} board of {v['turns'][-1][0]:,} stats (strength {v['turns'][-1][1]:,}; {others}) in {'/'.join(r['lobby'])}: "
                + ", ".join(f"{u['name']} {u['attack']}/{u['health']}" for u in v["board"])
                + (" | pieces: " + ", ".join(f"{p['turn']}: {p['pick'] or 'none'}" for p in v["picks"]) if v["picks"] else "")
            )


if __name__ == "__main__":
    if sys.argv[1] == "--summary":
        summary(sys.argv[2:])
    else:
        run(sys.argv[1:])
