"""What a card on the board as the turn ends adds to the board's strength now and some turns on,
between the lines of one decision (the look-ahead search's traced lines, `judge lines`).

    python engines.py DIR,DIR,... [--turns LO-HI] [--min-decisions N] [--top N] [--cards NAME,NAME]
                      [--with NAME] [--pairs N] [--out FILE.json]

Each line is one way of playing the same turn from the same Tavern, so two lines of a decision
differ only in what the turn did. Both strengths (log2) are regressed on the count of each card on
the board as the turn ends, the Tavern Tier and the Gold left, with the decision's own mean taken
out; the errors are clustered by lobby. A card is kept when its count differs between the lines of
`--min-decisions` decisions or more. `--with NAME` reads each card twice: on a board that holds
NAME as the turn ends, and on one that does not. `--pairs N` adds a term for every pair of cards
that are on the board together in some lines and not in others of N decisions or more: what the
two add together beyond what each adds alone.

The futures are played by the network the lines were traced with, so a card it cannot use shows
nothing here whatever it is worth in other hands.
"""
import json
import sys
from pathlib import Path

import numpy as np
import seaglass
from seaglass_rl import features

BOARD = features.MAX_BOARD
EXTRA = ("Tavern Tier as the turn ends", "Gold left as the turn ends")


def load(dirs: list[str]) -> dict:
    cols: dict = {k: [] for k in ("turn", "now", "ahead", "ok", "decision", "game", "board", "tier", "gold")}
    horizons = set()
    for i, d in enumerate(dirs):
        meta = json.load(open(Path(d) / "meta.json"))
        horizons.add(meta["horizons"][0])
        for name in meta["shards"]:
            z = np.load(Path(d) / name)
            cols["turn"].append(z["turn"].astype(np.int32))
            cols["now"].append(z["now"].astype(np.float64))
            cols["ahead"].append(z["ahead"][:, 0].astype(np.float64))
            cols["ok"].append(z["ahead_ok"][:, 0])
            cols["decision"].append(z["decision"].astype(np.int64) + i * 10**10)
            cols["game"].append(z["game"].astype(np.int64) + i * 10**6)
            cols["board"].append(z["slot_card_ids"][:, :BOARD].astype(np.int16))
            player = z["player_vec"]
            cols["tier"].append(np.rint(player[:, 3] * 6.0).astype(np.float64))
            cols["gold"].append((player[:, 4] * 10.0).astype(np.float64))
    if len(horizons) != 1:
        raise SystemExit(f"the lines look {sorted(horizons)} turns ahead: give lines of one horizon")
    out = {k: np.concatenate(v) for k, v in cols.items()}
    out["horizon"] = horizons.pop()
    return out


def take(d: dict, keep: np.ndarray) -> dict:
    return {k: (v[keep] if isinstance(v, np.ndarray) else v) for k, v in d.items()}


def run_starts(keys: np.ndarray) -> np.ndarray:
    """Where each run of equal values starts in the sorted `keys`."""
    return np.flatnonzero(np.r_[True, keys[1:] != keys[:-1]])


def demeaned(x: np.ndarray, starts: np.ndarray) -> np.ndarray:
    """`x` less its mean inside each run of rows (the runs start at `starts`)."""
    sizes = np.diff(np.r_[starts, len(x)])
    means = np.add.reduceat(x, starts, axis=0) / (sizes if x.ndim == 1 else sizes[:, None])
    return x - np.repeat(means, sizes, axis=0)


def varies_in(col: np.ndarray, starts: np.ndarray) -> int:
    """In how many decisions `col` differs between the lines (the rows are sorted by decision)."""
    return int((np.maximum.reduceat(col, starts) > np.minimum.reduceat(col, starts)).sum())


def regress(counts: np.ndarray, pairs: list, extra: np.ndarray, ys: list[np.ndarray], group: np.ndarray, game: np.ndarray, chunk: int = 12):
    """Least squares of each of `ys` on the cards' counts, the pairs (both on the board) and the
    extras, inside decisions, with the errors clustered by lobby. The rows are sorted by lobby and
    decision, and the sums are taken a few lobbies at a time so that the wide matrix is never held
    whole."""
    n_games = int(game.max()) + 1
    cuts = np.searchsorted(game, np.arange(0, n_games + chunk, chunk))
    first = np.array([i for i, _, _ in pairs], dtype=np.int64)
    second = np.array([j for _, j, _ in pairs], dtype=np.int64)
    f = counts.shape[1] + len(pairs) + extra.shape[1]

    def blocks():
        for a, b in zip(cuts[:-1], cuts[1:]):
            if b > a:
                block = counts[a:b]
                both = ((block[:, first] > 0) & (block[:, second] > 0)).astype(np.float64)
                starts = run_starts(group[a:b])
                x = demeaned(np.concatenate([block.astype(np.float64), both, extra[a:b]], axis=1), starts)
                yield a, b, x, [demeaned(y[a:b], starts) for y in ys]

    xtx = np.zeros((f, f))
    xty = [np.zeros(f) for _ in ys]
    for _, _, x, yd in blocks():
        xtx += x.T @ x
        for k, y in enumerate(yd):
            xty[k] += x.T @ y
    inv = np.linalg.pinv(xtx)
    betas = [inv @ v for v in xty]
    meat = [np.zeros((f, f)) for _ in ys]
    for a, b, x, yd in blocks():
        lobbies = run_starts(game[a:b])
        for k, y in enumerate(yd):
            scores = np.add.reduceat(x * (y - x @ betas[k])[:, None], lobbies, axis=0)
            meat[k] += scores.T @ scores
    errors = [np.sqrt(np.maximum(0.0, np.diag(inv @ m @ inv))) for m in meat]
    return betas, errors


def main() -> None:
    args = sys.argv[1:]
    opt = lambda name, default: args[args.index(name) + 1] if name in args else default
    lo, hi = (int(v) for v in opt("--turns", "1-99").split("-"))
    min_decisions = int(opt("--min-decisions", "150"))
    top = int(opt("--top", "20"))
    asked = [v for v in opt("--cards", "").split(",") if v]
    beside = opt("--with", None)
    d = load(args[0].split(","))
    d = take(d, d["ok"] & (d["turn"] >= lo) & (d["turn"] <= hi))
    _, group, sizes = np.unique(d["decision"], return_inverse=True, return_counts=True)
    d = take(d, sizes[group] >= 2)
    order = np.lexsort((d["decision"], d["game"]))
    d = take(d, order)
    _, group = np.unique(d["decision"], return_inverse=True)
    _, game = np.unique(d["game"], return_inverse=True)
    n, n_decisions, n_games = len(group), int(group.max()) + 1, int(game.max()) + 1
    starts = run_starts(group)

    catalog = {features.CARD_ID_TO_IDX[c.card_id]: c for c in seaglass.catalog("full") if c.card_id in features.CARD_ID_TO_IDX}
    by_name = {c.name: idx for idx, c in catalog.items()}
    split = None
    if beside:
        if beside not in by_name:
            raise SystemExit(f"no card is named {beside!r}")
        split = (d["board"] == by_name[beside]).any(axis=1)
    columns, cards, varies = [], [], []
    for idx in np.unique(d["board"]):
        if idx == 0 or idx not in catalog:
            continue
        x = (d["board"] == idx).sum(axis=1).astype(np.int8)
        parts = [(catalog[idx].name, x)]
        if split is not None and idx != by_name[beside]:
            parts = [(f"{catalog[idx].name} | with {beside}", x * split), (f"{catalog[idx].name} | without", x * ~split)]
        for label, col in parts:
            v = varies_in(col, starts)
            if v >= min_decisions:
                columns.append(col)
                cards.append((label, catalog[idx]))
                varies.append(v)
    pair_min = int(opt("--pairs", "0"))
    pairs: list[tuple[int, int, int]] = []
    singles = len(cards)
    if pair_min:
        held = np.stack(columns, axis=1) > 0
        together = np.zeros((singles, singles))
        for a in range(0, n, 200_000):
            block = held[a : a + 200_000].astype(np.float32)
            together += block.T @ block
        for i in range(singles):
            for j in range(i + 1, singles):
                if cards[i][1].card_id != cards[j][1].card_id and together[i, j] >= pair_min:
                    v = varies_in(held[:, i] & held[:, j], starts)
                    if v >= pair_min:
                        pairs.append((i, j, v))
        del held
    counts = np.stack(columns, axis=1)
    extra = np.stack([d["tier"], d["gold"]], axis=1)
    (b_now, b_ahead, b_gain), (e_now, e_ahead, e_gain) = regress(counts, pairs, extra, [d["now"], d["ahead"], d["ahead"] - d["now"]], group, game)
    now_in, ahead_in = demeaned(d["now"], starts), demeaned(d["ahead"], starts)
    carry = float((now_in * ahead_in).sum() / (now_in * now_in).sum())

    def row(j: int, name: str, card=None, decisions=None) -> dict:
        r = {"name": name, "now": b_now[j], "now_err": 2 * e_now[j], "ahead": b_ahead[j], "ahead_err": 2 * e_ahead[j], "gain": b_gain[j], "gain_err": 2 * e_gain[j]}
        if card is not None:
            r.update(tier=card.tavern_tier, type=str(card.tribe), decisions=decisions)
        return r

    rows = [row(j, label, card, varies[j]) for j, (label, card) in enumerate(cards)]
    pair_rows = []
    for k, (i, j, v) in enumerate(pairs):
        r = row(singles + k, f"{cards[i][0]} + {cards[j][0]}")
        r.update(decisions=v, first=rows[i]["ahead"], second=rows[j]["ahead"])
        pair_rows.append(r)
    others = [row(singles + len(pairs) + i, name) for i, name in enumerate(EXTRA)]
    pct = lambda v: f"{100 * (2 ** v - 1):+.1f}%"
    err = lambda v: f"±{100 * (2 ** v - 1):.1f}"
    horizon = d["horizon"]
    print(f"{n} lines of {n_decisions} decisions in {n_games} lobbies, turns {d['turn'].min()} to {d['turn'].max()}, strength {horizon} turns on")
    print(f"{len(cards)} cards differ between the lines of {min_decisions} decisions or more")
    print(f"between the lines of a decision, a lead in strength now carries over {carry:.2f} of itself")
    head = f"{'card':<44} {'Tier':>4} {'type':<16} {'decisions':>9} {'now':>8} {'':>6} {f'{horizon} turns on':>10} {'':>6} {'on less now':>11} {'':>6}"

    def show(title: str, rs: list[dict]) -> None:
        print(f"\n{title}\n{head}")
        for r in rs:
            print(
                f"{r['name']:<44} {r['tier']:>4} {r['type']:<16} {r['decisions']:>9} {pct(r['now']):>8} {err(r['now_err']):>6}"
                f" {pct(r['ahead']):>10} {err(r['ahead_err']):>6} {pct(r['gain']):>11} {err(r['gain_err']):>6}"
            )

    if pairs:
        print(f"{len(pairs)} pairs are together in some lines and not in others of {pair_min} decisions or more")

        def show_pairs(title: str, rs: list[dict]) -> None:
            print(f"\n{title}\n{'pair':<58} {'decisions':>9} {'each alone':>16} {'together, beyond the two':>26} {'':>6} {'now':>8} {'':>6}")
            for r in rs:
                alone = f"{pct(r['first'])}, {pct(r['second'])}"
                print(f"{r['name']:<58} {r['decisions']:>9} {alone:>16} {pct(r['ahead']):>26} {err(r['ahead_err']):>6} {pct(r['now']):>8} {err(r['now_err']):>6}")

        show_pairs(f"Pairs worth most together {horizon} turns on, beyond what each adds alone", sorted(pair_rows, key=lambda r: -r["ahead"])[:top])
        show_pairs(f"Pairs worth least together {horizon} turns on", sorted(pair_rows, key=lambda r: r["ahead"])[: max(5, top // 3)])
    elif asked or beside:
        chosen = [r for r in rows if any(a.lower() in r["name"].lower() for a in asked)] if asked else rows
        show("The cards asked for" if asked else f"Each card with and without {beside}", sorted(chosen, key=lambda r: r["name"]) if beside else sorted(chosen, key=lambda r: -r["ahead"]))
    else:
        show(f"Adds most {horizon} turns on", sorted(rows, key=lambda r: -r["ahead"])[:top])
        show(f"Grows most past its strength now ({horizon} turns on less now)", sorted(rows, key=lambda r: -r["gain"])[:top])
        show(f"Fades most ({horizon} turns on less now)", sorted(rows, key=lambda r: r["gain"])[:top])
    print()
    for r in others:
        print(f"{r['name']:<30} now {pct(r['now'])} {err(r['now_err'])} | {horizon} turns on {pct(r['ahead'])} {err(r['ahead_err'])} | on less now {pct(r['gain'])} {err(r['gain_err'])}")
    out = opt("--out", None)
    if out:
        meta = {"lines": n, "decisions": n_decisions, "lobbies": n_games, "turns": [lo, hi], "horizon": horizon, "min_decisions": min_decisions, "carry": carry}
        json.dump({**meta, "cards": rows, "pairs": pair_rows, "others": others}, open(out, "w"), indent=1)


if __name__ == "__main__":
    main()
