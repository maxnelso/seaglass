"""How much of the search's policy can a student learn? Learning curves on a `distill generate` data set.

Fine-tunes the starting network (or with `--student d_model,layers,heads,ff` a fresh one of another
size) on the search's policy as `distill train` does, and prints as it goes the KL from the search's
policy to the student, on the held-out games and on a sample of the games it trains on, with how
often its first choice is the search's and how far it has moved from the start. `--frac` trains on a
share of the games. A student that falls on its own games and not on the held-out ones is memorising;
one that falls on neither is not taking the search's policy in.

The first line is what there is to learn: the search's entropy on the held-out decisions and the
starting network's cross-entropy against it. Their difference is the KL at step 0. Part of that is
noise between searches (`target_noise.py`), which no student can close.

`--play-target` gives the student the board tokens at a Play's position (`transformer.with_play_target`)
and `--deeper N` gives it N more encoder layers (`transformer.with_more_layers`). Either is the same
network until it is trained; `--new-lr` is the learning rate of the new weights. Each report splits
the held-out KL by whether the search's pick plays a card or does something else.

    python student_fit.py --data DATA --init CKPT [--frac 1] [--epochs 3] [--lr 1e-4] [--anchor 0] [--vf 0] [--minibatch 2048] [--every 0.5]
                          [--student d,l,h,ff] [--play-target] [--deeper N] [--new-lr LR]
"""

import argparse
import copy
import time

import numpy as np
import torch
import torch.nn.functional as F

from seaglass_rl import checkpoint, distill
from seaglass_rl.actions import ACTION_SPACE_SIZE, action_from_index
from seaglass_rl.transformer import with_more_layers, with_play_target


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("--data", required=True)
    p.add_argument("--init", required=True)
    p.add_argument("--frac", type=float, default=1.0, help="the share of the training games to train on")
    p.add_argument("--epochs", type=float, default=3.0)
    p.add_argument("--lr", type=float, default=1e-4)
    p.add_argument("--anchor", type=float, default=0.0, help="weight of the KL to the starting network")
    p.add_argument("--vf", type=float, default=0.0, help="weight of the place cross-entropy")
    p.add_argument("--minibatch", type=int, default=2048)
    p.add_argument("--student", default=None, help="d_model,layers,heads,ff of a fresh student")
    p.add_argument("--every", type=float, default=0.5, help="passes between reports")
    p.add_argument("--threads", type=int, default=4)
    p.add_argument("--play-target", action="store_true", help="score a Play with the board tokens at its position too")
    p.add_argument("--new-lr", type=float, default=None, help="the learning rate of the new maps and layers (default: --lr)")
    p.add_argument("--deeper", type=int, default=0, help="add this many encoder layers that start as the identity")
    a = p.parse_args()
    torch.set_num_threads(a.threads)
    torch.manual_seed(0)
    data = distill.load_data(a.data)
    teacher, _ = checkpoint.load(a.init)
    init = copy.deepcopy(teacher).eval().requires_grad_(False)
    model = distill.student_from(teacher, a.student, 0) if a.student else teacher
    if a.play_target:
        model = with_play_target(model)
    model = with_more_layers(model, a.deeper)
    is_play = torch.tensor([action_from_index(i).kind == "play" for i in range(ACTION_SPACE_SIZE)])
    dev = torch.device("cpu")
    tr, val = distill.split_games(data["game"], 0.05, 0)
    rng = np.random.default_rng(0)
    games = np.unique(data["game"][tr])
    keep = rng.permutation(games)[: max(1, int(round(len(games) * a.frac)))]
    tr = tr[np.isin(data["game"][tr], keep)]
    sample = rng.permutation(tr)[:30000]

    @torch.no_grad()
    def measure(rows):
        model.eval()
        kl = ent = kl_play = 0.0
        n = agree = moved_n = n_play = 0
        moved = 0.0
        for s in range(0, len(rows), 4096):
            b = distill.batch_tensors(data, rows[s : s + 4096], dev)
            logits, _ = distill._forward(model, b)
            il, _ = distill._forward(init, b)
            sm = b["searched"]
            tgt, logp = b["target"][sm], F.log_softmax(logits[sm], -1)
            logt = tgt.clamp_min(1e-30).log()
            zero = torch.zeros_like(tgt)
            row_kl = torch.where(tgt > 0, tgt * (logt - logp), zero).sum(-1)
            kl += float(row_kl.sum())
            plays = is_play[tgt.argmax(-1)]
            kl_play += float(row_kl[plays].sum())
            n_play += int(plays.sum())
            ent += float(-torch.where(tgt > 0, tgt * logt, zero).sum())
            n += int(sm.sum())
            agree += int((logits[sm].argmax(-1) == tgt.argmax(-1)).sum())
            pi = F.softmax(il, -1)
            moved += float(torch.where(pi > 0, pi * (F.log_softmax(il, -1) - F.log_softmax(logits, -1)), torch.zeros_like(pi)).sum())
            moved_n += len(rows[s : s + 4096])
        model.train()
        n = max(1, n)
        return kl / n, agree / n, moved / max(1, moved_n), ent / n, kl_play / max(1, n_play), (kl - kl_play) / max(1, n - n_play), n_play / n

    per_pass = int(np.ceil(len(tr) / a.minibatch))
    total = int(round(a.epochs * per_pass))
    every = max(1, int(round(a.every * per_pass)))
    n_params = sum(q.numel() for q in model.parameters())
    v = measure(val)
    print(
        f"{len(tr)} training decisions of {len(keep)} games, {len(val)} held out | {n_params / 1e6:.2f}M parameters | "
        f"{total} steps of {a.minibatch} | lr {a.lr} anchor {a.anchor} vf {a.vf}"
    )
    print(f"held-out: the search's entropy {v[3]:.3f} | the starting network's cross-entropy {v[3] + v[0]:.3f} when it is the student", flush=True)
    print(f"held-out: the search's pick plays a card on {v[6]:.1%} of the decisions")
    first_new = model.config["layers"] - a.deeper

    def is_new(name: str) -> bool:
        return name in ("w_at.weight", "w_left.weight") or (name.startswith("encoder.layers.") and int(name.split(".")[2]) >= first_new)

    fresh = [q for name, q in model.named_parameters() if is_new(name)]
    rest = [q for name, q in model.named_parameters() if not is_new(name)]
    opt = torch.optim.Adam([{"params": rest, "lr": a.lr}, {"params": fresh, "lr": a.new_lr or a.lr}])
    t0 = time.time()

    def report(step: int) -> None:
        v, t = measure(val), measure(sample)
        print(
            f"step {step} ({step / per_pass:.2f} passes) | held-out KL {v[0]:.4f} (the pick is a play {v[4]:.4f}, another action {v[5]:.4f}) agree {v[1]:.1%} | "
            f"training KL {t[0]:.4f} agree {t[1]:.1%} | KL to the start {v[2]:.4f} | {time.time() - t0:.0f}s",
            flush=True,
        )

    report(0)
    step = 0
    model.train()
    while step < total:
        order = rng.permutation(tr)
        for s in range(0, len(order), a.minibatch):
            if step >= total:
                break
            b = distill.batch_tensors(data, order[s : s + a.minibatch], dev)
            with torch.no_grad():
                il, _ = distill._forward(init, b)
            t = distill.loss_terms(model, il, b)
            loss = t["policy"] + a.vf * t["value"] + a.anchor * t["kl"]
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
            step += 1
            if step % every == 0 or step == total:
                report(step)


if __name__ == "__main__":
    main()
