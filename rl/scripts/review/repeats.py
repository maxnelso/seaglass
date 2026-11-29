"""Does the search's pick repeat? The same decision searched twice on different seeds.

Eight seats of the net (NET) play five-type lobbies. At the start of turn `--turn` (default 10) two
living seats' Taverns are copied as the seat knows them (as `solver.py` takes them), and at each of
the copy's next `--decisions` decisions the search judged by measured strength is run twice, on two
seeds of its own: 8 candidates, 32 lines, the policy's first choice inside lines, no noise at the
root. `--ahead 0` judges the board as the turn ends and `--ahead K` judges it K turns on. With
`--value judge` the board is judged as the turn ends by the strength that the checkpoint's judge
expects of it some turns on (`seaglass_rl.judge`; `--judge-weight` weights its network). The
network's own first choice is played between the decisions.

A search's pick is worth learning from only as far as a second search of the same decision makes it
again. The summary prints how often the two searches pick the same action, how often a search picks
the network's first choice, the noise in one candidate's score against the spread of the candidates'
scores inside one search, how far a candidate's score in one search follows its score in the other,
and what one search's pick is worth when the other search is the judge.

    python repeats.py SEED0 N OUT.json [--turn 10] [--decisions 6] [--ahead 2] [--value judge] [--judge-weight 1] [--reps 2]
    python repeats.py --summary A.json [B.json ...] [--reference REF.json[,REF2.json]]

A run with `--ahead 2 --reps 8` on the same seeds is a reference: the mean of many look-ahead
searches is the steady value that one of them samples. With `--reference`, the summary also prints
how far each judge's candidate scores follow the mean of the reference's last three searches (a
candidate's score against its decision's mean, over the candidates every search looked at), for one
search and for two, next to one, two and four of the reference's own first searches. A decision's
first searches share their seeds between runs, so the last three are the ones no other score has
seen.
    python repeats.py --summary A.json [B.json ...]

The games run in this process; several runs on different seeds can be summarized together. With
`--reps R` each decision is searched R times (the summary reads the first two): the mean of many
searches of one decision is a steadier measure of its candidates than any one of them.
"""

import json
import math
import os
import statistics as st
import sys

import numpy as np


def run(argv):
    from project import take_upgrade
    from seaglass_rl import checkpoint, features, play, search
    from seaglass_rl.actions import ACTION_KIND_IDS, ACTION_KINDS, END_TURN_INDEX, action_from_index
    from seaglass_rl.ladder import checkpoint_options
    from seaglass_rl.play import GameSpec, LobbyConfig
    from seaglass_rl.search import SearchSpec
    from solver import _Root

    net = os.environ["NET"]
    seed0, n, out = int(argv[0]), int(argv[1]), argv[2]

    def opt(name, default):
        return argv[argv.index(name) + 1] if name in argv else default

    turn, decisions, ahead = int(opt("--turn", 10)), int(opt("--decisions", 6)), int(opt("--ahead", 2))
    value, weight, reps = opt("--value", "strength"), float(opt("--judge-weight", 1.0)), int(opt("--reps", 2))
    if value == "judge":
        ahead = 0
    model, _ = checkpoint.load(net)
    opts = checkpoint_options(net)
    config = LobbyConfig()
    taken, seen = [], set()

    def capture(mask, seat, obs, _limit):
        game = seat.game
        if game.phase == "turn" and game.turn == turn and seat.player not in seen and len(taken) < 2:
            seen.add(seat.player)
            taken.append((seat.player, game.belief_tavern(seat.player, len(taken)), game.context(seat.player)))

    # The buy limit's hook is called at every decision of a limited seat; here it only takes the copies.
    opts.school_buys = "own"
    play.limit_buys = capture
    spec = SearchSpec(
        top_m=8,
        sims=32,
        temperature=0.0,
        horizon="next_end" if ahead else "end",
        ahead=max(1, ahead),
        value=value,
        judge_weight=weight,
    )
    rust = features.rust_encoder() if opts.rust_encoder else None
    reposition, freeze = search.shopping_flags(opts)
    rows = []
    for g in range(n):
        seed = seed0 + g
        taken.clear()
        seen.clear()
        specs = [GameSpec(seed=seed, controllers=["agent"] * 8, tribes=config.tribes)]
        play.play_games(config, specs, {"agent": model}, opts, record=())
        for player, tavern, ctx in taken:
            t = tavern.copy()
            t.reseed(seed * 1009 + player)
            take_upgrade(t, opts.forced_curve)
            for step in range(decisions):
                mask = features.fast_mask_tavern(rust, t, reposition, freeze, opts.prune_dominated)
                if int(mask.sum()) < 2:
                    break
                enc = features.fast_encode_tavern(rust, t, ctx, False)
                logits, _ = search._forward(model, [enc], [mask])
                lg = np.where(mask, np.asarray(logits[0], dtype=np.float64), -np.inf)
                p = np.exp(lg - lg.max())
                p /= p.sum()
                first = int(p.argmax())
                res = []
                for rep in range(reps):
                    rng = np.random.default_rng(seed * 31 + player * 7 + step * 3 + rep)
                    line_seed = search.decision_seed(seed * 2 + rep, step * 2 + rep + 1)
                    coro = search.search_coroutine(
                        "", _Root(t, ctx), 0, opts, spec, rng, line_seed, root=(enc, mask), curve=opts.forced_curve
                    )
                    (r,) = search.run_searches({"": model}, [coro])
                    res.append(r)
                rows.append(
                    {
                        "seed": seed,
                        "player": player,
                        "step": step,
                        "legal": int(mask.sum()),
                        "net": first,
                        "net_p": float(p[first]),
                        "kind": ACTION_KINDS[int(ACTION_KIND_IDS[first])],
                        "picks": [int(r.action) for r in res],
                        "q": [{int(a): float(v) for a, v in r.q.items()} for r in res],
                        "visits": [{int(a): int(v) for a, v in r.visits.items()} for r in res],
                    }
                )
                if first == END_TURN_INDEX:
                    break
                try:
                    if t.step(action_from_index(first)):
                        break
                except ValueError:
                    break
        print(f"lobby {g + 1}/{n}: {len(rows)} decisions", flush=True)
    with open(out, "w") as f:
        judge = {"judge_weight": weight} if value == "judge" else {}
        json.dump({"net": os.path.basename(net), "turn": turn, "ahead": ahead, **judge, "rows": rows}, f)


def _same(rows):
    return sum(r["picks"][0] == r["picks"][1] for r in rows) / len(rows)


def _first(rows):
    return sum((r["picks"][0] == r["net"]) + (r["picks"][1] == r["net"]) for r in rows) / (2 * len(rows))


def _key(r):
    return (r["seed"], r["player"], r["step"])


def _centered(qs, common):
    """Each candidate's score against the mean of the `common` candidates, averaged over the searches `qs`."""
    out = {a: 0.0 for a in common}
    for q in qs:
        m = np.mean([q[a] for a in common])
        for a in common:
            out[a] += (q[a] - m) / len(qs)
    return out


def _follows(truth, rows, take):
    """The correlation of candidate scores (`take(row)`: a list of searches' scores) with the `truth` rows."""
    xs, ys = [], []
    for r in rows:
        ref = truth.get(_key(r))
        qs = take(r)
        if ref is None or not qs:
            continue
        common = [a for a in ref[0] if all(a in q for q in ref) and all(a in q for q in qs)]
        if len(common) < 3:
            continue
        x, y = _centered(qs, common), _centered(ref, common)
        xs += [x[a] for a in common]
        ys += [y[a] for a in common]
    return (float(np.corrcoef(xs, ys)[0, 1]), len(xs)) if len(xs) > 2 else (float("nan"), 0)


def summary(paths, reference=()):
    groups = {}
    for path in paths:
        with open(path) as f:
            d = json.load(f)
        groups.setdefault((d["turn"], d["ahead"], d.get("judge_weight", 0.0)), []).extend(d["rows"])
    ref_rows = []
    for path in reference:
        with open(path) as f:
            ref_rows += json.load(f)["rows"]
    if ref_rows and min(len(r["q"]) for r in ref_rows) < 7:
        raise SystemExit("--reference: a run with --reps 7 or more (four searches to compare, three to judge by)")
    truth = {_key(r): r["q"][-3:] for r in ref_rows}
    if ref_rows:
        print(f"reference: {len(ref_rows)} decisions, {len(ref_rows[0]['q'])} look-ahead searches each; the judge is the mean of the last three")
        for k in (1, 2, 4):
            c, n = _follows(truth, ref_rows, lambda r, k=k: r["q"][:k])
            print(f"   {k} of its own first searches follow{'s' if k == 1 else ''} it: correlation {c:.2f} over {n} candidates")
    for (turn, ahead, weight), rows in sorted(groups.items()):
        judge = f"strength {ahead} turns on" if ahead else "strength as the turn ends"
        if weight:
            judge = f"the strength the checkpoint's judge expects some turns on (its network's weight {weight:g})"
        print(f"== turn {turn}, judged by {judge}: {len(rows)} decisions, {st.mean(r['legal'] for r in rows):.1f} legal actions")
        print(f"   the two searches pick the same action {_same(rows):.1%} | a search picks the network's first choice {_first(rows):.1%}")
        for lo, hi in ((0, 0.6), (0.6, 0.9), (0.9, 1.01)):
            sel = [r for r in rows if lo <= r["net_p"] < hi]
            if sel:
                print(
                    f"   network's probability of its first choice in [{lo}, {min(hi, 1)}{']' if hi > 1 else ')'}: {len(sel)} decisions"
                    f" | same pick {_same(sel):.1%} | the network's first choice {_first(sel):.1%}"
                )
        # A candidate's score (the mean of its lines, in log2 of strength over par) in the two searches.
        diff, spread, xs, ys, gain = [], [], [], [], []
        for r in rows:
            q0, q1 = r["q"]
            common = [a for a in q0 if a in q1]
            diff += [q0[a] - q1[a] for a in common]
            spread += [float(np.std(list(q.values()))) for q in (q0, q1) if len(q) >= 2]
            if len(common) >= 3:
                m0, m1 = np.mean([q0[a] for a in common]), np.mean([q1[a] for a in common])
                xs += [q0[a] - m0 for a in common]
                ys += [q1[a] - m1 for a in common]
            for mine, other, pick in ((q0, q1, r["picks"][0]), (q1, q0, r["picks"][1])):
                if str(pick) in other and str(r["net"]) in other:
                    gain.append(other[str(pick)] - other[str(r["net"])])
        noise = float(np.std(diff)) / math.sqrt(2)
        print(
            f"   noise in one candidate's score: {noise:.3f} log2 ({2**noise - 1:.0%})"
            f" | spread of the candidates' scores inside one search: sd {np.mean(spread):.3f}"
        )
        print(f"   a candidate's score against its decision's mean, one search against the other: correlation {np.corrcoef(xs, ys)[0, 1]:.2f} over {len(xs)} candidates")
        g, se = float(np.mean(gain)), 2 * float(np.std(gain)) / math.sqrt(len(gain))
        print(f"   one search's pick over the network's first choice, judged by the other search: {g:+.3f} ± {se:.3f} log2 ({2**g - 1:+.1%}) over {len(gain)}")
        if truth:
            (c1, n), (c2, _) = (_follows(truth, rows, lambda r, k=k: r["q"][:k]) for k in (1, 2))
            print(f"   against the reference: one search follows it {c1:.2f}, two searches {c2:.2f} (correlation over {n} candidates)")


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--summary":
        args = sys.argv[2:]
        ref = args.pop(args.index("--reference") + 1).split(",") if "--reference" in args else []
        summary([a for a in args if a != "--reference"], ref)
    else:
        run(sys.argv[1:])
