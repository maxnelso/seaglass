"""What a card is worth to a board, by exact projection.

Eight seats of the net (NET) play five-type lobbies. At the start of turn `--turn` (default 10) each
living seat's Tavern is copied as the seat knows it (`LobbyGame.belief_tavern`: a copy whose card
pool leaves out the cards the seat cannot see). Each copy is then played forward twice for every
Tier 5 and 6 minion of the lobby:

    offered   the card is put in the shop; the seat buys and plays it (selling its smallest minion
              if the board is full), spends the rest of the Gold, and plays `--ahead` more turns
    baseline  the same turns with no card put in the shop

Nothing in a projection is learned. A stand-in player plays the turns: it takes the curve's Tavern
upgrade, then keeps taking whichever buy-and-play, play, Hero Power or Activate leaves the board
with the most stats, refreshes while it can still afford a minion, and ends the turn when nothing
adds stats. It never sells the offered card. After each turn the board fights a sparring board (seven
minions of equal Attack and Health, at `strength.SPAR` of the board's strength), so Deathrattles and other
combat effects that last are in the next turn's board, and the next turn starts.

A board's strength is measured, not judged: the total stats of the sparring board it beats half the
time. A board of plain minions is as strong as its stats; Divine Shields, Deathrattles and the like
make a board stronger than its stats.

For each card this prints how much stronger the offered board is than the baseline board as each
turn ends (this turn, and 1, 2 and 3 turns on), as the geometric mean of the ratio over the boards
(a board's ratio counts as at most `CLIP` and at least one over it: a Venomous board beats any
sparring board). A card whose ratio grows with the turns is an engine. A second table gives the best cards for the boards of each
minion type.

    python project.py SEED0 N OUT.json [--turn 10] [--ahead 3] [--samples 2] [--tribes 5] [--type TYPE] [--with CARD] [--curve standard|off] [--cap 80]
    python project.py --summary A.json [B.json ...]

`--tribes K` plays lobbies of K minion types, and `--type TYPE` only lobbies that offer TYPE (the
seeds from SEED0 on that do), so `--tribes 1 --type undead` gives Undead boards. `--with CARD` gives
every board CARD first, bought and played in both arms: what the other cards are worth next to it.
Both arms of a board use the same seeds. The games run in this process; several runs on different seeds can be
summarized together.
"""

import json
import math
import os
import statistics as st
import sys

import seaglass
from seaglass_rl import checkpoint, curriculum, play
from seaglass_rl.ladder import checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig
from seaglass_rl.strength import fight_sparring, stats, strength

NET = os.environ.get("NET", "runs/capacity/small/latest.pt")
HIGH_TIERS = (5, 6)
USE = ("play", "play_on_shop")  # a hand card played
FREE = ("activate", "hero_power", "hero_power_2")  # other single steps the stand-in may take
MAX_STEPS = 40  # of the stand-in player in one turn
MAX_ROLLS = 6
CLIP = 4.0  # a board's ratio counts as at most this, and at least one over it, in a card's mean
A = seaglass.TavernAction


def _step(t, actions) -> bool:
    for a in actions:
        if not t.is_legal(a):
            return False
        try:
            t.step(a)
        except ValueError:
            return False
    return True


def _after(t, actions):
    """A copy of `t` after `actions`, or None if one of them is not legal there."""
    c = t.copy()
    return c if _step(c, actions) else None


def _uses(c) -> list:
    """The plays of a hand card worth trying on `c`: every target of a spell, every place of a
    Magnetic minion, and one place (the right end) for any other minion."""
    hand = c.observe().hand
    out, right = [], {}
    for a in c.legal_actions():
        if a.kind == "play" and not hand[a.args[0]].is_spell and not hand[a.args[0]].magnetic:
            if a.args[0] not in right or a.args[1] > right[a.args[0]].args[1]:
                right[a.args[0]] = a
        elif a.kind in USE:
            out.append(a)
    return out + list(right.values())


def _best_use(c):
    """The play of one hand card that leaves `c`'s board with the most stats: (stats, the action or
    None when no play adds any)."""
    best = (stats(c.observe().board), None)
    for a in _uses(c):
        d = _after(c, [a])
        if d is not None:
            s = stats(d.observe().board)
            if s > best[0]:
                best = (s, a)
    return best


def _smallest(board, protect: tuple[str, ...] = ()) -> int | None:
    own = [i for i, u in enumerate(board) if u.name not in protect]
    return min(own, key=lambda i: board[i].attack + board[i].health) if own else None


def plans(t, protect: tuple[str, ...] = ()) -> tuple[list[tuple[int, list]], bool]:
    """The moves open to the stand-in player on `t`, each as (the board's stats after it, its
    actions): a hand card played, a Hero Power or an Activate, a shop card bought and played, and on
    a full board the same after selling the smallest minion (never one named in `protect`). One
    move per hand card and per shop card: the placement that leaves the most stats. The flag is set
    when a Discover or an offer is pending: then the moves are its choices, and one has to be taken."""
    legal = t.legal_actions()
    obs = t.observe()
    out: list[tuple[int, list]] = []
    choices = [a for a in legal if a.kind.startswith("choose_")]
    if choices:
        for a in choices:
            c = _after(t, [a])
            if c is not None:
                s, use = _best_use(c)
                out.append((s, [a] + ([use] if use is not None else [])))
        return out, True

    def moves(c, first: list) -> None:
        used: dict[int, tuple[int, list]] = {}
        for a in _uses(c):
            d = _after(c, [a])
            if d is not None:
                s = stats(d.observe().board)
                if a.args[0] not in used or s > used[a.args[0]][0]:
                    used[a.args[0]] = (s, first + [a])
        for a in c.legal_actions():
            if a.kind in FREE and not first:
                d = _after(c, [a])
                if d is not None:
                    out.append((stats(d.observe().board), [a]))
            elif a.kind == "buy":
                d = _after(c, [a])
                if d is not None:
                    s, use = _best_use(d)
                    if use is not None:
                        out.append((s, first + [a, use]))
        out.extend(used.values())

    moves(t, [])
    if len(obs.board) >= 7:  # a full board: sell the smallest minion for the next one
        i = _smallest(obs.board, protect)
        c0 = _after(t, [A.sell(i)]) if i is not None else None
        if c0 is not None:
            moves(c0, [A.sell(i)])
    return out, False


def can_roll(t) -> bool:
    obs = t.observe()
    return obs.gold >= obs.refresh_cost + obs.minion_cost and t.is_legal(A.refresh())


def take_upgrade(t, curve) -> None:
    """The curve's Tavern upgrade, as the environment takes it for a forced seat."""
    obs = t.observe()
    if curve and obs.tavern_tier < curriculum.target_tier(curve, obs.turn):
        _step(t, [A.upgrade_tavern()])


def greedy_turn(t, curve, protect: tuple[str, ...] = ()) -> None:
    """The stand-in player's turn on `t`, up to the end of the shopping (it does not end the turn)."""
    take_upgrade(t, curve)
    rolls = 0
    for _ in range(MAX_STEPS):
        now = stats(t.observe().board)
        options, forced = plans(t, protect)
        best = max(options, key=lambda p: p[0], default=None)
        if forced:
            if best is None or not _step(t, best[1]):
                break
            continue
        if best is not None and best[0] > now and _step(t, best[1]):
            continue
        if rolls < MAX_ROLLS and can_roll(t) and _step(t, [A.refresh()]):
            rolls += 1
            continue
        break


def offer(t, unit, protect: tuple[str, ...] = ()) -> bool:
    """Put `unit` in `t`'s shop, buy it and play it (the smallest minion sold first if the board is
    full, never one named in `protect`). False if the seat cannot."""
    obs = t.observe()
    if obs.discover_pending:
        return False
    if len(obs.board) >= 7:
        i = _smallest(obs.board, protect)
        if i is None or not _step(t, [A.sell(i)]):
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


def project(t, ahead: int, curve, seed: int, protect: tuple[str, ...] = (), shop_first: bool = True, shop=None) -> list[tuple[int, int]]:
    """(stats, strength) of `t`'s board as this turn ends and as each of the next `ahead` turns
    ends. Shorter if the seat dies in a combat on the way. Without `shop_first` this turn ends as it
    stands. `shop(t, k)` plays the shopping of the k-th of these turns in place of the stand-in
    player (it does not end the turn)."""
    out = []
    for k in range(ahead + 1):
        if shop is not None:
            shop(t, k)
        elif k or shop_first:
            greedy_turn(t, curve, protect)
        _step(t, [A.end_turn()])
        obs = t.observe()
        x = strength(t, obs.tavern_tier, seed + 97 * k)
        out.append((stats(obs.board), 14 * x))
        if k == ahead:
            break
        if not fight_sparring(t, x, obs.tavern_tier, seed + 97 * k + 1):
            break
        t.start_turn()
    return out


def candidates(tribes: list[str]) -> list:
    """The lobby's Tier 5 and 6 minions (`game::in_lobby`: one of the lobby's types, none, or every)."""
    lobby = set(tribes)
    return [c for c in seaglass.catalog("full") if c.tavern_tier in HIGH_TIERS and (c.tribe in ("none", "all") or lobby.intersection(c.tribe.split("_")))]


def run(argv: list[str]) -> dict:
    seed0, n, out = int(argv[0]), int(argv[1]), argv[2]
    args = argv[3:]
    opt = lambda name, default: args[args.index(name) + 1] if name in args else default
    turn, ahead, samples = int(opt("--turn", 10)), int(opt("--ahead", 3)), int(opt("--samples", 2))
    tribes, kind, given = int(opt("--tribes", 5)), opt("--type", None), opt("--with", None)
    first = next(c for c in seaglass.catalog("full") if c.name == given) if given else None
    model, _ = checkpoint.load(NET)
    opts = checkpoint_options(NET)
    curve = opt("--curve", "checkpoint")
    if curve != "checkpoint":
        opts.forced_curve = curriculum.parse_curve(curve)
    opts.max_steps_per_turn = int(opt("--cap", opts.max_steps_per_turn))
    opts.school_buys = "own"  # the hook below stands in for `play.limit_buys` and limits nothing
    config = LobbyConfig(tribes=tribes)
    seeds, seed = [], seed0
    while len(seeds) < n:  # the lobby's types follow from its seed
        if kind is None or kind in config.make(seed).tribes:
            seeds.append(seed)
        seed += 1
    taken: list[tuple] = []
    seen: set[tuple[int, int]] = set()

    def capture(mask, seat, obs, _limit):
        game = seat.game
        if game.phase == "turn" and game.turn == turn and (id(game), seat.player) not in seen:
            seen.add((id(game), seat.player))
            taken.append((seat.player, game.belief_tavern(seat.player, len(taken)), list(game.tribes)))

    play.limit_buys = capture
    rows = []
    for g, seed in enumerate(seeds):
        taken.clear()
        seen.clear()
        play.play_games(config, [GameSpec(seed=seed, controllers=["agent"] * 8, tribes=tribes)], {"agent": model}, opts, record=())
        for player, tavern, lobby in list(taken):
            board = tavern.observe().board
            base_seed = seed * 1009 + player * 101
            held = (first.name,) if first else ()
            if first is not None:  # every arm starts with the `--with` card bought and played
                if not offer(tavern, first.instantiate()):
                    continue
            arms: dict[str, list] = {"": []}
            for j in range(samples):
                t = tavern.copy()
                t.reseed(base_seed + j)
                arms[""].append(project(t, ahead, opts.forced_curve, base_seed + j, held))
            for card in candidates(lobby):
                if card.name in held:
                    continue
                unit = card.instantiate()
                arms[card.name] = []
                for j in range(samples):
                    t = tavern.copy()
                    t.reseed(base_seed + j)
                    if offer(t, unit, held):
                        arms[card.name].append(project(t, ahead, opts.forced_curve, base_seed + j, held + (card.name,)))
            rows.append({"seed": seed, "player": player, "lobby": lobby, "type": play.board_type(board) or "none", "stats": stats(board), "arms": arms})
        print(f"lobby {g + 1}/{n}: {len(rows)} boards", flush=True)
    result = {"net": NET, "lobbies": n, "seed": seed0, "tribes": tribes, "type": kind, "with": given, "turn": turn, "ahead": ahead, "samples": samples, "curve": curriculum.label(opts.forced_curve), "boards": rows}
    with open(out, "w") as f:
        json.dump(result, f)
    return result


def summarize(results: list[dict]) -> None:
    ahead = results[0]["ahead"]
    cards = {c.name: c for c in seaglass.catalog("full")}
    boards = [b for r in results for b in r["boards"]]

    def ratios(board: dict, name: str, what: int) -> list[float] | None:
        """The offered board over the baseline board at each turn, by strength (`what` 1) or stats (0)."""
        base, mine = board["arms"][""], board["arms"].get(name) or []
        out = []
        for k in range(ahead + 1):
            b = [p[k][what] for p in base if len(p) > k]
            m = [p[k][what] for p in mine if len(p) > k]
            if not b or not m or st.mean(b) <= 0 or st.mean(m) <= 0:
                return None
            out.append(st.mean(m) / st.mean(b))
        return out

    def table(sub: list[dict], top: int | None) -> None:
        lines = []
        for name in sorted({a for b in sub for a in b["arms"] if a}):
            rs = [r for b in sub if (r := ratios(b, name, 1)) is not None]
            ss = [r for b in sub if (r := ratios(b, name, 0)) is not None]
            if len(rs) < 10:
                continue
            geo = lambda k, v: math.exp(st.mean(math.log(min(CLIP, max(1 / CLIP, r[k]))) for r in v))
            lines.append((geo(ahead, rs), name, len(rs), [geo(k, rs) for k in range(ahead + 1)], geo(ahead, ss)))
        lines.sort(reverse=True)
        for _, name, count, by_turn, by_stats in lines[:top]:
            c = cards[name]
            turns = "  ".join(f"{100 * (x - 1):>+6.0f}%" for x in by_turn)
            print(f"  {name:<28} T{c.tavern_tier} {c.tribe:<14} {count:>5}   {turns}   {100 * (by_stats - 1):>+6.0f}%")

    base = [p for b in boards for p in b["arms"][""] if len(p) > ahead]
    held = f" | every board holds {results[0]['with']}" if results[0].get("with") else ""
    print(f"{results[0]['net']} | {len(boards)} boards at the start of turn {results[0]['turn']} | curve {results[0]['curve']} | {results[0]['samples']} samples a board{held}")
    print("the baseline board, median stats and strength as each turn ends: " + "  ".join(f"+{k}: {st.median(p[k][0] for p in base):,.0f} / {st.median(p[k][1] for p in base):,.0f}" for k in range(ahead + 1)))
    head = f"  {'card':<28} {'':<17} boards   " + "  ".join(f"{'now' if k == 0 else f'+{k}':>7}" for k in range(ahead + 1)) + f"   stats +{ahead}"
    print("\nstrength of the offered board over the baseline board, every board:")
    print(head)
    table(boards, None)
    for kind in sorted({b["type"] for b in boards}):
        sub = [b for b in boards if b["type"] == kind]
        if len(sub) >= 20:
            print(f"\n{kind} boards ({len(sub)}), the eight best cards:")
            print(head)
            table(sub, 8)


def main() -> None:
    if sys.argv[1] == "--summary":
        summarize([json.load(open(p)) for p in sys.argv[2:]])
    else:
        summarize([run(sys.argv[1:])])


if __name__ == "__main__":
    main()
