"""The late school (`train_lobby --late-from --early-net`): a frozen network plays the early turns
and the learner plays, and learns, only from a given turn (`phases.py`, `ppo.build_batch`)."""

from __future__ import annotations

import json

import numpy as np
import pytest
import torch

from seaglass_rl import checkpoint, packing, phases, train_lobby
from seaglass_rl.play import GameSpec, LobbyConfig, PlayOptions, play_games
from seaglass_rl.ppo import TURN_SCALE, build_batch, late_rows
from seaglass_rl.transformer import EntityTransformer

SMALL = dict(d_model=32, layers=2, heads=2, ff=64, head_dim=32, card_embed_dim=8)
CONFIG = LobbyConfig(players=4, max_turns=6)


def _model(seed: int) -> EntityTransformer:
    torch.manual_seed(seed)
    model = EntityTransformer(seed=seed, value_places=4, **SMALL)
    with torch.no_grad():
        model.actor_out.weight.normal_(std=1.0)
    return model.eval()


def _play(pack: bool):
    specs = [GameSpec(seed=s, controllers=["learner", "heuristic"] * 2) for s in (1, 2)]
    opts = PlayOptions(pack=pack, max_steps_per_turn=12)
    return [t for r in play_games(CONFIG, specs, {"learner": _model(0)}, opts, record=("learner",)) for t in r.trajectories]


def test_select_rows_keeps_the_rows_packed() -> None:
    (tr, *_) = _play(pack=True)
    n = len(tr["actions"])
    rows = np.array([n - 1, 0, 3, 3, n // 2])
    ptr, idx, val = packing.select_rows(tr["num_ptr"], tr["num_idx"], tr["num_val"], rows)
    assert len(ptr) == len(rows) + 1 and ptr[0] == 0 and ptr[-1] == len(idx) == len(val)
    assert np.array_equal(
        packing.unpack_rows(ptr, idx, val, np.arange(len(rows))),
        packing.unpack_rows(tr["num_ptr"], tr["num_idx"], tr["num_val"], rows),
    )
    none = packing.select_rows(tr["num_ptr"], tr["num_idx"], tr["num_val"], np.array([], dtype=np.int64))
    assert list(none[0]) == [0] and len(none[1]) == 0


@pytest.mark.parametrize("pack", [False, True])
def test_a_batch_from_a_turn_on_is_the_whole_batchs_late_rows(pack: bool) -> None:
    trajs = _play(pack)
    full = build_batch(trajs, gamma=1.0, lam=0.95)
    late = build_batch(trajs, gamma=1.0, lam=0.95, first_turn=4)
    keep = late_rows(full["player_vec"].numpy(), 4)
    turns = np.round(full["player_vec"].numpy()[:, 0] * TURN_SCALE)
    assert np.array_equal(keep, turns >= 4) and 0 < keep.sum() < len(keep)
    # The same decisions, with the advantages and returns they have in the whole trajectory.
    for k in ("player_vec", "slot_card_ids", "actions", "old_log_probs", "old_values", "advantages", "returns", "places"):
        assert torch.equal(late[k], full[k][torch.from_numpy(keep)]), k
    rows = np.flatnonzero(keep)
    if pack:
        assert late["packed"] and len(late["num_ptr"]) == len(rows) + 1
        assert np.array_equal(
            packing.unpack_rows(late["num_ptr"], late["num_idx"], late["num_val"], np.arange(len(rows))),
            packing.unpack_rows(full["num_ptr"], full["num_idx"], full["num_val"], rows),
        )
        assert np.array_equal(late["mask_bits"], full["mask_bits"][rows])
    else:
        assert torch.equal(late["slot_num_feats"], full["slot_num_feats"][rows])
        assert torch.equal(late["action_mask"], full["action_mask"][rows])
    # A turn nobody reaches leaves an empty batch, and the first turn leaves the hero pick out.
    assert build_batch(trajs, gamma=1.0, lam=0.95, first_turn=CONFIG.max_turns + 1)["actions"].shape[0] == 0
    assert build_batch(trajs, gamma=1.0, lam=0.95, first_turn=1)["actions"].shape[0] == int((turns >= 1).sum())


def test_train_lobby_runs_a_late_school(tmp_path) -> None:
    early_path, init_path = tmp_path / "early.pt", tmp_path / "init.pt"
    checkpoint.save(early_path, _model(1), args={"max_steps_per_turn": 12})
    checkpoint.save(init_path, _model(2), args={"max_steps_per_turn": 12})
    common = [
        "--iterations", "2", "--games", "2", "--workers", "0", "--device", "cpu", "--threads", "1", "--minibatch", "256",
        "--epochs", "1", "--no-reposition", "--max-steps-per-turn", "12", "--eval-games", "2", "--no-eval-probe",
        "--no-eval-yardstick", "--snapshot-every", "1", "--eval-every", "1", "--players", "4", "--max-turns", "6",
        "--eval-ladder", "heuristic",
    ]  # fmt: skip
    for extra in (
        ["--late-from", "4"],  # no early network
        ["--early-net", str(early_path)],  # no turn
        ["--late-from", "1", "--early-net", str(early_path)],  # the early network would play nothing
        ["--late-from", "7", "--early-net", str(early_path)],  # past the lobby's last turn
        ["--late-from", "4", "--early-net", str(early_path), "--explore-cards", "0.02"],
    ):
        with pytest.raises(SystemExit):
            train_lobby.main(["--run-dir", str(tmp_path / "bad"), *common, *extra])

    # With no --init the learner starts as the early network: the run's network is that network.
    run = tmp_path / "late"
    train_lobby.main(["--run-dir", str(run), *common, "--late-from", "4", "--early-net", str(early_path), "--anneal-lr"])
    rows = [json.loads(line) for line in (run / "log.jsonl").read_text().splitlines()]
    assert len(rows) == 2 and all(r["steps"] > 0 for r in rows)
    early, _ = checkpoint.load(early_path)
    for name in ("snapshots/iter_00001.pt", "latest.pt"):
        model, ckpt = checkpoint.load(run / name)
        assert isinstance(model, phases.PhaseNets) and model.turn == 4
        assert ckpt["args"]["late_from"] == 4 and ckpt["args"]["early_net"] == str(early_path)
        # The early network is as it was; the late one has learned from it.
        for k, v in early.state_dict().items():
            assert torch.equal(model.early.state_dict()[k], v), k
        assert any(not torch.equal(model.late.state_dict()[k], v) for k, v in early.state_dict().items())
    # The optimizer holds the late network alone.
    _, ckpt = checkpoint.load(run / "latest.pt")
    (group,) = ckpt["optimizer_state"]["param_groups"]
    assert len(group["params"]) == len(list(early.parameters()))

    # It resumes as that run, and only as that run.
    train_lobby.main(["--run-dir", str(run), *common, "--late-from", "4", "--early-net", str(early_path), "--resume", str(run / "latest.pt")])
    resumed, ckpt = checkpoint.load(run / "latest.pt")
    assert ckpt["iteration"] == 4 and isinstance(resumed, phases.PhaseNets)
    for k, v in early.state_dict().items():
        assert torch.equal(resumed.early.state_dict()[k], v), k
    with pytest.raises(SystemExit):
        train_lobby.main(["--run-dir", str(run), *common, "--late-from", "5", "--early-net", str(early_path), "--resume", str(run / "latest.pt")])
    with pytest.raises(SystemExit):
        train_lobby.main(["--run-dir", str(run), *common, "--late-from", "4", "--early-net", str(early_path), "--resume", str(init_path)])

    # --init is the learner's start: a plain network, or the late half of another late school's.
    init, _ = checkpoint.load(init_path)
    for source, late in ((init_path, init), (run / "snapshots" / "iter_00001.pt", checkpoint.load(run / "snapshots" / "iter_00001.pt")[0].late)):
        out = tmp_path / f"from_{source.stem}"
        train_lobby.main(
            ["--run-dir", str(out), *common[2:], "--iterations", "1", "--lr", "0", "--late-from", "3",
             "--early-net", str(early_path), "--init", str(source)]
        )  # fmt: skip
        model, _ = checkpoint.load(out / "latest.pt")
        assert model.turn == 3
        # At a learning rate of zero the learner is still what it started as.
        for k, v in late.state_dict().items():
            assert torch.equal(model.late.state_dict()[k], v), k
        for k, v in early.state_dict().items():
            assert torch.equal(model.early.state_dict()[k], v), k
