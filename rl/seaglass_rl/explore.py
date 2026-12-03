"""An exploration bonus for the cards a run has stopped trying (`train_lobby --explore-cards`).

A trained policy buys a few high-Tier minions and gives the rest a chance of one in a million or
less (`scripts/review/buyprobs.py`). Self-play samples from the policy, so a card at that chance is
never bought again, and whatever it would be worth next to the boards the network builds now is
never seen. An entropy bonus does not reach it: the gradient on an action's logit scales with the
action's probability.

With `--explore-cards RATE`, every minion of Tavern Tier `--explore-tier` or higher has two numbers
that the network adds to the logits of buying it and of playing it, and takes from the logit of
selling it (`EntityTransformer(card_bonus=True)`):

- The bonus, set here. After each iteration a card's bonus moves so that the learner buys the card
  at about RATE of the decisions at which it is on offer and affordable: up while the card is
  bought less often than that, down to zero once the network buys it that often by itself. The
  target rate holds for the first part of a run and then falls to zero, and the bonus with it.
- The bias, a weight the update trains at its own learning rate (`--explore-lr`), for the cards
  that have had a bonus. The network's own logit for such a card sits ten to twenty nats down,
  further than a run's learning rate moves it from a few purchases an iteration. The bias is one
  number, so it moves as fast as the purchases turn out well or badly. A few purchases an iteration
  say little about a card, so a card whose bias has risen is tried more: its target rate grows
  with the bias, by a factor of e for each nat, up to `max_rate`. A card that goes on doing well
  at that rate carries its bias up until the bonus has given way to it. A card whose bias falls is
  tried at RATE as before, and is dropped again when the bonus goes.

A card bought on the bonus is often sold again. The network sells a card it has stopped buying
as surely as it leaves it in the shop: with the bonus alone, half of the Drakkari Enchanters and
most of the Branns that run J bought at iteration 80 were sold again, most of them the same turn
(`scripts/review/tryvalue.py`). With `--explore-keep NATS`, every card that has had a bonus has
that much more taken from the logit of selling it while the target is on (`card_keep`), and less
in proportion as the target falls. It is off by default: kept on the board, run J's purchases
earned less credit from the trainer, not more (the sprint doc has the numbers).

All of it is part of the policy that plays and of the policy the update differentiates, so the
update stays on-policy. The run is rated as, and ends as, the network with no bonus, nothing kept
and the bias it learned (`settled`).

No card is named: the bonus is set from the run's own counts by one rule for every card, and the
bias by the places the purchases led to.

    python -m seaglass_rl.explore show CKPT            # the cards with a bonus or a bias in a checkpoint
    python -m seaglass_rl.explore settle CKPT OUT      # the same network with no bonus and nothing kept (bias kept)
    python -m seaglass_rl.explore strip CKPT OUT       # with neither: the plain network under them
    python -m seaglass_rl.explore keep CKPT NATS OUT   # the same network with NATS against selling each card tried
"""

from __future__ import annotations

import math
import sys
from typing import Any

import numpy as np
import torch

from . import packing
from .actions import ACTION_TO_INDEX, MAX_SHOP
from .features import CARD_ID_TO_IDX, VOCAB_SIZE
from .transformer import (
    SHOP_OFFSET,
    EntityTransformer,
    settled,
    with_card_bonus,
    without_card_bonus,
)

# The Buy action of each shop position.
BUY = [ACTION_TO_INDEX[("buy", s, None)] for s in range(MAX_SHOP)]


def card_names() -> dict[int, tuple[str, int]]:
    """{card index: (name, Tavern Tier)} of the catalog's minions."""
    import seaglass

    return {CARD_ID_TO_IDX[t.card_id]: (t.name, t.tavern_tier) for t in seaglass.catalog() if t.card_id in CARD_ID_TO_IDX}


def eligible(min_tier: int) -> np.ndarray:
    """Which cards may get a bonus: the minions of Tavern Tier `min_tier` or higher, `(VOCAB_SIZE,)`."""
    out = np.zeros(VOCAB_SIZE, dtype=np.bool_)
    for idx, (_, tier) in card_names().items():
        out[idx] = tier >= min_tier
    return out


def shop_counts(trajectories: list[dict[str, np.ndarray]]) -> tuple[np.ndarray, np.ndarray]:
    """`(offers, buys)` by card, each `(VOCAB_SIZE,)`: the decisions at which buying the card was
    legal (in the shop and affordable), and those at which it was bought."""
    offers = np.zeros(VOCAB_SIZE, dtype=np.float64)
    buys = np.zeros(VOCAB_SIZE, dtype=np.float64)
    for tr in trajectories:
        n = len(tr["actions"])
        if n == 0:
            continue
        if "mask_bits" in tr:
            mask = packing.unpack_mask(tr["mask_bits"], np.arange(n))
        else:
            mask = np.asarray(tr["action_mask"], dtype=np.bool_)
        ids = np.asarray(tr["slot_card_ids"]).astype(np.int64)
        actions = np.asarray(tr["actions"])
        for s, a in enumerate(BUY):
            cards = ids[:, SHOP_OFFSET + s]
            offers += np.bincount(cards[mask[:, a]], minlength=VOCAB_SIZE)
            buys += np.bincount(cards[actions == a], minlength=VOCAB_SIZE)
    return offers, buys


class CardExplorer:
    """Sets a network's card bonus after each iteration (module docstring).

    `rate`: the share of a card's offers at which the learner should buy it. `max_rate`: the share
    for a card whose learned bias has risen (the target is `rate * exp(bias)` between the two).
    `hold` and `end`: the target is that for the first `hold` of the run, falls in a line to zero
    at `end`, and the bonus is zero from there. `step`: how far a bonus moves for each factor of e
    between the rate and the target. `decay`: how much of the earlier iterations' counts is kept. A card moves only
    once it has been on offer `min_offers` times in the kept counts. `keep`: the nats taken from the
    logit of selling a card that has had a bonus, while the target is at `rate` (less in proportion
    as the target falls, 0 for none). The learned bias is kept
    between `min_bias` and `max_bonus`: a bias far below zero would put a card out of the bonus's
    reach, and at a chance near zero nothing moves it back (the gradient scales with the chance).
    So while the target is on a card goes on being tried, whatever its first purchases led to, and
    it is dropped when the bonus goes, not before.
    """

    def __init__(
        self,
        rate: float,
        min_tier: int = 5,
        max_rate: float = 0.2,
        max_bonus: float = 30.0,
        min_bias: float = -5.0,
        step: float = 0.3,
        decay: float = 0.5,
        min_offers: float = 50.0,
        hold: float = 0.6,
        end: float = 0.9,
        keep: float = 0.0,
    ) -> None:
        if not 0.0 < rate < 1.0:
            raise ValueError("the exploration rate is a share of a card's offers: above 0, below 1")
        if not 0.0 <= hold <= end <= 1.0:
            raise ValueError("hold and end are shares of the run: 0 <= hold <= end <= 1")
        if keep < 0.0:
            raise ValueError("keep is taken from a Sell logit: 0 or more")
        self.rate, self.max_bonus, self.step, self.decay, self.min_offers = rate, max_bonus, step, decay, min_offers
        self.min_bias, self.max_rate = min_bias, max(max_rate, rate)
        self.hold, self.end, self.keep = hold, end, keep
        self.eligible = eligible(min_tier)
        self.offers = np.zeros(VOCAB_SIZE, dtype=np.float64)
        self.buys = np.zeros(VOCAB_SIZE, dtype=np.float64)

    def target(self, frac: float) -> float:
        """The target rate when `frac` of the run is done."""
        if frac >= self.end:
            return 0.0
        if frac <= self.hold:
            return self.rate
        return self.rate * (self.end - frac) / (self.end - self.hold)

    def update(self, model: EntityTransformer, trajectories: list[dict[str, np.ndarray]], frac: float) -> dict[str, Any]:
        """Count the learner's offers and buys in `trajectories`, and move `model.card_bonus` for the
        next iteration, which starts with `frac` of the run done. Returns the log's `explore` entry."""
        offers, buys = shop_counts(trajectories)
        bonus = model.card_bonus.detach().cpu().numpy().astype(np.float64)
        tried = model.card_tried.detach().cpu().numpy() > 0
        boosted = bonus > 0
        row: dict[str, Any] = {
            # What the bonus did this iteration: the buys of cards that had one, a learner seat-game.
            "buys": float(buys[boosted].sum()) / max(1, len(trajectories)),
            "offers": float(offers[boosted].sum()) / max(1, len(trajectories)),
            # And the cards that have had one, with it or since.
            "tried_buys": float(buys[tried].sum()) / max(1, len(trajectories)),
        }
        self.offers = self.decay * self.offers + offers
        self.buys = self.decay * self.buys + buys
        target = self.target(frac)
        # A card's own target: more for a card whose learned bias has risen.
        more = np.exp(np.clip(model.card_bias.detach().cpu().numpy().astype(np.float64) * tried, 0.0, None))
        wanted = target * np.minimum(more, self.max_rate / self.rate)
        if target <= 0.0:
            bonus[:] = 0.0
        else:
            seen = self.eligible & (self.offers >= self.min_offers)
            rate = self.buys[seen] / self.offers[seen]
            # A card never bought counts as bought at a fiftieth of its target, so a step is bounded.
            error = np.log(wanted[seen]) - np.log(np.maximum(rate, wanted[seen] / 50.0))
            bonus[seen] = np.clip(bonus[seen] + self.step * np.maximum(error, -math.log(50.0)), 0.0, self.max_bonus)
            bonus[~self.eligible] = 0.0
        tried |= bonus > 0
        # A card that is being tried is not sold: as much as the target is on.
        kept = self.keep * (target / self.rate)
        keep = np.where(tried & self.eligible, kept, 0.0)
        with torch.no_grad():
            model.card_bonus.copy_(torch.from_numpy(bonus).to(model.card_bonus.dtype))
            model.card_tried.copy_(torch.from_numpy(tried).to(model.card_tried.dtype))
            model.card_keep.copy_(torch.from_numpy(keep).to(model.card_keep.dtype))
            model.card_bias.clamp_(self.min_bias, self.max_bonus)
        bias = model.card_bias.detach().cpu().numpy()[tried]
        on = bonus > 0
        row.update(
            target=target,
            keep=kept,
            cards=int(on.sum()),
            bonus_mean=float(bonus[on].mean()) if on.any() else 0.0,
            bonus_max=float(bonus.max()),
            tried=int(tried.sum()),
            # The learned bias of the cards tried: how many it has moved a nat up or down, and how far.
            bias_up=int((bias > 1.0).sum()),
            bias_down=int((bias < -1.0).sum()),
            bias_max=float(bias.max()) if len(bias) else 0.0,
            bias_min=float(bias.min()) if len(bias) else 0.0,
            # The cards tried at more than the base rate because their bias has risen by half a nat or more.
            favored=int(((wanted > 1.6 * target) & on).sum()) if target > 0 else 0,
        )
        return row

    def report(self, model: EntityTransformer) -> list[dict[str, Any]]:
        """The cards that may get a bonus, as rows for `explore.json`: each one's bonus and learned
        bias, and its offers, buys and rate in the kept counts. The highest bias first."""
        return card_report(model, self.eligible, self.offers, self.buys)


def card_report(
    model: EntityTransformer, which: np.ndarray | None = None, offers: np.ndarray | None = None, buys: np.ndarray | None = None
) -> list[dict[str, Any]]:
    """`model`'s bonus and bias by card (`which`: a mask of the cards to list; default, those with either)."""
    names = card_names()
    bonus = model.card_bonus.detach().cpu().numpy()
    tried = model.card_tried.detach().cpu().numpy() > 0
    bias = model.card_bias.detach().cpu().numpy() * tried
    keep = model.card_keep.detach().cpu().numpy()
    if which is None:
        which = (bonus > 0) | tried
    rows = []
    for idx in np.flatnonzero(which):
        name, tier = names.get(int(idx), (f"#{idx}", 0))
        row: dict[str, Any] = {
            "card": name,
            "tier": tier,
            "bonus": round(float(bonus[idx]), 3),
            "bias": round(float(bias[idx]), 3),
            "tried": bool(tried[idx]),
            "keep": round(float(keep[idx]), 3),
        }
        if offers is not None and buys is not None:
            row.update(
                offers=round(float(offers[idx]), 1),
                buys=round(float(buys[idx]), 1),
                rate=round(float(buys[idx] / offers[idx]), 5) if offers[idx] > 0 else None,
            )
        rows.append(row)
    return sorted(rows, key=lambda r: (-r["bias"], -r["bonus"], r["card"]))


def param_groups(model: torch.nn.Module, lr: float, bias_lr: float) -> list[dict[str, Any]]:
    """The optimizer's parameter groups: the network at `lr` and the cards' learned bias at `bias_lr`."""
    rest = [p for name, p in model.named_parameters() if name != "card_bias"]
    return [{"params": rest, "lr": lr}, {"params": [model.card_bias], "lr": bias_lr}]


def settled_source(model: torch.nn.Module) -> tuple[dict[str, Any], dict[str, torch.Tensor]]:
    """`model` as a `(config, state_dict)` source for `play.py`, with no bonus, nothing kept and the
    learned bias: the network that is rated, and that the run ends as."""
    from .device import cpu_state_dict

    state = cpu_state_dict(model)
    if getattr(model, "has_card_bonus", False):
        state["card_bonus"].zero_()
        state["card_keep"].zero_()
    return dict(model.config), state


def main(argv: list[str] | None = None) -> None:
    from . import checkpoint

    argv = list(sys.argv[1:] if argv is None else argv)
    if len(argv) == 2 and argv[0] == "show":
        model, ckpt = checkpoint.load(argv[1])
        if not getattr(model, "has_card_bonus", False):
            print(f"{argv[1]}: no card bonus")
            return
        rows = card_report(model)
        with_bonus = sum(r["bonus"] > 0 for r in rows)
        kept = max((r["keep"] for r in rows), default=0.0)
        print(f"{argv[1]} (iteration {ckpt.get('iteration')}): {with_bonus} cards with a bonus, {len(rows)} tried, {kept:g} against selling them")
        print("  card (Tier) | bonus | learned bias")
        for r in rows:
            print(f"  {r['card']} ({r['tier']}) | {r['bonus']:.1f} | {r['bias']:+.2f}")
    elif len(argv) == 3 and argv[0] in ("settle", "strip"):
        model, ckpt = checkpoint.load(argv[1])
        if getattr(model, "has_card_bonus", False):
            model = settled(model) if argv[0] == "settle" else without_card_bonus(model)
        checkpoint.save(argv[2], model, iteration=int(ckpt.get("iteration", 0)), args=ckpt.get("args"), extra=ckpt.get("extra"))
        what = "with no card bonus" if argv[0] == "settle" else "with no card bonus and no learned bias"
        print(f"{argv[2]}: {argv[1]} {what}")
    elif len(argv) == 4 and argv[0] == "keep":
        model, ckpt = checkpoint.load(argv[1])
        if not getattr(model, "has_card_bonus", False):
            raise SystemExit(f"{argv[1]}: no card bonus")
        with torch.no_grad():
            model.card_keep.copy_(float(argv[2]) * (model.card_tried > 0).to(model.card_keep.dtype))
        checkpoint.save(argv[3], model, iteration=int(ckpt.get("iteration", 0)), args=ckpt.get("args"), extra=ckpt.get("extra"))
        print(f"{argv[3]}: {argv[1]} with {float(argv[2]):g} against selling each of the {int((model.card_tried > 0).sum())} cards tried")
    else:
        raise SystemExit(__doc__)


__all__ = [
    "CardExplorer",
    "card_report",
    "eligible",
    "param_groups",
    "settled",
    "settled_source",
    "shop_counts",
    "with_card_bonus",
    "without_card_bonus",
]

if __name__ == "__main__":
    main()
