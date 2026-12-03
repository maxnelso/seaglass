"""How much stronger a board gets when exact projection picks the moves.

Eight seats of the net (NET) play five-type lobbies. At the start of turn `--turn` (default 10) each
living seat's Tavern is copied as the seat knows it (`LobbyGame.belief_tavern`), and the copy is
played to the end of turn `--turn + --ahead` (default 3 turns on) by each of the `--arms`, on the same
seeds:

    plain      the stand-in player of `project.py` alone: whatever adds the most stats now
    solver     at each step every move open to the stand-in, a refresh and stopping are each tried
               on a copy; the stand-in plays the copy on to the end of the last turn, and the move
               whose board is strongest there, on average over `--samples` seeds, is made
    net        the net plays the copy itself (its policy, sampled as in a game)
    critic     the net with the search of `search.py` as Stage 4 left it: lines to the end of the
               turn, scored by the critic
    now        the same search scored by the measured strength of the board as the turn ends
               (`--now-scale` is its `c_scale`: how far a score moves the pick from the policy's order)
    strength   the same search with lines that play on to the end of the last turn (at most
               `--horizon` turns on), scored by the measured strength of the board there
    judge      the search of `now` with each line scored by the strength the checkpoint's judge
               expects some turns on (`seaglass_rl.judge`; NET is then a checkpoint with a judge,
               `--judge-weight` weights its network and `--judge-scale` is the search's `c_scale`)
    now1       `now` in the first turn only: the net plays the turns after it with no search
    judge1     `judge` in the first turn only, likewise. Against `now1` two turns on, this is the
               judge's own question: which first turn leaves the stronger board when the net plays on
    plan8      no search at the decisions: the turn is played 8 times over from the same state
               (once by the net's first choices, the rest sampled), and the actions of the turn whose
               end the judge scores highest are made. The plans have another luck than the turn
               itself, so the seat plans again whenever what it sees is no longer what the plan saw
               (after a refresh, a Discover or any other draw). `plan32` plays it 32 times over
    seen8      the same with the turn's own luck in the plans (`seen32` likewise): the seat has in
               effect seen its refreshes before choosing, which no seat in a game can. An upper bound

Combats on the way are `project.py`'s sparring combats, and a board's strength is its measure (the
total stats of the sparring board it beats half the time, `seaglass_rl.strength`). The net's own
board in the game itself is measured next to them as each of those turns ends, for the seats still
alive (`game`).

`solver` and `strength` look only at the last turn's board, so the table shows what that costs on
the turns before it. With `--horizon H` they look H turns ahead of each move instead (and to the last
turn once that is nearer), which is how a seat in a lobby would have to use them.

In a copy the net plays without its end-of-turn step (no Freeze, no reordering), as the lines of the
search do, and it reads the lobby as it stood when the copy was made.

    python solver.py SEED0 N OUT.json [--arms plain,net,critic,strength] [--turn 10] [--ahead 3] [--horizon H]
                     [--samples 2] [--boards 2] [--top 8] [--sims 32] [--line-temperature 0] [--curve standard|off] [--cap 80]
                     [--judge-weight 1] [--judge-scale 1] [--now-scale 1]
    python solver.py --summary A.json [B.json ...]

`--boards` is the number of seats taken from each lobby (the first ones alive). `--top`, `--sims` and
`--line-temperature` are the search's candidates, lines per decision and the policy's temperature
inside lines. The games run in this process; several runs on different seeds can be summarized
together.
"""

import dataclasses
import json
import math
import os
import statistics as st
import sys

import numpy as np
from project import A, MAX_STEPS, _step, can_roll, plans, project, take_upgrade
from seaglass_rl import checkpoint, curriculum, features, play, search
from seaglass_rl.actions import ACTION_SPACE_SIZE, END_TURN_INDEX, action_from_index
from seaglass_rl.ladder import checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig
from seaglass_rl.search import SearchSpec
from seaglass_rl.strength import stats, strength

NET = os.environ.get("NET", "runs/capacity/small/latest.pt")
MAX_ROLLS = 6
ARMS = ("plain", "solver", "net", "likely", "critic", "now", "strength", "judge", "judgeplace", "judgeother", "now1", "judge1", "plan8", "plan32", "seen8", "seen32")
ACCEPT = {"judge": "all", "judgeplace": "place", "judgeother": "other"}  # `SearchSpec.accept` of the judge's arms


def solver_turn(t, curve, last_turn: int, samples: int, seed: int, horizon: int | None = None) -> list[str]:
    """The solver's turn on `t`, up to the end of the shopping. Returns the moves it made."""
    take_upgrade(t, curve)
    ahead = last_turn - t.observe().turn
    if horizon is not None:
        ahead = min(ahead, horizon)
    made, rolls = [], 0
    for step in range(MAX_STEPS):
        options, forced = plans(t)
        moves = [p[1] for p in options]
        if not forced:
            if rolls < MAX_ROLLS and can_roll(t):
                moves.append([A.refresh()])
            moves.append([])  # stop: end the turn as it stands
        if not moves:
            break
        best, best_value = moves[0], -1.0
        if len(moves) > 1:
            for move in moves:
                values = []
                for j in range(samples):
                    c = t.copy()
                    c.reseed(seed + 1009 * step + j)
                    if not _step(c, move):
                        break
                    line = project(c, ahead, curve, seed + 1009 * step + j, shop_first=bool(move))
                    values.append(line[-1][1] if len(line) == ahead + 1 else 0)
                if len(values) == samples and st.mean(values) > best_value:
                    best, best_value = move, st.mean(values)
        if not best or not _step(t, best):
            break
        rolls += best[0].kind == "refresh"
        made.append("+".join(a.kind for a in best))
    return made


class _Root:
    """A Tavern copy as the game of `search.search_coroutine`: its lines start from reseeded copies."""

    phase = "turn"

    def __init__(self, tavern, ctx) -> None:
        self.tavern, self.ctx = tavern, ctx

    def context(self, p: int):
        return self.ctx

    def belief_tavern(self, p: int, seed: int):
        c = self.tavern.copy()
        c.reseed(seed)
        return c


def net_turn(model, opts, ctx, t, curve, spec: SearchSpec | None, rng, seed: int) -> list[str]:
    """The net's turn on the copy `t`, up to the end of the shopping: its policy alone, or with the
    search `spec` at every decision. Returns the kinds of the actions it took."""
    take_upgrade(t, curve)
    rust = features.rust_encoder() if opts.rust_encoder else None
    reposition, freeze = search.shopping_flags(opts)
    made = []
    for step in range(opts.max_steps_per_turn):
        mask = features.fast_mask_tavern(rust, t, reposition, freeze, opts.prune_dominated)
        if not mask.any():
            break
        enc = features.fast_encode_tavern(rust, t, ctx, False)
        if spec is not None and int(mask.sum()) >= 2:
            coro = search.search_coroutine("", _Root(t, ctx), 0, opts, spec, rng, search.decision_seed(seed, step), root=(enc, mask), curve=curve)
            (res,) = search.run_searches({"": model}, [coro])
            a = res.action
        else:
            logits, _ = search._forward(model, [enc], [mask])
            a = int(search._sample(logits, 0.0 if opts.deterministic else 1.0, rng)[0])
        if a == END_TURN_INDEX:
            break
        action = action_from_index(a)
        made.append(action.kind)
        try:
            if t.step(action):
                break  # the engine ended the turn
        except ValueError:
            break
    return made


def _best_plan(model, opts, ctx, base, luck: int, plans_n: int, rng, steps_left: int, judge_weight: float) -> list[int]:
    """The actions of the best of `plans_n` whole turns from `base`'s state, each played on a copy
    with the luck `luck` (the first by the net's first choices, the others sampled as in a game). The
    judge scores the state each ends in with its measured strength."""
    rust = features.rust_encoder() if opts.rust_encoder else None
    reposition, freeze = search.shopping_flags(opts)
    copies = [base.copy() for _ in range(plans_n)]
    for c in copies:
        c.reseed(luck)
    acts: list[list[int]] = [[] for _ in copies]
    running = list(range(plans_n))
    while running:
        batch, encs, masks = [], [], []
        for i in running:
            mask = features.fast_mask_tavern(rust, copies[i], reposition, freeze, opts.prune_dominated)
            if len(acts[i]) >= steps_left or not mask.any():
                continue
            batch.append(i)
            encs.append(features.fast_encode_tavern(rust, copies[i], ctx, False))
            masks.append(mask)
        if not batch:
            break
        logits, _ = search._forward(model, encs, masks)
        greedy = search._sample(logits, 0.0, rng)
        sampled = search._sample(logits, 1.0, rng)
        running = []
        for row, i in enumerate(batch):
            a = int(greedy[row] if i == 0 else sampled[row])
            if a == END_TURN_INDEX:
                continue
            try:
                done = copies[i].step(action_from_index(a))
            except ValueError:
                continue
            acts[i].append(a)
            if not done:
                running.append(i)
    only_end = np.zeros(ACTION_SPACE_SIZE, dtype=np.bool_)
    only_end[END_TURN_INDEX] = True
    encs = [search._end_enc(rust, c, ctx) for c in copies]
    logs = []
    for c in copies:
        try:
            c.end_turn()
        except ValueError:
            pass
        logs.append(math.log2(max(1.0, 14.0 * strength(c, c.observe().tavern_tier, search._mix(luck, 107) & (2**63 - 1)))))
    share, rest = search._forward(search._model_for({"": model}, "" + search.JUDGE), encs, [only_end] * len(copies))
    scores = [float(w) * x + judge_weight * float(h) for x, w, h in zip(logs, share.numpy(), rest.numpy())]
    return acts[int(np.argmax(scores))]


def _seen(rust, t, ctx) -> bytes:
    """Everything the net reads of the Tavern `t`, to tell whether two Taverns still agree."""
    return b"".join(np.ascontiguousarray(part).tobytes() for part in features.fast_encode_tavern(rust, t, ctx, False))


def plan_turn(model, opts, ctx, t, curve, plans_n: int, rng, seed: int, judge_weight: float = 1.0, foresight: bool = True) -> list[str]:
    """The turn on the copy `t` with no search at its decisions: the turn is played `plans_n` times
    over and the actions of the turn the judge scores highest are made on `t`.

    With `foresight` the plans have `t`'s own luck, so the whole plan is carried out as planned: the
    seat has in effect seen its refreshes before choosing, which no seat in a game can. Without it
    the plans have another luck, and the seat plans again from where it stands whenever what it sees
    is no longer what the plan saw (after a refresh, a Discover or any other draw)."""
    take_upgrade(t, curve)
    rust = features.rust_encoder() if opts.rust_encoder else None
    made: list[str] = []
    if foresight:
        luck = seed & (2**63 - 1)
        t.reseed(luck)
        for a in _best_plan(model, opts, ctx, t, luck, plans_n, rng, opts.max_steps_per_turn, judge_weight):
            action = action_from_index(a)
            made.append(action.kind)
            try:
                if t.step(action):
                    break
            except ValueError:
                break
        return made
    for again in range(opts.max_steps_per_turn):
        luck = search._mix(seed, again, 211) & (2**63 - 1)
        acts = _best_plan(model, opts, ctx, t, luck, plans_n, rng, opts.max_steps_per_turn - len(made), judge_weight)
        shadow = t.copy()
        shadow.reseed(luck)
        agree = True
        for a in acts:
            action = action_from_index(a)
            try:
                over = t.step(action)
            except ValueError:
                agree = False
                break
            made.append(action.kind)
            if over:
                return made
            try:
                shadow.step(action)
            except ValueError:
                agree = False
                break
            if _seen(rust, t, ctx) != _seen(rust, shadow, ctx):
                agree = False
                break
        if agree or len(made) >= opts.max_steps_per_turn:
            break
    return made


def run(argv: list[str]) -> dict:
    seed0, n, out = int(argv[0]), int(argv[1]), argv[2]
    args = argv[3:]
    opt = lambda name, default: args[args.index(name) + 1] if name in args else default
    turn, ahead, samples, per_lobby = int(opt("--turn", 10)), int(opt("--ahead", 3)), int(opt("--samples", 2)), int(opt("--boards", 2))
    horizon = int(opt("--horizon", 0)) or None
    arms = tuple(str(opt("--arms", "plain,net,critic,strength")).split(","))
    if any(a not in ARMS for a in arms):
        raise SystemExit(f"--arms: a comma-separated list of {', '.join(ARMS)}")
    top, sims, line_t = int(opt("--top", 8)), int(opt("--sims", 32)), float(opt("--line-temperature", 0))
    judge_weight = float(opt("--judge-weight", 1))
    judge_scale = float(opt("--judge-scale", 1))
    now_scale = float(opt("--now-scale", 1))
    model, _ = checkpoint.load(NET)
    opts = checkpoint_options(NET)
    curve = opt("--curve", "checkpoint")
    if curve != "checkpoint":
        opts.forced_curve = curriculum.parse_curve(curve)
    opts.max_steps_per_turn = int(opt("--cap", opts.max_steps_per_turn))
    opts.school_buys = "own"  # the hook below stands in for `play.limit_buys` and limits nothing
    config = LobbyConfig()
    taken: list[tuple] = []
    seen: set[int] = set()
    own: dict[tuple[int, int], tuple[int, int]] = {}

    def capture(mask, seat, obs, _limit):
        game = seat.game
        if game.phase == "turn" and game.turn == turn and seat.player not in seen and len(taken) < per_lobby:
            seen.add(seat.player)
            taken.append((seat.player, game.belief_tavern(seat.player, len(taken)), game.context(seat.player)))

    def on_turn_end(g, p, game, obs):
        if p in seen and turn <= game.turn <= turn + ahead:
            c = game.belief_tavern(p, 0)  # the seat has ended its turn: the board that fights
            o = c.observe()
            own[(p, game.turn)] = (stats(o.board), 14 * strength(c, o.tavern_tier, 1))

    def searching(k: int, value: str) -> SearchSpec:
        """The search of the k-th projected turn: `strength` looks to the last turn, or `horizon` on."""
        if value in ACCEPT:
            return SearchSpec(top_m=top, sims=sims, temperature=line_t, value="judge", judge_weight=judge_weight, c_scale=judge_scale, accept=ACCEPT[value])
        on = min(ahead - k, horizon or ahead) if value == "strength" else 0
        scale = now_scale if value == "now" else 1.0
        return SearchSpec(top_m=top, sims=sims, temperature=line_t, horizon="next_end" if on else "end", ahead=max(1, on), value="critic" if value == "critic" else "strength", c_scale=scale)

    play.limit_buys = capture
    rows = []
    for g in range(n):
        seed = seed0 + g
        taken.clear()
        seen.clear()
        own.clear()
        play.play_games(config, [GameSpec(seed=seed, controllers=["agent"] * 8, tribes=config.tribes)], {"agent": model}, opts, record=(), on_turn_end=on_turn_end)
        for player, tavern, ctx in list(taken):
            s = seed * 1009 + player * 101
            last_turn = tavern.observe().turn + ahead
            lines, moves, last = {}, {}, {}
            for arm in arms:
                t = tavern.copy()
                t.reseed(s)
                made: list[list[str]] = []
                rng = np.random.default_rng(s)
                if arm == "plain":
                    shop = None
                elif arm == "solver":
                    shop = lambda t, k: made.append(solver_turn(t, opts.forced_curve, last_turn, samples, s + 7919 * k, horizon))
                else:
                    if arm.startswith(("plan", "seen")):
                        shop = lambda t, k, arm=arm: made.append(plan_turn(model, opts, ctx, t, opts.forced_curve, int(arm[4:]), rng, s + 7919 * k, judge_weight, foresight=arm.startswith("seen")))
                        lines[arm] = project(t, ahead, opts.forced_curve, s, shop=shop)
                        moves[arm] = made
                        last[arm] = [u.name for u in t.observe().board]
                        continue
                    if arm in ("net", "likely"):
                        spec_of = lambda k: None
                    elif arm.endswith("1"):  # the search in the first turn only
                        spec_of = lambda k, arm=arm: searching(k, arm[:-1]) if k == 0 else None
                    else:
                        spec_of = lambda k, arm=arm: searching(k, arm)
                    how = dataclasses.replace(opts, deterministic=True) if arm == "likely" else opts
                    shop = lambda t, k, how=how: made.append(net_turn(model, how, ctx, t, opts.forced_curve, spec_of(k), rng, s + 7919 * k))
                lines[arm] = project(t, ahead, opts.forced_curve, s, shop=shop)
                moves[arm] = made
                last[arm] = [u.name for u in t.observe().board]
            game = [own.get((player, turn + k)) for k in range(ahead + 1)]
            rows.append({"seed": seed, "player": player, "type": play.board_type(tavern.observe().board) or "none", "arms": lines, "game": game, "moves": moves, "last": last})
        print(f"lobby {g + 1}/{n}: {len(rows)} boards", flush=True)
    result = {"net": NET, "lobbies": n, "seed": seed0, "turn": turn, "ahead": ahead, "horizon": horizon, "samples": samples, "search": {"top_m": top, "sims": sims, "temperature": line_t}, "arms": list(arms), "curve": curriculum.label(opts.forced_curve), "boards": rows}
    with open(out, "w") as f:
        json.dump(result, f)
    return result


def summarize(results: list[dict]) -> None:
    ahead, turn = results[0]["ahead"], results[0]["turn"]
    boards = [b for r in results for b in r["boards"]]
    arms = [a for a in ARMS if all(a in b["arms"] for b in boards)]
    s = results[0]["search"]
    print(f"{results[0]['net']} | {len(boards)} boards from the start of turn {turn} | curve {results[0]['curve']} | search: {s['top_m']} candidates, {s['sims']} lines, line temperature {s['temperature']:g}" + (f" | horizon {results[0]['horizon']}" if results[0]["horizon"] else ""))
    print(f"{'as the turn ends':<18}" + "".join(f"{f'turn {turn + k}':>22}" for k in range(ahead + 1)))
    series = {a: [b["arms"][a] for b in boards] for a in arms} | {"game": [b["game"] for b in boards]}
    for name, lines in series.items():
        cells = []
        for k in range(ahead + 1):
            v = [x[k] for x in lines if len(x) > k and x[k] is not None]
            cells.append(f"{st.median(x[0] for x in v):>9,.0f} /{st.median(x[1] for x in v):>7,.0f} ({len(v)})" if v else "-")
        print(f"{name:<18}" + "".join(f"{c:>22}" for c in cells))
    print("median stats / median strength (boards)")
    base = "net" if "net" in arms else arms[0]
    print(f"\nstrength over the arm `{base}`, board by board (geometric mean, a board's ratio at most 4 and at least 1/4; two sigma; the boards ahead):")
    for name, lines in series.items():
        if name == base:
            continue
        cells = []
        for k in range(ahead + 1):
            r = [math.log(min(4.0, max(0.25, x[k][1] / y[k][1]))) for x, y in zip(lines, series[base]) if len(x) > k and len(y) > k and x[k] is not None and x[k][1] > 0 and y[k][1] > 0]
            if len(r) < 2:
                cells.append("-")
                continue
            m, e = st.mean(r), 2 * st.stdev(r) / math.sqrt(len(r))
            cells.append(f"{math.exp(m):.2f}x ±{100 * (math.exp(e) - 1):.0f}% {100 * sum(x > 0 for x in r) / len(r):.0f}% ({len(r)})")
        print(f"{name:<18}" + "".join(f"{c:>22}" for c in cells))
    for arm in arms:
        if arm in ("solver", "strength", "judge", "judge1"):
            bought: dict[str, int] = {}
            for b in boards:
                for name in b["last"][arm]:
                    bought[name] = bought.get(name, 0) + 1
            top = sorted(bought.items(), key=lambda kv: -kv[1])[:15]
            print(f"\nminions on the last boards of `{arm}`: " + ", ".join(f"{name} {count}" for name, count in top))


def main() -> None:
    if sys.argv[1] == "--summary":
        summarize([json.load(open(p)) for p in sys.argv[2:]])
    else:
        summarize([run(sys.argv[1:])])


if __name__ == "__main__":
    main()
