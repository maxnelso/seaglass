"""What a search's training targets look like next to the policies trained on them.

Reads the searched decisions of the held-out games of a `distill generate` data set (the split
`distill train` makes) and prints, for the search's targets, for the network the search started from
and for each student: how sharp the distribution is, how often its first choice is the search's, and
which kinds of action the search prefers where it differs from the starting network.

    python targets.py DATA START.pt [STUDENT.pt ...] [--rows 24000]
"""

import sys

import numpy as np
import torch
import torch.nn.functional as F
from seaglass_rl import checkpoint, distill
from seaglass_rl.actions import ACTION_KIND_IDS, ACTION_KINDS


def entropy(p):
    return -(torch.where(p > 0, p * p.clamp_min(1e-30).log(), torch.zeros_like(p))).sum(-1)


def share(x):
    return float(x.float().mean())


def main(argv):
    rows = 24000
    if "--rows" in argv:
        i = argv.index("--rows")
        rows = int(argv[i + 1])
        argv = argv[:i] + argv[i + 2 :]
    data_dir, start_path, *students = argv
    data = distill.load_data(data_dir)
    _, held = distill.split_games(data["game"], 0.05, 0)
    idx = held[data["searched"][held]]
    idx = np.sort(np.random.default_rng(1).choice(idx, size=min(len(idx), rows), replace=False))
    print(f"{len(data['actions'])} decisions, {int(data['searched'].sum())} searched, {len(idx)} held-out searched decisions read")
    models = {"start": checkpoint.load(start_path)[0]}
    for path in students:
        models[path.split("/")[-1]] = checkpoint.load(path)[0]
    probs = {name: [] for name in models}
    target, played = [], []
    with torch.no_grad():
        for i in range(0, len(idx), 4096):
            chunk = idx[i : i + 4096]
            b = distill.batch_tensors(data, chunk, torch.device("cpu"))
            target.append(b["target"])
            played.append(torch.from_numpy(data["actions"][chunk].astype(np.int64)))
            for name, model in models.items():
                model.eval()
                probs[name].append(F.softmax(distill._forward(model, b)[0], dim=-1))
    target, played = torch.cat(target), torch.cat(played)
    probs = {name: torch.cat(p) for name, p in probs.items()}
    kinds = torch.as_tensor(np.asarray(ACTION_KIND_IDS))
    want = target.argmax(-1)
    top = target.max(-1).values
    print(
        f"search's target: entropy {entropy(target).mean():.3f} | probability of its first choice {top.mean():.3f}"
        f" | above 0.9 on {share(top > 0.9):.1%} of decisions, above 0.99 on {share(top > 0.99):.1%}"
        f" | actions above 1%: {(target > 0.01).sum(-1).float().mean():.2f} | the action played is its first choice {share(played == want):.1%}"
    )
    for name, p in probs.items():
        ce = -(target * p.clamp_min(1e-30).log()).sum(-1).mean()
        print(
            f"{name}: entropy {entropy(p).mean():.3f} | probability of its first choice {p.max(-1).values.mean():.3f}"
            f" | first choice is the search's {share(p.argmax(-1) == want):.1%} | probability on the search's choice {p.gather(1, want[:, None]).mean():.3f}"
            f" | cross-entropy to the target {ce:.3f} | actions above 1%: {(p > 0.01).sum(-1).float().mean():.2f}"
        )
    start = probs["start"]
    own = start.argmax(-1)
    print("by the kind of the starting network's first choice: share of decisions, agreement with the search, and what the search prefers where they differ")
    for k, name in enumerate(ACTION_KINDS):
        sel = kinds[own] == k
        if int(sel.sum()) < 50:
            continue
        differ = sel & (own != want)
        pref = torch.bincount(kinds[want[differ]], minlength=len(ACTION_KINDS)).float()
        pref = pref / pref.sum().clamp_min(1)
        best = ", ".join(f"{ACTION_KINDS[j]} {float(pref[j]):.0%}" for j in pref.argsort(descending=True)[:3])
        print(f"  {name:16} {share(sel):.1%} | agrees {share(own[sel] == want[sel]):.1%} | the search prefers: {best}")
    for name, p in probs.items():
        if name != "start":
            print(f"{name}: first choice is the starting network's {share(p.argmax(-1) == own):.1%}")


if __name__ == "__main__":
    main(sys.argv[1:])
