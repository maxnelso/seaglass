"""What the trainer's own advantage says of each purchase of a card, in the lobbies a run trains on.

Every seat of N lobbies plays NET, a snapshot of a run with `--explore-cards` that still holds its
card bonus (`explore.py`), so it buys the cards that are being tried. The lobbies are drawn as the
run draws them (its type mix and its board school, from the arguments saved in the snapshot), and
every seat is recorded as the learner's seats are. The advantage of each decision is then the
trainer's (`ppo.gae` with the run's `--gamma`, `--lam` and `--lam-per`), divided by the standard
deviation over all decisions. For each minion of Tavern Tier `--tier` (default 5) or higher the
script prints its purchases and their mean advantage: over all lobbies, by the lobby's kind (the
game or a board school lobby, and how many minion types it holds) and by the turns left when the
card was bought (board school lobbies only, where the last turn is known to the script and not to
the network). It also prints what became of the purchases: how many were never sold again and how
many were sold the turn they were bought, which says nothing of a card.

A card's learned bias moves with the advantage of buying it less the advantage of what the network
did at the other decisions it was on offer, which the last column gives for the same decisions.

    python tryvalue.py NET.pt SEED N OUT.json [--tier 5] [--workers 4]
    python tryvalue.py --report OUT.json [--cards "Drakkari Enchanter,Titus Rivendare"] [--min 30]
    python tryvalue.py --pairs OUT.json "Drakkari Enchanter" [--min 25]

`--pairs` splits one card's purchases by each other card that was on the board when it was bought.
"""

import argparse
import json
import random
import sys
from collections import defaultdict

import numpy as np
from seaglass_rl import checkpoint, packing
from seaglass_rl.actions import ACTIONS
from seaglass_rl.explore import BUY, card_names
from seaglass_rl.features import MAX_BOARD
from seaglass_rl.play import Player
from seaglass_rl.ppo import gae
from seaglass_rl.train_lobby import LEARNER, board_school, lobby_config, make_specs, play_options, type_mix
from seaglass_rl.transformer import BOARD_OFFSET, SHOP_OFFSET

TURN = 0  # `features.encode_observation`: the turn over 20 is the first number of a decision's player vector
# The board position each Sell action sells.
SELL = {a: action.args[0] for a, action in enumerate(ACTIONS) if action.kind == "sell"}


def kind(spec) -> str:
    types = "all types" if spec.tribes is None else f"{spec.tribes} type" + ("s" if spec.tribes > 1 else "")
    return ("school" if spec.final_turn is not None else "game") + ", " + types


def main(argv) -> None:
    net, seed0, n, out = argv[0], int(argv[1]), int(argv[2]), argv[3]
    opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
    tier = int(opt("--tier", 5))
    model, ckpt = checkpoint.load(net)
    args = argparse.Namespace(**ckpt["args"])
    config = lobby_config(args)
    specs = make_specs(
        config, n, config.units, [], [], 0.0, random.Random(seed0), seed0,
        force_share=args.force_share if args.force_curve is not None else 1.0,
        type_mix=type_mix(args), buys_share=args.school_buys_share, board_school=board_school(args),
    )  # fmt: skip
    names = card_names()
    # [card, lobby kind, turn, turns left or -1, advantage, bought, and of a purchase: the turns until
    # the seat next sold that card, -1 if it never did]
    rows = []
    boards = []  # the cards on the board at each row's decision
    every = []
    player = Player(int(opt("--workers", 4)))
    try:
        # A hundred lobbies at a time: every seat's decisions are held only while they are read.
        for at in range(0, n, 100):
            part = specs[at : at + 100]
            results = player.play(config, part, {LEARNER: net}, play_options(args), seed=seed0 + at)
            for spec, r in zip(part, results):
                read(spec, r, args, names, tier, rows, boards, every)
    finally:
        player.close()
    sd = float(np.concatenate(every).std())
    bonus = model.card_bonus.detach().cpu().numpy() if getattr(model, "has_card_bonus", False) else None
    bias = model.card_bias.detach().cpu().numpy() if bonus is not None else None
    res = {
        "net": net, "lobbies": n, "seed": seed0, "tier": tier, "decisions": int(sum(len(a) for a in every)), "advantage_sd": sd,
        "kinds": {k: sum(kind(s) == k for s in specs) for k in sorted({kind(s) for s in specs})},
        "bonus": {names[c][0]: float(bonus[c]) for c in names} if bonus is not None else {},
        "bias": {names[c][0]: float(bias[c]) for c in names} if bias is not None else {},
        "rows": [[c, k, t, left, round(a / sd, 4), b, sold] for c, k, t, left, a, b, sold in rows],
    }  # fmt: skip
    with open(out, "w") as f:
        json.dump(res, f)
    # Beside it, for `--pairs`: each row's board as card indices, and the cards' names by index.
    np.savez_compressed(out + ".boards.npz", boards=np.asarray(boards, dtype=np.int16), names=np.array([names.get(c, ("", 0))[0] for c in range(max(names) + 1)]))
    print(report(res))


def read(spec, r, args, names, tier, rows, boards, every) -> None:
    """Add one lobby's offers of the minions of Tier `tier` or higher to `rows`, and every decision's advantage to `every`."""
    k = kind(spec)
    for tr in r.trajectories:
        count = len(tr["actions"])
        if count == 0:
            continue
        adv, _ = gae(tr["rewards"], tr["values"], tr["turn_end"], bool(tr["done"]), args.gamma, args.lam, args.lam_per)
        every.append(adv)
        mask = packing.unpack_mask(tr["mask_bits"], np.arange(count)) if "mask_bits" in tr else np.asarray(tr["action_mask"])
        ids = np.asarray(tr["slot_card_ids"]).astype(np.int64)
        turn = np.rint(np.asarray(tr["player_vec"])[:, TURN] * 20).astype(int)
        actions = np.asarray(tr["actions"])
        made = []  # (decision, card index, row) of each purchase
        for s, a in enumerate(BUY):
            for i in np.flatnonzero(mask[:, a]):
                card = int(ids[i, SHOP_OFFSET + s])
                if card in names and names[card][1] >= tier:
                    left = spec.final_turn - int(turn[i]) if spec.final_turn is not None else -1
                    bought = bool(actions[i] == a)
                    if bought:
                        made.append((int(i), card, len(rows)))
                    rows.append([names[card][0], k, int(turn[i]), left, float(adv[i]), bought, -1 if bought else None])
                    boards.append(ids[i, BOARD_OFFSET : BOARD_OFFSET + MAX_BOARD])
        # When each purchase was sold again: a sale of the card ends the seat's oldest purchase of it.
        held: dict[int, list[int]] = defaultdict(list)
        buys = {i: (card, row) for i, card, row in made}
        for i in range(count):
            if i in buys:
                held[buys[i][0]].append(buys[i][1])
            elif int(actions[i]) in SELL:
                card = int(ids[i, BOARD_OFFSET + SELL[int(actions[i])]])
                if held[card]:
                    row = held[card].pop(0)
                    rows[row][6] = int(turn[i]) - rows[row][2]


def kept(rows) -> str:
    """Of the purchases in `rows`: how many were never sold, and how many were sold the turn they were bought."""
    sold = [r[6] for r in rows if r[5] and len(r) > 6]
    if not sold:
        return "no purchases"
    return f"never sold {sum(x < 0 for x in sold) / len(sold):.0%}, sold the same turn {sum(x == 0 for x in sold) / len(sold):.0%}"


def cell(rows) -> str:
    """Purchases, their mean advantage with its standard error, and the other offers' mean."""
    bought = [r[4] for r in rows if r[5]]
    rest = [r[4] for r in rows if not r[5]]
    if not bought:
        return f"0 of {len(rows)}"
    se = np.std(bought) / len(bought) ** 0.5 if len(bought) > 1 else float("nan")
    other = f"{np.mean(rest):+.2f}" if rest else "none"
    return f"{len(bought)} of {len(rows)}: {np.mean(bought):+.2f} ± {se:.2f} (other offers {other})"


def report(res: dict, cards: list[str] | None = None, least: int = 30) -> str:
    rows = res["rows"]
    by_card = defaultdict(list)
    for r in rows:
        by_card[r[0]].append(r)
    lines = [
        f"{res['net']} | {res['lobbies']} lobbies as the run draws them ({', '.join(f'{v} {k}' for k, v in res['kinds'].items())}) | seed"
        f" {res['seed']} | {res['decisions']:,} decisions | advantages in units of their standard deviation ({res['advantage_sd']:.2f})",
        "purchases of the decisions on offer and affordable: mean advantage ± one standard error (mean advantage of the other offers)",
    ]
    tried = [r for r in rows if res["bonus"].get(r[0], 0.0) > 0]
    plain = [r for r in rows if not res["bonus"].get(r[0], 0.0) > 0]
    for label, part in (("cards with a bonus", tried), ("cards without", plain)):
        lines.append(f"{label}: {cell(part)} | {kept(part)}")
        lines.append(f"  purchases never sold: {cell([r for r in part if not r[5] or r[6] < 0])}")
        lines.append(f"  purchases sold the same turn: {cell([r for r in part if not r[5] or r[6] == 0])}")
        for k in res["kinds"]:
            lines.append(f"  {k}: {cell([r for r in part if r[1] == k])}")
        for left in range(0, 8):
            sub = [r for r in part if r[3] == left]
            if sub:
                lines.append(f"  school lobbies, {left} turns left: {cell(sub)}")
        for t in range(7, 17):
            sub = [r for r in part if r[2] == t]
            if sub:
                lines.append(f"  turn {t}: {cell(sub)}")
    # Card by card: the purchases' mean advantage less the mean of the card's other offers.
    for label, has in (("with a bonus", True), ("without", False)):
        gaps = []
        for c, part in by_card.items():
            bought = [r[4] for r in part if r[5]]
            rest = [r[4] for r in part if not r[5]]
            if (res["bonus"].get(c, 0.0) > 0) == has and len(bought) >= 60 and rest:
                gaps.append((np.mean(bought) - np.mean(rest), np.std(bought) / len(bought) ** 0.5))
        if gaps:
            lines.append(
                f"the {len(gaps)} cards {label} and 60 or more purchases: their purchases are {np.mean([g for g, _ in gaps]):+.2f} from the"
                f" card's other offers on average | {sum(g > 2 * se for g, se in gaps)} cards more than two standard errors above,"
                f" {sum(g < -2 * se for g, se in gaps)} below"
            )
    lines.append("card | bonus | bias | what became of its purchases | all lobbies | by kind | school lobbies with 3 or more turns left | with 2 or fewer")
    order = sorted(by_card, key=lambda c: -sum(r[5] for r in by_card[c]))
    for c in order:
        part = by_card[c]
        if cards is not None and c not in cards:
            continue
        if cards is None and sum(r[5] for r in part) < least:
            continue
        kinds = " | ".join(f"{k}: {cell([r for r in part if r[1] == k])}" for k in res["kinds"])
        early = cell([r for r in part if r[3] >= 3])
        late = cell([r for r in part if 0 <= r[3] <= 2])
        lines.append(
            f"{c} | {res['bonus'].get(c, 0.0):.1f} | {res['bias'].get(c, 0.0):+.2f} | {kept(part)} | {cell(part)} | {kinds} | {early} | {late}"
        )
    return "\n".join(lines)


def pairs(res: dict, boards: np.ndarray, names: np.ndarray, card: str, least: int = 25) -> str:
    """For `card`: its purchases and their advantage by each other card that was on the board, against
    the other decisions at which `card` was on offer with that card on the board."""
    at = [i for i, r in enumerate(res["rows"]) if r[0] == card]
    adv = np.array([res["rows"][i][4] for i in at])
    bought = np.array([res["rows"][i][5] for i in at], dtype=bool)
    held = boards[at]
    lines = [
        f"{card}: {int(bought.sum())} purchases at {len(at)} offers | mean advantage {adv[bought].mean():+.2f}, of the other offers {adv[~bought].mean():+.2f}",
        "with this card on the board | purchases | their mean advantage ± one standard error | the other offers' with it | the difference",
    ]
    out = []
    for y in np.unique(held):
        has = (held == y).any(axis=1)
        b, o = adv[has & bought], adv[has & ~bought]
        if y <= 0 or len(b) < least or len(o) == 0:
            continue
        se = b.std() / len(b) ** 0.5
        out.append(((b.mean() - o.mean()) / se, f"{names[y]} | {len(b)} | {b.mean():+.2f} ± {se:.2f} | {o.mean():+.2f} | {b.mean() - o.mean():+.2f}"))
    return "\n".join(lines + [line for _, line in sorted(out, reverse=True)])


if __name__ == "__main__":
    if sys.argv[1] == "--pairs":
        argv = sys.argv[2:]
        saved = np.load(argv[0] + ".boards.npz")
        print(pairs(json.load(open(argv[0])), saved["boards"], saved["names"], argv[1], int(argv[argv.index("--min") + 1]) if "--min" in argv else 25))
    elif sys.argv[1] == "--report":
        argv = sys.argv[2:]
        opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
        named = [c.strip() for c in opt("--cards", "").split(",") if c.strip()] or None
        print(report(json.load(open(argv[0])), named, int(opt("--min", 30))))
    else:
        main(sys.argv[1:])
