"""The human yardstick (`yardstick.py`), the style stats of a turn (`play.TurnStat`) and the forced
leveling curve (`curriculum.py`, `PlayOptions.forced_curve`, `train_lobby --force-curve`)."""

from __future__ import annotations

import json

import numpy as np
import pytest
import seaglass

from seaglass_rl import checkpoint, curriculum, ladder, train_lobby, yardstick
from seaglass_rl.actions import ACTION_TO_INDEX
from seaglass_rl.model import BattlegroundsMLP
from seaglass_rl.play import LEARNER, GameSpec, LobbyConfig, Player, PlayOptions, board_type, play_games
from seaglass_rl.yardstick import YardstickSpec

UPGRADE = ACTION_TO_INDEX[("upgrade_tavern", None, None)]


def _model() -> BattlegroundsMLP:
    return BattlegroundsMLP(seed=0, kind_prior=True)


# -- The yardstick --------------------------------------------------------------------------------


@pytest.mark.parametrize("name", [YardstickSpec().name, "hspulse-2026-11-30"])
def test_every_human_board_builds_in_this_engine(name: str) -> None:
    spec = YardstickSpec(name=name)
    data = yardstick.load(spec.name)
    full = yardstick.boards(spec.name)
    assert len(full) == len(data["boards"]) >= 10
    for entry, board, row in zip(data["boards"], full, yardstick.summary(spec.name)):
        assert 1 <= len(board) <= 7 and len(board) == len(entry["minions"])
        assert row["stats"] == sum(u.attack + u.health for u in board)
        for minion, u in zip(entry["minions"], board):
            assert (u.attack, u.health) == (minion["attack"], minion["health"])
            assert bool(u.is_golden) == bool(minion.get("golden", False))
            if minion["card"] is not None:
                assert u.name.replace("Golden ", "") == minion["card"]
    tenth = yardstick.boards(spec.name, 0.1)
    assert all(u.attack >= 1 and u.health >= 1 for board in tenth for u in board)
    assert sum(u.attack for b in tenth for u in b) < 0.11 * sum(u.attack for b in full for u in b)


def test_yardstick_scores_by_scale_and_only_on_its_turns() -> None:
    spec = YardstickSpec(sims=2)
    weak = [seaglass.parse_unit("2/2 beast t1")]
    huge = [seaglass.parse_unit("9000000/9000000 beast t1") for _ in range(7)]
    assert yardstick.score(spec, weak, 1, spec.min_turn - 1, seed=1) is None
    assert yardstick.score(spec, weak, 1, spec.max_turn + 1, seed=1) is None
    low = yardstick.score(spec, weak, 1, 12, seed=1)
    high = yardstick.score(spec, huge, 6, 12, seed=1)
    assert len(low) == len(high) == len(spec.scales)
    assert all(0.0 <= x <= 0.05 for x in low)
    # Not 1.0: one human board wins through Venomous, whatever the stats.
    assert all(0.8 <= x <= 1.0 for x in high)
    assert yardstick.score(spec, weak, 1, 12, seed=1) == low


def test_board_type() -> None:
    mech, beast, wild = (seaglass.parse_unit(f"1/1 {t} t1") for t in ("mech", "beast", "all"))
    assert board_type([]) == ""
    assert board_type([mech] * 3 + [beast] * 3) == ""
    assert board_type([mech] * 4 + [beast] * 3) == "mech"
    assert board_type([mech] * 3 + [wild] + [beast] * 2) == "mech"
    assert board_type([wild] * 7) == ""


def test_rating_reports_the_yardstick_and_the_style() -> None:
    res = ladder.rate("9kgamerbot", games=3, probe=None, player=Player(0), yardstick=YardstickSpec(sims=1))
    table = res["by_turn"]["agent"]
    assert all("stats" in e and "high" in e for e in table.values())
    scored = {t: e for t, e in table.items() if "human" in e}
    assert scored and all(10 <= t <= 16 for t in scored)
    for e in scored.values():
        assert len(e["human"]) == 2 and all(0.0 <= x <= 1.0 for x in e["human"]) and e["human_n"] >= 1
    assert res["meta"]["yardstick"]["name"] == YardstickSpec().name and res["meta"]["forced_curve"] is None
    types = res["behavior"]["agent"]["final_types"]
    assert abs(sum(types.values()) - 1.0) < 1e-9
    report = ladder.format_report(res)
    assert "human" in report and "h@10%" in report and "last boards by minion type" in report
    assert "vs humans" in ladder.format_summary(res)
    summary = ladder.human_summary(res)
    assert summary["scales"] == [1.0, 0.1] and summary["by_turn"]
    loaded = json.loads(json.dumps(res))
    assert ladder.format_report(loaded) == report and ladder.human_summary(loaded)["gate"] == summary["gate"]
    off = ladder.rate("9kgamerbot", games=3, probe=None, player=Player(0), yardstick=None)
    assert off["lobbies"] == res["lobbies"] and ladder.human_summary(off) is None
    assert all("human" not in e for e in off["by_turn"]["agent"].values())


def test_old_results_still_format() -> None:
    res = ladder.rate("heuristic", games=2, probe=None, player=Player(0), yardstick=None)
    for e in res["by_turn"]["agent"].values():
        del e["stats"], e["high"]
        e["kinds"].pop("forced_upgrade")
    del res["behavior"]["agent"]["final_types"], res["meta"]["yardstick"], res["meta"]["forced_curve"]
    assert "avg place" in ladder.format_report(res) and "avg place" in ladder.format_summary(res)


# -- The forced curve -----------------------------------------------------------------------------


def test_curves_parse() -> None:
    assert curriculum.parse_curve(None) is None and curriculum.parse_curve("off") is None
    assert curriculum.parse_curve("standard") == curriculum.CURVES["standard"]
    assert curriculum.parse_curve("7:4, 2:2".replace(" ", "")) == ((2, 2), (7, 4))
    for bad in ("nope", "2:9", "0:2", "2-3"):
        with pytest.raises(ValueError):
            curriculum.parse_curve(bad)
    curve = curriculum.CURVES["standard"]
    assert [curriculum.target_tier(curve, t) for t in (1, 2, 4, 5, 7, 9, 11, 20)] == [1, 2, 2, 3, 4, 5, 6, 6]
    assert curriculum.label(curve) == "standard" and curriculum.label(((3, 2),)) == "3:2" and curriculum.label(None) == "off"


def _play(options: PlayOptions, controllers: list[str], unforced: tuple[int, ...] = (), seed: int = 11):
    m = _model()
    spec = GameSpec(seed=seed, controllers=controllers, unforced_units=unforced)
    (res,) = play_games(LobbyConfig(), [spec], {LEARNER: m, "old": m}, options, record=(LEARNER,))
    return res


def test_forced_seats_follow_the_curve_and_the_upgrades_are_not_recorded() -> None:
    curve = curriculum.CURVES["standard"]
    base = dict(turn_stats=True, max_steps_per_turn=12, allow_reposition=False)
    controllers = [LEARNER] * 3 + ["old"] * 2 + ["heuristic"] * 3
    res = _play(PlayOptions(forced_curve=curve, **base), controllers, unforced=(2,))
    forced_upgrades = 0
    for u, stats in enumerate(res.turn_stats):
        n = sum(s.actions.get("forced_upgrade", 0) for s in stats)
        if controllers[u] == "heuristic" or u == 2:
            assert n == 0  # a rule bot, and the unit left off the curve
            continue
        forced_upgrades += n
        # An upgrade always fits the Gold of the curve's turn, so a forced seat is never below it
        # for more than a turn.
        for prev, s in zip(stats, stats[1:]):
            assert s.tier >= curriculum.target_tier(curve, prev.turn)
        assert any(s.tier >= 4 for s in stats if s.turn >= 8) or stats[-1].turn < 8
    assert forced_upgrades >= 4
    # The trajectories hold the policy's own decisions only: every forced upgrade is missing from them.
    own = sum(s.actions.get("upgrade_tavern", 0) for u in (0, 1, 2) for s in res.turn_stats[u])
    recorded = sum(int((t["actions"] == UPGRADE).sum()) for t in res.trajectories)
    assert recorded == own
    # With no curve, the same seed plays as before the option existed.
    plain = _play(PlayOptions(**base), controllers)
    assert all(s.actions.get("forced_upgrade", 0) == 0 for stats in plain.turn_stats for s in stats)


def test_forced_upgrades_are_marked_in_a_kept_replay(tmp_path) -> None:
    """A rating with `--replays` keeps the engine replay of a forced lobby: each forced upgrade is
    one step with the engine's `forced` note, and the replay still re-simulates."""
    curve = curriculum.CURVES["standard"]
    options = PlayOptions(forced_curve=curve, turn_stats=True, keep_replays=True, max_steps_per_turn=12, allow_reposition=False)
    controllers = [LEARNER] * 3 + ["old"] * 2 + ["heuristic"] * 3
    res = _play(options, controllers)
    counted = sum(s.actions.get("forced_upgrade", 0) for stats in res.turn_stats for s in stats)
    assert counted >= 4
    path = tmp_path / "school.replay.pb"
    res.save_replay(path)
    timeline = seaglass.Timeline.load(str(path))
    assert timeline.is_faithful
    # (The engine also marks the End Turn it makes for a seat at the step cap.)
    made = [f for f in timeline if f.kind == "act" and f.note and f.note.get("forced")]
    forced = [f for f in made if f.action.kind == "upgrade_tavern"]
    assert len(forced) == counted
    assert all("logp" not in f.note for f in forced)
    # The seat's own upgrades are its decisions: none of them is marked.
    own = sum(s.actions.get("upgrade_tavern", 0) for stats in res.turn_stats for s in stats)
    upgrades = [f for f in timeline if f.kind == "act" and f.action.kind == "upgrade_tavern"]
    assert len(upgrades) == counted + own


def test_forced_controllers_limit_the_curve_to_one_side() -> None:
    curve = curriculum.CURVES["to4"]
    opts = PlayOptions(turn_stats=True, max_steps_per_turn=10, forced_curve=curve, forced_controllers=("old",))
    controllers = [LEARNER] * 4 + ["old"] * 4
    res = _play(opts, controllers)
    for u, stats in enumerate(res.turn_stats):
        n = sum(s.actions.get("forced_upgrade", 0) for s in stats)
        assert (n > 0) == (controllers[u] == "old")


def test_checkpoints_are_rated_on_their_curve_only_when_every_seat_was_forced(tmp_path) -> None:
    m = _model()
    cases = (
        ({"force_curve": "standard"}, curriculum.CURVES["standard"]),
        ({"force_curve": "standard", "force_share": 1.0}, curriculum.CURVES["standard"]),
        ({"force_curve": "standard", "force_share": 0.5}, None),
        ({"force_curve": None}, None),
        ({}, None),
    )
    for i, (args, want) in enumerate(cases):
        path = tmp_path / f"m{i}.pt"
        checkpoint.save(path, m, iteration=1, args=args)
        assert ladder.checkpoint_options(str(path)).forced_curve == want


def test_versus_forces_each_side_as_its_own_options_say() -> None:
    m = _model()
    agent = (dict(m.config), m.state_dict())
    curve = curriculum.CURVES["to4"]
    cap = dict(max_steps_per_turn=10)
    out = ladder.versus(
        agent,
        agent,
        games=1,
        workers=0,
        options_a=PlayOptions(forced_curve=curve, **cap),
        options_b=PlayOptions(**cap),
        yardstick=YardstickSpec(sims=1),
    )
    assert out["meta"]["forced_a"] == "to4" and out["meta"]["forced_b"] is None
    forced = {side: sum(e["kinds"]["forced_upgrade"] for e in out["by_turn"][side].values()) for side in ("a", "b")}
    assert forced["a"] > 0 and forced["b"] == 0
    text = ladder.format_versus(out)
    assert "forced curve: to4" in text and "tier" in text
    json.dumps(out)
    with pytest.raises(ValueError):
        ladder.versus(
            agent,
            agent,
            games=1,
            workers=0,
            options_a=PlayOptions(forced_curve=curve, **cap),
            options_b=PlayOptions(forced_curve=curriculum.CURVES["fast"], **cap),
        )


def test_make_specs_leaves_units_off_the_curve_by_share() -> None:
    import random

    config = LobbyConfig()
    args = (config, 200, 4, [], ["heuristic"], 1.0, random.Random(0))
    every = train_lobby.make_specs(*args, seed=5)
    assert all(s.unforced_units == () for s in every)
    half = train_lobby.make_specs(config, 200, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, force_share=0.5)
    # The seating does not depend on the share.
    assert [s.controllers for s in half] == [s.controllers for s in every]
    left_off = sum(len(s.unforced_units) for s in half)
    assert 600 < left_off < 1000
    none = train_lobby.make_specs(config, 20, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, force_share=0.0)
    assert all(s.unforced_units == tuple(range(8)) for s in none)


def test_train_lobby_curve_options_and_guards(tmp_path) -> None:
    def parsed(*extra: str):
        return train_lobby.parse_args(["--run-dir", "x", *extra])

    assert train_lobby.play_options(parsed(), aux=True).forced_curve is None
    on = parsed("--force-curve", "standard")
    assert train_lobby.play_options(on, aux=True).forced_curve == curriculum.CURVES["standard"]
    assert train_lobby.play_options(on).forced_curve == curriculum.CURVES["standard"]
    half = parsed("--force-curve", "standard", "--force-share", "0.5")
    assert train_lobby.play_options(half, aux=True).forced_curve == curriculum.CURVES["standard"]
    assert train_lobby.play_options(half).forced_curve is None  # the evaluation: it must level by itself
    for extra in (["--pure", "--force-curve", "standard"], ["--force-curve", "nope"], ["--force-curve", "to4", "--force-share", "2"]):
        with pytest.raises(SystemExit):
            train_lobby.main(["--run-dir", str(tmp_path / "run"), "--iterations", "1", "--workers", "0", "--device", "cpu", *extra])


def test_train_lobby_runs_an_endgame_school_iteration(tmp_path) -> None:
    run = tmp_path / "school"
    train_lobby.main(
        [
            "--run-dir", str(run), "--iterations", "1", "--games", "2", "--workers", "0", "--device", "cpu",
            "--threads", "1", "--minibatch", "256", "--epochs", "1", "--no-reposition", "--max-steps-per-turn", "12",
            "--force-curve", "standard", "--eval-games", "2", "--no-eval-probe",
        ]
    )  # fmt: skip
    (row,) = [json.loads(line) for line in (run / "log.jsonl").read_text().splitlines()]
    assert row["eval"]["tier"]["7"] == 4.0 and "stats" in row["eval"] and "final_types" in row["eval"]
    _, ckpt = checkpoint.load(run / "latest.pt")
    assert ckpt["args"]["force_curve"] == "standard" and ckpt["args"]["force_share"] == 1.0
    assert ladder.checkpoint_options(str(run / "latest.pt")).forced_curve == curriculum.CURVES["standard"]


# -- The type school ------------------------------------------------------------------------------


def test_type_mixes_parse() -> None:
    assert curriculum.parse_type_mix(None) == () and curriculum.parse_type_mix("off") == ()
    assert curriculum.parse_type_mix("1:0.5") == ((1, 0.5),)
    mix = curriculum.parse_type_mix("1:0.4,2:0.2")
    assert mix == ((1, 0.4), (2, 0.2))
    for bad in ("1", "0:0.5", "11:0.5", "1:0", "1:0.7,2:0.7", "1:0.2,1:0.2", "x:y"):
        with pytest.raises(ValueError):
            curriculum.parse_type_mix(bad)
    # Each entry takes its share of the draws, and the rest keep the lobby config's own types.
    assert [curriculum.draw_types(mix, x) for x in (0.0, 0.39, 0.41, 0.59, 0.61, 0.99)] == [1, 1, 2, 2, None, None]
    assert curriculum.draw_types(((1, 1.0),), 0.999) == 1


def test_a_game_can_have_its_own_number_of_minion_types() -> None:
    config = LobbyConfig(max_turns=3)
    bots = ["heuristic"] * 8
    specs = [GameSpec(seed=21, controllers=bots, tribes=1), GameSpec(seed=22, controllers=bots, tribes=2), GameSpec(seed=23, controllers=bots)]
    seen: dict[int, list[str]] = {}
    play_games(config, specs, {}, record=(), on_turn_end=lambda g, p, game, obs: seen.setdefault(g, list(game.tribes)))
    assert [len(seen[g]) for g in range(3)] == [1, 2, 5]
    # The lobby is the one its seed makes with that many types, and the rest of the config is kept.
    one = LobbyConfig(max_turns=3, tribes=1).make(21)
    assert seen[0] == list(one.tribes)


def test_a_game_can_have_its_own_flat_damage_cap() -> None:
    config = LobbyConfig(max_turns=5)
    bots = ["heuristic"] * 8
    specs = [GameSpec(seed=21, controllers=bots, damage_cap=3), GameSpec(seed=21, controllers=bots), GameSpec(seed=21, controllers=bots, tribes=1, damage_cap=3)]
    caps: dict[int, set[int | None]] = {}
    types: dict[int, int] = {}

    def on_turn_end(g, p, game, obs):
        caps.setdefault(g, set()).add(game.damage_cap)
        types[g] = len(game.tribes)

    play_games(config, specs, {}, record=(), on_turn_end=on_turn_end)
    # The game's own caps are 5 on turns 1 to 3 and 10 after; the flat cap is 3 on every turn.
    assert caps == {0: {3}, 1: {5, 10}, 2: {3}}
    assert types == {0: 5, 1: 5, 2: 1}
    assert specs[1].config(config) is config


def test_make_specs_draws_lobby_types_by_share() -> None:
    import random

    config = LobbyConfig()
    plain = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5)
    assert all(s.tribes is None for s in plain)
    mixed = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, type_mix=((1, 0.5), (2, 0.25)))
    # The seating does not depend on the mix.
    assert [s.controllers for s in mixed] == [s.controllers for s in plain]
    counts = {n: sum(s.tribes == n for s in mixed) for n in (1, 2, None)}
    assert 160 < counts[1] < 240 and 70 < counts[2] < 130 and 70 < counts[None] < 130


def test_train_lobby_runs_a_type_school_iteration(tmp_path) -> None:
    with pytest.raises(SystemExit):
        train_lobby.main(["--run-dir", str(tmp_path / "bad"), "--iterations", "1", "--workers", "0", "--device", "cpu", "--school-tribes", "6"])
    run = tmp_path / "types"
    train_lobby.main(
        [
            "--run-dir", str(run), "--iterations", "1", "--games", "2", "--workers", "0", "--device", "cpu",
            "--threads", "1", "--minibatch", "256", "--epochs", "1", "--no-reposition", "--max-steps-per-turn", "12",
            "--school-tribes", "1:1", "--eval-games", "2", "--no-eval-probe", "--no-eval-yardstick",
        ]
    )  # fmt: skip
    (row,) = [json.loads(line) for line in (run / "log.jsonl").read_text().splitlines()]
    assert row["school_games"] == 2 and "eval" in row
    _, ckpt = checkpoint.load(run / "latest.pt")
    assert ckpt["args"]["school_tribes"] == "1:1" and ckpt["args"]["tribes"] == 5


def _buys(monkeypatch, model, options: PlayOptions, specs: list[GameSpec], config: LobbyConfig | None = None) -> list[tuple]:
    """Play `specs` and list every Buy taken: (game's types, controller, is a spell, the card's types, unit)."""
    from seaglass_rl import play

    seen: list[tuple] = []
    apply = play._apply

    def spy(game, p, st, idx, note, kind=None):
        if idx in play.BUY_INDICES and game.phase == "turn":
            u = game.observe(p).shop[play.BUY_INDICES.index(idx)]
            seen.append((tuple(game.tribes), st.controller, u.is_spell, "all" if u.tribe == "all" else tuple(u.tribes), game.unit_of(p)))
        apply(game, p, st, idx, note, kind)

    model._np_rng = np.random.default_rng(7)  # the sampling stream, as a worker seeds it: the same play every call
    with monkeypatch.context() as patch:
        patch.setattr(play, "_apply", spy)
        play_games(config or LobbyConfig(max_turns=7), specs, {LEARNER: model}, options, record=(LEARNER,))
    return seen


def _own(buy: tuple) -> bool:
    lobby, _, spell, types = buy[:4]
    return not spell and (types == "all" or bool(set(lobby).intersection(types)))


def test_school_buys_limit_the_model_seats_of_a_school_lobby(monkeypatch) -> None:
    m, base = _model(), dict(max_steps_per_turn=12, allow_reposition=False)
    controllers = [LEARNER] * 6 + ["heuristic"] * 2
    specs = [GameSpec(seed=31, controllers=controllers, tribes=1), GameSpec(seed=32, controllers=controllers, tribes=2)]
    # With no limit the same seats buy Tavern spells and minions of no type or another type.
    free = [b for b in _buys(monkeypatch, m, PlayOptions(**base), specs) if b[1] == LEARNER]
    assert any(b[2] for b in free) and any(not b[2] and not _own(b) for b in free)

    own = _buys(monkeypatch, m, PlayOptions(school_buys="own", **base), specs)
    model = [b for b in own if b[1] == LEARNER]
    assert len(model) > 20 and all(_own(b) for b in model)
    assert {len(b[0]) for b in model} == {1, 2}
    # A rule bot of the same lobby is not limited.
    assert any(not _own(b) for b in own if b[1] == "heuristic")

    minions = [b for b in _buys(monkeypatch, m, PlayOptions(school_buys="minions", **base), specs) if b[1] == LEARNER]
    assert not any(b[2] for b in minions) and any(not _own(b) for b in minions)


def test_free_units_are_left_off_the_buy_limit(monkeypatch) -> None:
    m, base = _model(), dict(max_steps_per_turn=12, allow_reposition=False)
    specs = [GameSpec(seed=34, controllers=[LEARNER] * 8, tribes=1, free_units=(1, 4, 6))]
    buys = _buys(monkeypatch, m, PlayOptions(school_buys="own", **base), specs)
    free = [b for b in buys if b[4] in (1, 4, 6)]
    limited = [b for b in buys if b[4] not in (1, 4, 6)]
    assert len(limited) > 8 and all(_own(b) for b in limited)
    assert any(b[2] for b in free) and any(not b[2] and not _own(b) for b in free)


def test_make_specs_leaves_units_off_the_buy_limit_by_share() -> None:
    import random

    config = LobbyConfig()
    args = (config, 400, 4, [], ["heuristic"], 1.0)
    full = train_lobby.make_specs(*args, random.Random(0), seed=5, type_mix=((1, 0.5),))
    assert all(s.free_units == () for s in full)
    half = train_lobby.make_specs(*args, random.Random(0), seed=5, type_mix=((1, 0.5),), buys_share=0.5)
    # The seating and the lobbies do not depend on the share, and only a school lobby has free units.
    assert [(s.controllers, s.tribes) for s in half] == [(s.controllers, s.tribes) for s in full]
    assert all(s.free_units == () for s in half if s.tribes is None)
    school = [s for s in half if s.tribes is not None]
    free = sum(len(s.free_units) for s in school)
    assert 0.42 < free / (len(school) * config.units) < 0.58


def test_school_buys_leave_other_games_alone(monkeypatch) -> None:
    m, base = _model(), dict(max_steps_per_turn=12, allow_reposition=False)
    specs = [GameSpec(seed=33, controllers=[LEARNER] * 8)]
    # A game with the config's own number of types is not a school lobby: the limit is inert there,
    # so it plays action for action as with no limit (also a one-type config, as in a review script).
    for config in (LobbyConfig(max_turns=6), LobbyConfig(max_turns=6, tribes=1)):
        plain = _buys(monkeypatch, m, PlayOptions(**base), specs, config)
        assert _buys(monkeypatch, m, PlayOptions(school_buys="own", **base), specs, config) == plain
        assert any(not _own(b) for b in plain)
    with pytest.raises(ValueError):
        play_games(LobbyConfig(max_turns=2), specs, {LEARNER: m}, PlayOptions(school_buys="spells"))


def test_train_lobby_school_buys_options_and_guards(tmp_path) -> None:
    def parsed(*extra: str):
        return train_lobby.parse_args(["--run-dir", "x", *extra])

    assert train_lobby.play_options(parsed("--school-tribes", "1:0.5"), aux=True).school_buys is None
    on = parsed("--school-tribes", "1:0.5", "--school-buys", "own")
    assert train_lobby.play_options(on, aux=True).school_buys == "own"
    for extra in (
        ["--school-buys", "own"],
        ["--pure", "--school-tribes", "1:0.5", "--school-buys", "own"],
        ["--school-tribes", "1:0.5", "--school-buys-share", "0.5"],
        ["--school-tribes", "1:0.5", "--school-buys", "own", "--school-buys-share", "1.5"],
    ):
        with pytest.raises(SystemExit):
            train_lobby.main(["--run-dir", str(tmp_path / "bad"), "--iterations", "1", "--workers", "0", "--device", "cpu", *extra])
    run = tmp_path / "buys"
    train_lobby.main(
        [
            "--run-dir", str(run), "--iterations", "1", "--games", "2", "--workers", "0", "--device", "cpu",
            "--threads", "1", "--minibatch", "256", "--epochs", "1", "--no-reposition", "--max-steps-per-turn", "12",
            "--school-tribes", "1:1", "--school-buys", "own", "--school-buys-share", "0.5",
            "--eval-games", "2", "--no-eval-probe", "--no-eval-yardstick",
        ]
    )  # fmt: skip
    (row,) = [json.loads(line) for line in (run / "log.jsonl").read_text().splitlines()]
    assert row["school_games"] == 2 and "eval" in row
    _, ckpt = checkpoint.load(run / "latest.pt")
    assert ckpt["args"]["school_buys"] == "own" and ckpt["args"]["school_buys_share"] == 0.5


# -- Board school -----------------------------------------------------------------------------------


def test_a_round_robin_ranks_the_boards_by_fighting_each_other() -> None:
    from seaglass_rl import strength

    config = LobbyConfig(max_turns=6)
    taverns: dict[int, object] = {}

    def on_turn_end(g, p, game, obs):
        if game.turn == 6:
            taverns[p] = game.belief_tavern(p, 5)

    play_games(config, [GameSpec(seed=21, controllers=["heuristic"] * 8, damage_cap=1)], {}, record=(), on_turn_end=on_turn_end)
    players = sorted(taverns)
    assert len(players) == 8
    held = [taverns[p] for p in players]
    boards = [list(t.observe().board) for t in held]
    tiers = [t.observe().tavern_tier for t in held]
    scores = strength.round_robin(held, boards, tiers, seed=3)
    # Every fight is one board's win and the other's loss, so the results add up to half the boards.
    assert all(0.0 <= s <= 1.0 for s in scores) and sum(scores) == pytest.approx(4.0)
    assert scores == strength.round_robin(held, boards, tiers, seed=3)
    assert len(set(scores)) > 1
    # An empty board loses to every other board.
    emptied = strength.round_robin(held, [[]] + boards[1:], tiers, seed=3)
    assert emptied[0] == 0.0 and sum(emptied) == pytest.approx(4.0)
    assert strength.round_robin(held[:1], boards[:1], tiers[:1], seed=3) == [0.5]


def test_a_board_school_game_ends_on_its_last_turn_and_is_placed_by_its_boards(monkeypatch) -> None:
    from seaglass_rl import strength

    config = LobbyConfig()
    bots = ["heuristic"] * 8
    school = GameSpec(seed=21, controllers=bots, final_turn=5, damage_cap=1)
    assert school.config(config).max_turns == 5 and school.config(config).flat_damage_cap == 1
    # With the boards' stats as the round robin's result, the places are the order of the stats.
    with monkeypatch.context() as patch:
        patch.setattr(strength, "round_robin", lambda taverns, boards, tiers, seed, fights=16: [float(strength.stats(b)) for b in boards])
        by_stats, plain = play_games(config, [school, GameSpec(seed=21, controllers=bots, damage_cap=1)], {}, record=())
    assert by_stats.turns == 5 and sorted(by_stats.placements) == list(range(1, 9))
    assert len(by_stats.final_stats) == 8 and min(by_stats.final_stats) > 0
    order = sorted(range(8), key=lambda u: by_stats.placements[u])
    assert [by_stats.final_stats[u] for u in order] == sorted(by_stats.final_stats, reverse=True)
    # A game with no last turn of its own is the lobby's game, with its places.
    assert plain.turns > 5 and plain.final_stats == []
    # The real round robin places every unit once, and the same way every time.
    (a,) = play_games(config, [school], {}, record=())
    (b,) = play_games(config, [school], {}, record=())
    assert sorted(a.placements) == list(range(1, 9)) and a.placements == b.placements
    assert a.final_stats == by_stats.final_stats


def test_a_board_school_game_under_the_games_damage_places_the_living_by_their_boards(monkeypatch) -> None:
    from seaglass_rl import strength

    # No cap of its own: the lobby's damage is the game's, so seats are knocked out before the last turn.
    school = GameSpec(seed=21, controllers=["heuristic"] * 8, final_turn=11)
    assert school.config(LobbyConfig()).flat_damage_cap is None
    with monkeypatch.context() as patch:
        patch.setattr(strength, "round_robin", lambda taverns, boards, tiers, seed, fights=16: [float(strength.stats(b)) for b in boards])
        (res,) = play_games(LobbyConfig(), [school], {}, record=())
    assert res.turns == 11 and sorted(res.placements) == list(range(1, 9))
    out = [u for u in range(8) if res.final_stats[u] is None]
    alive = [u for u in range(8) if res.final_stats[u] is not None]
    assert out and len(alive) >= 2
    # A seat knocked out on the way keeps the place the game gave it, behind every seat still in.
    assert min(res.placements[u] for u in out) > max(res.placements[u] for u in alive)
    # The seats still in take the places above, in the order of their boards.
    order = sorted(alive, key=lambda u: res.placements[u])
    assert [res.placements[u] for u in order] == list(range(1, len(alive) + 1))
    assert [res.final_stats[u] for u in order] == sorted((res.final_stats[u] for u in alive), reverse=True)


def test_a_board_school_seat_is_rewarded_for_its_board_place() -> None:
    model = _model()
    spec = GameSpec(seed=33, controllers=[LEARNER] * 8, final_turn=4, damage_cap=1)
    (res,) = play_games(LobbyConfig(), [spec], {LEARNER: model}, PlayOptions(allow_reposition=False, max_steps_per_turn=12), record=(LEARNER,))
    assert res.turns == 4 and len(res.trajectories) == 8
    places = sorted(int(t["place"]) for t in res.trajectories)
    assert places == list(range(1, 9)) == sorted(res.placements)
    from seaglass_rl.play import placement_reward

    for t in res.trajectories:
        # The whole reward of a seat's game is the reward of its place by the boards.
        assert float(np.sum(t["rewards"])) == pytest.approx(placement_reward(int(t["place"]), 8))


def test_make_specs_draws_board_school_lobbies_by_share() -> None:
    import random

    config = LobbyConfig()
    plain = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5)
    assert all(s.final_turn is None and s.damage_cap is None for s in plain)
    mixed = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, board_school=(16, 16, 1, 0.75))
    assert [s.controllers for s in mixed] == [s.controllers for s in plain]
    school = [s for s in mixed if s.final_turn is not None]
    assert 270 < len(school) < 330
    assert all(s.final_turn == 16 and s.damage_cap == 1 for s in school)
    assert all(s.damage_cap is None for s in mixed if s.final_turn is None)
    # A range of last turns: every turn of it is drawn, and nothing outside it.
    ranged = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, board_school=(12, 16, 2, 1.0))
    assert {s.final_turn for s in ranged} == {12, 13, 14, 15, 16} and all(s.damage_cap == 2 for s in ranged)
    assert train_lobby.board_school(train_lobby.parse_args(["--run-dir", "x"])) is None
    assert train_lobby.board_school(train_lobby.parse_args(["--run-dir", "x", "--school-boards", "16"])) == (16, 16, (1,), 1.0)
    on = train_lobby.parse_args(["--run-dir", "x", "--school-boards", "12-16", "--school-boards-cap", "3", "--school-boards-share", "0.5"])
    assert train_lobby.board_school(on) == (12, 16, (3,), 0.5)
    # One cap in a tuple is the same lobbies as the cap alone: nothing more is drawn.
    alone = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, board_school=(12, 16, (2,), 1.0))
    assert [(s.final_turn, s.damage_cap) for s in alone] == [(s.final_turn, s.damage_cap) for s in ranged]


def test_make_specs_draws_each_board_school_lobbys_damage_cap() -> None:
    import random

    config = LobbyConfig()
    several = train_lobby.parse_args(["--run-dir", "x", "--school-boards", "12-16", "--school-boards-cap", "1,3,5,game"])
    school = train_lobby.board_school(several)
    assert school == (12, 16, (1, 3, 5, None), 1.0)
    specs = train_lobby.make_specs(config, 400, 4, [], ["heuristic"], 1.0, random.Random(0), seed=5, board_school=school)
    caps = [s.damage_cap for s in specs]
    assert set(caps) == {1, 3, 5, None} and all(60 < caps.count(c) < 140 for c in (1, 3, 5, None))
    assert {s.final_turn for s in specs} == {12, 13, 14, 15, 16}
    # The game's own damage in a school lobby: the lobby's config keeps its caps and ends on the last turn.
    own = next(s for s in specs if s.damage_cap is None).config(config)
    assert own.flat_damage_cap is None and own.damage_caps and own.max_turns in (12, 13, 14, 15, 16)
    for bad in ("0", "1,0", "2,high", ""):
        with pytest.raises(SystemExit):
            train_lobby.board_caps(bad)
    # A checkpoint from before there were several holds the cap as a number.
    assert train_lobby.board_caps(1) == (1,)


def test_train_lobby_runs_a_board_school_iteration(tmp_path) -> None:
    for extra in (
        ["--school-boards", "0"],
        ["--school-boards", "40"],
        ["--school-boards", "16-12"],
        ["--school-boards", "late"],
        ["--school-boards", "6", "--school-boards-cap", "0"],
        ["--school-boards", "6", "--school-boards-share", "0"],
        ["--pure", "--school-boards", "6"],
    ):
        with pytest.raises(SystemExit):
            train_lobby.main(["--run-dir", str(tmp_path / "bad"), "--iterations", "1", "--workers", "0", "--device", "cpu", *extra])
    run = tmp_path / "boards"
    train_lobby.main(
        [
            "--run-dir", str(run), "--iterations", "1", "--games", "2", "--workers", "0", "--device", "cpu",
            "--threads", "1", "--minibatch", "256", "--epochs", "1", "--no-reposition", "--max-steps-per-turn", "12",
            "--school-boards", "4", "--eval-games", "2", "--no-eval-probe", "--no-eval-yardstick",
        ]
    )  # fmt: skip
    (row,) = [json.loads(line) for line in (run / "log.jsonl").read_text().splitlines()]
    assert row["board_games"] == 2 and row["board_stats"] > 0 and row["real_place"] is None and row["turns"] == 4.0
    assert row["board_alive"] == 1.0
    assert "eval" in row
    _, ckpt = checkpoint.load(run / "latest.pt")
    assert ckpt["args"]["school_boards"] == "4" and ckpt["args"]["school_boards_cap"] == "1"


def test_versus_plays_board_school_lobbies() -> None:
    m = _model()
    agent = (dict(m.config), m.state_dict())
    out = ladder.versus(agent, agent, games=2, workers=0, yardstick=None, final_turn=4, damage_cap=1)
    assert out["meta"]["final_turn"] == 4 and out["meta"]["damage_cap"] == 1
    assert out["final_stats"]["a"]["boards"] == out["final_stats"]["b"]["boards"] == 8
    text = ladder.format_versus(out)
    assert "the last turn is 4" in text and "flat damage cap 1" in text and "board stats as turn 4's shopping ends" in text
    assert "final_stats" not in ladder.versus(agent, agent, games=1, workers=0, yardstick=None, config=LobbyConfig(max_turns=3))


def test_versus_seats_one_side_on_any_number_of_a_lobbys_seats() -> None:
    m = _model()
    agent = (dict(m.config), m.state_dict())
    out = ladder.versus(agent, agent, games=3, workers=0, yardstick=None, final_turn=4, damage_cap=1, seats_a=1)
    assert out["meta"]["seats_a"] == 1
    assert out["a"]["seat_games"] == 3 and out["b"]["seat_games"] == 21
    assert all(len(g["a_places"]) == 1 and len(g["b_places"]) == 7 for g in out["lobbies"])
    assert all(sorted(g["a_places"] + g["b_places"]) == list(range(1, 9)) for g in out["lobbies"])
    # Under a damage cap of 1 every seat is alive on the last turn, on either side.
    assert out["final_stats"]["a"]["alive"] == out["final_stats"]["b"]["alive"] == 1.0
    assert "1 of the 8 seats are a's, 7 b's" in ladder.format_versus(out)
    # The default is the 4 seats each of every earlier result, and its header is unchanged.
    even = ladder.versus(agent, agent, games=1, workers=0, yardstick=None, config=LobbyConfig(max_turns=3))
    assert even["meta"]["seats_a"] == 4 and "4 seats each" in ladder.format_versus(even)
    with pytest.raises(ValueError):
        ladder.versus(agent, agent, games=1, workers=0, yardstick=None, seats_a=8)


def test_a_round_robin_counts_a_pair_the_engine_cannot_fight_as_drawn() -> None:
    from collections import namedtuple

    from seaglass_rl import strength

    Fights = namedtuple("Fights", "a_win_rate draw_rate")

    class PanicException(BaseException):
        pass

    class Tavern:
        def __init__(self, wins: float, panics: bool = False) -> None:
            self.wins, self.panics = wins, panics

        def equity_against(self, board, tier, n, base_seed):
            if self.panics:
                raise PanicException("combat")
            return Fights(self.wins, 0.0)

    # The first board always wins as the Tavern and always loses as the bare board of the second,
    # whose own fights panic: 1 and 0.5 for the first, 0 and 0.5 for the second.
    scores = strength.round_robin([Tavern(1.0), Tavern(0.0, panics=True)], [["x"], ["y"]], [1, 1], seed=0)
    assert scores == [0.75, 0.25]

    class Broken:
        def equity_against(self, board, tier, n, base_seed):
            raise KeyboardInterrupt

    with pytest.raises(KeyboardInterrupt):
        strength.round_robin([Broken(), Broken()], [["x"], ["y"]], [1, 1], seed=0)
