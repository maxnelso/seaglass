"""The exploration bonus for cards a run has stopped trying (`explore.py`, `train_lobby --explore-cards`)."""

from __future__ import annotations

import json

import numpy as np
import pytest
import torch

from seaglass_rl import checkpoint, explore, train_lobby
from seaglass_rl.actions import ACTION_SPACE_SIZE, ACTIONS
from seaglass_rl.features import NUM_SLOTS, PLAYER_DIM, SLOT_NUM_DIM, VOCAB_SIZE
from seaglass_rl.transformer import (
    BOARD_OFFSET,
    HAND_OFFSET,
    SHOP_OFFSET,
    EntityTransformer,
    settled,
    with_card_bonus,
    without_card_bonus,
)


def _batch(seed: int = 0, rows: int = 12):
    g = torch.Generator().manual_seed(seed)
    pv = torch.randn(rows, PLAYER_DIM, generator=g)
    ids = torch.randint(1, VOCAB_SIZE, (rows, NUM_SLOTS), generator=g)
    nf = torch.randn(rows, NUM_SLOTS, SLOT_NUM_DIM, generator=g)
    mask = torch.rand(rows, ACTION_SPACE_SIZE, generator=g) < 0.3
    return pv, ids, nf, mask


def _wanted(base: torch.Tensor, moved: torch.Tensor, unmasked: torch.Tensor, ids, mask, by_card: torch.Tensor, keep=None) -> None:
    """`moved` is `base` with `by_card` added to each card's Buy and Play logits and taken from its Sell
    logit, and `keep` taken from its Sell logit alone."""
    slot = {"buy": SHOP_OFFSET, "play": HAND_OFFSET, "sell": BOARD_OFFSET}
    sign = {"buy": 1.0, "play": 1.0, "sell": -1.0}
    for a, action in enumerate(ACTIONS):
        want = torch.zeros(len(ids))
        if action.kind in slot:
            want = sign[action.kind] * by_card[ids[:, slot[action.kind] + action.args[0]]]
        if action.kind == "sell" and keep is not None:
            want = want - keep[ids[:, BOARD_OFFSET + action.args[0]]]
        legal = mask[:, a]
        assert torch.allclose((moved - base)[legal, a], want[legal], atol=1e-5), action
        assert torch.allclose(unmasked[:, a], want, atol=1e-5), action


def test_a_card_bonus_moves_only_that_cards_buy_play_and_sell_logits(tmp_path) -> None:
    plain = EntityTransformer(d_model=32, layers=1, heads=2, ff=32, head_dim=16, kind_prior=True).eval()
    pv, ids, nf, mask = _batch()
    model = with_card_bonus(plain)
    assert model.config["card_bonus"] is True and "card_bonus" not in plain.config and not model.training
    with torch.no_grad():
        base, value = plain(pv, ids, nf, mask)
        same, same_value = model(pv, ids, nf, mask)
        # At zero it is the network it was made from.
        assert torch.equal(base, same) and torch.equal(value, same_value)
        bonus = torch.randn(VOCAB_SIZE, generator=torch.Generator().manual_seed(1))
        model.card_bonus.copy_(bonus)
        moved, moved_value = model(pv, ids, nf, mask)
        unmasked = model(pv, ids, nf)[0] - plain(pv, ids, nf)[0]
    assert torch.equal(value, moved_value)
    _wanted(base, moved, unmasked, ids, mask, bonus)
    # The learned bias counts only for the cards that have had a bonus, and is a weight: the update
    # reaches it through those cards' actions alone.
    g = torch.Generator().manual_seed(2)
    bias = torch.randn(VOCAB_SIZE, generator=g)
    tried = (torch.rand(VOCAB_SIZE, generator=g) < 0.5).float()
    with torch.no_grad():
        model.card_bias.copy_(bias)
        assert torch.equal(model(pv, ids, nf, mask)[0], moved)
        model.card_tried.copy_(tried)
        both = model(pv, ids, nf, mask)[0]
        unmasked = model(pv, ids, nf)[0] - plain(pv, ids, nf)[0]
    _wanted(base, both, unmasked, ids, mask, bonus + tried * bias)
    assert "card_bias" in dict(model.named_parameters()) and "card_bonus" not in dict(model.named_parameters())
    logits = model(pv, ids, nf, mask)[0]
    torch.log_softmax(logits, dim=-1)[mask].sum().backward()
    assert float(model.card_bias.grad[tried == 0].abs().sum()) == 0.0 and float(model.card_bias.grad.abs().sum()) > 0.0
    # What is kept is taken from the Sell logit alone: a card that is being tried stays on the board.
    keep = torch.rand(VOCAB_SIZE, generator=g) * 20.0
    with torch.no_grad():
        model.card_keep.copy_(keep)
        held = model(pv, ids, nf, mask)[0]
        unmasked = model(pv, ids, nf)[0] - plain(pv, ids, nf)[0]
    _wanted(base, held, unmasked, ids, mask, bonus + tried * bias, keep)
    # All of it is saved with the weights. Settled, the bonus and what is kept are gone and the bias
    # stays; with none of it, it is the plain network.
    checkpoint.save(tmp_path / "bonus.pt", model, iteration=3)
    loaded, _ = checkpoint.load(tmp_path / "bonus.pt")
    assert loaded.has_card_bonus and torch.equal(loaded.card_bonus, bonus) and torch.equal(loaded.card_bias, bias)
    assert torch.equal(loaded.card_keep, keep)
    kept = settled(loaded)
    assert kept is not loaded and float(kept.card_bonus.abs().sum()) == 0.0 and torch.equal(loaded.card_bonus, bonus)
    assert float(kept.card_keep.abs().sum()) == 0.0 and torch.equal(loaded.card_keep, keep)
    assert torch.equal(kept.card_bias, bias) and torch.equal(kept.card_tried, tried)
    with torch.no_grad():
        unmasked = kept(pv, ids, nf)[0] - plain(pv, ids, nf)[0]
        _wanted(base, kept(pv, ids, nf, mask)[0], unmasked, ids, mask, tried * bias)
    config, state = explore.settled_source(loaded)
    assert config == kept.config and all(torch.equal(v, kept.state_dict()[k]) for k, v in state.items())
    back = without_card_bonus(loaded)
    assert "card_bonus" not in back.config
    assert not set(back.state_dict()) & {"card_bonus", "card_tried", "card_bias", "card_keep"}
    with torch.no_grad():
        assert torch.equal(back(pv, ids, nf, mask)[0], base)
    # A checkpoint saved before `card_keep` (run J's snapshots) loads with nothing kept.
    old = EntityTransformer(**loaded.config)
    old.load_state_dict({k: v for k, v in loaded.state_dict().items() if k != "card_keep"})
    assert float(old.card_keep.abs().sum()) == 0.0 and torch.equal(old.card_bonus, bonus)
    assert with_card_bonus(model) is model and without_card_bonus(plain) is plain and settled(plain) is plain
    # The optimizer's two groups: the cards' bias at its own rate, everything else at the run's.
    rest, card = explore.param_groups(model, 5e-5, 3e-3)
    assert card["lr"] == 3e-3 and len(card["params"]) == 1 and card["params"][0] is model.card_bias
    assert rest["lr"] == 5e-5 and len(rest["params"]) == len(list(plain.parameters()))


def _trajectory(card: int, offers: int, buys: int, shop_slot: int = 2) -> dict[str, np.ndarray]:
    """A trajectory of `offers` decisions with `card` in a shop slot and affordable, bought at `buys`."""
    ids = np.zeros((offers, NUM_SLOTS), dtype=np.int32)
    ids[:, SHOP_OFFSET + shop_slot] = card
    mask = np.zeros((offers, ACTION_SPACE_SIZE), dtype=np.bool_)
    mask[:, explore.BUY[shop_slot]] = True
    mask[:, 0] = True
    actions = np.zeros(offers, dtype=np.int64)
    actions[:buys] = explore.BUY[shop_slot]
    return {"slot_card_ids": ids, "action_mask": mask, "actions": actions}


def test_the_bonus_follows_how_often_a_card_is_bought() -> None:
    cards = np.flatnonzero(explore.eligible(5))
    low = np.flatnonzero(explore.eligible(1) & ~explore.eligible(5))
    assert len(cards) > 50 and len(low) > 50 and not explore.eligible(5)[0]
    never, often, cheap = int(cards[0]), int(cards[1]), int(low[0])
    trajs = [_trajectory(never, 400, 0), _trajectory(often, 400, 40), _trajectory(cheap, 400, 0)]
    offers, buys = explore.shop_counts(trajs)
    assert offers[never] == offers[often] == offers[cheap] == 400 and buys[often] == 40 and buys[never] == 0
    assert offers.sum() == 1200 and buys.sum() == 40
    # Packed trajectories count the same.
    from seaglass_rl import packing

    packed = [{**t, "mask_bits": packing.pack_mask(t["action_mask"])} for t in trajs]
    for t in packed:
        del t["action_mask"]
    assert all(np.array_equal(a, b) for a, b in zip(explore.shop_counts(packed), (offers, buys)))

    model = with_card_bonus(EntityTransformer(d_model=32, layers=1, heads=2, ff=32, head_dim=16))
    explorer = explore.CardExplorer(0.01, min_tier=5, step=0.3, keep=20.0)
    row = explorer.update(model, trajs, 0.0)
    bonus = model.card_bonus.numpy().copy()
    # A card never bought goes up by the largest step, one bought more often than the target stays at
    # zero, and a card under the Tier gets none.
    assert bonus[never] == pytest.approx(0.3 * np.log(50.0), rel=1e-5) and bonus[often] == 0.0 and bonus[cheap] == 0.0
    assert row["cards"] == 1 and row["target"] == 0.01 and row["buys"] == 0.0
    # A card that has had a bonus is marked as tried, for its learned bias; the others are not.
    assert model.card_tried[never] == 1.0 and float(model.card_tried.sum()) == 1.0 and row["tried"] == 1
    for _ in range(200):
        explorer.update(model, trajs, 0.3)
    assert model.card_bonus[never] == explorer.max_bonus
    # Once the card is bought more often than the target, its bonus comes down again.
    row = explorer.update(model, [_trajectory(never, 400, 200)], 0.3)
    assert model.card_bonus[never] < explorer.max_bonus and row["buys"] == 200.0 and row["tried_buys"] == 200.0
    # A card whose learned bias has risen is tried more: its target grows by e for each nat, up to
    # `max_rate`. A card whose bias has fallen keeps the base rate.
    fresh = with_card_bonus(EntityTransformer(d_model=32, layers=1, heads=2, ff=32, head_dim=16))
    keen = explore.CardExplorer(0.01, min_tier=5, step=0.3)
    liked, disliked, plain_card = int(cards[2]), int(cards[3]), int(cards[4])
    at_3pc = [_trajectory(c, 1000, 30, shop_slot=i) for i, c in enumerate((liked, disliked, plain_card))]
    with torch.no_grad():
        fresh.card_tried[[liked, disliked, plain_card]] = 1.0
        fresh.card_bonus[[liked, disliked, plain_card]] = 5.0
        fresh.card_bias[liked] = 2.0
        fresh.card_bias[disliked] = -2.0
    row = keen.update(fresh, at_3pc, 0.1)
    # Bought at 3% of its offers: above the base rate of 1%, and below the liked card's 1% * e^2.
    assert fresh.card_bonus[liked] == pytest.approx(5.0 + 0.3 * (np.log(0.01) + 2.0 - np.log(0.03)), rel=1e-5)
    assert fresh.card_bonus[disliked] == fresh.card_bonus[plain_card] == pytest.approx(5.0 + 0.3 * np.log(1 / 3), rel=1e-5)
    assert row["favored"] == 1
    with torch.no_grad():
        fresh.card_bias[liked] = 9.0
    before = float(fresh.card_bonus[liked])
    keen.update(fresh, at_3pc, 0.1)  # no further than `max_rate`, 20%
    assert fresh.card_bonus[liked] == pytest.approx(before + 0.3 * (np.log(0.2) - np.log(0.03)), rel=1e-5)
    # The learned bias is reported, and kept within the bonus's own limit.
    with torch.no_grad():
        model.card_bias[never] = 40.0
        model.card_bias[often] = -40.0  # not tried: it does not count
    row = explorer.update(model, trajs, 0.3)
    assert model.card_bias[never] == explorer.max_bonus and row["bias_max"] == explorer.max_bonus
    assert model.card_bias[often] == explorer.min_bias == -5.0
    assert row["bias_up"] == 1 and row["bias_down"] == 0 and row["bias_min"] == explorer.max_bonus
    report = explorer.report(model)
    assert len(report) == len(cards) and report[0]["card"] == explore.card_names()[never][0]
    assert report[0]["bias"] == explorer.max_bonus and report[0]["tried"] and report[0]["offers"] > 400
    assert {r["card"]: r for r in report}[explore.card_names()[often][0]]["bias"] == 0.0
    # A card that has had a bonus is kept on the board while the target is on, and no other card is.
    assert row["keep"] == explorer.keep == 20.0 and model.card_keep[never] == 20.0 and float(model.card_keep.sum()) == 20.0
    assert report[0]["keep"] == 20.0 and {r["card"]: r for r in report}[explore.card_names()[often][0]]["keep"] == 0.0
    # The target falls in a line after `hold`, and what is kept with it. From `end` on there is no
    # bonus and nothing is kept. A card stays tried.
    assert explorer.target(0.6) == 0.01 and explorer.target(0.75) == pytest.approx(0.005) and explorer.target(0.9) == 0.0
    row = explorer.update(model, trajs, 0.75)
    assert row["keep"] == pytest.approx(10.0) and float(model.card_keep[never]) == pytest.approx(10.0)
    row = explorer.update(model, trajs, 0.95)
    assert float(model.card_bonus.abs().sum()) == 0.0 and row["cards"] == 0 and row["target"] == 0.0
    assert float(model.card_keep.abs().sum()) == 0.0 and row["keep"] == 0.0
    assert model.card_tried[never] == 1.0 and row["tried"] == 1 and row["buys"] == 0.0
    # By default nothing is kept: the Sell logit moves only as the Buy logit does (run J).
    loose = explore.CardExplorer(0.01, min_offers=1.0)
    again = with_card_bonus(EntityTransformer(d_model=32, layers=1, heads=2, ff=32, head_dim=16))
    row = loose.update(again, trajs, 0.0)
    assert row["cards"] >= 1 and row["keep"] == 0.0 and float(again.card_keep.abs().sum()) == 0.0
    with pytest.raises(ValueError):
        explore.CardExplorer(0.01, keep=-1.0)
    for bad in (0.0, 1.0):
        with pytest.raises(ValueError):
            explore.CardExplorer(bad)


def test_train_lobby_explores_cards_and_ends_with_no_bonus(tmp_path, capsys, monkeypatch) -> None:
    common = [
        "--iterations", "2", "--games", "2", "--workers", "0", "--device", "cpu", "--threads", "1", "--minibatch", "256",
        "--epochs", "1", "--no-reposition", "--max-steps-per-turn", "12", "--eval-games", "2", "--no-eval-probe",
        "--no-eval-yardstick", "--snapshot-every", "1", "--eval-every", "1",
    ]  # fmt: skip
    with pytest.raises(SystemExit):  # an MLP has no card slot to read the bonus from
        train_lobby.main(["--run-dir", str(tmp_path / "bad"), *common, "--explore-cards", "0.01"])
    with pytest.raises(SystemExit):
        train_lobby.main(["--run-dir", str(tmp_path / "bad"), *common, "--model", "transformer", "--explore-cards", "1.5"])
    run = tmp_path / "explore"
    # Two small lobbies show a card a handful of times: let a card move on its first offer.
    explorer = explore.CardExplorer
    monkeypatch.setattr(explore, "CardExplorer", lambda rate, **kw: explorer(rate, min_offers=1.0, **kw))
    train_lobby.main(
        ["--run-dir", str(run), *common, "--model", "transformer", "--explore-cards", "0.01", "--explore-tier", "1",
         "--explore-lr", "0.01", "--explore-keep", "7", "--anneal-lr"]
    )  # fmt: skip
    rows = [json.loads(line) for line in (run / "log.jsonl").read_text().splitlines()]
    assert len(rows) == 2 and all("explore" in r and "eval" in r for r in rows)
    assert rows[0]["explore"]["target"] == 0.01 and rows[0]["explore"]["buys"] == 0.0
    assert rows[1]["explore"]["tried"] >= rows[0]["explore"]["tried"] == rows[0]["explore"]["cards"] > 0
    # A snapshot keeps the bonus it played with; the run's last checkpoint has none, and the bias it learned.
    snap, _ = checkpoint.load(run / "snapshots" / "iter_00001.pt")
    assert snap.has_card_bonus and int((snap.card_bonus > 0).sum()) == rows[0]["explore"]["cards"]
    # And what it kept: `--explore-keep` against selling each card that has had a bonus.
    assert rows[0]["explore"]["keep"] == 7.0 and torch.equal(snap.card_keep, 7.0 * snap.card_tried)
    last, ckpt = checkpoint.load(run / "latest.pt")
    assert last.has_card_bonus and float(last.card_bonus.abs().sum()) == 0.0 and ckpt["args"]["explore_cards"] == 0.01
    assert float(last.card_keep.abs().sum()) == 0.0 and ckpt["args"]["explore_keep"] == 7.0
    assert int(last.card_tried.sum()) == rows[1]["explore"]["tried"]
    # The second iteration's update moved the bias of cards tried in the first, and of no other card.
    moved = last.card_bias != 0
    assert bool(moved.any()) and not bool((moved & (last.card_tried == 0)).any())
    # The two learning rates, annealed together: the last iteration ran at half of each.
    groups = ckpt["optimizer_state"]["param_groups"]
    assert [g["lr"] for g in groups] == [pytest.approx(3e-4 / 2), pytest.approx(0.01 / 2)]
    cards = json.loads((run / "explore.json").read_text())
    assert cards["iteration"] == 2 and len(cards["cards"]) > 200 and {"card", "tier", "bonus", "bias", "rate"} <= set(cards["cards"][0])
    # The command line: the cards of a checkpoint, the network with no bonus, and with no bias either.
    capsys.readouterr()
    explore.main(["show", str(run / "snapshots" / "iter_00001.pt")])
    assert f"{rows[0]['explore']['cards']} cards with a bonus" in capsys.readouterr().out
    explore.main(["settle", str(run / "snapshots" / "iter_00002.pt"), str(tmp_path / "settled.pt")])
    kept, _ = checkpoint.load(tmp_path / "settled.pt")
    assert kept.has_card_bonus and float(kept.card_bonus.abs().sum()) == 0.0 and float(kept.card_keep.abs().sum()) == 0.0
    explore.main(["keep", str(run / "snapshots" / "iter_00002.pt"), "12.5", str(tmp_path / "held.pt")])
    held, _ = checkpoint.load(tmp_path / "held.pt")
    assert torch.equal(held.card_keep, 12.5 * held.card_tried) and "12.5 against selling" in capsys.readouterr().out
    explore.main(["strip", str(run / "snapshots" / "iter_00001.pt"), str(tmp_path / "plain.pt")])
    plain, _ = checkpoint.load(tmp_path / "plain.pt")
    assert not plain.has_card_bonus and "card_bonus" not in plain.config
    with pytest.raises(SystemExit):  # nothing was tried in a network with no card bonus
        explore.main(["keep", str(tmp_path / "plain.pt"), "5", str(tmp_path / "no.pt")])
    for (name, a), b in zip(((n, p) for n, p in snap.named_parameters() if n != "card_bias"), plain.parameters()):
        assert torch.equal(a, b), name
