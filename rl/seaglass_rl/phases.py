"""Two networks as one player: one plays the turns before a given turn, the other the turns from it.

Board school (`curriculum.py`) trains a network that builds a larger late board and gives up the
early one. `PhaseNets` asks what its late game is worth with the early game kept: the network from
before the school plays to the turn, the school's network plays on from the board it is handed. It
is a player for `ladder versus` and the ladders, saved and loaded as any checkpoint. Nothing in it
is trained here.

    python -m seaglass_rl.phases EARLY.pt LATE.pt --turn 10 --out PHASES.pt
"""

from __future__ import annotations

import argparse
from typing import Any

import numpy as np
import torch
from torch import nn

from .transformer import EntityTransformer

# `features.encode`: the first player feature is the turn over this.
TURN_SCALE = 20.0


class PhaseNets(nn.Module):
    """`early` on the turns before `turn`, `late` on the turns from it; each sees only its turns."""

    def __init__(self, turn: int, early: dict[str, Any], late: dict[str, Any], arch: str = "phases") -> None:
        super().__init__()
        from .checkpoint import model_from_config

        if turn < 1:
            raise ValueError("the late network's first turn is at least 1")
        self.config: dict[str, Any] = {"arch": "phases", "turn": int(turn), "early": dict(early), "late": dict(late)}
        self.turn = int(turn)
        self.early = model_from_config(early)
        self.late = model_from_config(late)
        # The player's own generator for sampling (`act_batch`); `play.py` reseeds it for each worker.
        self._np_rng = np.random.default_rng(0)

    def forward(
        self,
        player_vec: torch.Tensor,
        slot_card_ids: torch.Tensor,
        slot_num_feats: torch.Tensor,
        action_mask: torch.Tensor | None = None,
        return_value_logits: bool = False,
        return_aux: bool = False,
    ) -> tuple[torch.Tensor | None, ...]:
        """The outputs of the network whose turn it is, row by row (as `EntityTransformer.forward`)."""
        is_late = player_vec[:, 0] * TURN_SCALE >= self.turn - 0.5
        parts = []
        for net, rows in ((self.early, ~is_late), (self.late, is_late)):
            if bool(rows.any()):
                out = net(
                    player_vec[rows],
                    slot_card_ids[rows],
                    slot_num_feats[rows],
                    None if action_mask is None else action_mask[rows],
                    return_value_logits=return_value_logits,
                    return_aux=return_aux,
                )
                parts.append((rows, out))
        merged: list[torch.Tensor | None] = []
        for k in range(len(parts[0][1])):
            first = parts[0][1][k]
            if first is None:
                merged.append(None)
                continue
            full = first.new_zeros((player_vec.shape[0], *first.shape[1:]))
            for rows, out in parts:
                full[rows] = out[k]
            merged.append(full)
        return tuple(merged)

    # Sampling is the same as one network's: it reads `forward` and the player's own generator.
    act_batch = EntityTransformer.act_batch
    act = EntityTransformer.act


def join(early: nn.Module, late: nn.Module, turn: int) -> PhaseNets:
    """`early` and `late` (two loaded networks) as one player that changes hands on `turn`."""
    model = PhaseNets(turn, dict(early.config), dict(late.config))
    model.early.load_state_dict(early.state_dict())
    model.late.load_state_dict(late.state_dict())
    model.eval()
    return model


def main(argv: list[str] | None = None) -> None:
    from . import checkpoint

    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("early", help="the checkpoint that plays the turns before --turn")
    p.add_argument("late", help="the checkpoint that plays from --turn")
    p.add_argument("--turn", type=int, required=True, help="the first turn the late network plays")
    p.add_argument("--out", required=True)
    args = p.parse_args(argv)
    early, ckpt = checkpoint.load(args.early)
    late, late_ckpt = checkpoint.load(args.late)
    # One player, one set of move rules: the early checkpoint's. The two must have been trained under the same.
    checkpoint.save(
        args.out,
        join(early, late, args.turn),
        iteration=int(late_ckpt.get("iteration", 0)),
        args=ckpt.get("args"),
        extra={"phases": {"early": args.early, "late": args.late, "turn": args.turn}},
    )
    print(f"{args.out}: {args.early} to turn {args.turn - 1}, {args.late} from turn {args.turn}")


if __name__ == "__main__":
    main()
