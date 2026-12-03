"""What the search's policy changes in the network's: which kinds of decision.

Reads `distill generate`'s decisions (DATA) and the network they were searched from (CKPT), and on the
held-out games compares the search's pick (the top of its policy) with the network's first choice:
how often they differ by kind of action, how much of the KL from the search's policy to the
network's those decisions hold, and, where both play a card, whether it is another card or the same
card to another place (a minion's place on the board, a Magnetic minion's Mech, a spell's target).

    python search_changes.py DATA CKPT [--holdout 0.05]
"""

import sys
from collections import Counter, defaultdict

import seaglass
import torch
import torch.nn.functional as F
from seaglass_rl import checkpoint, distill, features
from seaglass_rl.actions import ACTION_SPACE_SIZE, action_from_index
from seaglass_rl.features import MAX_BOARD


def main(argv) -> None:
    data = distill.load_data(argv[0])
    net, _ = checkpoint.load(argv[1])
    net.eval()
    holdout = float(argv[argv.index("--holdout") + 1]) if "--holdout" in argv else 0.05
    _, val = distill.split_games(data["game"], holdout, 0)
    acts = [action_from_index(a) for a in range(ACTION_SPACE_SIZE)]
    card_of = {i: cid for cid, i in features.CARD_ID_TO_IDX.items()}
    minions = {c.card_id: c for c in seaglass.catalog("full")}

    def hand_card(ids, h: int) -> str:
        c = minions.get(card_of.get(int(ids[MAX_BOARD + h])))
        if c is None:
            return "a spell"
        return "a Magnetic minion" if "magnetic" in c.keywords else "a minion"

    n, total = 0, 0.0
    pairs, pair_kl = Counter(), defaultdict(float)  # (the network's kind, the search's kind) where the picks differ
    plays, play_kl = Counter(), defaultdict(float)  # play -> play: (another card or place, the card's kind)
    first, kept, same_kind = Counter(), Counter(), Counter()
    dev = torch.device("cpu")
    with torch.no_grad():
        for s in range(0, len(val), 4096):
            b = distill.batch_tensors(data, val[s : s + 4096], dev)
            logits, _ = distill._forward(net, b)
            m = b["searched"]
            tgt, lg, ids = b["target"][m], logits[m], b["card_ids"][m]
            logp = F.log_softmax(lg, -1)
            kl = torch.where(tgt > 0, tgt * (tgt.clamp_min(1e-30).log() - logp), torch.zeros_like(tgt)).sum(-1)
            pick, own = tgt.argmax(-1), lg.argmax(-1)
            n += len(kl)
            total += float(kl.sum())
            for i in range(len(kl)):
                a, o = acts[int(pick[i])], acts[int(own[i])]
                first[o.kind] += 1
                kept[o.kind] += int(pick[i]) == int(own[i])
                same_kind[o.kind] += a.kind == o.kind
                if int(pick[i]) == int(own[i]):
                    continue
                pairs[(o.kind, a.kind)] += 1
                pair_kl[(o.kind, a.kind)] += float(kl[i])
                if a.kind == "play" and o.kind == "play":
                    key = ("the same card to another place" if a.args[0] == o.args[0] else "another card first", hand_card(ids[i], a.args[0]))
                    plays[key] += 1
                    play_kl[key] += float(kl[i])
    differ = sum(pairs.values())
    print(f"{n:,} searched decisions of the held-out games | KL from the search's policy to the network's {total / n:.3f}")
    print(f"the search's pick is not the network's first choice on {differ / n:.1%} of them; they hold {sum(pair_kl.values()) / total:.1%} of the KL")
    print("the network's first choice | share of decisions | the search keeps it | the search picks the same kind")
    for kind, c in first.most_common():
        if c / n >= 0.005:
            print(f"  {kind}: {c / n:.1%} | {kept[kind] / c:.1%} | {same_kind[kind] / c:.1%}")
    print("the network's first choice -> the search's pick, where they differ | share of decisions | share of the KL")
    for key, c in pairs.most_common(12):
        print(f"  {key[0]} -> {key[1]}: {c / n:.2%} | {pair_kl[key] / total:.1%}")
    print("both play a card | share of decisions | share of the KL")
    for key, c in plays.most_common():
        print(f"  {key[0]}, {key[1]}: {c / n:.2%} | {play_kl[key] / total:.1%}")
    groups = {
        "a card is played to another place or another card is played first": lambda k: k == ("play", "play"),
        "another choice of the same kind (a Discover, a purchase, a sale)": lambda k: k[0] == k[1] and k[0] != "play",
        "another kind of action": lambda k: k[0] != k[1],
    }
    for name, test in groups.items():
        keys = [k for k in pairs if test(k)]
        print(f"{name}: {sum(pairs[k] for k in keys) / n:.1%} of decisions, {sum(pairs[k] for k in keys) / differ:.0%} of those that differ, {sum(pair_kl[k] for k in keys) / total:.1%} of the KL")
    buys = [k for k in pairs if k[0] != k[1] and ("buy" in k or "refresh" in k or "sell" in k or "end_turn" in k)]
    print(f"of them, a purchase, a sale, a refresh or the end of the turn on one side: {sum(pairs[k] for k in buys) / n:.1%} of decisions")


if __name__ == "__main__":
    main(sys.argv[1:])
