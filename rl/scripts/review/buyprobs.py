"""How likely a network is to buy each minion when it is on offer and affordable.

Eight seats of the network play N board school lobbies (last turn 16, flat damage cap 1). At every
decision from turn `--from` (default 9) at which a Buy is legal, the network's chance of each legal
Buy is read from the replay, as the lobby's own sampling saw it, and added up by the card in that
shop slot. For each minion of Tavern Tier `--tier` (default 5) or higher the script prints the
decisions with the card on offer and affordable, the mean and the median chance of buying it then,
and how often it was bought.

A card at a chance of one in a million is not sampled in a training run, so the network never
learns what it is worth next to the boards it builds now (`explore.py`).

    python buyprobs.py NET.pt SEED N OUT.json [--tier 5] [--from 9] [--workers 4]
    python buyprobs.py --report OUT.json [--tier 5]
"""

import json
import os
import re
import statistics as st
import sys
import tempfile
from collections import defaultdict

import numpy as np
import seaglass
import torch
from seaglass_rl import checkpoint
from seaglass_rl.actions import action_mask
from seaglass_rl.explore import BUY, card_names
from seaglass_rl.features import encode_observation
from seaglass_rl.ladder import AGENT, checkpoint_options
from seaglass_rl.play import GameSpec, LobbyConfig, Player
from seaglass_rl.transformer import SHOP_OFFSET

SHOP_INDEX = re.compile(r"Buy \{ shop_index: (\d+) \}")
ROWS = 512


def decisions(replay: bytes, first_turn: int) -> list[tuple]:
    """(encoded observation, legal actions, shop slot bought or None) of each decision with a Buy legal."""
    with tempfile.NamedTemporaryFile(suffix=".replay.pb", delete=False) as f:
        f.write(replay)
        path = f.name
    out = []
    try:
        tl = seaglass.Timeline.load(path)
        for i in range(len(tl)):
            e = tl[i]
            if e.kind != "act" or e.turn < first_turn:
                continue
            try:
                t = tl.player_at(i - 1, e.player)
                o = t.observe()
            except Exception:
                continue
            if not o.shop:
                continue
            mask = action_mask(t, prune_dominated=True, obs=o)
            if not mask[BUY].any():
                continue
            m = SHOP_INDEX.fullmatch(repr(e.action))
            out.append((encode_observation(o), mask, int(m.group(1)) if m else None))
        return out
    finally:
        os.unlink(path)


def main(argv) -> None:
    net, seed0, n, out = argv[0], int(argv[1]), int(argv[2]), argv[3]
    opt = lambda name, default: argv[argv.index(name) + 1] if name in argv else default  # noqa: E731
    tier, first_turn = int(opt("--tier", 5)), int(opt("--from", 9))
    opts = checkpoint_options(net)
    opts.keep_replays = True
    specs = [GameSpec(seed=seed0 + g, controllers=[AGENT] * 8, final_turn=16, damage_cap=1) for g in range(n)]
    player = Player(int(opt("--workers", 4)))
    try:
        results = player.play(LobbyConfig(), specs, {AGENT: net}, opts, record=(), seed=seed0)
    finally:
        player.close()
    model, _ = checkpoint.load(net)
    rows = [d for r in results for d in decisions(r.replay, first_turn)]
    chances, bought = defaultdict(list), defaultdict(int)
    for k in range(0, len(rows), ROWS):
        part = rows[k : k + ROWS]
        pv = torch.from_numpy(np.stack([p[0][0] for p in part])).float()
        ids = torch.from_numpy(np.stack([p[0][1] for p in part])).long()
        nf = torch.from_numpy(np.stack([p[0][2] for p in part])).float()
        mask = torch.from_numpy(np.stack([p[1] for p in part]))
        with torch.no_grad():
            chance = torch.softmax(model(pv, ids, nf, mask)[0], dim=-1)
        for j, (_, legal, slot) in enumerate(part):
            for s, a in enumerate(BUY):
                if legal[a]:
                    card = int(ids[j, SHOP_OFFSET + s])
                    chances[card].append(float(chance[j, a]))
                    bought[card] += slot == s
    names = card_names()
    cards = [
        {"card": names[c][0], "tier": names[c][1], "offers": len(ps), "mean": st.mean(ps), "median": st.median(ps), "bought": bought[c]}
        for c, ps in chances.items()
        if c in names
    ]
    res = {"net": net, "lobbies": n, "seed": seed0, "from_turn": first_turn, "decisions": len(rows), "cards": cards}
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
