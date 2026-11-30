"""The search's learned judge (`judge.py`): its data, its training, and the search scored by it."""

from __future__ import annotations

import json

import numpy as np
import pytest
import torch

from seaglass_rl import checkpoint, judge, ladder, search
from seaglass_rl.model import Judge
from seaglass_rl.play import GameSpec, LobbyConfig, PlayOptions, play_games
from seaglass_rl.probe import ProbeSpec
from seaglass_rl.search import SearchSpec
from seaglass_rl.transformer import EntityTransformer

SMALL = dict(d_model=32, layers=2, heads=2, ff=64, head_dim=32, card_embed_dim=8)


def _model(seed: int = 0) -> EntityTransformer:
    torch.manual_seed(seed)
    m = EntityTransformer(seed=seed, kind_prior=True, value_places=8, **SMALL)
    m.eval()
    return m


@pytest.fixture(scope="module")
def trained(tmp_path_factory):
    root = tmp_path_factory.mktemp("judge")
    init = root / "init.pt"
    checkpoint.save(init, _model(), args={"max_steps_per_turn": 30})
    meta = judge.generate(str(init), root / "data", lobbies=3, workers=0, seed=77, chunk=2, horizons=(1, 2))
    out = root / "with_judge.pt"
    history = judge.run_train(str(init), str(root / "data"), str(out), horizon=1, epochs=1, minibatch=64, holdout=0.34, device="cpu")
    return init, root / "data", meta, out, history


def test_strength_targets_are_the_boards_measured_strength_by_turn() -> None:
    config = LobbyConfig(max_turns=8)
    specs = [GameSpec(seed=11, controllers=["a"] * 8)]
    opts = PlayOptions(aux_strength=True, aux_horizons=(0, 2), allow_reposition=False)
    (res,) = play_games(config, specs, {"a": _model()}, opts, record=("a",))
    assert len(res.trajectories) == 8
    for t in res.trajectories:
        target, mask, turn = t["aux_target"], t["aux_mask"], t["aux_turn"]
        assert target.shape == mask.shape == (len(t["actions"]), 2) and len(turn) == len(t["actions"])
        # The hero phase has no turn and no target; a decision's two targets are its turn's and two on.
        assert not mask[turn == 0].any()
        assert (target[mask] >= 0).all() and float(target[mask].max()) < 24
        last = int(turn.max())
        assert not mask[turn > last - 2, 1].any()
        for k in np.unique(turn[turn > 0]):
            rows = turn == k
            assert len(np.unique(target[rows], axis=0)) == 1
            if mask[rows, 1].all() and (turn == k + 2).any():
                assert target[rows, 1][0] == target[turn == k + 2, 0][0]
    with pytest.raises(ValueError):
        play_games(config, specs, {"a": _model()}, PlayOptions(aux_strength=True, aux_probe=ProbeSpec()), record=("a",))


def test_generate_keeps_one_row_for_each_turn_a_seat_ends(trained) -> None:
    _, data_dir, meta, _, _ = trained
    assert len(list(data_dir.glob("shard_*.npz"))) == 2
    on_disk = json.loads((data_dir / "meta.json").read_text())
    assert on_disk["lobbies"] == 3 and on_disk["horizons"] == [1, 2] and on_disk["rows"] == meta["rows"]
    data = judge.load_data(data_dir)
    n = len(data["now"])
    assert n == meta["rows"] > 0
    assert data["ahead"].shape == data["ahead_ok"].shape == (n, 2)
    assert len(data["num_ptr"]) == n + 1 and len(data["player_vec"]) == len(data["slot_card_ids"]) == n
    assert sorted(np.unique(data["game"])) == [0, 1, 2]
    # A seat's rows are one a turn, in order, and the strength a turn on is the next row's strength now.
    seat = (data["game"] == 0) & (data["place"] == 1)
    turns = data["turn"][seat]
    assert list(turns) == sorted(set(turns)) and turns[0] >= 1
    ok = data["ahead_ok"][seat, 0]
    np.testing.assert_array_equal(data["ahead"][seat, 0][ok][:-1], data["now"][seat][1:][ok[:-1]][: int(ok.sum()) - 1])


def test_train_saves_the_checkpoint_unchanged_with_its_judge(trained) -> None:
    init, _, _, out, history = trained
    assert [h["epoch"] for h in history] == [0, 1] and all(np.isfinite(h["rmse"]) for h in history)
    before, _ = checkpoint.load(init)
    model, ckpt = checkpoint.load(out)
    assert not hasattr(before, "judge")
    for k, v in before.state_dict().items():
        assert torch.equal(v, model.state_dict()[k])
    assert not any(k.startswith("judge") for k in model.state_dict())
    assert ckpt["args"] == {"max_steps_per_turn": 30}
    saved = ckpt["extra"]["judge"]
    assert saved["horizon"] == 1 and saved["config"]["value_places"] == 0 and saved["metrics"] == history[-1]
    # The judge is a network of the model's shape with one output, and no parameter of the model.
    assert isinstance(model.judge, Judge) and isinstance(model.judge.net, EntityTransformer) and not model.judge.training
    assert set(saved["state"]) == set(model.judge.state_dict()) and {"now_weight", "level"} < set(saved["state"])
    assert sum(p.numel() for p in model.parameters()) == sum(p.numel() for p in before.parameters())
    with pytest.raises(ValueError):
        judge.run_train(str(init), str(trained[1]), str(out) + ".x", horizon=4, epochs=1, device="cpu")


def test_a_judge_starts_from_the_models_own_weights() -> None:
    model = _model()
    j = judge.judge_from(model)
    assert j.config["value_places"] == 0
    own, theirs = j.net.state_dict(), model.state_dict()
    same = [k for k in own if k in theirs and own[k].shape == theirs[k].shape]
    assert len(same) > len(own) - 4 and all(torch.equal(own[k], theirs[k]) for k in same)
    # Before any training it keeps all of the strength now, at every turn.
    assert torch.equal(j.now_weight, torch.ones(Judge.TURNS)) and torch.equal(j.level, torch.zeros(Judge.TURNS))


def test_a_judge_returns_its_share_of_the_strength_now_and_the_rest_by_turn() -> None:
    from seaglass_rl.features import NUM_SLOTS, PLAYER_DIM, SLOT_NUM_DIM

    j = judge.judge_from(_model()).eval()
    with torch.no_grad():
        j.now_weight.copy_(torch.arange(Judge.TURNS) / 10.0)
        j.level.copy_(torch.arange(Judge.TURNS) * 1.0)
    pv = torch.zeros(3, PLAYER_DIM)
    pv[:, 0] = torch.tensor([4, 11, 19]) / 20.0  # the turn is the player vector's first entry
    rows = (pv, torch.zeros(3, NUM_SLOTS, dtype=torch.long), torch.zeros(3, NUM_SLOTS, SLOT_NUM_DIM))
    with torch.no_grad():
        share, rest = j(*rows)
        _, value = j.net(*rows)
    assert share.tolist() == pytest.approx([0.4, 1.1, 1.5])  # turns from 15 on share their numbers
    assert (rest - value).tolist() == pytest.approx([4.0, 11.0, 15.0], abs=1e-5)


def test_the_search_scored_by_the_judge_runs_and_is_deterministic(trained) -> None:
    from seaglass_rl import curriculum

    init, _, _, out, _ = trained
    spec = SearchSpec(top_m=3, sims=4, value="judge", temperature=0.0, max_line=8)
    config = LobbyConfig(max_turns=6)
    specs = [GameSpec(seed=5, controllers=["a"] + ["heuristic"] * 7)]
    opts = PlayOptions(search=spec, search_controllers=("a",), allow_reposition=False, forced_curve=curriculum.parse_curve("standard"))

    def play(path):
        model, _ = checkpoint.load(path)
        return play_games(config, specs, {"a": model}, opts, record=("a",))

    (r1,) = play(out)
    (r2,) = play(out)
    assert r1.placements == r2.placements and sorted(r1.placements) == list(range(1, 9))
    target = r1.trajectories[0]["search_policy"].astype(np.float32)
    assert (target.sum(axis=1) > 0).any()
    # A checkpoint with no judge cannot be searched by one.
    with pytest.raises(ValueError, match="judge"):
        play(init)


def _shopping_game(seed: int = 3, turn: int = 3):
    """A lobby at the start of a turn-phase shop (as in `test_search.py`)."""
    from seaglass_rl.actions import action_from_index
    from seaglass_rl.play import Seat, _bot

    game = LobbyConfig().make(seed)
    bots = [_bot("heuristic", p) for p in range(8)]
    while not game.done:
        game.begin_phase()
        if game.phase == "turn" and game.turn >= turn:
            return game
        while game.active_players():
            for p in game.active_players():
                seat = Seat(game, p)
                seat.step(action_from_index(bots[p].act(seat)))
        game.end_phase()
    raise AssertionError("no such turn")


def test_the_judge_scores_a_line_from_its_strength_now_and_its_network(trained) -> None:
    """A judge that keeps all of the strength now, with its network's weight 0, is the search by
    strength as the turn ends."""
    model, _ = checkpoint.load(trained[3])
    game = _shopping_game(seed=3, turn=5)
    p = game.active_players()[0]
    run = lambda spec: search.search_decision(model, game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    plain = run(SearchSpec(top_m=4, sims=8, value="strength", temperature=0.0))
    full = run(SearchSpec(top_m=4, sims=8, value="judge", temperature=0.0))
    assert all(-1.0 <= q <= 1.0 for q in full.q.values()) and min(full.q.values()) <= 0.0 <= max(full.q.values())
    object.__setattr__(model, "judge", judge.judge_from(model).eval())
    zero = run(SearchSpec(top_m=4, sims=8, value="judge", judge_weight=0.0, temperature=0.0))
    assert zero.action == plain.action and zero.q == pytest.approx(plain.q)
    assert zero.forwards > plain.forwards
    # With no share of the strength now and no network, nothing tells the lines apart.
    with torch.no_grad():
        model.judge.now_weight.zero_()
    flat = run(SearchSpec(top_m=4, sims=8, value="judge", judge_weight=0.0, temperature=0.0))
    assert all(q == pytest.approx(0.0, abs=1e-6) or q == -1.0 for q in flat.q.values())


def test_a_judge_meets_the_strength_search_head_to_head(trained) -> None:
    """`ladder versus` with a search on each side: a's lines scored by the judge, b's by strength."""
    out = str(trained[3])
    a = SearchSpec(top_m=2, sims=2, max_line=6, value="judge")
    b = ladder.spec_with(a, "value=strength,c_scale=2")
    assert (b.value, b.c_scale, b.top_m) == ("strength", 2.0, 2)
    with pytest.raises(ValueError):
        ladder.spec_with(a, "values=strength")
    res = ladder.versus(out, out, games=1, workers=0, config=LobbyConfig(max_turns=4), search_a=a, search_b=b, yardstick=None)
    assert res["meta"]["search_a"]["value"] == "judge" and res["meta"]["search_b"]["value"] == "strength"
    assert "scored by judge" in ladder.format_versus(res) and "c_scale=2" in ladder.format_versus(res)
    # The side with no judge cannot be the one scored by it.
    with pytest.raises(ValueError, match="judge"):
        ladder.versus(str(trained[0]), out, games=1, workers=0, config=LobbyConfig(max_turns=4), search_a=a, search_b=b, yardstick=None)


def test_the_judge_looks_ahead_itself() -> None:
    with pytest.raises(ValueError):
        SearchSpec(value="judge", horizon="next_end")
    import argparse

    parser = argparse.ArgumentParser()
    ladder._search_args(parser)
    spec = ladder._search_spec(parser.parse_args(["--search-value", "judge", "--search-judge-weight", "0.5", "--search-c-scale", "3"]))
    assert (spec.horizon, spec.value, spec.judge_weight, spec.c_scale) == ("end", "judge", 0.5, 3.0)


def test_the_look_ahead_search_can_trace_its_lines() -> None:
    game = _shopping_game(seed=3, turn=5)
    p = game.active_players()[0]
    spec = SearchSpec(top_m=4, sims=8, horizon="next_end", ahead=2, value="strength", temperature=0.0)
    run = lambda spec: search.search_decision(_model(), game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    plain = run(spec)
    traced = run(SearchSpec(**{**spec.__dict__, "trace": True}))
    # Tracing changes nothing about the search.
    assert plain.trace is None and traced.action == plain.action and traced.q == plain.q
    assert 0 < len(traced.trace) <= traced.lines
    for cand, enc, now, last, end in traced.trace:
        assert cand in traced.q and len(enc) == 3 and now >= 0
        # A line that lived has the strength it was scored by and the state its last turn ended in.
        assert (last is None) == (end is None) and (last is None or (last >= 0 and len(end) == 3))
        if end is not None:  # two turns on
            assert round(float(end[0][0]) * 20) == round(float(enc[0][0]) * 20) + 2
    # A line scored as its first turn ends has no later strength to trace.
    assert run(SearchSpec(top_m=4, sims=8, value="strength", temperature=0.0, trace=True)).trace == []


def test_one_plan_for_a_lines_later_turns_is_the_policys_own_play() -> None:
    # A single plan is the policy's first choices, made on a copy with another luck and planned again
    # whenever the line no longer sees what the copy saw: step for step the policy's own turn.
    game = _shopping_game(seed=3, turn=5)
    p = game.active_players()[0]
    spec = SearchSpec(top_m=4, sims=8, horizon="next_end", ahead=2, value="strength", temperature=0.0, trace=True)
    run = lambda spec: search.search_decision(_model(), game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    plain, planned = run(spec), run(SearchSpec(**{**spec.__dict__, "future_plans": 1}))
    assert planned.action == plain.action and planned.q == plain.q and len(planned.trace) == len(plain.trace) > 0
    for a, b in zip(plain.trace, planned.trace):
        assert (a[0], a[2], a[3]) == (b[0], b[2], b[3])
    with pytest.raises(ValueError, match="past this turn"):
        SearchSpec(value="strength", future_plans=2)
    with pytest.raises(ValueError, match="past this turn"):
        SearchSpec(horizon="next_end", future_plans=2)


def test_a_lines_later_turns_can_be_played_by_the_judges_plans(trained, tmp_path) -> None:
    init, _, _, out, _ = trained
    game = _shopping_game(seed=3, turn=5)
    p = game.active_players()[0]
    spec = SearchSpec(top_m=4, sims=8, horizon="next_end", ahead=2, value="strength", temperature=0.0, trace=True, future_plans=3)
    run = lambda path: search.search_decision(checkpoint.load(path)[0], game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    a, b = run(out), run(out)
    assert a.action == b.action and a.q == b.q and 0 < len(a.trace) <= a.lines
    for cand, enc, now, last, end in a.trace:
        if end is not None:  # two turns on, as with the policy's own futures
            assert last >= 0 and round(float(end[0][0]) * 20) == round(float(enc[0][0]) * 20) + 2
    # The plans are scored by the checkpoint's judge.
    with pytest.raises(ValueError, match="has none"):
        run(init)
    config = LobbyConfig(max_turns=6)
    meta = judge.generate_lines(str(out), tmp_path / "lines", lobbies=1, seed=5, rate=0.05, ahead=1, top_m=3, sims=4, chunk=1, config=config, future_plans=2)
    assert meta["search"]["future_plans"] == 2 and meta["rows"] > 0
    with pytest.raises(ValueError, match="has none"):
        judge.generate_lines(str(init), tmp_path / "none", lobbies=1, seed=5, rate=0.05, ahead=1, top_m=3, sims=4, config=config, future_plans=2)


def test_lines_are_traced_at_decisions_of_ordinary_games(tmp_path) -> None:
    init = tmp_path / "init.pt"
    checkpoint.save(init, _model(), args={"max_steps_per_turn": 30})
    config = LobbyConfig(max_turns=7)
    meta = judge.generate_lines(str(init), tmp_path / "lines", lobbies=2, seed=5, rate=0.05, ahead=1, top_m=3, sims=4, chunk=1, config=config)
    data = judge.load_data(tmp_path / "lines")
    assert meta["kind"] == "lines" and meta["horizons"] == [1] and len(data["now"]) == meta["rows"] > 0
    ids = judge.decision_ids(data)
    assert len(np.unique(ids)) == meta["decisions"] > 1
    for d in np.unique(ids):
        rows = ids == d
        assert len(np.unique(data["turn"][rows])) == len(np.unique(data["game"][rows])) == 1
        assert data["turn"][rows][0] >= 3 and len(np.unique(data["cand"][rows])) >= 2
    # The games themselves are the ordinary ones: the same lobbies with no tracing end the same way.
    opts = ladder.checkpoint_options(str(init))
    specs = [GameSpec(seed=5, controllers=["agent"] * 8)]
    seen: list[int] = []
    (a,) = play_games(config, specs, {"agent": checkpoint.load(init)[0]}, opts, record=())
    hook = lambda g, p, game, mask: seen.append(p)
    (b,) = play_games(config, specs, {"agent": checkpoint.load(init)[0]}, opts, record=(), on_decision=hook)
    assert a.placements == b.placements and len(seen) > 8
    # Training inside each decision reports how the lines of one decision are ordered.
    out = tmp_path / "with_judge.pt"
    history = judge.run_train(str(init), str(tmp_path / "lines"), str(out), horizon=1, epochs=1, minibatch=64, holdout=0.5, device="cpu", within=True)
    assert [h["epoch"] for h in history] == [0, 1] and all(-1.0 <= h[k] <= 1.0 for h in history for k in ("now", "judge", "mix"))
    model, ckpt = checkpoint.load(out)
    assert ckpt["extra"]["judge"]["within"] is True and isinstance(model.judge, Judge)
    assert "by_turn" in history[-1] and len(history[-1]["now_weight"]) == Judge.TURNS
    # The lines keep their last states, one turn on here, and a line knocked out has none.
    alive = data["ahead_ok"][:, 0]
    turns = np.round(data["last_player_vec"][:, 0] * 20)
    assert np.array_equal(turns[alive], data["turn"][alive] + 1) and not data["last_player_vec"][~alive].any()
    # Bootstrapping: the judge of one turn scores those states, and the judge trained on its scores
    # looks two turns on.
    scored = judge.bootstrapped(model.judge, data, 0, torch.device("cpu"))
    assert scored["ahead"].shape == (len(alive), 1) and np.isfinite(scored["ahead"]).all() and not scored["ahead"][~alive].any()
    two = tmp_path / "two.pt"
    judge.run_train(str(out), str(tmp_path / "lines"), str(two), horizon=1, epochs=1, minibatch=64, holdout=0.5, device="cpu", within=True, bootstrap=True)
    saved = checkpoint.load(two)[1]["extra"]["judge"]
    assert (saved["horizon"], saved["played"]) == (2, 1)
    with pytest.raises(ValueError, match="no judge"):
        judge.run_train(str(init), str(tmp_path / "lines"), str(two), horizon=1, epochs=1, device="cpu", within=True, bootstrap=True)
    # `check`: a judge against the strength that lines measured.
    seen = judge.check(str(two), str(tmp_path / "lines"), device="cpu")
    assert seen["horizon"] == 1 and seen["lines"] == int(alive.sum()) and -1.0 <= seen["judge"] <= 1.0 and "by_turn" in seen
    with pytest.raises(ValueError, match="no judge"):
        judge.check(str(init), str(tmp_path / "lines"), device="cpu")


def test_training_inside_decisions_needs_line_data(trained) -> None:
    _, data_dir, _, out, _ = trained
    model, _ = checkpoint.load(out)
    with pytest.raises(ValueError):
        judge.train(model.judge, judge.load_data(data_dir), 0, within=True)


def _lines(share: float, seed: int = 0) -> tuple[np.ndarray, ...]:
    """200 decisions of 10 lines at turn 6: decisions differ far more than the lines inside one, and
    inside a decision the strength ahead keeps `share` of a line's strength now."""
    rng = np.random.default_rng(seed)
    decision = np.repeat(np.arange(200), 10)
    level = np.repeat(rng.normal(5, 2, 200), 10)
    inside = rng.normal(0, 0.2, 2000)
    growth = rng.normal(0, 0.2, 2000)
    ahead = level + 1.0 + share * inside + growth + rng.normal(0, 0.05, 2000)
    return decision, level + inside, growth, ahead


def test_within_report_credits_a_judge_that_orders_a_decisions_lines() -> None:
    decision, now, growth, ahead = _lines(share=1.0)
    good = judge.within_report(now, ahead, now + growth, decision)
    none = judge.within_report(now, ahead, now, decision)
    assert good["judge"] > 0.9 > none["judge"] > 0.5 and none["judge"] == pytest.approx(none["now"]) == pytest.approx(good["now"])
    # Nothing is left for the strength now to add to a judge that uses it as it should.
    assert good["w_now"] == pytest.approx(0.0, abs=0.1) and good["w_judge"] == pytest.approx(1.0, abs=0.1)
    assert good["r2"] > 0.9 > none["r2"] and good["sd_judge"] > good["sd_now"]


def test_the_share_of_the_strength_now_is_fitted_inside_decisions() -> None:
    decision, now, _, ahead = _lines(share=0.4)
    turn = np.full(2000, 6)
    # Between decisions a stronger board stays as much stronger; inside one, 40% of a lead is kept.
    share, level = judge.fit_now(now, ahead, turn, decision)
    assert share[6] == pytest.approx(0.4, abs=0.08) and level[6] == pytest.approx(float(np.mean(ahead - share[6] * now)), abs=1e-4)
    between, _ = judge.fit_now(now, ahead, turn)
    assert between[6] == pytest.approx(1.0, abs=0.05)
    # A turn with too few rows takes the slope of all the rows.
    turn[:50] = 9
    share, _ = judge.fit_now(now, ahead, turn, decision)
    assert share[9] == share[0] and share[9] == pytest.approx(0.4, abs=0.08) and share[6] != share[9]


def _rows(turns: list[int], health: list[float], armor: list[float] | None = None) -> tuple[torch.Tensor, ...]:
    from seaglass_rl.features import NUM_SLOTS, PLAYER_DIM, SLOT_NUM_DIM

    n = len(turns)
    pv = torch.zeros(n, PLAYER_DIM)
    pv[:, 0] = torch.tensor(turns) / 20.0
    pv[:, 1] = torch.tensor(health) / 30.0
    pv[:, 2] = torch.tensor(armor or [0.0] * n) / 10.0
    return pv, torch.zeros(n, NUM_SLOTS, dtype=torch.long), torch.zeros(n, NUM_SLOTS, SLOT_NUM_DIM)


def test_scoring_mixes_the_strength_now_in_by_turn_and_health() -> None:
    j = judge.judge_from(_model()).eval()
    rows = _rows([10, 10, 10, 10, 6], [6.0, 10.0, 12.0, 25.0, 6.0], [0.0, 0.0, 0.0, 10.0, 0.0])
    with torch.no_grad():
        j.now_weight.fill_(0.4)
        share, rest = j(*rows)
        # With no tempo the score is the prediction alone.
        plain = j.scoring(*rows)
        assert torch.equal(plain[0], share) and torch.equal(plain[1], rest)
        j.tempo[10, 0] = 0.5  # turn 10, Health to 10
        j.tempo[10, 3] = 0.25  # turn 10, Health above 30 (Armor counts)
        mixed_share, mixed_rest = j.scoring(*rows)
        again = j(*rows)
    assert mixed_share.tolist() == pytest.approx([0.7, 0.7, 0.4, 0.55, 0.4])
    assert (mixed_rest / rest).tolist() == pytest.approx([0.5, 0.5, 1.0, 0.75, 1.0])
    # `forward` is still the prediction: training and `check` do not see the tempo.
    assert torch.equal(again[0], share) and torch.equal(again[1], rest)


def test_a_judge_saved_before_tempo_loads_as_the_prediction_alone(trained, tmp_path) -> None:
    _, ckpt = checkpoint.load(trained[3])
    state = {k: v for k, v in ckpt["extra"]["judge"]["state"].items() if k != "tempo"}
    assert len(state) == len(ckpt["extra"]["judge"]["state"]) - 1
    ckpt["extra"]["judge"]["state"] = state
    torch.save(ckpt, tmp_path / "old.pt")
    model, _ = checkpoint.load(tmp_path / "old.pt")
    assert torch.equal(model.judge.tempo, torch.zeros(Judge.TURNS, len(Judge.HEALTH) + 1))


def test_a_judge_that_is_all_tempo_is_the_search_by_strength_now(trained) -> None:
    model, _ = checkpoint.load(trained[3])
    game = _shopping_game(seed=3, turn=5)
    p = game.active_players()[0]
    run = lambda spec: search.search_decision(model, game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    plain = run(SearchSpec(top_m=4, sims=8, value="strength", temperature=0.0))
    with torch.no_grad():
        model.judge.tempo.fill_(1.0)
    now = run(SearchSpec(top_m=4, sims=8, value="judge", temperature=0.0))
    assert now.action == plain.action and now.q == pytest.approx(plain.q)


def _turn_ends(n: int, risk: float, seed: int = 0) -> dict[str, np.ndarray]:
    """Seats of turn 9 at 15 Health. The strength at the horizon is worth 1.5 places a doubling to the
    seats alive there. With `risk`, a seat is knocked out before the horizon (seventh place) more
    often the weaker its board is now."""
    from seaglass_rl.features import PLAYER_DIM

    rng = np.random.default_rng(seed)
    now = rng.normal(10.0, 0.5, n)
    ahead = now + rng.normal(1.0, 0.5, n)
    out = rng.random(n) < np.clip(0.4 - risk * (now - 10.0), 0.0, 1.0) if risk else np.zeros(n, dtype=bool)
    place = np.where(out, 7.0, 4.5 - 1.5 * (ahead - 11.0)) + rng.normal(0.0, 0.5, n)
    pv = np.zeros((n, PLAYER_DIM), dtype=np.float32)
    pv[:, 0], pv[:, 1] = 9 / 20.0, 15 / 30.0
    return {
        "turn": np.full(n, 9, dtype=np.int16),
        "now": now.astype(np.float32),
        "ahead": ahead[:, None].astype(np.float32),
        "ahead_ok": ~out[:, None],
        "place": np.clip(np.rint(place), 1, 8).astype(np.int8),
        "player_vec": pv,
    }


def test_place_fit_weighs_the_strength_now_by_the_risk_of_not_seeing_the_horizon() -> None:
    safe = judge.place_fit(_turn_ends(6000, risk=0.0))
    (cell,) = safe["cells"]
    # Every seat lives: the place is the strength at the horizon's, and the strength now adds nothing.
    assert (cell["turn"], cell["band"], cell["out"]) == (9, 1, 0.0)
    assert cell["ahead"] == pytest.approx(-1.5, abs=0.12) and abs(cell["now"]) < 0.12 and cell["tempo"] < 0.08
    risky = judge.place_fit(_turn_ends(6000, risk=0.4))
    (cell,) = risky["cells"]
    # 40% are knocked out, 0.4 more of them for each halving of the strength now, and they place
    # seventh where the others place about 4.3: 0.4 * 2.7 = 1.1 places a doubling of strength now,
    # against 0.6 * 1.5 = 0.9 for the strength at the horizon.
    assert cell["out"] == pytest.approx(0.4, abs=0.03)
    assert cell["now"] == pytest.approx(-1.1, abs=0.25) and cell["ahead"] == pytest.approx(-0.9, abs=0.12)
    assert cell["tempo"] == pytest.approx(0.55, abs=0.08)
    # The one cell with seats stands for the other Health bands of its turn, and for the other turns.
    assert risky["tempo"].shape == (Judge.TURNS, len(Judge.HEALTH) + 1)
    assert np.allclose(risky["tempo"], cell["tempo"])
    with pytest.raises(ValueError, match="holds"):
        judge.place_fit(_turn_ends(100, risk=0.0))


def test_place_saves_the_fit_as_the_judges_tempo(trained, tmp_path, capsys) -> None:
    out = tmp_path / "tempo.pt"
    fit = judge.run_place(str(trained[1]), str(trained[3]), str(out), floor=12)
    assert "share of the score" in capsys.readouterr().out
    model, ckpt = checkpoint.load(out)
    assert torch.allclose(model.judge.tempo, torch.from_numpy(fit["tempo"]))
    assert float(model.judge.tempo.min()) >= 0.0 and float(model.judge.tempo.max()) <= 1.0
    about = ckpt["extra"]["judge"]
    # The judge's own horizon (1 turn here) is the one fitted, and what was known of the judge is kept.
    assert about["tempo"]["horizon"] == about["horizon"] == 1 and about["tempo"]["cells"] and "history" in about
    before, _ = checkpoint.load(trained[3])
    assert all(torch.equal(v, before.judge.state_dict()[k]) for k, v in model.judge.state_dict().items() if k != "tempo")
    with pytest.raises(ValueError, match="no judge"):
        judge.run_place(str(trained[1]), str(trained[0]), str(out))


def test_scoring_mixes_a_far_judge_in_by_turn_and_health() -> None:
    j = judge.judge_from(_model()).eval()
    j.far = judge.judge_from(_model(1)).eval()
    rows = _rows([10, 10], [6.0, 25.0])
    with torch.no_grad():
        j.now_weight.fill_(0.4)
        j.far.now_weight.fill_(0.8)
        share, rest = j(*rows)
        far_share, far_rest = j.far(*rows)
        # With no share for it, the far judge says nothing.
        assert torch.equal(j.scoring(*rows)[1], rest)
        j.far_share[10, 0] = 0.5  # turn 10, Health to 10
        mixed = j.scoring(*rows)
        assert mixed[0].tolist() == pytest.approx([0.6, 0.4])
        assert mixed[1].tolist() == pytest.approx([0.5 * float(rest[0]) + 0.5 * float(far_rest[0]), float(rest[1])], abs=1e-5)
        # The strength now's share is taken from the mix of the two.
        j.tempo[10, 0] = 0.5
        both = j.scoring(*rows)
    assert both[0].tolist() == pytest.approx([0.8, 0.4]) and float(both[1][0]) == pytest.approx(0.5 * float(mixed[1][0]), abs=1e-5)
    assert "far.now_weight" in j.state_dict() and far_share.tolist() == pytest.approx([0.8, 0.8])


def test_place_fit_gives_the_far_horizon_what_the_place_owes_to_it() -> None:
    data = _turn_ends(6000, risk=0.0)
    rng = np.random.default_rng(1)
    far = data["ahead"][:, 0] + rng.normal(1.0, 0.5, 6000).astype(np.float32)
    # Every seat lives to both horizons, and its place is the far strength's alone.
    data["place"] = np.clip(np.rint(4.5 - 1.5 * (far - 12.0) + rng.normal(0.0, 0.5, 6000)), 1, 8).astype(np.int8)
    data["ahead"] = np.stack([data["ahead"][:, 0], far], axis=1)
    data["ahead_ok"] = np.ones((6000, 2), dtype=bool)
    fit = judge.place_fit(data, 0, far_column=1)
    (cell,) = fit["cells"]
    assert cell["far"] == pytest.approx(-1.5, abs=0.12) and abs(cell["ahead"]) < 0.12 and abs(cell["now"]) < 0.12
    assert cell["far_share"] > 0.92 and cell["tempo"] < 0.08 and np.allclose(fit["far_share"], cell["far_share"])
    # With the first horizon alone, that horizon stands for everything after it.
    near = judge.place_fit(data, 0)
    assert near["cells"][0]["ahead"] == pytest.approx(-1.5, abs=0.12) and not near["far_share"].any()
    # Too few seats alive at the far horizon: the cell is fitted with the first horizon alone.
    data["ahead_ok"][100:, 1] = False
    data["place"][100:] = 8
    assert judge.place_fit(data, 0, far_column=1)["cells"][0]["far_share"] == 0.0


def test_place_saves_a_far_judge_with_its_share(trained, tmp_path) -> None:
    init, data, _, near, _ = trained
    far = tmp_path / "far.pt"
    judge.run_train(str(init), str(data), str(far), horizon=2, epochs=1, minibatch=64, holdout=0.34, device="cpu")
    out = tmp_path / "both.pt"
    fit = judge.run_place(str(data), str(near), str(out), floor=12, far_path=str(far))
    model, ckpt = checkpoint.load(out)
    far_model, _ = checkpoint.load(far)
    assert isinstance(model.judge.far, Judge) and model.judge.far.far is None
    assert all(torch.equal(v, far_model.judge.state_dict()[k]) for k, v in model.judge.far.state_dict().items())
    assert torch.allclose(model.judge.far_share, torch.from_numpy(fit["far_share"]))
    assert torch.allclose(model.judge.tempo, torch.from_numpy(fit["tempo"]))
    about = ckpt["extra"]["judge"]
    assert about["far"]["horizon"] == about["tempo"]["far_horizon"] == 2 and about["horizon"] == 1
    # The search asks both judges about a line.
    game = _shopping_game(seed=3, turn=5)
    p = game.active_players()[0]
    spec = SearchSpec(top_m=4, sims=8, value="judge", temperature=0.0)
    res = search.search_decision(model, game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    again = search.search_decision(model, game, p, PlayOptions(), spec, np.random.default_rng(0), 7)
    assert res.action == again.action and res.q == pytest.approx(again.q)
    # A far judge has to look further than the judge it is saved with.
    with pytest.raises(ValueError, match="no further"):
        judge.run_place(str(data), str(far), str(tmp_path / "no.pt"), floor=12, far_path=str(near))
    # Training starts again from the prediction alone.
    judge.run_train(str(out), str(data), str(tmp_path / "again.pt"), horizon=1, epochs=1, minibatch=64, holdout=0.34, device="cpu")
    retrained, _ = checkpoint.load(tmp_path / "again.pt")
    assert retrained.judge.far is None and not retrained.judge.tempo.any() and not retrained.judge.far_share.any()
