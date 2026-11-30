"""How much of the search's policy is noise? The same decision searched several times.

Eight seats of the net (NET) play five-type lobbies. At the start of turn `--turn` (default 10) two
living seats' Taverns are copied as the seat knows them (as `solver.py` takes them), and at each of
the copy's next `--decisions` decisions the judge's search is run `--reps` times as `distill generate`
runs it (8 candidates, 32 lines, the judge as the turn ends, Gumbel noise at the root), each on its
own seeds. Every search's improved policy is kept, with the network's own policy. The first search's
pick is played between the decisions, as a searching seat plays it.

A student of the search's policy can learn the part that is the same from search to search. The
summary splits the mean KL from one search's policy to the network's policy into the KL from the
searches to their own mean (noise; times R / (R - 1) for the R searches the mean was taken over) and
the rest, which a student could close. It also prints one search against the mean of the others and
against another search, how often two searches pick the same action, how often a search picks the
network's first choice, and how often the mean of the searches has it on top.

    NET=ckpt python target_noise.py SEED0 N OUT.json [--turn 10] [--decisions 10] [--reps 4]
    python target_noise.py --summary A.json [B.json ...]
"""

import json
import math
import os
import sys

import numpy as np


def run(argv):
    from project import take_upgrade
    from seaglass_rl import checkpoint, features, play, search
    from seaglass_rl.actions import END_TURN_INDEX, action_from_index
    from seaglass_rl.ladder import checkpoint_options
    from seaglass_rl.play import GameSpec, LobbyConfig
    from seaglass_rl.search import SearchSpec
    from solver import _Root

    net = os.environ["NET"]
    seed0, n, out = int(argv[0]), int(argv[1]), argv[2]

    def opt(name, default):
        return argv[argv.index(name) + 1] if name in argv else default

    turn, decisions, reps = int(opt("--turn", 10)), int(opt("--decisions", 10)), int(opt("--reps", 4))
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
    spec = SearchSpec(top_m=8, sims=32, temperature=0.0, horizon="end", value="judge", gumbel_noise=True)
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
                res = []
                for rep in range(reps):
                    rng = np.random.default_rng(seed * 31 + player * 7 + step * 3 + rep * 101)
                    line_seed = search.decision_seed(seed * 2 + rep, step * 2 + rep + 1)
                    coro = search.search_coroutine(
                        "", _Root(t, ctx), 0, opts, spec, rng, line_seed, root=(enc, mask), curve=opts.forced_curve
                    )
                    (r,) = search.run_searches({"": model}, [coro])
                    res.append(r)
                legal = np.nonzero(mask)[0]
                rows.append(
                    {
                        "seed": seed,
                        "player": player,
                        "step": step,
                        "turn": turn,
                        "legal": [int(a) for a in legal],
                        "net": [float(p[a]) for a in legal],
                        "targets": [[float(r.policy_target[a]) for a in legal] for r in res],
                        "picks": [int(r.action) for r in res],
                    }
                )
                act = int(res[0].action)
                if act == END_TURN_INDEX:
                    break
                try:
                    if t.step(action_from_index(act)):
                        break
                except ValueError:
                    break
        print(f"lobby {g + 1}/{n}: {len(rows)} decisions", flush=True)
    with open(out, "w") as f:
        json.dump({"net": os.path.basename(net), "turn": turn, "reps": reps, "rows": rows}, f)


def _kl(a, b) -> float:
    a = np.asarray(a, float)
    b = np.clip(np.asarray(b, float), 1e-12, None)
    m = a > 0
    return float((a[m] * (np.log(a[m]) - np.log(b[m]))).sum())


def _entropy(a) -> float:
    a = np.asarray(a, float)
    m = a > 0
    return float(-(a[m] * np.log(a[m])).sum())


def _summarize(rows, label) -> None:
    total, noise, loo, pair, same, first, top, ent = [], [], [], [], [], [], [], []
    for r in rows:
        T, p = np.array(r["targets"]), np.array(r["net"])
        R = len(T)
        if len(p) < 2 or R < 2:
            continue
        mean = T.mean(0)
        total.append(np.mean([_kl(t, p) for t in T]))
        noise.append(np.mean([_kl(t, mean) for t in T]) * R / (R - 1))
        loo.append(np.mean([_kl(T[i], (T.sum(0) - T[i]) / (R - 1)) for i in range(R)]))
        pair.append(np.mean([_kl(T[i], T[j]) for i in range(R) for j in range(R) if i != j]))
        picks, legal = r["picks"], r["legal"]
        same.append(np.mean([picks[i] == picks[j] for i in range(R) for j in range(i + 1, R)]))
        first.append(np.mean([legal[int(p.argmax())] == k for k in picks]))
        top.append(int(mean.argmax()) == int(p.argmax()))
        ent.append(np.mean([_entropy(t) for t in T]))
    if not total:
        return
    err = lambda x: 2 * np.std(x) / math.sqrt(len(x))  # noqa: E731
    t, z = float(np.mean(total)), float(np.mean(noise))
    print(
        f"{label}: {len(total)} decisions | KL from one search's policy to the network's {t:.3f} ± {err(total):.3f} "
        f"(the search's entropy {np.mean(ent):.3f}) | noise between searches {z:.3f} ± {err(noise):.3f} ({z / t:.0%}) | "
        f"left to learn {t - z:.3f} ({1 - z / t:.0%}) | one search against the mean of the others {np.mean(loo):.3f}, "
        f"against another search {np.mean(pair):.3f} | two searches pick the same {np.mean(same):.0%} | a search picks "
        f"the network's first choice {np.mean(first):.0%} | the searches' mean has it on top {np.mean(top):.0%}"
    )


def summary(paths) -> None:
    every = []
    for path in paths:
        with open(path) as f:
            d = json.load(f)
        every += d["rows"]
        _summarize(d["rows"], f"turn {d['turn']}")
    _summarize(every, "all")
    _summarize([r for r in every if len(r["legal"]) <= 30], "30 legal actions or fewer")
    _summarize([r for r in every if len(r["legal"]) > 30], "more than 30")
    from seaglass_rl.actions import action_from_index

    def first_kind(r) -> str:
        return action_from_index(r["legal"][int(np.argmax(r["net"]))]).kind

    _summarize([r for r in every if first_kind(r) == "play"], "the network's first choice plays a card")
    _summarize([r for r in every if first_kind(r) != "play"], "the network's first choice is another action")
    for kind in ("buy", "refresh", "sell", "end_turn"):
        _summarize([r for r in every if first_kind(r) == kind], f"  of them {kind}")


if __name__ == "__main__":
    if sys.argv[1] == "--summary":
        summary(sys.argv[2:])
    else:
        run(sys.argv[1:])
