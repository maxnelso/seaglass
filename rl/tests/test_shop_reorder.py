"""`PlayOptions.shop_reorder` (`--shop-reorder`): Reposition while shopping, only while the seat holds a
card that reads board order (`LobbyGame.order_card_moves`), at most board size - 1 times a turn."""

from __future__ import annotations

import random

import numpy as np
import pytest
import seaglass
import torch

from seaglass_rl import checkpoint, ladder, search
from seaglass_rl.actions import action_from_index
from seaglass_rl.model import BattlegroundsMLP
from seaglass_rl.play import LEARNER, GameSpec, LobbyConfig, PlayOptions, play_games, shop_reorders_open


def _model() -> BattlegroundsMLP:
    return BattlegroundsMLP(seed=0, kind_prior=True)


def _boom() -> int:
    raise AssertionError("the engine must not be asked with the flag off")


def test_helper_never_asks_the_engine_with_the_flag_off() -> None:
    assert not shop_reorders_open(PlayOptions(), 0, _boom)
    assert not shop_reorders_open(PlayOptions(shop_reorder=False), 3, _boom)


def test_helper_budget() -> None:
    opts = PlayOptions(shop_reorder=True)
    assert shop_reorders_open(opts, 0, lambda: 2)
    assert shop_reorders_open(opts, 1, lambda: 2)
    assert not shop_reorders_open(opts, 2, lambda: 2)
    assert not shop_reorders_open(opts, 0, lambda: 0)


def test_engine_bindings_start_at_zero() -> None:
    game = seaglass.LobbyGame(players=4, heroes=False, seed=1)
    game.begin_phase()
    assert [game.order_card_moves(p) for p in range(4)] == [0, 0, 0, 0]
    with pytest.raises(ValueError):
        game.order_card_moves(9)
    assert seaglass.TavernGame().order_card_moves() == 0


def _play(options: PlayOptions, games: int, seed: int = 100):
    torch.manual_seed(seed)  # the policy samples from torch's generator
    m = _model()
    specs = [GameSpec(seed=seed + i, controllers=[LEARNER] * 8) for i in range(games)]
    return play_games(LobbyConfig(), specs, {LEARNER: m}, options, record=(LEARNER,))


def _places(results) -> list:
    return [[(t["place"], len(t["actions"])) for t in r.trajectories] for r in results]


def test_flag_off_is_the_default_and_unchanged() -> None:
    base = dict(allow_reposition=False, max_steps_per_turn=12)
    a = _play(PlayOptions(**base), 3)
    b = _play(PlayOptions(shop_reorder=False, **base), 3)
    assert _places(a) == _places(b)


def test_no_reposition_without_the_flag() -> None:
    res = _play(PlayOptions(allow_reposition=False, shop_reorder=False, turn_stats=True, max_steps_per_turn=12), 3)
    for r in res:
        for stats in r.turn_stats:
            assert all(s.actions.get("reposition", 0) == 0 for s in stats)


def test_flag_on_stays_within_the_budget(capsys) -> None:
    opts = PlayOptions(allow_reposition=False, shop_reorder=True, turn_stats=True, max_steps_per_turn=12)
    res = _play(opts, 20)
    total, turns = 0, 0
    for r in res:
        for stats in r.turn_stats:
            for s in stats:
                n = s.actions.get("reposition", 0)
                assert n <= 6  # MAX board (7) - 1
                total += n
                turns += n > 0
    with capsys.disabled():
        print(f"\nshopping Repositions with --shop-reorder: {total} in {turns} turns, 20 lobbies")


def test_checkpoint_options_round_trip(tmp_path) -> None:
    m = BattlegroundsMLP(seed=0, kind_prior=True)
    on, off = tmp_path / "on.pt", tmp_path / "off.pt"
    checkpoint.save(on, m, iteration=1, args={"shop_reorder": True})
    checkpoint.save(off, m, iteration=1, args={})
    assert ladder.checkpoint_options(str(on)).shop_reorder is True
    assert ladder.checkpoint_options(str(off)).shop_reorder is False
    assert "shop_reorder" in ladder._RULES


def test_a_line_starts_with_no_shop_moves() -> None:
    assert search._Line(1, object(), 2).shop_moves == 0
    assert search._Line(1, object()).shop_moves == 0
    assert search._Line(1, object(), 0, 3).shop_moves == 3


def _holding_state(seed: int, max_actions: int = 5000):
    """A lobby walked by uniformly random legal actions (no Reposition) to the first shopping state in
    which a player holds a card that reads board order and may Reposition now (no Discover or trinket
    choice pending): `(game, player)`, or None."""
    rng = random.Random(seed)
    game = seaglass.LobbyGame(players=8, heroes=False, seed=seed)
    n = 0
    while not game.done and n < max_actions:
        game.begin_phase()
        while True:
            todo = [p for p in game.active_players() if not game.is_done(p)]
            if not todo:
                break
            for p in todo:
                if game.is_done(p):
                    continue
                actions = game.legal_actions(p)
                if game.phase == "turn" and game.order_card_moves(p) > 0 and any(a.kind == "reposition" for a in actions):
                    return game, p
                legal = [a for a in actions if a.kind != "reposition"]
                ends = [a for a in legal if a.kind == "end_turn"]
                game.step(p, ends[0] if ends and rng.random() < 0.15 else rng.choice(legal))
                n += 1
        game.end_phase()
    return None


def test_search_opens_repositions_only_with_the_flag_and_budget() -> None:
    from seaglass_rl.search import SearchSpec, _REPOSITION, search_decision

    found = _holding_state(1)
    assert found is not None  # deterministic: seed 1 reaches one
    game, p = found
    budget = game.order_card_moves(p)
    assert budget >= 1
    spec = SearchSpec(top_m=2, sims=2, max_line=6)
    model = _model()

    def reposition_mass(opts: PlayOptions, shop_moves: int) -> float:
        g = game.copy()
        res = search_decision(model, g, p, opts, spec, np.random.default_rng(0), 3, shop_moves=shop_moves)
        assert g.is_legal(p, action_from_index(res.action))
        return float(res.policy_target[_REPOSITION].sum())

    off = PlayOptions(allow_reposition=False)
    on = PlayOptions(allow_reposition=False, shop_reorder=True)
    assert reposition_mass(off, 0) == 0.0
    assert reposition_mass(on, 0) > 0.0
    assert reposition_mass(on, budget) == 0.0
