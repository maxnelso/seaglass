"""How likely a network is to buy each minion when it is on offer and affordable.

Eight seats of the network play N board school lobbies (last turn 16, flat damage cap 1) and every
seat's decisions are recorded as a training run records them. At every decision from turn `--from`
(default 9) at which a Buy is legal, the network's chance of each legal Buy is worked out again
from the recorded inputs, which are the ones the lobby sampled from, and added up by the card in
that shop slot. For each minion of Tavern Tier `--tier` (default 5) or higher the script prints the
decisions with the card on offer and affordable, the mean and the median chance of buying it then,
and how often it was bought.

A card at a chance of one in a million is not sampled in a training run, so the network never
learns what it is worth next to the boards it builds now (`explore.py`).

    python buyprobs.py NET.pt SEED N OUT.json [--tier 5] [--from 9] [--workers 4]
    python buyprobs.py --report OUT.json [--tier 5]
"""

import json
import statistics as st
import sys
from collections import defaultdict

import numpy as np
import torch
from seaglass_rl import checkpoint, packing
from seaglass_rl.explore import BUY, card_names
from seaglass_rl.ladder import AGENT, checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig, Player
from seaglass_rl.transformer import SHOP_OFFSET

ROWS = 512
TURN = 0  # `features.encode_observation`: the turn over 20 is the first number of a decision's player vector


def main(argv) -> None:
    net, seed0, n, out = argv[0], int(argv[1]), int(argv[2]), argv[3]
    opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
    tier, first_turn = int(opt("--tier", 5)), int(opt("--from", 9))
    opts = checkpoint_options(net)
    opts.pack = True
    specs = [GameSpec(seed=seed0 + g, controllers=[AGENT] * 8, final_turn=16, damage_cap=1) for g in range(n)]
    player = Player(int(opt("--workers", 4)))
    try:
        results = player.play(LobbyConfig(), specs, {AGENT: net}, opts, record=(AGENT,), seed=seed0)
    finally:
        player.close()
    model, _ = checkpoint.load(net)
    model.eval()
    chances, bought = defaultdict(list), defaultdict(int)
    decisions, off = 0, 0.0
    for tr in (t for r in results for t in r.trajectories):
        count = len(tr["actions"])
        if count == 0:
            continue
        legal = packing.unpack_mask(tr["mask_bits"], np.arange(count))
        turn = np.rint(np.asarray(tr["player_vec"])[:, TURN] * 20).astype(int)
        rows = np.flatnonzero((turn >= first_turn) & legal[:, BUY].any(axis=1))
        decisions += len(rows)
        for k in range(0, len(rows), ROWS):
            part = rows[k : k + ROWS]
            pv = torch.from_numpy(np.asarray(tr["player_vec"])[part]).float()
            ids = torch.from_numpy(np.asarray(tr["slot_card_ids"])[part].astype(np.int64))
            nf = torch.from_numpy(packing.unpack_rows(tr["num_ptr"], tr["num_idx"], tr["num_val"], part)).float()
            mask = torch.from_numpy(legal[part])
            with torch.no_grad():
                logp = torch.log_softmax(model(pv, ids, nf, mask)[0], dim=-1)
            chance = logp.exp().numpy()
            acts = np.asarray(tr["actions"])[part]
            # The recorded chance of the action taken, against the one worked out here.
            off = max(off, float(np.abs(logp.numpy()[np.arange(len(part)), acts] - np.asarray(tr["log_probs"])[part]).max()))
            for j, i in enumerate(part):
                for s, a in enumerate(BUY):
                    if legal[i, a]:
                        card = int(ids[j, SHOP_OFFSET + s])
                        chances[card].append(float(chance[j, a]))
                        bought[card] += int(acts[j] == a)
    names = card_names()
    cards = [
        {"card": names[c][0], "tier": names[c][1], "offers": len(ps), "mean": st.mean(ps), "median": st.median(ps), "bought": bought[c]}
        for c, ps in chances.items()
        if c in names
    ]
    res = {"net": net, "lobbies": n, "seed": seed0, "from_turn": first_turn, "decisions": decisions, "log_prob_off": off, "cards": cards}
    with open(out, "w") as f:
        json.dump(res, f, indent=1)
    print(report(res, tier))


def report(res: dict, tier: int = 5) -> str:
    high = sorted((c for c in res["cards"] if c["tier"] >= tier), key=lambda c: c["mean"])
    lines = [
        f"{res['net']} | {res['lobbies']} board school lobbies | seed {res['seed']} | {res['decisions']:,} decisions from turn "
        f"{res['from_turn']} with a Buy legal | {len(high)} minions of Tier {tier}+ were on offer"
    ]
    for cut in (1e-4, 1e-3, 1e-2):
        lines.append(f"  mean chance of buying under {cut:g}: {sum(c['mean'] < cut for c in high)} of {len(high)}")
    lines.append(
        f"  check: the chances add up to {sum(c['offers'] * c['mean'] for c in high):,.0f} purchases of these minions and"
        f" {sum(c['bought'] for c in high):,} were made"
        + (f"; a recorded log chance and the one worked out here differ by {res['log_prob_off']:.1e} at most" if "log_prob_off" in res else "")
    )
    lines.append("  card (Tier) | decisions on offer and affordable | mean chance of buying it | median | times bought")
    for c in high:
        lines.append(f"  {c['card']} ({c['tier']}) | {c['offers']} | {c['mean']:.5f} | {c['median']:.1e} | {c['bought']}")
    return "\n".join(lines)


if __name__ == "__main__":
    if sys.argv[1] == "--report":
        argv = sys.argv[2:]
        print(report(json.load(open(argv[0])), int(argv[argv.index("--tier") + 1]) if "--tier" in argv else 5))
    else:
        main(sys.argv[1:])
