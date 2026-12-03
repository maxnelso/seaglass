# Neural Opponents: Near-Term Sprint

*Written 2026-11-21. Measurements were taken at commit `711794e` in a 4-core Linux container with CPU PyTorch, on the default Solo lobby.*

This is the working plan for making the neural opponents stronger.

- [Section 1](#1-aims-and-decisions) states the aims and the decisions that scope the sprint.
- [Section 2](#2-the-sprint) is the sprint: five stages, each with a gate, and a sixth added by the [review after Stage 4](review-2026-11-27.md).
- [Section 3](#3-why-this-order-the-critique) is the critique of the current approach that the plan answers.
- [Section 4](#4-measurements) holds the measurements, and [Section 5](#5-caveats) says how far to trust them.

## 1. Aims and Decisions

The project goals are in the [top-level README](../README.md#project-goals). These decisions scope the sprint.

| Question | Decision |
| :--- | :--- |
| What comes first? | Strength. Difficulty levels and play-style variety are not goals. Speed at play time is welcome later and is not required now. |
| What is the objective? | Linear in placement: one point per opponent beaten, 7 for 1st down to 0 for 8th. |
| Which mode? | Solos on one fixed patch. Duos and patch updates come later. |
| What is the target design? | AlphaZero-style: learned policy and value, self-play, and a search designed by researchers. No hand-written play rules and no hand-engineered features at the level of single cards or situations. |
| What about the hand-written bots? | They keep their own utilities and stay as they are. They are opponents to bootstrap from and fixed points to measure against. |
| What hardware? | An Apple-silicon Mac for now. The CUDA path must keep working for other machines. |
| Is `bots/` protected? | No. It can change on this fork, and anything needed later can be recovered from git history. |

The existing PPO reward already matches the objective. `play.placement_reward` gives +1 for 1st down to -1 for 8th, which is `2 * points / 7 - 1`.

Reports use average place, where 4.5 is level and lower is better. Average points are 8 minus the average place.

## 2. The Sprint

Each stage has a gate. A later stage should not start until the gate before it passes, except Stage 3, which runs alongside Stages 1 and 2.

| Stage | Deliverable | Gate |
| :--- | :--- | :--- |
| 1. Measure | One command that rates any agent on a fixed ladder | Two runs of the same agent agree within the stated interval |
| 2. Fix the learner, then scale | New PPO defaults and one run of 100,000 games or more | A pure network beats 9kgamerbot at milliseconds per decision |
| 3. Raise throughput (parallel) | Observation encoding out of Python, batched inference | 5 times more games per core, with 10 times as the target |
| 4. Search inside the turn | Policy-guided search scored by the learned critic | Search plus net beats the net alone, then the distilled net beats the old net |
| 5. Freeze `bots/` | A pinned reference opponent, useful ideas ported to `rl/` | No hand-written card knowledge in the training path |
| 6. Teach the late game | A human yardstick on the ladder, then a network trained in lobbies that reach the late game | With no forced leveling, the network levels and wins more against human winner boards |

### Stage 1: Build the Measuring Instrument

Every later choice depends on telling a real gain from noise, and the current evaluation cannot do that. The trainer checks itself on 96 games, which is good to about ±0.45 places at two sigma.

Build one command that rates any agent, and use it for every claim. `seaglass_rl.evaluate` and `play.Player` already do most of the work.

- **Fast ladder.** Seat the agent in 2 of 8 seats, with two each of `9kgamerbot`, `9kgamerbot-tempo` and `heuristic`. Play 500 lobbies on fixed seeds with shuffled seats. That is 1,000 seat-games and about ±0.15 places at two sigma.
- **Slow ladder.** Add one `sovereign` seat and play about 100 lobbies. SovereignBot costs 30 to 50 seconds of CPU per game, so run this rarely.
- **Pin the anchors.** The ladder bots must not change between runs. Record the commit with every result.
- **Report** average place with its standard error, top-4 rate and first-place rate. Also report behaviour by turn: Tavern tier, Gold left unspent and actions taken.
- **Add a per-turn probe.** Fight each end-of-turn board against a frozen library of reference boards for the same turn, and report the win rate by turn. The combat simulator runs about 40,000 fights per second on one core, so this is nearly free.
- **Raise the trainer's own check.** `train_lobby --eval-games` defaults to 96 against seven HeuristicBots. Point it at the fast ladder instead.

The probe matters because placement arrives once per game and is noisy. Board strength by turn is a far denser signal, and it shows directly whether an agent is trading early strength for late strength.

**Gate.** Two runs of the same agent on different seeds agree within the stated interval. The rule-bot order from [Section 4](#4-measurements) reproduces.

#### Stage 1 Result (2026-11-21): the gate passes

The instrument is `python -m seaglass_rl.ladder` (`rl/seaglass_rl/ladder.py`, `probe.py`), described in the [`rl` README](../rl/README.md#rating-agents-ladderpy). `train_lobby` now rates itself on the fast ladder. The result files are in [`results/stage1/`](results/stage1/), taken at commit `2004905`, engine build `34fd1ee4a7df`, on the Mac mini's CPU with 2 to 3 worker processes. A fast-ladder rating took 8 seconds for a rule bot and 24 seconds for the MLP.

Two seeds of the same agent agree. The ± figures are one standard error, clustered by lobby. The difference column is at two sigma.

| Agent on the fast ladder | Seed 5,000,000 | Seed 5,500,000 | Difference |
| :--- | :--- | :--- | :--- |
| HeuristicBot | 5.06 ± 0.06 | 5.08 ± 0.06 | -0.03 ± 0.17 |
| 9kgamerbot | 4.32 ± 0.07 | 4.34 ± 0.08 | -0.02 ± 0.20 |
| Clone of HeuristicBot (60 games, MLP) | 5.88 ± 0.05 | 5.88 ± 0.06 | -0.00 ± 0.15 |

The rule-bot order reproduces. Rating `random` seats two each of four bots, the composition of the 400-lobby ranking in [Section 4](#how-the-rule-bots-rank). The anchors in that run came out at 3.04, 3.20 and 4.28 for 9kgamerbot, 9kgamerbot-tempo and HeuristicBot, against 3.13, 3.13 and 4.29 there. Random placed 7.48, against 7.46.

| Agent on the fast ladder | Average place | Top 4 | First |
| :--- | :--- | :--- | :--- |
| 9kgamerbot-tempo | 4.14 ± 0.07 | 56% | 14% |
| 9kgamerbot | 4.32 ± 0.07 | 54% | 16% |
| HeuristicBot | 5.06 ± 0.06 | 40% | 3% |
| Clone of HeuristicBot | 5.88 ± 0.05 | 23% | 3% |
| Random | 7.48 ± 0.01 | 0% | 0% |

The slow ladder took 12 minutes for 100 lobbies on 3 workers, about 21 seconds of CPU per lobby. Its file is marked dirty only because this document was being edited during the run. SovereignBot placed 1.27 ± 0.07 with 81% firsts, against 1.40 in the 48-lobby table of [Section 4](#how-the-search-bots-rank). 9kgamerbot as the agent placed 5.21 ± 0.15, and the anchors 4.71 to 5.31. So the slow ladder spends most of its resolution on SovereignBot's dominance, and it will only matter once an agent is near the top of the fast ladder.

Pairing two agents on the same seeds barely narrows the interval. 9kgamerbot against HeuristicBot is -0.73 ± 0.17 at two sigma paired and ± 0.18 unpaired. Once the agent's own play differs, a shared seed shares little luck, so the 500-lobby size is what buys the precision.

The probe shows each bot's curve, and it reproduces to within 0.02 across seeds. It is the win rate of the agent's end-of-turn board against 32 reference boards from the same turn.

| Probe by turn | 2 | 4 | 6 | 8 | 10 | 12 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| HeuristicBot | 0.46 | 0.63 | 0.59 | 0.46 | 0.34 | 0.32 |
| 9kgamerbot | 0.45 | 0.19 | 0.31 | 0.65 | 0.59 | 0.59 |
| 9kgamerbot-tempo | 0.45 | 0.51 | 0.55 | 0.54 | 0.47 | 0.49 |
| Clone of HeuristicBot | 0.37 | 0.45 | 0.41 | 0.32 | 0.29 | 0.34 |

HeuristicBot is strongest on turns 4 to 6 and fades. 9kgamerbot gives up board strength on turns 4 to 6 and is the strongest from turn 8. That is the tempo-against-greed trade the probe was meant to show. The clone is weaker than its teacher on every turn, which fits its deficit of 0.8 places.

### Stage 2: Fix the Learner's Defaults, Then Run It at Scale

The PPO pipeline in `rl/` is the right base. Its defaults push it toward buying stats every turn, and its runs are far too short. Change the defaults in one pass, then spend the compute on a single long run.

| Change | Where | Why |
| :--- | :--- | :--- |
| Apply λ once per turn, and set the per-turn γ to 1 | `ppo.gae`, `train_lobby --gamma` | Today λ = 0.95 decays per action, so credit halves every one to three turns. A level-up on turn 5 gets almost no credit for a win on turn 12. `architect/train_fast_dist_ppo.py` has a turn-level version. |
| Replace the scalar critic with an 8-way placement distribution | `model.py`, `transformer.py`, `ppo.py` | It is a better-conditioned target, and the linear value is its expectation. The Architect trainers have one, but with first-place-heavy atoms. Use linear atoms here. |
| Turn off stat-sum shaping | `train_lobby --shaping` (default 0.3) | The potential is a log of summed Attack and Health. It is blind to Deathrattles, auras and scaling, and it rewards stats now. If shaping is still needed, use the Stage 1 probe as the potential. |
| Take positioning out of the policy | `train_lobby --no-reposition`, plus a solver in the environment | The simulator can score a board order exactly. `bots/seaglass_bots/sovereign_positioning.py` already does this. |
| Use a stronger warm start | `pretrain.py` | It clones HeuristicBot today. 9kgamerbot is a full place better and plays 13 games per second. SovereignBot is about four places better again but slow, so use it for a smaller dataset and to relabel the learner's own states. |
| Widen the league | `train_lobby --p-heuristic`, `--pool-size` | Keep both 9kgamerbot variants in the field permanently. Sample past snapshots from the whole history, not only the last ten. |
| Add an auxiliary head for future board strength | model and loss | It gives the network a reason to represent scaling before the placement signal can teach it. |
| Pick the model by a matched run | `train_lobby --model` | The entity transformer scores each action from the card it touches, so it should generalise better than the flat MLP. Test that on the ladder before making it the default. |

Then make one run of 100,000 to 1,000,000 games. At the speed measured here, 100,000 games take about ten hours on four cores, so the low end is possible today.

The warm start and the rule-bot opponents are scaffolding. Once this stage passes its gate, repeat the run with `train_lobby --pure` and no warm start. That run is the check that the method works with no hand-written play at all.

**Gate.** A pure network, with no search, beats 9kgamerbot on the fast ladder.

#### Stage 2 Progress (2026-11-21): the gate passes on short runs, and the long run is next

The changes are in. Each one is a flag, and `rl/README.md` lists the flags that restore the old behaviour.

| Change | Status |
| :--- | :--- |
| λ once per turn, γ = 1 | Done: `--lam-per turn` and `--gamma 1` are the defaults. |
| 8-way placement critic, linear atoms | Done for the MLP and the transformer: `--value-head placement`, the default. Old scalar checkpoints still load. |
| Shaping off | Done: `--shaping 0`. |
| Positioning out of the policy | `--no-reposition` plus `--auto-position`, a budgeted search with the combat simulator that names no cards. It measured no gain, so it is off by default (below). |
| Stronger warm start | Done: `pretrain --teacher 9kgamerbot` is the default, with the trainer's move-rule flags. |
| Wider league | Done: both 9kgamerbots stay in the field (`--bots`, `--p-bot 0.3`), and snapshots come from the whole history (`--pool-recent 4 --pool-history 4`). |
| Auxiliary head for future board strength | Built: `--aux-coef` predicts the probe score 0, 2 and 4 turns ahead. Off by default until an A/B run. |
| Model chosen by a matched run | Done on a short run: the entity transformer wins by 1.7 places (below). |

The result files are in [`results/stage2/`](results/stage2/). All runs are on the Mac mini's CPU with 3 workers. The ± figures are one standard error.

**The warm start.** A clone of 9kgamerbot from 150 lobbies places 5.07 ± 0.07 on the fast ladder. The HeuristicBot clone from Stage 1 places 5.88. Two settings mattered.

| Clone of 9kgamerbot, 150 lobbies | Held-out action accuracy | Fast ladder |
| :--- | :--- | :--- |
| 4 epochs, critic trained | 74% | 6.03 ± 0.06 |
| 12 epochs, critic trained | 78% | 5.22 ± 0.06 |
| 12 epochs, critic untrained and zeroed | 77% | 5.07 ± 0.07 |

The cloned critic memorises each game's outcome. Every decision of a game shares its final place, so the old split by decision hid this. On whole held-out games its place cross-entropy rose from 2.17 after one epoch to 7.1 after twelve, against 2.08 for a uniform guess. PPO from that clone started with a value loss of 5.0, and its ladder place got worse, to 5.63 at iteration 25, before it recovered. `pretrain` now holds out whole games and, by default, leaves the critic untrained with its last layer zeroed. Memory caps the clone at about 150 lobbies: 157,000 decisions took a peak of 8 GB. Stage 3's packed storage would lift that cap.

**Positioning by search.** The 12-epoch clone placed 5.22 without `--auto-position`, 5.21 with it, and 5.25 with a search 16 times larger: 8 opponent boards, 8 fights each and 48 orders a turn. The moves were applied, about one a turn, and changed the outcome of 475 of 500 lobbies, but not the average. At this level of play, board order is not where the places are.

**A short PPO run passes the gate.** From the 12-epoch clone, with the new defaults, `--no-reposition` and `--lr 1e-4`, 150 iterations of 64 lobbies (9,600 games) took 34 minutes. The trainer's own fast-ladder check:

| Iteration | 25 | 50 | 75 | 100 | 125 | 150 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Average place | 5.63 | 4.87 | 4.28 | 4.00 | 3.82 | 3.74 |

On a fresh seed the iteration-150 network places 3.82 ± 0.06. 9kgamerbot on the same seed places 4.34 ± 0.08. The paired difference is -0.52 ± 0.18 at two sigma, z = -5.7. The network plays without search, so this meets the gate as written. It was still improving by about 0.1 places every 25 iterations.

Its style is narrow. Its mean Tavern tier reaches 3.8 by turn 8 and stays there, and from turn 9 it rolls 4 to 7 times a turn. The anchors reach tier 5.5 to 6. Its probe is 0.60 to 0.74 from turn 6 to turn 11 and fades to about 0.5 after turn 12. That is a tempo strategy that out-tempos the rule bots. Whether it holds against stronger play is what the long run, the slow ladder and the `--pure` repeat should show.

Speed: an iteration took 7 seconds at the start and 13 seconds by iteration 150, as games got longer and snapshots took opponent seats. The update was 40% to 60% of it.

**The transformer is far stronger.** The matched run cloned 9kgamerbot into the default entity transformer (64 wide, 3 layers) the same way, then ran the same 150 iterations. Its clone already placed 4.82 ± 0.07, against 5.07 for the MLP clone. After PPO:

| Iteration | 25 | 50 | 75 | 100 | 125 | 150 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Transformer | 3.48 | 2.66 | 2.44 | 2.22 | 2.18 | 2.04 |
| MLP | 5.63 | 4.87 | 4.28 | 4.00 | 3.82 | 3.74 |

The MLP run started from the clone whose critic had memorised its games, so the first 25 iterations are not a fair match. The gap at iteration 150 is too large for that to explain.

On a fresh seed the iteration-150 transformer places 2.08 ± 0.04, with 94% top 4 and 40% firsts. On the slow ladder it places 2.88 ± 0.08, second to SovereignBot at 1.55 ± 0.11, and well clear of the rule bots at 5.46 to 6.03. With 9kgamerbot in the agent seats SovereignBot placed 1.27 and took 81% of firsts; against the network it took 69%.

Its play differs from the MLP's. It often skips the turn-2 level, buying a second minion instead, and its probe on turn 2 is 0.78. It reaches a mean Tavern tier of 4.0 by turn 9 and keeps levelling, to 5.9. Its probe stays between 0.68 and 0.86 from turn 6 on, so it is not trading late strength for early strength.

It costs more to train. On 3 CPU threads its update took 20 to 32 seconds an iteration against 4 to 7 for the MLP, and the 150 iterations took 79 minutes. At that rate 100,000 games take about 14 hours on the CPU. The GPU gave the 64-wide transformer no speed-up in an earlier test, so that needs measuring before the long run.

**The long run.** On 2026-11-22 the transformer run continued from iteration 150 on 6 CPU cores. With the learning rate at 1e-4 it peaked at iteration 300, at 1.91 on the trainer's check, then slipped to 2.12 at 350 and 2.17 at 400. Head to head, iteration 400 lost to iteration 300, 4.63 against 4.37. So the run restarted from the iteration-300 snapshot at 5e-5, annealed linearly to 0 over 300 more iterations. That part used the Rust encoder and packed trajectories: about 32 seconds an iteration, 4 of them playing. It took 2 hours 51 minutes.

| Iteration | 150 | 300 | 375 | 450 | 525 | 600 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Fast ladder, trainer's check | 2.04 | 1.91 | 1.85 | 1.85 | 1.80 | 1.79 |

The final network has seen 38,400 games along its line (600 iterations of 64), not the 100,000 planned: the transformer's update is the bottleneck on the CPU.

| Iteration-600 network | Result |
| :--- | :--- |
| Fast ladder, fresh seed | 1.79 ± 0.03, 98% top 4, 46% firsts (iteration 150: 2.08) |
| Slow ladder | 2.11 ± 0.06, with SovereignBot at 2.29 ± 0.14 (iteration 150: 2.88, SovereignBot 1.55) |
| Head to head with iteration 300 | 4.05 ± 0.06 against 4.95 |
| Head to head with iteration 150 | 3.72 ± 0.06 against 5.28 |

The network is now level with SovereignBot on the slow ladder, within the interval and slightly ahead, with no search and no hand-written knowledge. SovereignBot costs about 20 seconds of CPU a game; the network takes milliseconds a decision.

Its style moved again. It levels slowly, with a mean tier of 3.0 at turn 8 and 4.1 at turn 12, and from turn 7 it rolls 2 to 4 times a turn at low tiers. Its probe is 0.87 to 0.94 from turn 8 on. The anchors reach tier 5.5 by turn 10.

Lesson for later runs: anneal the learning rate. At a constant 1e-4 the policy drifted after about 300 iterations.

**More games (2026-11-23).** The run continued from iteration 600 on 6 CPU cores.

- **The first try drifted.** The learning rate restarted at 5e-5, annealed again. Head to head against iteration 600, iteration 700 lost 4.61 to 4.39 and iteration 800 lost 4.63 to 4.37. The trainer's check slipped from 1.79 to about 1.9. So it was stopped after 200 iterations.
- **The second try held.** It restarted from iteration 600 at 2e-5, annealed to 0 over 770 iterations, with rule bots in 15% of opponent seats instead of 30%. The bots now place about 5.5, so many bot seats mostly teach the network to exploit weak play. Iteration 700 was level with 600 head to head (4.47 against 4.53), and the run took 5 hours 16 minutes.

| Iteration | 600 | 700 | 900 | 1100 | 1300 | 1370 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Fast ladder, trainer's check | 1.79 | 1.79 | 1.76 | 1.75 | 1.72 | 1.71 |

The iteration-1370 network has seen 87,680 games along its line.

| Iteration-1370 network | Result |
| :--- | :--- |
| Fast ladder, fresh seed | 1.75 ± 0.03, 98% top 4, 47% firsts (iteration 600: 1.79) |
| Slow ladder | 2.21 ± 0.08, with SovereignBot at 2.21 ± 0.12 (iteration 600: 2.11 against 2.29) |
| Head to head with iteration 600 | 4.20 ± 0.06 against 4.80 |

Head to head it is clearly stronger. The two slow-ladder runs (100 lobbies each) agree within their intervals: the network and SovereignBot are level.

Lesson: once a run has annealed, continue it at a much lower learning rate, and check snapshots head to head every 100 iterations or so. The fast ladder is too close to its floor to show drift.

Still to do in this stage: the `--pure` repeat and the A/B test of the auxiliary head (built, off by default: `--aux-coef`).

### Stage 3: Raise Throughput (in Parallel)

The engine is fast and the Python around it is slow. Engine calls take about 3% of rollout time. Building the observation in Python takes 43% to 59%.

Device selection is already done. Since `f425ecd` the gradient update runs on MPS or CUDA through `rl/seaglass_rl/device.py`, and self-play stays on CPU workers. On MPS the update of a 224-wide, 6-layer transformer runs about twice as fast, and the small default models gain little.

What remains is the rollout path.

- **Move observation encoding and the legal-action mask out of Python.** `features.encode_observation` and `actions.action_mask` should write straight into NumPy buffers from Rust. Test the result for exact parity with the Python encoder.
- **Step many lobbies per call** and run the network once per batch of decisions.
- **Store observations packed.** The dense format costs 40 KB per decision and is over 97% zeros. The documented 400-game pretrain ran out of memory in a 15 GB container because of it.

The README's rule is that Rust never hardcodes a neural network feature. To keep that true for the engine, put the encoder in a separate crate or module that depends on the engine. Where it lives is an open design point for the maintainers.

The gate is 5 times because of where the time goes. Removing encoding, masking and packing from Python leaves about 30% of today's cost. Batched inference and multi-lobby stepping are what take it toward 10 times.

**Gate.** Network rollouts run at 5 times today's games per core, from a baseline of 3.6 games per second with the MLP.

#### Stage 3 Result (2026-11-22): done at about 2x

James called this stage done on 2026-11-22. The 5x gate is not met, for the reasons below. The forward pass is where later speed-ups should come from.

Three of the items are in.

- **The encoder and the mask are in Rust.** `seaglass.Encoder` lives in the Python-bindings layer (`engine/src/python/encode.rs`), not in the game logic. Python still owns the layout: `features.py` passes in the vocabularies, the action table and every offset, and the Rust side holds only the formulas. Its output is bit-identical to `features.encode_observation` and `actions.action_mask` over 17,815 checked decisions, Solo and Duos. One call takes 8 µs against 86 µs in Python. `PlayOptions(rust_encoder=False)` keeps the Python path, which stays the reference.
- **Trajectories are packed.** The slot features travel as their nonzeros (about 109 a decision), the mask as bits and the card ids as uint16. That is 1.5 KB a decision against 21.5 KB, and the encoder hands the nonzeros over directly. Cloning a bot on 40 games peaked at 0.9 GB instead of 2.7 GB, and a 16-lobby rollout process at 0.4 GB instead of 1.1 GB.
- **The baseline moved.** This Mac is about 2.5 times faster per core than the container the baseline came from, so the comparisons below are against the Python path on the same Mac. Each is one core with 8 recorded seats.

| Policy | Python encoder, dense | Rust encoder, packed | Speed-up |
| :--- | :--- | :--- | :--- |
| Transformer, 64 wide, 3 layers | 2.2 games/s | 3.8 to 4.2 games/s | about 1.8x |
| MLP, 256 wide | about 9 games/s (fresh weights) | 13.4 to 13.9 games/s (cloned weights) | about 2.5x |

The MLP figures come from different weights, because a fresh network loses fast and plays shorter games, so treat that row as approximate.

Batched multi-lobby stepping is not done, and it cannot reach 5x. The network's forward pass is now the largest cost: 43% of an MLP rollout and 42% of a transformer one. The batches are already about 100 decisions wide, because `play_games` runs every lobby in a worker in lockstep. What is left outside the network is about a third of the time.

Training is also not rollout-bound now. A transformer iteration of 64 lobbies spends about 6 seconds playing and 30 seconds in the update, and more CPU threads did not shorten the update. So the next speed-up for training is in the update: the GPU when it is free, larger minibatches, or fewer epochs. More rollout speed would not help much.

### Stage 4: Add Search Only Where the Simulator Is Exact

Search pays when the model of the world is exact. In this game that means combat and the rest of the current turn. The future shop is hidden and random, so deep multi-turn search mostly measures its own guesses.

The ladder shows what search inside the turn is worth. SovereignBot's search with a hand-written evaluator finished about four places ahead of the best rule bot. This stage keeps that strength while a learned critic replaces the hand-written evaluator.

- Ship the positioning solver as part of the environment, from Stage 2.
- Add policy-guided search within a turn. Score each line with the learned placement critic at the start of the next turn.
- Once the critic has seen at least 100,000 games, use the search as the teacher. The Gumbel-style targets in `architect/gumbel_az.py` are the right tool.
- Keep `belief_tavern` as the only way search sees the future. It is what keeps the search honest about hidden information.

This is the AlphaZero loop the repo is already reaching for. The difference is that the value function is learned from enough games first, and every step is judged on the ladder. Search comes after Stages 1 to 3 because it needs their critic and their speed.

**Gate.** Search plus net beats the net alone, outside the interval. Then the net distilled from that search beats the previous net.

#### Stage 4 Progress (2026-11-22): the first half of the gate passes

`rl/seaglass_rl/search.py` searches a shopping decision with Gumbel sequential halving at the root:
- **Candidates.** The top 8 actions by the policy's logits (Gumbel noise off for play) are the candidates.
- **Lines.** Each candidate is continued by the policy in belief Taverns (`LobbyGame.belief_tavern`: the player's own state with a belief pool, so the search never sees the true hidden pool) until the policy ends its turn. That is 16 lines a decision in all, with the same seeds across candidates.
- **Scoring.** A line is scored by the placement critic on its end-of-turn observation. There is no combat, no future turn and no card knowledge.
- **Targets.** It also returns the completed-Q policy target, for distillation later.

`ladder.versus` seats two agents in 4 seats each and measures them against each other.

| Head to head, 200 lobbies | Average place |
| :--- | :--- |
| Iteration-600 network with search | 4.12 ± 0.06 |
| The same network without search | 4.88 ± 0.06 |

Search adds 0.76 places against the same network, well outside the interval. It costs about 7 seconds of CPU per searching seat per game, against well under a second without it, so it is a teacher and an evaluator, not a default.

Not done yet:
- **Ratings with search.** The search has not been rated on the slow ladder or the fast ladder.
- **Its knobs.** The candidates, lines, temperature and the σ scale (`c_visit` 50) are untuned.
- **Distillation works, but does not pass yet.** See the first try below.

#### Stage 4, First Distillation (2026-11-23): no gain yet

`distill.py` is expert iteration done offline. It plays lobbies where some seats search, records what the search preferred, and fine-tunes the network toward it.

- **The run.** The teacher was the iteration-1370 network (87,680 games). It searched in 2 seats of each of 2,000 lobbies, with Gumbel noise at the root, against copies of itself without search. That gave 806,481 recorded decisions, 747,341 of them searched, and took 53 minutes on 8 CPU workers. Each student fine-tuned for 2 epochs, about 4 minutes, on three terms: cross-entropy to the search's improved policy, the placement critic, and a KL anchor (0.1) to the teacher.
- **The students barely moved.**

| Student | Held-out policy cross-entropy | Top action agrees with search | KL to teacher | Head to head with teacher, 400 lobbies | Fast ladder |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Teacher, for reference | 0.561 | 89.7% | 0 | 4.50 by definition | 1.75 |
| lr 3e-5 | 0.558 | 89.6% | 0.004 | 4.45 ± 0.05 | 1.73 |
| lr 1e-4 | 0.560 | 89.2% | 0.008 | 4.46 ± 0.04 | 1.74 |

Both students edge the teacher by about 0.05 places, inside the interval. So the second half of the gate has not passed.

What this says:
- **The network and the search mostly agree.** Its top action is the search's top action on 90% of searched decisions, so the targets carry about 10% of new information.
- **The disagreements didn't transfer.** On held-out games the students never matched the search's choice more often than the teacher did. A likely reason: with 16 lines a decision, the search's verdict on close calls is noisy. Its 0.76-place edge in play may come from many small improvements that are hard to learn one decision at a time from 750,000 examples. That is a guess, and the next tries test it.

Two follow-ups ran the same night. Neither moved the result.

| Student | Held-out agreement with search (teacher's) | Head to head with teacher, 400 lobbies |
| :--- | :--- | :--- |
| Harder training: lr 3e-4, 4 epochs, no anchor | 88.1% (89.7%) | 4.45 ± 0.05 |
| Harder training: lr 1e-3, 4 epochs, no anchor | 86.4% (89.7%) | 4.52 ± 0.04 |
| Cleaner targets: 64 lines a decision, 500 lobbies, lr 3e-5 | 89.7% (89.9%) | 4.51 ± 0.05 |
| Cleaner targets: 64 lines a decision, 500 lobbies, lr 1e-4 | 88.9% (89.9%) | 4.46 ± 0.05 |

- **Harder training overfits.** It moves the students further, with a KL to the teacher of up to 0.06. Their agreement with search on unseen games falls instead of rising, and the critic's held-out loss grows.
- **More lines change little.** With 64 lines, the network still agrees with the search on 90% of decisions, and the students learn no more from the rest.
- **So noise in the targets is probably not the main problem.** The more likely limit is the student. The search computes each turn's consequences exactly in a simulator. The network is a 0.18M-parameter transformer that has to guess them in one forward pass, and it may not have the capacity to represent what the search adds.

Next tries:
- **A bigger student.** For example 128 wide and 4 layers (about 1M parameters), cloned from the current network, then trained on the search's targets and PPO. This is where the GPU earns its keep: an earlier test found MPS 2x faster than the CPU for a 224-wide, 6-layer transformer.
- **Distil inside PPO.** Act with search in a fraction of the training seats, so PPO learns from the better games, and add the search policy as an extra loss on those decisions.
- **Keep the search at play time.** At about 7 seconds of CPU per seat per game (50 to 100 ms a decision), the network plus search is already affordable as an opponent. That is the AlphaZero design anyway: the network guides the search, and the search plays.

#### Stage 4, a Bigger Student (2026-11-24)

`distill train --student 128,4,4,256` trains a fresh entity transformer, 128 wide and 4 layers, with 0.70M parameters, 4 times the teacher's. It is trained on both overnight data sets: about 1M decisions from 2,500 lobbies. There are three terms: the search's targets, the teacher's own policy (the anchor at weight 1.0, here acting as distillation), and the final places. It ran 8 epochs of about 5 minutes each on 6 CPU threads.

| | Held-out agreement with search | KL to teacher | Head to head with teacher, 400 lobbies | Fast ladder |
| :--- | :--- | :--- | :--- | :--- |
| Teacher (0.18M) | 89.3% | 0 | 4.50 by definition | 1.75 |
| Student (0.70M), epoch 8 | 84.1% | 0.063 | 4.54 ± 0.05 | 1.75 |

- **Almost the teacher, from scratch.** The student plays almost as well as the teacher, inside the interval, after one pass of supervised training. But it learned neither the teacher's policy exactly nor the search's refinements: its agreement with search is lower than the teacher's.
- **Its critic memorised the games.** Held-out value cross-entropy was best at epoch 2 (1.62) and reached 2.79 by epoch 8. With only 2,500 lobbies' outcomes, a fresh critic learns which game it is in, as the cloned critics did in Stage 2. It doesn't matter for play without search, but it would mislead search and PPO.
- **So this doesn't settle the capacity question.** A fresh student is limited by data before capacity.

**With the critic distilled too** (`--value-target teacher`, 6 epochs), the student's critic now learns the teacher's place distribution instead of the outcomes. Its held-out loss fell every epoch, to 1.58. The student ends level with the teacher head to head, 4.50 against 4.50 over 400 lobbies, at 85.0% agreement with search and a KL to the teacher of 0.053. On the fast ladder it places 1.72, against the teacher's 1.75. That makes it a sound starting point: a network 4 times larger, as strong as the old one, with a healthy critic, after 30 minutes on the CPU.

Next:
- **The real test of capacity.** Continue the bigger student with PPO, matched against the small network's own continuation. That is a long run, and it is where the GPU would help.

#### Stage 4, the Capacity Test (2026-11-24)

The test was two matched PPO continuations from iteration 1370, run side by side with both updates on the GPU:
- **Big:** the distilled 0.70M student.
- **Small:** the 0.18M network it was distilled from.
- **Same for both:** 500 iterations (32,000 games each), lr 2e-5 annealed to 0, 15% rule-bot seats, the same league history and fresh optimizer state. Sharing the GPU, the big run took about 60 seconds an iteration and the small one about 40. Both finished in about 7 hours.

| | Big (0.70M) | Small (0.18M) |
| :--- | :--- | :--- |
| Head to head, the two finals, 800 lobbies | 4.55 ± 0.03 | 4.45 ± 0.03 |
| Final against its own start, 400 lobbies | 4.43 against 4.57 | 4.46 against 4.54 |
| Slow ladder (SovereignBot in the same lobbies) | 2.16 ± 0.06 (2.12) | 2.21 ± 0.08 (2.22) |
| Fast ladder, trainer's check at the end | 1.73 | 1.71 |

**The bigger network did not pull ahead.** The finals are level head to head, with the small one marginally ahead. Each improved a little on its own start, inside the interval. At this training budget, the network's size is not what limits strength, so a bigger student isn't the route to distilling the search either. The search's measured gain (0.76 places at play time) remains the clearest one.

Next:
- **Improve the search itself.** First tune its knobs with short head-to-head runs. Then score lines at the start of the next turn, with this turn's combat simulated against sampled opponent boards (see "Later: Search Beyond the Turn").

#### Stage 4, Tuning the Search and Looking Past the Turn (2026-11-26)

Each variant searched in 4 seats of 400 lobbies against the iteration-1870 network without search in the other 4, on the same seeds. The table gives the searching side's average place (the network alone is 4.5 minus the gap, about 4.8 to 4.9). The difference column is paired by lobby against the default, at two sigma. Lower is better.

| Variant | Searching side | Against the default |
| :--- | :--- | :--- |
| Default: 8 candidates, 16 lines, line temperature 1, `c_visit` 50 | 4.125 | — |
| 32 lines | 4.138 | +0.013 ± 0.110 |
| 4 candidates | 4.195 | +0.070 ± 0.111 |
| 16 candidates, 32 lines | 4.227 | +0.102 ± 0.110 |
| Smaller σ scale (`c_visit` 10) | 4.274 | +0.149 ± 0.111 |
| Larger σ scale (`c_scale` 2) | 4.085 | -0.040 ± 0.111 |
| Larger σ scale, line temperature 0.5 | 4.084 | -0.041 ± 0.111 |
| Line temperature 0.5 | 4.113 | -0.012 ± 0.111 |
| Greedy lines (temperature 0) | 4.109 | -0.016 ± 0.117 |
| Scored at the start of the next turn, rule-bot opponent boards | 4.072 | -0.052 ± 0.113 |
| Scored at the start of the next turn, the network's own boards | 4.059 | -0.066 ± 0.113 |
| Scored at the end of the next turn, the network's own boards | 4.159 | +0.034 ± 0.112 |

- **The default knobs are near the optimum.** Only the smaller σ scale is clearly worse. Every other change is within ±0.11, the most 400 lobbies can resolve.
- **Scoring at the start of the next turn helps a little.** The line ends its turn, fights a sampled opponent board, starts the next turn (with its Gold and a fresh shop) and is scored there. That gave the best two results, 4.059 with the network's own boards and 4.072 with the rule bots'. Both are 0.05 to 0.07 better than the default, but inside the interval.
- **Scoring at the end of the next turn does not.** It came out at 4.159. Playing a whole extra turn on guessed shops and guessed opponents adds noise faster than information, as the Stage 4 caution predicted.
- **The confirmation was stopped early.** It was an 800-lobby rerun on a fresh seed, default against next-turn-start scoring with greedy lines. The default half finished at 4.187 ± 0.030. The second half was stopped when the weekend's runs were wrapped up early.

### Later: Search Beyond the Turn (to Evaluate)

These came out of a design discussion with James on 2026-11-23. Each one is to be built behind a flag and judged head to head (`ladder.versus`) and on the slow ladder, like everything else.

**How the AI picks an action today.** At each decision of its turn (a buy, a roll, a level, a Discover pick, and so on):
1. The network reads the observation. That is its own Tavern, the leaderboard (each opponent's Health, Tier, streak and hero), the damage cap, and the board its next opponent had when it last fought them.
2. Without search, it samples the policy, or takes its top action.
3. With search, it takes the 8 likeliest actions and plays each one forward to the end of the turn in belief Taverns. A belief Tavern is a copy of its own state whose card pool leaves out the cards it can see, so refreshes and Discovers draw what they plausibly could, never the hidden truth.
4. The policy plays the rest of each line, and the critic scores the line's end-of-turn state, before combat. Sixteen lines are spread over the candidates by Gumbel sequential halving, with the same random seeds for every candidate.
5. The best candidate is played on the real game, the real randomness is revealed, and the next decision searches again from scratch.

There is no tree below the root, no combat in the search and no model of opponents' coming boards. All of that is left to the critic, which learned it from outcomes.

| Idea | What it would add | Cost and risk |
| :--- | :--- | :--- |
| More lines per decision (for example 100 seeds instead of 16) | Less noise in each candidate's score. | Cost grows with the lines, about 7 s of CPU per seat-game now. The follow-up actions must stay the policy's, or another planner that sees only revealed information. A line that picks its later actions knowing the seed would roll because it knows the roll pays (clairvoyance). |
| Score at the start of the next turn, not before combat | The damage this turn's board takes or deals, made explicit. The roadmap's Stage 4 text asked for this; the current search stops before combat. | Needs a sample of the next opponent's board (below). Adds combat fights, which are cheap at about 10 µs each. |
| Look ahead to the end of the next turn (turn + 1, maybe + 2) | Curve and gold math made explicit. An example is James's turn-2 case: level, or buy Prisonguard and pump Scarlet Survivor, then see what turn 3's shop and 5 Gold allow. | Each extra turn multiplies the cost and compounds three guesses: our policy's later play, the shop draws, and the opponents' boards. The Stage 4 caution applies: past the turn the search "mostly measures its own guesses". Test whether it beats the critic's own estimate, early game first, where curves matter most. |
| A prior over the coming opponents' boards | The board to fight in the two ideas above. It could start as an empirical library: end-of-turn boards from recent self-play, keyed by turn and Tavern tier, like the probe's library but from the network's own lobbies. Later it could be a learned generative model. | The library is cheap and honest, since it holds only boards the lobby could produce. A learned model is a project of its own. |
| Every opponent's last-seen board in the observation, not only the next opponent's | More of what a person tracks about the lobby, for the policy and the critic. | A feature change: more slots, a retrained model, a new feature-spec version. |

### Stage 5: Freeze `bots/`

`bots/` should become a pinned reference, not the place where new work lands. Its evaluators hard-code card names and trinket priors from samples as small as 12 games, so part of it expires with every patch.

- Pin SovereignBot as the ladder's top anchor and as a teacher.
- Port four ideas into `rl/` with tests: the placement critic, turn-level advantage estimation, auxiliary heads and Gumbel targets.
- Keep hand-written card knowledge out of the training path. The static card features already give the network what it needs.

**Gate.** Nothing on the training path names a card.

#### Stage 5 Result (2026-11-26): the gate passes; the pure network is strong but behind the warm-started one

- **The gate.** `rl/tests/test_stage5.py` checks the modules `train_lobby --pure` trains with: the trainer, play, encoding, the network, PPO and the search. No string in them names a card, hero, trinket or Dark Gift. `--pure` games hold no rule bots, and `--pure` refuses everything that would bring rule-bot play into training: `--init`, bot seats, `--auto-position`, `--aux-coef`.
- **The bots stay as anchors.** The bots stay as the ladder's anchors and as opponents, and every rating now records an `anchors_fingerprint` of their sources.
- **The four ideas are ported into `rl/`, with tests.** They are the placement critic, turn-level advantages, auxiliary heads and Gumbel targets.

**The pure repeat.** It is the default transformer, trained from scratch with no warm start and no rule bots in training, on the GPU. It was planned for 3,000 iterations and stopped early, at iteration 795 (about 51,000 games), when the weekend's runs were wrapped up. Its last snapshot is iteration 790.

| Pure network, iteration 790 | Result |
| :--- | :--- |
| Fast ladder, fresh seed | 2.02 ± 0.04: far ahead of every rule bot (9kgamerbot places 4.31) |
| Slow ladder | 2.66 ± 0.11, with SovereignBot at 2.03 ± 0.11 |
| Head to head with the warm-started iteration-1870 network, 400 lobbies | 5.08 against 3.92 |

So the method works with no hand-written play at all: from nothing it passed every rule bot. On this budget it is clearly behind the line that started from a 9kgamerbot clone and had about 120,000 games. Its trainer's check was still improving slowly when it stopped:

| Iteration | 50 | 100 | 200 | 300 | 450 | 600 | 750 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Fast ladder, trainer's check | 5.88 | 3.55 | 2.80 | 2.26 | 2.12 | 2.10 | 2.03 |

### Stage 6: Teach the Late Game

*Added 2026-11-27, after the [review after Stage 4](review-2026-11-27.md).*

The review played the best network (iteration 1870) and compared it with strong human play on this patch. Three findings set this stage.

- **The network wins on Tavern Tiers 2 and 3.** On turn 11 its seats average Tier 3.1, where strong players are on Tier 6. It has one real comp, Mech magnetize, and almost never holds a Tier 5 or 6 engine. Search does not change either.
- **Its boards are far below human boards.** On turns 12 to 15 they win 1% to 5% of fights against 13 published human winner boards, which hold about 20 times the stats. The rule bots and SovereignBot are in the same range, so every ladder so far has ranked agents inside a low-power field.
- **It is a stable point, so more of the same will not move it.** Forcing the network onto a human leveling curve costs it 0.57 places against its unforced self. Leveling pays only for a player who can turn Tier 5 and 6 shops into a scaling board, and nobody in the training pool can.

So the late game is an exploration problem. The learner never pays for it, so it never sees it, so it never learns that it pays. This stage puts the learner there directly, measures it against humans, and then takes the scaffold away.

| Step | Deliverable | Gate |
| :--- | :--- | :--- |
| 6a. Human yardstick | Every ladder rating reports the win rate against human winner boards, with the style behind it | The number reproduces between runs, and every later step is judged by it |
| 6b. Endgame school | A network trained with every model seat forced onto the standard leveling curve | Its boards grow several-fold on the forced curve, and Tier 5 and 6 engines appear |
| 6c. Take the scaffold away | The same network trained with fewer and then no forced seats, with the school network kept in the pool | With no curve it still levels, holds its human win rate, and beats iteration 1870 head to head |
| 6d. Lift the caps | A higher action cap, and board order re-tested on late boards | No loss of strength per hour of training |

**6a. The human yardstick** (`yardstick.py`). Placement and the probe are relative to the field. The yardstick is the absolute mark.

- It fights the agent's end-of-turn boards on turns 10 to 16 against a fixed set of human winner boards, in the combat simulator, at the published stats and at a tenth of them. The second number moves while the first is still near zero.
- The boards are data (`rl/seaglass_rl/data/human_boards/`). The first set is the 13 example winner boards from hspulse.net's comp pages for this patch. Boards from real game logs should replace it: `replay/` already rebuilds a game from a `Power.log`, and the Season 14 logs have to be saved before Patch 37.2 on 2026-12-01. The logs were most likely not saved (James, 2026-11-30), so that evening one winner board of each of the 27 comps on the same pages was saved as a second set, `hspulse-2026-11-30` (see *A second set of human boards* below).
- A rating also reports the board's total stats and its Tier 5 and 6 minions by turn, and the minion types of the agent's last boards.
- **The gate number** is the win rate on turn 13 at the published stats.

**6b. Endgame school** (`curriculum.py`, `train_lobby --force-curve standard`). Every model seat is put on the standard curve by the environment: Tier 2 on turn 2, 3 on 5, 4 on 7, 5 on 9 and 6 on 11.

- Whenever a forced seat is below the curve and the Tavern upgrade is legal, the environment takes the upgrade. It is not one of the policy's decisions and is not recorded, so PPO does not train on it.
- Every model seat pays the same cost, so nobody is punished for leveling, and the learner spends turns 9 and later in Tier 5 and 6 shops against boards built there.
- The curve is a hand-written play rule. It is scaffolding in the same sense as the rule-bot warm start: `--pure` refuses it, and step 6c removes it.
- The run continues from iteration 1870 with the capacity test's recipe, a higher learning rate (the old one had annealed to zero) and a higher action cap.
- **If the boards grow several-fold and engines appear,** exploration was the block. Go to 6c.
- **If nothing changes with the whole lobby on Tier 6,** the block is structural: the action cap, the card representation, or credit across five or more turns. Lift the cap further (6d), add the auxiliary head that predicts the board's strength a few turns ahead (`--aux-coef`), and repeat.

**6c. Take the scaffold away** (`--force-share`). A network that was always leveled by the environment has never had to choose to level.

- Train on with half the model seats forced, then none. An unforced seat that is below the curve can tell it is on its own, so the policy can learn what leveling is worth there.
- Keep the endgame-school network in the opponent pool at 15% to 25% of seats, on its curve, so the learner keeps meeting boards that scale.
- A checkpoint trained with some seats unforced is rated with no curve. That is the only rating that says whether a network levels by itself.
- **Gate.** With no curve: mean Tier 4.5 or more on turn 10, the human win rate of 6b held, and a head-to-head win over iteration 1870.
- **If it slides back to Tier 2 and still wins,** the engine's balance of damage and tempo is the next suspect. Compare lobby length and damage per turn with the human logs: the network's lobbies last 17.4 turns, and the published human winners finish on turns 12 to 15.

**6d. Lift the caps.** The checkpoints so far were trained with at most 30 decisions a turn, and that cap already binds in 5% to 8% of turns 8 to 12. The top human comps of this patch take many actions a turn. Board order is also outside the policy (`--no-reposition`), and the position solver was off because it measured no gain on Tier 2 stat piles. Raise the cap toward the engine's own turn timer and measure the cost, and re-test `--auto-position` on boards with Taunts, cleaves and Deathrattle engines.

**After this stage.** Return to search and distillation. A critic that has seen engines pay has something for the search to find and for distillation to pass on. Until then the search stays at its current default.

**Not worth more time before then:** more iterations of the current recipe, a bigger network, more search knobs, or a longer search horizon scored by the same critic.

**The patch.** The engine models Patch 37.0.2. Patch 37.2 (Season 15) goes live on 2026-12-01 and removes Trinkets and Dark Gifts. This stage finishes on 37.0.2: a method that finds engines on one patch should find them on the next, and the hours from scratch to the gate are the cost of a new patch.

#### Stage 6 Progress (2026-11-27): the yardstick and the school are built

**6a is built.** `ladder rate`, `ladder versus` and the trainer's check now report the human win rate, the board's stats and Tier 5 and 6 minions by turn, and the minion types of the last boards. The baselines on the fast ladder, 500 lobbies each:

| Agent | Place | Tier on turns 7 / 10 / 13 | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Win rate against human boards, turn 13 | Same, human stats at 10% |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Iteration 1870 | 1.77 ± 0.05 | 2.6 / 2.9 / 4.0 | 1,478 | 1.4 | 1.6% | 21.8% |
| Iteration 1870, another seed | 1.75 ± 0.05 | 2.6 / 2.9 / 3.9 | 1,446 | 1.3 | 1.5% | 21.6% |
| Iteration 1870 on the standard curve | 1.99 ± 0.07 | 4.0 / 5.0 / 6.0 | 1,316 | 2.6 | 1.2% | 19.8% |
| 9kgamerbot | 4.31 ± 0.14 | 4.0 / 5.4 / 6.0 | 642 | 2.6 | 0.1% | 8.2% |

- **The gate number reproduces.** Two seeds give 1.6% and 1.5% at the published stats, and 21.8% and 21.6% at a tenth of them. The review measured 2.6% in lobbies of the network against itself, where boards grow a little larger than against the rule bots.
- **The starting line for 6b is the third row.** Put on the curve with no training, the network holds twice the Tier 5 and 6 minions and builds a slightly weaker board with them.
- **Its last boards are 41% Mechs, 22% Pirates and 18% Dragons.** Beasts, Murlocs, Quilboar, Elementals and Aberrations are each 1% or less. 9kgamerbot's are spread over all ten types.

**6b is built.** `train_lobby --force-curve standard` passes its tests (`rl/tests/test_endgame_school.py`), and six iterations on CPU from iteration 1870 ran clean, with every model seat on Tier 4 on turn 7 and Tier 6 on turn 11.

- **The first run** (`runs/school/a` on the Mac mini): `--init` from iteration 1870, `--force-curve standard`, `--max-steps-per-turn 80`, `--lr 1e-4` held constant, `--p-bot 0.15`, 64 lobbies an iteration, and a check every 25 iterations. An iteration takes about 14 seconds there, so the run is set to 2,400 iterations or 10 hours, whichever comes first. The capacity test fine-tuned at 2e-5 annealed to zero and held its style. This run has to change its style, which is why it started with a fresh optimizer at 1e-4.
- **What to read.** The win rate against human boards on turn 13, the median board stats, the Tier 5 and 6 minions on the board, and the minion types. Place on the fast ladder is expected to slip and is not the measure here.
- **Its first check found a bug.** With `--replays` the check keeps replays, and the forced upgrade passed a replay note the engine does not take. The run stopped at iteration 25. The forced upgrade and the automatic reorder now carry the engine's `forced` note (commit `332387d`), and the run continued from its saved iteration 25 with `--resume`.
- **Its second check found a combat that never ends.** A `Heroic Broodmother` with the `Invulnerability` Dark Gift takes no damage while attacking and gets its Divine Shield back on every attack. Against a human board with thousands of Health it can neither die nor win, and the engine had no limit on combat length, so the fight ran until the worker ran out of memory and the check waited for it forever. The engine now calls a combat a draw after 1,000 attack turns ([`engine/docs/combat.md`](../engine/docs/combat.md) §5.2). The same fight can come up between two late boards in a lobby, so this guards the training games too. The run continued from its saved iteration 50.
- **A worker that dies now stops the run.** `multiprocessing.Pool` waits forever for the task of a worker that died, which is how the endless combat became a silent hang. `Player.play` now raises instead.

**Run A went the wrong way, and its learning rate is why.** Its checks on the curve, 500 lobbies each:

| Iteration | Place | Win rate against human boards, turn 13 | Same, human stats at 10% | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Start (iteration 1870 on the curve) | 1.99 | 1.2% | 19.8% | 1,316 | 2.6 |
| 75 | 1.95 | 1.1% | 19.0% | 1,244 | 2.5 |
| 100 | 2.06 | 1.0% | 18.6% | 1,256 | 2.2 |
| 150 | 2.03 | 0.8% | 16.0% | 1,078 | 1.9 |
| 200 | 2.03 | 0.8% | 16.4% | 1,092 | 1.9 |
| 250 | 2.10 | 0.5% | 14.1% | 1,000 | 1.5 |

- **The policy re-heated.** Its entropy rose from 0.46 to 0.57 in 100 iterations. That is the entropy `runs/stage2-tf` held at a constant 1e-4, with a ladder place near 2.0. The later runs cooled the network at 5e-5 and 2e-5, annealed, to an entropy of 0.49 and a place of 1.72. A constant 1e-4 undoes that cooling, and whatever the school teaches cannot be read under it.
- **It did learn to level.** Rated with no curve, the iteration-250 network is on Tier 3.1, 3.9 and 5.7 on turns 7, 10 and 13, against 2.6, 2.9 and 4.0 for the starting network, and on Tier 6 on turn 15. Its boards are weaker: 929 median stats on turn 13 and 0.3% against human boards, for a place of 2.05 ± 0.07.
- **Run A was stopped at iteration 278.** Its files are kept in `runs/school/a`.

**Run B closed the cost of the curve and did not find engines.** `runs/school/b` started from iteration 1870 again with `--lr 5e-5 --anneal-lr` over 1,800 iterations and everything else as in run A. It ran all 1,800 iterations (115,200 lobbies) in 7.6 hours. Its checks on the curve, averaged over 300 iterations (12 checks of 500 lobbies):

| Iterations | Place | Win rate against human boards, turn 13 | Same, human stats at 10% | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Dragons among the last boards | Policy entropy |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 to 300 | 1.97 | 1.2% | 19.7% | 1,238 | 2.2 | 25% | 0.52 |
| 301 to 600 | 2.03 | 1.2% | 19.1% | 1,181 | 2.1 | 27% | 0.53 |
| 601 to 900 | 2.02 | 1.3% | 19.6% | 1,206 | 2.1 | 27% | 0.54 |
| 901 to 1,200 | 1.90 | 1.4% | 20.3% | 1,227 | 2.3 | 30% | 0.53 |
| 1,201 to 1,500 | 1.84 | 1.5% | 21.6% | 1,304 | 2.3 | 29% | 0.54 |
| 1,501 to 1,800 | 1.79 | 1.6% | 22.4% | 1,355 | 2.4 | 30% | 0.55 |

Its last network on the fast ladder, 500 lobbies each. The school plays with a cap of 80 actions a turn, so the starting network was rated again with that cap:

| Network | Curve | Place | Tier on turns 7 / 10 / 13 | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Win rate against human boards, turn 13 | Same, human stats at 10% |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Iteration 1870 | standard | 1.90 ± 0.07 | 4.0 / 5.0 / 6.0 | 1,314 | 2.6 | 1.2% | 19.9% |
| Iteration 1870, another seed | standard | 1.98 ± 0.08 | 4.0 / 5.0 / 6.0 | 1,276 | 2.6 | 1.2% | 19.9% |
| Run B, iteration 1800 | standard | 1.77 ± 0.05 | 4.0 / 5.0 / 6.0 | 1,397 | 2.5 | 1.8% | 23.1% |
| Run B, iteration 1800, another seed | standard | 1.78 ± 0.06 | 4.0 / 5.0 / 6.0 | 1,294 | 2.5 | 1.6% | 22.2% |
| Iteration 1870 | none | 1.74 ± 0.05 | 2.6 / 2.9 / 4.0 | 1,464 | 1.4 | 1.7% | 21.7% |
| Run B, iteration 1800 | none | 1.78 ± 0.05 | 2.6 / 3.0 / 4.3 | 1,238 | 1.0 | 1.1% | 18.6% |

Head to head against iteration 1870 with no curve, four seats each, 400 lobbies (`ladder versus`):

| Four seats of | Their place | Iteration 1870's place | Gap to 4.5 (positive is worse) |
| :--- | :--- | :--- | :--- |
| Iteration 1870 on the curve | 5.01 | 3.99 | +0.51 ± 0.08 |
| Run B's last network on the curve | 4.57 | 4.43 | +0.07 ± 0.09 |
| Run B's last network with no curve | 4.63 | 4.37 | +0.13 ± 0.09 |

- **The curve no longer costs places.** Put on the curve with no training, the starting network lost half a place to itself. After the school it is level. On the fast ladder it places 1.77 on the curve, where the starting network places 1.90 to 1.98 on the curve and 1.74 off it.
- **Against human boards it gained half a point.** It wins 1.6% to 1.8% on turn 13, from 1.2% on the curve, and 22% to 23% against human boards at a tenth of their stats, from 19.9%. That is where the starting network stands off the curve (1.7% and 21.7%).
- **The 6b gate is not met.** The gate asked for boards that grow several-fold and for Tier 5 and 6 engines. The median board on turn 13 holds 1,294 to 1,397 stats against 1,276 to 1,314 before, and 2.5 Tier 5 and 6 minions against 2.6.
- **The gains came late and had not stopped.** The first 900 iterations, with the learning rate between 5e-5 and 2.5e-5, are level with the start. Each 300 iterations after that gained on every measure, and the last check is the best one.
- **It does not level by itself.** With no curve it is on Tier 2.6, 3.0 and 4.3 on turns 7, 10 and 13, as the starting network is, and its boards are weaker than the starting network's. It never chose an upgrade in training, so this is step 6c's question.
- **The trainer's last check and the cloud rating agree to the digit** (1.77, 1.8%, 23.1%, 1,397), so a Mac checkpoint can be rated in either place.

**What the networks buy on Tier 6** (`rl/scripts/review/shoptake.py`, 120 lobbies of eight seats on the standard curve, shops seen with 3 or more Gold):

| Network | Tier 5 minions bought, of those offered on Tavern Tier 6 | Tier 6 minions bought | Tier 5 and 6 cards bought at least 1 time in 10, of 85 | Volumizers bought |
| :--- | :--- | :--- | :--- | :--- |
| Iteration 1870 | 1.9% | 3.3% | 8 | 67% to 75% |
| Run A, iteration 250 | 0.6% | 2.2% | 4 | 36% to 42% |
| Run B, iteration 230 | 2.2% | 4.2% | 11 | 45% to 49% |
| Run B, iteration 1800 | 3.3% | 6.1% | 10 | 51% to 66% |

- **On Tier 6 the starting network passes on almost every high-tier minion.** It buys 8 of the 85 Tier 5 and 6 cards it is shown with any regularity (`Falling Sky Golem`, `Hopebringer`, `Charging Czarina`, `Crimson Vindicator`, `Resourceful Robot` and three more) and never buys most of the rest. It still buys two of every three Volumizers.
- **Run B is moving toward Dragons.** By iteration 230, `Crimson Vindicator` went from 36% to 59%, `Bronze Timewalker` from 1% to 16%, `Persistent Poet` from 4% to 18%, `Firescale Hoarder` from 0% to 12%, `Felfire Conjurer` from 10% to 19% and `Heroic Broodmother` from 3% to 11%. The Volumizers fell from about 70% to about 47%. Its checks on the curve are level with the starting line so far (1.1% to 1.4% against human boards), so the new buys have not yet made stronger boards.
- **Run A unlearned.** Its take rates fell across the board, which fits the re-heating.
- **Run B's last network buys more of the same cards.** `Crimson Vindicator` ends at 96%, `Hopebringer` at 88% (from 62%), `Falling Sky Golem` at 86% (from 71%), `Charging Czarina` at 74% (from 57%), `Eternal Summoner` at 30% (from 14%) and `Heroic Broodmother` at 26%. The cards it tried at iteration 230 are back under 6%: `Bronze Timewalker` 1%, `Persistent Poet` 5%, `Firescale Hoarder` 1%. It never buys 51 of the 85 Tier 5 and 6 cards, the same count as the starting network (41 at iteration 230).

The counts are in [`docs/results/stage6/`](results/stage6/) (`shoptake_*.json`).

**What wins a place in a school lobby** (`rl/scripts/review/whatwins.py`, 400 lobbies of eight seats of one network, every seat still alive on turn 11, by quarter of board stats from weakest to strongest):

| Network | Seats alive on turn 11, of 3,200 | Lobby length, turns | Median board stats by quarter | Final place by quarter | Rank correlation with place: board stats | Same: Tier 5 and 6 minions |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Iteration 1870, no curve | 2,700 | 17.5 | 562 / 849 / 1,165 / 1,652 | 5.02 / 4.36 / 3.74 / 2.58 | -0.47 | -0.14 |
| Iteration 1870 on the curve | 2,420 | 15.9 | 452 / 667 / 899 / 1,278 | 4.53 / 4.08 / 3.40 / 2.40 | -0.45 | -0.16 |
| Run B, iteration 790, on the curve | 2,406 | 15.6 | 407 / 640 / 903 / 1,337 | 4.53 / 4.00 / 3.43 / 2.37 | -0.45 | -0.20 |
| Run B, iteration 1800, on the curve | 2,430 | 15.8 | 464 / 719 / 978 / 1,394 | 4.52 / 4.01 / 3.37 / 2.52 | -0.43 | -0.12 |

| Tier 5 and 6 minions on the board, turn 11 | 0 | 1 | 2 | 3 | 4 or more |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Final place, iteration 1870 on the curve | 4.11 | 3.83 | 3.63 | 3.47 | 3.04 |
| Final place, run B at iteration 790 | 4.08 | 3.79 | 3.36 | 3.16 | 2.96 |
| Median board stats, run B at iteration 790 | 607 | 732 | 822 | 891 | 933 |

- **The size of the board on turn 11 decides the place far more than what is on it.** The strongest quarter of boards finishes two places ahead of the weakest. Four high-tier minions against none is worth about one place, and those boards are also half again as large, so part of that place is stats.
- **The curve makes the boards smaller and the lobby shorter.** The Gold for the upgrades comes out of the board: every quarter holds about 20% fewer stats on turn 11, 780 seats are dead by then against 500, and the lobby ends on turn 15.9 against 17.5.
- **A school lobby ends about five turns after the curve reaches Tier 6.** In those turns the larger board wins now, and a board that would scale has no time to. The curve puts the network in front of the Tier 6 shop, but the reward in a lobby of tempo boards still goes to tempo.
- **High-tier minions paid a little more in the middle of run B, and not at its end.** Their rank correlation with place went from -0.16 to -0.20 at iteration 790 and is -0.12 for the last network. Its boards on turn 11 are 3% to 9% larger than the starting network's in every quarter.
- **Dragons place best with the smallest boards.** Dragon boards finish at 3.34 to 3.40 on a median of about 590 stats, and Mech boards at 3.50 to 3.53 on 900 to 970. Total stats under-read what Dragons do in combat. Run B plays more of them: 693 Dragon seats alive on turn 11 against 507.

The counts are in `whatwins_*.json` in the same folder. The no-curve row was played with the plain cap of 30 actions a turn, and the curve rows with the school's 80.

**What Stage 6b says.** Leveling was not what kept the network from the late game. On Tier 6 it plays the game it already knew, a little better, with ten high-tier cards.

- **The school taught play from Tier 6, and nothing wider.** The cost of the curve is gone, the take rates on Tier 6 nearly doubled, and the cards behind that are the ones the starting network already bought.
- **A lobby of these boards pays for the board that is larger now.** It ends about five turns after the curve reaches Tier 6. A card that pays later, or only next to two others, is worth less than a Volumizer in the turns that are left, so the cards tried in the warm first half of run B were dropped again.
- **The plan's next step for this case was the auxiliary head and a higher cap.** The measurements point at something narrower: 51 of 85 high-tier cards are never bought, and five of the ten minion types together make up under 1% of its last boards. The network has no games in which those cards could pay.
- **Three ways forward are open, and the choice is James's:** a second scaffold that makes each school seat play one minion type, so that it has to make that type's cards work; learning from human games, which needs Season 14 logs saved before 2026-12-01 and puts human data on the training path; or step 6c with the network as it is. James chose the first on 2026-11-27, with no human data.

**In a lobby of one minion type the network is strong in three types and lost in the rest** (`rl/scripts/review/bytype.py`, 400 lobbies of eight seats on the curve, each lobby's shop holding one type and the typeless minions; boards on turn 13):

| The lobby's type | Median board stats, iteration 1870 | Same, run B's last network | Win rate against human boards, iteration 1870 | Same, run B's last network | Boards of the lobby's type, run B's last network |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 2,859 | 3,225 | 4.5% | 6.3% | 100% |
| Dragon | 1,274 | 1,732 | 4.3% | 5.3% | 100% |
| Pirate | 1,661 | 2,268 | 1.7% | 3.6% | 91% |
| Demon | 1,472 | 1,533 | 1.2% | 1.4% | 75% |
| Elemental | 1,215 | 1,483 | 0.6% | 1.2% | 55% |
| Aberration | 1,207 | 1,281 | 0.2% | 0.6% | 52% |
| Murloc | 1,030 | 1,266 | 0.5% | 0.9% | 53% |
| Quilboar | 1,224 | 1,162 | 0.6% | 0.9% | 48% |
| Undead | 1,060 | 1,070 | 0.2% | 0.6% | 78% |
| Beast | 728 | 856 | 0.4% | 0.4% | 47% |
| Mean over the types | 1,373 | 1,588 | 1.4% | 2.1% | 70% |

- **The school's gain shows more clearly here.** With only Mechs in the shop, run B's last network wins 6.3% against human boards on turn 13, and 49% against them at a tenth of their stats.
- **In six types its boards are weak.** With only Beasts in the shop its median board holds 856 stats on turn 13, a quarter of its Mech board, and half its boards there are a typeless pile. The published human Beast board holds about 52,000.
- **A one-type lobby is a place where those cards can pay.** Every seat is equally lost in a Beast lobby, so the first seat to make Beasts work wins it. That is the incentive the five-type lobby does not give, because Mechs, Dragons or Pirates are almost always on offer there.
- **`train_lobby --school-tribes 1:0.5` plays half the training lobbies with one type** (the type school, `curriculum.py`). The check stays on the five-type ladder.

**In a one-type lobby the network does not buy the type** (`shoptake.py --tribes 1`, 150 lobbies on the curve, minions offered from turn 9 on in shops seen with 3 or more Gold). The seven weak types are Aberration, Beast, Demon, Elemental, Murloc, Quilboar and Undead:

| Network | Minions of the lobby's type bought, weak types | Same, Tier 5 and 6 only | Same, Beast lobbies, Tier 5 and 6 | Minions of the lobby's type bought, Mech, Dragon and Pirate | Shop minions seen per lobby | Tier 5 and 6 cards never bought |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Run B, iteration 790 | 0.7% | 1.5% | 0.1% | 5.4% | 832 | 44 of 80 |
| Run B, iteration 1800 | 1.6% | 3.7% | 0.5% | 4.9% | 695 | 43 of 78 |
| Run D (type school), iteration 650 | 0.4% | 0.9% | 0.1% | 3.6% | 965 | 63 of 82 |
| Run D (type school), iteration 1175 | 1.0% | 1.9% | 0.5% | 4.1% | 881 | 49 of 81 |

- **With only Beasts in the shop, run B's last network buys 6 of the 1,135 Tier 5 and 6 Beasts it is shown** and none of 3,429 lower Beasts. It rolls and buys Tavern spells for the board it has: from turn 9 on in Beast lobbies, 32% of its actions are rolls, 12% buy a spell and 1% buy a minion.
- **Its board is full by turn 8, so a new minion replaces a grown one.** A Tier 6 minion off the shelf holds fewer stats than a Tier 2 minion with four turns of buffs on it. It is worth the slot only as an engine, over turns the lobby does not last.
- **Run D, the first type school run, tries fewer of these cards, not more.** (`runs/school/d` on the Mac mini, from run B's last network, `--school-tribes 1:0.5`, otherwise as run B.) At iteration 650 its weak-type boards were 10% to 35% larger than run B's at iteration 790, and it got them by rolling more and buying less. Its checks on the five-type ladder dipped to 0.8% against human boards and came back along run B's shape, to 1.16% at iteration 1175, where run B was at 1.45%.
- **At two thirds of the run its one-type boards are 5% larger than run B's last network's, with the same share of typed boards.** The mean over the types is 1,669 stats on turn 13 against 1,588, and 70% of its boards are of the lobby's type, as before. It buys 1.0% of the lobby's minions in the weak types, where run B's last network buys 1.6%. A shop of one type alone does not make it buy the type.

**A one-type shop needs a buy limit to teach the type** (`train_lobby --school-buys own`, `PlayOptions.school_buys`). A model seat of a school lobby can buy only minions of the lobby's types, so no Tavern spell and no typeless minion. The limit masks Buy actions, so every decision is still the policy's own and is trained on as usual. Rule bots, the five-type lobbies and every check are not limited. Run B's last network under the limit, before any training with it (`bytype.py --tribes 1 --buys own`, the same 400 lobbies; `--buys minions` allows every minion and no spell; boards on turn 13):

| The lobby's type | Median board stats, no limit | Same, only minions | Same, only the lobby's type | Boards of the lobby's type, no limit | Same, only the lobby's type |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 3,225 | 3,275 | 3,512 | 100% | 100% |
| Dragon | 1,732 | 1,548 | 1,485 | 100% | 100% |
| Pirate | 2,268 | 1,717 | 1,521 | 91% | 99% |
| Demon | 1,533 | 1,480 | 1,464 | 75% | 99% |
| Elemental | 1,483 | 1,323 | 1,157 | 55% | 89% |
| Aberration | 1,281 | 967 | 653 | 52% | 84% |
| Murloc | 1,266 | 953 | 668 | 53% | 85% |
| Quilboar | 1,162 | 1,012 | 1,218 | 48% | 94% |
| Undead | 1,070 | 889 | 899 | 78% | 98% |
| Beast | 856 | 585 | 357 | 47% | 88% |
| Mean over the types | 1,588 | 1,375 | 1,293 | 70% | 94% |

- **Mech boards do not need spells or typeless minions.** They are 9% larger under the limit. Demon and Quilboar boards are level, Dragon boards lose 14% and Pirate boards a third.
- **In the other types the board falls to what the type's cards are worth in this network's hands.** A Beast board holds 357 stats on turn 13, a tenth of a Mech board, and Aberration and Murloc boards about 650. The typeless pile and the spells were holding those boards up.
- **Under the limit it buys more of the lobby's minions, and mostly it rolls** (`shoptake.py --tribes 1 --buys own`, 150 lobbies, from turn 9 on). In the seven weak types it buys 5.9% of the Tier 5 and 6 minions of the lobby's type it is shown, against 3.7% with no limit, and 1.5% of the lower ones, against 0.8%. In Beast lobbies it buys 49 of 1,530 high-tier Beasts and none of 4,412 lower ones, 57% of its actions are rolls and 1% buy a minion. 36 of 80 Tier 5 and 6 cards are never bought, against 43 of 78.
- **That gap is what the school can teach.** Every model seat of a school lobby is limited alike, so nothing else on the shelf can stand in for the type's cards, and the seat that makes them work wins the lobby.
- **Run E is run D with the limit** (`runs/school/e` on the Mac mini, started 2026-11-27 at 12:05 PM Pacific: `--school-tribes 1:0.5 --school-buys own --seed 3`, from run B's last network with the pool seeded with it, otherwise as run D). Run D was stopped at iteration 1207 of 1,800 to make room for it. Its snapshots are kept, so it can be resumed as the control.

**Run E at a third of the way: under the limit the weak types' boards grow** (iteration 630 of 1,800; `bytype.py --tribes 1` with and without `--buys own`, the same 400 lobbies, boards on turn 13, against run B's last network, which run E started from):

| The lobby's type | Median board stats under the limit, run B's last network | Same, run E at iteration 630 | Median board stats with no limit, run B's last network | Same, run E at iteration 630 | Win rate against human boards under the limit, run B's last network | Same, run E at iteration 630 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 3,512 | 3,151 | 3,225 | 3,286 | 6.2% | 5.6% |
| Dragon | 1,485 | 1,421 | 1,732 | 1,607 | 5.3% | 4.4% |
| Pirate | 1,521 | 1,682 | 2,268 | 1,993 | 1.0% | 2.0% |
| Demon | 1,464 | 2,221 | 1,533 | 1,910 | 1.0% | 2.8% |
| Elemental | 1,157 | 1,528 | 1,483 | 1,618 | 0.8% | 1.4% |
| Aberration | 653 | 956 | 1,281 | 1,395 | 0.5% | 0.5% |
| Murloc | 668 | 1,004 | 1,266 | 1,274 | 0.4% | 0.5% |
| Quilboar | 1,218 | 3,317 | 1,162 | 2,110 | 1.1% | 3.6% |
| Undead | 899 | 1,055 | 1,070 | 1,098 | 0.3% | 0.3% |
| Beast | 357 | 570 | 856 | 827 | 0.4% | 1.0% |
| Mean over the types | 1,293 | 1,691 | 1,588 | 1,712 | 1.7% | 2.2% |

- **Under the limit all seven weak types build larger boards, by 17% to 172%.** Quilboar is the first type to work: its median board holds 3,317 stats, as much as a Mech board, from 1,218. Demon boards are half again as large, and Beast, Murloc and Aberration boards about half again from a low start.
- **Some of it carries over to one-type lobbies with no limit.** There Quilboar boards hold 2,110 stats from 1,162 and Demon boards 1,910 from 1,533. The mean over the types is 8% above run B's last network, and 75% of boards are of the lobby's type, from 70%.
- **It buys the lobby's minions twice as often** (`shoptake.py --tribes 1`, 150 lobbies, from turn 9 on, the seven weak types). Under the limit it takes 12.8% of the Tier 5 and 6 minions of the lobby's type it is shown, from 5.9%, and 3.2% of the lower ones, from 1.5%. With no limit it takes 6.3% and 1.6%, from 3.7% and 0.8%, and 4.4% of the high-tier Beasts, from 0.5%. With no limit 29 of 78 Tier 5 and 6 cards are never bought, from 43 of 78.
- **The three strong types gave a little back,** as every run has in its warm first half: Mech and Dragon boards are 4% to 10% smaller under the limit.
- **The five-type ladder has not moved yet.** The checks stand at place 1.89 and 1.0% to 1.1% against human boards at iteration 600, in the same dip runs B and D had there (2.08 and 1.2%, 2.01 and 0.8%). Runs B and D gained on the ladder only in their second half, so the last network decides.

**Run E at two thirds: two types hold what they learned, and none of it leaves the school yet** (iteration 1190; the same measures, median board stats on turn 13):

| The lobby's type | Under the limit, run B's last network | Same, run E at 630 | Same, run E at 1190 | No limit, run B's last network | Same, run E at 630 | Same, run E at 1190 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 3,512 | 3,151 | 4,029 | 3,225 | 3,286 | 4,010 |
| Dragon | 1,485 | 1,421 | 1,728 | 1,732 | 1,607 | 1,976 |
| Pirate | 1,521 | 1,682 | 1,790 | 2,268 | 1,993 | 2,082 |
| Demon | 1,464 | 2,221 | 2,226 | 1,533 | 1,910 | 2,126 |
| Elemental | 1,157 | 1,528 | 1,356 | 1,483 | 1,618 | 1,669 |
| Aberration | 653 | 956 | 977 | 1,281 | 1,395 | 1,391 |
| Murloc | 668 | 1,004 | 1,116 | 1,266 | 1,274 | 1,472 |
| Quilboar | 1,218 | 3,317 | 3,141 | 1,162 | 2,110 | 1,792 |
| Undead | 899 | 1,055 | 866 | 1,070 | 1,098 | 1,135 |
| Beast | 357 | 570 | 490 | 856 | 827 | 738 |
| Mean over the types | 1,293 | 1,691 | 1,772 | 1,588 | 1,712 | 1,839 |

- **The weak types' gains came in the warm first third and then stopped.** Quilboar, Demon, Murloc and Aberration hold theirs. Undead, Beast and Elemental gave part back. The mean still rose, because Mech and Dragon came back: a Mech board holds 4,029 stats under the limit, from 3,512.
- **With free buying it builds a smaller Quilboar board than under the limit.** In a Quilboar lobby with no limit its median board holds 1,792 stats and 60% of its boards are Quilboar boards. Under the limit they hold 3,141 and 99% are. The limit masks the buys of spells and typeless minions, so the policy is never trained on the choice between those and the type's minions. With the mask off, its old preference for them is still there.
- **In lobbies of two and five types it does not play the new types** (`rl/scripts/review/boardtypes.py`, 400 lobbies with no limit, seats alive on turn 13, the board's type by `play.board_type`):

| Boards of the type, of the seats in a lobby that has it | Two-type lobbies, run B's last network | Same, run E at 1190 | Five-type lobbies, run B's last network | Same, run E at 1190 |
| :--- | :--- | :--- | :--- | :--- |
| Quilboar | 10.6% | 9.3% | 0.5% | 0.1% |
| Demon | 30.2% | 38.4% | 3.6% | 2.9% |
| Elemental | 14.4% | 33.1% | 0.6% | 1.3% |
| Undead | 37.4% | 48.8% | 3.7% | 5.9% |
| Mech | 95.7% | 97.7% | 70.8% | 75.7% |
| Boards of no type, of all seats | 21.1% | 14.6% | 11.9% | 15.2% |
| Median board stats, all seats | 1,742 | 1,846 | 1,798 | 1,744 |

- **Next to another type, Quilboar is played by 9% of the seats that could, as before the school.** Demon, Elemental and Undead boards are more common in two-type lobbies and typeless boards rarer, and the median board there is 6% larger. In five-type lobbies nothing has changed: Mech, Dragon or Pirate is on offer in 92% of them, and the network takes those.
- **The five-type ladder says the same.** The checks stand at place 1.85 and 1.2% against human boards at iteration 1175, where run B had 1.90 and 1.45%.
- **Seat for seat, the school closed most of the gap between its type play and its free play** (`rl/scripts/review/freeseats.py`, 400 one-type lobbies, four seats under the limit against four free seats of the same network; average place, and for run E the median board stats on turn 13):

| The lobby's type | Run B's last network, free seats | Same, limited seats | Run E at 1190, free seats | Same, limited seats | Run E at 1190, board stats of free seats | Same, limited seats |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 4.13 | 4.87 | 4.30 | 4.70 | 3,770 | 3,544 |
| Dragon | 3.71 | 5.29 | 4.31 | 4.69 | 1,810 | 1,736 |
| Pirate | 3.34 | 5.66 | 3.81 | 5.19 | 1,930 | 1,921 |
| Demon | 3.57 | 5.43 | 4.98 | 4.02 | 2,074 | 2,135 |
| Elemental | 3.50 | 5.50 | 4.42 | 4.58 | 1,562 | 1,378 |
| Aberration | 2.98 | 6.02 | 3.45 | 5.55 | 1,254 | 1,007 |
| Murloc | 3.16 | 5.84 | 3.50 | 5.50 | 1,226 | 1,318 |
| Quilboar | 3.47 | 5.53 | 4.65 | 4.35 | 1,846 | 2,916 |
| Undead | 4.49 | 4.51 | 4.99 | 4.01 | 1,089 | 985 |
| Beast | 3.36 | 5.64 | 4.58 | 4.42 | 826 | 591 |
| Mean over the types | 3.57 | 5.43 | 4.30 | 4.70 | | |

- **Before the school the limited seats lost in every type, by almost a place on average. Now they win in four.** In Demon, Undead, Quilboar and Beast lobbies the seats that can buy only the type place ahead of the seats that buy freely, so there the network plays the type better than it chooses to. In Aberration, Murloc and Pirate lobbies free buying is still more than a place ahead.
- **The next step takes the limit away seat by seat** (`train_lobby --school-buys-share`, `GameSpec.free_units`). Each unit of a school lobby is left off the limit with chance one minus the share. A free seat sits next to limited seats that play the type, and its buys of spells and typeless minions are now trained against the type's minions, with the play that follows them already learned. Lobbies of two types (`--school-tribes 1:0.3,2:0.2`) carry the choice between types toward the five-type lobby.

**Run E's last network: it plays every type better, and the five-type game does not show it yet** (all 1,800 iterations, 7.5 hours; one-type lobbies as above, boards on turn 13; the last two columns are the average place of four seats under the limit against four free seats of the same network, `freeseats.py`):

| The lobby's type | Board stats under the limit, run B's last network | Same, run E's | Board stats with no limit, run B's last network | Same, run E's | Win rate against human boards with no limit, run B's last network | Same, run E's | Place of the limited seats, run B's last network | Same, run E's |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 3,512 | 4,258 | 3,225 | 3,684 | 6.3% | 6.4% | 4.87 | 4.45 |
| Dragon | 1,485 | 1,656 | 1,732 | 2,053 | 5.3% | 5.9% | 5.29 | 4.71 |
| Pirate | 1,521 | 1,862 | 2,268 | 2,142 | 3.6% | 3.7% | 5.66 | 4.93 |
| Demon | 1,464 | 2,161 | 1,533 | 2,342 | 1.4% | 2.7% | 5.43 | 4.34 |
| Elemental | 1,157 | 1,601 | 1,483 | 1,756 | 1.2% | 2.7% | 5.50 | 4.39 |
| Aberration | 653 | 1,112 | 1,281 | 1,510 | 0.6% | 1.0% | 6.02 | 5.14 |
| Murloc | 668 | 1,213 | 1,266 | 1,646 | 0.9% | 2.0% | 5.84 | 4.87 |
| Quilboar | 1,218 | 4,430 | 1,162 | 2,505 | 0.9% | 3.3% | 5.53 | 4.15 |
| Undead | 899 | 1,016 | 1,070 | 1,241 | 0.6% | 0.6% | 4.51 | 3.89 |
| Beast | 357 | 687 | 856 | 960 | 0.4% | 1.7% | 5.64 | 4.20 |
| Mean over the types | 1,293 | 2,000 | 1,588 | 1,984 | 2.1% | 3.0% | 5.43 | 4.51 |

- **Under the limit every type's board is larger, and Quilboar boards are 3.6 times as large.** A Quilboar board holds 4,430 stats, more than a Mech board. Beast, Murloc and Aberration boards are 1.7 to 1.9 times as large, Demon and Elemental boards 1.4 to 1.5 times.
- **With no limit the one-type boards are 25% larger on average,** and they win 3.0% against human boards, from 2.1% (32% from 26% at a tenth of the human stats). Quilboar boards doubled and Demon boards are half again as large.
- **Limited seats are now level with free seats.** Before the school a seat that could buy only the lobby's type finished at 5.43 on average against free seats of the same network. Now it finishes at 4.51, and ahead of them in Undead, Quilboar, Beast, Demon, Elemental and Mech lobbies. In those six types the network plays the type better than it chooses to.
- **It buys the lobby's minions three times as often.** In the weak types with no limit it takes 5.5% of the lobby's minions it is shown from turn 9 on, from 1.6%, and 10.9% of the Tier 5 and 6 ones, from 3.7%. 22 of 76 Tier 5 and 6 cards are never bought, from 43 of 78.

On the five-type ladder (fast ladder, 500 lobbies) it is level with run B's last network in place and a little behind in boards:

| Network | Curve | Place | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Win rate against human boards, turn 13 | Same, human stats at 10% |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Run B, iteration 1800 | standard | 1.77 ± 0.05 | 1,397 | 2.5 | 1.8% | 23.1% |
| Run B, iteration 1800, another seed | standard | 1.78 ± 0.06 | 1,294 | 2.5 | 1.6% | 22.2% |
| Run E, iteration 1800 | standard | 1.73 ± 0.05 | 1,347 | 2.2 | 1.5% | 21.6% |
| Run E, iteration 1800, another seed | standard | 1.78 ± 0.05 | 1,208 | 2.2 | 1.2% | 19.8% |
| Run B, iteration 1800 | none | 1.78 ± 0.05 | 1,238 | 1.0 | 1.1% | 18.6% |
| Run E, iteration 1800 | none | 1.81 ± 0.05 | 1,137 | 0.8 | 0.8% | 16.4% |

- **Head to head against iteration 1870 with no curve it is level, as run B's was** (+0.08 ± 0.09, four seats each over 400 lobbies; run B's last network: +0.07 ± 0.09).
- **In five-type lobbies it still plays Mech, Dragon and Pirate.** Quilboar boards are 0.5% of the seats in a lobby that has Quilboars, as before, and the median board on turn 13 holds 1,764 stats against 1,798 (`boardtypes.py --tribes 5`).
- **In two-type lobbies the lesson shows.** The median board holds 1,972 stats, from 1,742. Elemental boards went from 14% to 35% of the seats that could play them, Beast boards from 12% to 25%, Undead from 37% to 47% and Demon from 30% to 39%, and boards of no type fell from 21% to 13%. Quilboar stays at 11%.
- **What this says.** The buy limit works as a teacher: in five of the seven weak types the network now plays the type at least as well as it plays with free buying, and in all seven its boards are larger. What it has not learned is to choose them. In a five-type lobby one of its three old types is on offer nine times in ten, and nothing there asks it to compare.

**Run F takes the limit away seat by seat** (`runs/school/f` on the Mac mini, started 2026-11-27 at 7:39 PM Pacific from run E's last network: `--school-tribes 1:0.3,2:0.2 --school-buys own --school-buys-share 0.5 --seed 4`, 2,400 iterations, otherwise as run E). Half the units of a school lobby buy freely next to limited ones, and two lobbies in ten have two types. It is judged by the one-type boards with no limit, by which types are played in two-type and five-type lobbies, and by the five-type ladder.

**What the limit takes away is the Tavern spell** (measured in the cloud on run E's last network while run F trains). Could a seat simply be told which type to play? In five-type lobbies that offer a type, two seats can buy only that type's minions and no Tavern spell from a given turn on, and six seats of the same network buy freely (`committed.py`, 160 lobbies a cell; average place of the two committed seats, with the six free seats' place in brackets):

| The type | Committed from turn 1 | From turn 6 | From turn 8 |
| :--- | :--- | :--- | :--- |
| Quilboar | 6.69 (3.77) | 5.78 (4.07) | 5.28 (4.24) |
| Demon | 6.71 (3.76) | 5.76 (4.08) | 5.40 (4.20) |
| Undead | 6.33 (3.89) | 5.56 (4.15) | 5.32 (4.23) |
| Elemental | 6.81 (3.73) | 5.88 (4.04) | 5.34 (4.22) |

The cost from turn 8 splits into its two halves (`--limit type` and `--limit spells`):

| What the two seats cannot buy from turn 8 | Quilboar lobbies | Demon lobbies |
| :--- | :--- | :--- |
| Minions of other types, and Tavern spells | 5.28 (4.24) | 5.40 (4.20) |
| Minions of other types | 4.62 (4.46) | 4.61 (4.46) |
| Tavern spells | 4.73 (4.42) | 4.86 (4.38) |

- **A seat cannot commit from the first turn.** It finishes near seventh, and 23 to 53 of the 320 committed seats are alive on turn 13, against 56% to 59% of the free seats. One type is too thin in a five-type shop to build the early board from.
- **From turn 8 the type costs little, the spells cost more, and the two together cost a place.** A seat held to one type's minions gives up 0.15 places as long as it can buy spells. It buys them, and only 7% to 13% of its boards on turn 13 are of the type. A seat that loses only the spells gives up 0.3 to 0.5 places. A seat that loses both gives up 1.0 to 1.2.
- **So the network's late game is the board it has on turn 8 plus Tavern spells.** That fits what it buys: from turn 9 in a Beast lobby, 32% of the actions of run B's last network were rolls, 12% bought a spell and 1% bought a minion. The buy limit teaches because it takes the spell away. Assigning a seat its type would not teach the same thing.

The same limit in lobbies of more types (`freeseats.py --tribes 2` and `--tribes 5`; in a five-type lobby the limit leaves every minion of the lobby's types and takes away the Tavern spells and the typeless minions), as the average place of four limited seats against four free seats of the same network:

| Minion types in the lobby | Run B's last network: limited | Free | Run E's last network: limited | Free |
| :--- | :--- | :--- | :--- | :--- |
| 1 | 5.43 | 3.57 | 4.51 | 4.49 |
| 2 | 5.24 | 3.76 | 4.78 | 4.22 |
| 5 | 5.28 | 3.72 | 5.15 | 3.85 |

- **The one-type school carried into two-type lobbies and hardly into five-type ones.** The limited seats' deficit fell from 1.9 places to none in one-type lobbies, from 1.5 to 0.6 in two-type lobbies, and from 1.6 to 1.3 in five-type lobbies.
- **A five-type lobby under the limit has the same lesson left to teach that the one-type lobby had.** Run E closed a gap of that size in 1,800 iterations. School lobbies of five types (`--school-tribes 1:...,2:...,5:...`, no new code) would train the minion game in the lobby that the yardstick is measured in.

With only the Tavern spells taken away in one-type lobbies (`bytype.py --buys minions`), run E's last network holds 1,825 stats on turn 13 on average, against 1,984 with no limit and 2,000 under the full limit. The types differ in which way the limit cuts:

- **In Quilboar lobbies the network chooses wrongly.** Its board holds 4,430 stats when it can buy only Quilboars (98% of the boards are Quilboar boards), 2,183 when it can also buy typeless minions (63%) and 2,505 with spells as well (54%). It builds a board twice as large when the typeless minions are off the menu, and it takes them when they are on it. Mech boards are larger under the limit too (4,258 against 3,684).
- **In Aberration, Murloc, Dragon and Pirate lobbies free buying is not a mistake.** The free boards are the larger ones (1,510 against 1,112, 1,646 against 1,213, 2,053 against 1,656 and 2,142 against 1,862), so there the limit has taught the type without making it the better choice.

**Run F stopped on an engine panic at iteration 1,207 and was resumed** (2026-11-28). It ran for five hours and ended at 12:44 AM Pacific on `index out of bounds` in `cards::on_activate`.

- **The bug.** Paying for a minion's Activate fires the Gold-spent triggers before the ability resolves. The Gold replaced a `Quartermaster's Hook` (a Pirate trinket that turns into a random Greater one after 40 Gold), and the new trinket completed a Triple at once: a `Designer Eyepatch` makes two Pirates a Golden one, and a `Privateer Portrait` puts a `Proud Privateer` in the hand. The board shrank under the ability, which then read its minion at the old place. It needs a Pirate lobby, that trinket and an Activate on the 40th Gold, which is why 1,200 iterations of one-type lobbies found it and nothing before had.
- **The engine fix** (`85df78d`). The payment and the ability now share one deferred-Triples pass, as every trigger pass does (`engine/docs/tavern.md` §5): the Triple forms once the ability has resolved. A scenario in `trinkets/quartermasters_hook.yaml` reproduces the panic on the old code.
- **A crash now costs one play, not the night** (`dee58eb`). An engine panic used to end the worker process and the run with it. It is now a `play.LostPlay` that names the lobbies' seeds, a `Player` whose worker died starts its pool again, and `train_lobby` plays a lost iteration again on other seeds and skips a lost check. More than `--max-lost-plays` (3) of them still stop the run.
- **The resume.** `--resume runs/school/f/latest.pt --lr 2.5e-5 --anneal-lr --iterations 1200` continues from the save at iteration 1,200 on the original learning-rate schedule (with `--resume` the anneal runs over the new iterations, so half the rate over half the iterations is the same line).
- **Where it stood.** Its own checks dipped as every restart at this rate has (place 1.93 and 0.8% against human boards at iteration 700) and were coming back at the stop: place 1.75, 1.2%, 1,127 stats on turn 13 at iteration 1,200.

The network saved at iteration 1,200, measured in the cloud as run E's last network was (boards on turn 13):

| Measure | Run E's last network | Run F at 680 | Run F at 1,200 |
| :--- | :--- | :--- | :--- |
| One-type lobbies with no limit: median board stats, mean over the types | 1,984 | 1,699 | 1,933 |
| One-type lobbies under the limit: the same | 2,000 | 1,603 | 1,889 |
| Quilboar lobbies under the limit | 4,430 | 2,150 | 3,328 |
| Two-type lobbies with no limit: median board stats | 1,972 | 1,621 | 1,908 |
| Five-type lobbies with no limit: median board stats | 1,764 | 1,543 | 1,683 |
| One-type lobbies: place of four limited seats, and of four free seats | 4.51, 4.49 | 4.88, 4.12 | 4.86, 4.14 |
| Two-type lobbies: the same | 4.78, 4.22 | | 5.00, 4.00 |
| Five-type lobbies: the same | 5.15, 3.85 | | 5.11, 3.89 |

- **The boards are almost back to run E's, with the cooling half still to come.** Runs B and E made their gains there.
- **The free seats have pulled ahead of the limited seats again, by 0.7 places.** Run E ended with the two level. Since half the seats of a school lobby buy freely, the free seats win in nine of the ten types (all but Beast), and they do it without playing the type more: in Quilboar lobbies 62% of their boards are Quilboar boards (55% before), their median board holds 1,947 stats and they place 4.17, while the limited seats hold 3,690 and place 4.83.
- **So a larger board on turn 13 still loses the lobby to a faster one.** It is the finding of run B again: places are decided by the board on turn 11. Seat by seat, the limit's lesson does not pay yet, and the free seat has no reason to take it up.

**Run F's last network: the strongest one head to head and in lobbies of one and two types, and the five-type yardstick has not moved** (all 2,400 iterations, about ten hours of training in its two parts, no play lost after the resume; measured as run E's last network was, boards on turn 13):

| The lobby's type | Board stats with no limit, run E's last network | Same, run F's | Win rate against human boards with no limit, run E's | Same, run F's | Board stats under the limit, run E's | Same, run F's | Place of four limited seats, and of four free seats, run F's |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Mech | 3,684 | 4,336 | 6.4% | 7.0% | 4,258 | 3,922 | 4.75, 4.25 |
| Dragon | 2,053 | 2,305 | 5.9% | 6.0% | 1,656 | 1,993 | 5.01, 3.99 |
| Pirate | 2,142 | 2,420 | 3.7% | 4.7% | 1,862 | 1,809 | 5.60, 3.40 |
| Demon | 2,342 | 2,637 | 2.7% | 3.3% | 2,161 | 2,642 | 4.90, 4.10 |
| Elemental | 1,756 | 1,940 | 2.7% | 2.4% | 1,601 | 1,748 | 4.86, 4.14 |
| Aberration | 1,510 | 1,578 | 1.0% | 1.2% | 1,112 | 1,150 | 5.39, 3.61 |
| Murloc | 1,646 | 1,715 | 2.0% | 1.7% | 1,213 | 1,347 | 4.97, 4.03 |
| Quilboar | 2,505 | 3,510 | 3.3% | 4.6% | 4,430 | 5,362 | 4.51, 4.49 |
| Undead | 1,241 | 1,335 | 0.6% | 0.2% | 1,016 | 986 | 4.67, 4.33 |
| Beast | 960 | 1,262 | 1.7% | 1.8% | 687 | 872 | 4.56, 4.44 |
| Mean over the types | 1,984 | 2,304 | 3.0% | 3.3% | 2,000 | 2,183 | 4.92, 4.08 |

The three school runs side by side (run B had the leveling curve only, run E the one-type school under the limit, run F the limit on half the seats and two-type lobbies):

| Measure | Run B's last network | Run E's | Run F's |
| :--- | :--- | :--- | :--- |
| One-type lobbies with no limit: median board stats, mean over the types | 1,588 | 1,984 | 2,304 |
| The same: win rate against human boards | 2.1% | 3.0% | 3.3% |
| One-type lobbies under the limit: median board stats, mean over the types | 1,293 | 2,000 | 2,183 |
| Two-type lobbies with no limit: median board stats | 1,742 | 1,972 | 2,112 |
| Five-type lobbies with no limit: median board stats | 1,798 | 1,764 | 1,852 |
| One-type lobbies: place of four limited seats, and of four free seats | 5.43, 3.57 | 4.51, 4.49 | 4.92, 4.08 |
| Two-type lobbies: the same | 5.24, 3.76 | 4.78, 4.22 | 5.00, 4.00 |
| Five-type lobbies: the same | 5.28, 3.72 | 5.15, 3.85 | 5.15, 3.85 |
| Weak types, no limit, from turn 9: share taken of the lobby's minions shown | 1.6% | 5.5% | 6.6% |
| The same, Tier 5 and 6 minions | 3.7% | 10.9% | 14.6% |
| Tier 5 and 6 cards never bought in one-type lobbies (of those shown 40 times or more) | 43 of 78 | 22 of 76 | 15 of 77 |
| Head to head against iteration 1870, four seats each over 400 lobbies (negative: the school network is ahead) | +0.07 ± 0.09 | +0.08 ± 0.09 | −0.20 ± 0.08 |

On the five-type ladder (fast ladder, 500 lobbies):

| Network | Curve | Place | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Win rate against human boards, turn 13 | Same, human stats at 10% |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Run E, iteration 1800 | standard | 1.73 ± 0.05 | 1,347 | 2.2 | 1.5% | 21.6% |
| Run E, iteration 1800, another seed | standard | 1.78 ± 0.05 | 1,208 | 2.2 | 1.2% | 19.8% |
| Run F, iteration 2400 | standard | 1.67 ± 0.04 | 1,295 | 2.6 | 1.5% | 22.0% |
| Run F, iteration 2400, another seed | standard | 1.73 ± 0.05 | 1,318 | 2.6 | 1.6% | 22.3% |
| Run E, iteration 1800 | none | 1.81 ± 0.05 | 1,137 | 0.8 | 0.8% | 16.4% |
| Run F, iteration 2400 | none | 1.80 ± 0.05 | 1,144 | 0.9 | 0.8% | 16.4% |

- **The cooling half delivered again.** At iteration 1,200 the one-type boards were still below run E's (1,933 against 1,984). At the end they are 16% above them, and 45% above run B's. Its own checks went from place 1.75 and 1.2% against human boards at iteration 1,200 to 1.67 and 1.55% at the end.
- **It is the first school network that beats the network the school started from.** Head to head against iteration 1870 it is 0.20 ± 0.08 places ahead, where runs B and E were level. On the ladder it places 1.67 and 1.73, against run E's 1.73 and 1.78.
- **With no limit it plays the weak types more and larger.** In Quilboar lobbies 73% of its boards are Quilboar boards (54% for run E's network) and the median board holds 3,510 stats (2,505). In two-type lobbies it plays Quilboar on 18% of the seats that could (11%) and Demon on 46% (38%). Elemental fell back from 35% to 21%, and Murloc and Aberration stay near nothing (2% and 5%).
- **The five-type yardstick is where it was.** 1.5% and 1.6% against human boards on turn 13, and every school network so far is between 1.2% and 1.8%. In five-type lobbies it plays Dragon on 80% of the seats that could (66%), Mech on 54% (64%) and Pirate on 18% (28%); Demon and Undead are at 5% to 6% (3% to 4%) and Quilboar at 1%.
- **Free seats beat limited seats at every lobby size, and by more as the lobby has more types:** 0.8 places with one type, 1.0 with two, 1.3 with five. In two-type lobbies the limited seats that reach turn 13 hold the larger board (2,134 stats against 1,878) and still finish a place behind. In Quilboar lobbies the two are level (4.51, 4.49) while the limited seats hold 4,792 against 3,307.
- **So the limit teaches a type's late game, and the lobby does not pay for it.** The reason is the one found after run B: places are decided by the board on turn 11, and a lobby ends about five turns after Tier 6. A seat that gives up Tavern spells for scaling minions is behind for those turns and rarely lives to collect. Training the free seat next to the limited one (this run) did not change that, because the free seat's policy is the one that wins the lobby.

**Run G puts the limit into the five-type lobby** (`runs/school/g` on the Mac mini, started 2026-11-28 at 11:59 AM Pacific from run F's last network: `--school-tribes 1:0.2,2:0.2,5:0.2 --school-buys own --school-buys-share 0.5 --seed 5`, 1,800 iterations, otherwise as run F). In a five-type school lobby the limited seats buy every minion of the lobby's five types and neither Tavern spells nor typeless minions, so the minion game is trained in the lobby that the yardstick is measured in. It is judged by the five-type row of the limited-against-free table (5.15, 3.85 for runs E and F), by the five-type ladder and by which types are played in five-type lobbies. If free seats still win by a place there, the lever left on the pure path is the length of the lobby itself.

**Run G's last network: level with run F's, and the limit in the five-type lobby did not move the five-type game** (all 1,800 iterations, 7.9 hours, finished 2026-11-28 at 7:51 PM Pacific; measured as run F's last network was, boards on turn 13):

| Measure | Run F's last network | Run G's |
| :--- | :--- | :--- |
| Five-type lobbies: place of four limited seats, and of four free seats | 5.15, 3.85 | 5.20, 3.80 |
| Two-type lobbies: the same | 5.00, 4.00 | 4.97, 4.03 |
| One-type lobbies: the same, mean over the types | 4.92, 4.08 | 4.92, 4.08 |
| Five-type lobbies with no limit: share of the seats that could play Dragon, Mech and Pirate and do | 80%, 54%, 18% | 74%, 52%, 19% |
| The same, each of the other seven types | 0% to 6% | 0% to 5% |
| Five-type lobbies with no limit: median board stats | 1,852 | 1,898 |
| Two-type lobbies with no limit: median board stats | 2,112 | 2,095 |
| One-type lobbies with no limit: median board stats, mean over the types | 2,304 | 2,206 |
| The same: win rate against human boards | 3.3% | 3.3% |
| One-type lobbies under the limit: median board stats, mean over the types | 2,183 | 2,172 |
| Weak types, no limit, from turn 9: share taken of the lobby's minions shown | 6.6% | 9.0% |
| The same, Tier 5 and 6 minions | 14.6% | 15.5% |
| Tier 5 and 6 cards never bought in one-type lobbies (of those shown 40 times or more) | 15 of 77 | 23 of 78 |
| Head to head against iteration 1870, four seats each over 400 lobbies (negative: the school network is ahead) | −0.20 ± 0.08 | −0.16 ± 0.09 |
| Head to head against run F's last network, the same way | | −0.08 ± 0.08 |

On the five-type ladder (fast ladder, 500 lobbies):

| Network | Curve | Place | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Win rate against human boards, turn 13 | Same, human stats at 10% |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Run F, iteration 2400 | standard | 1.67 ± 0.04 | 1,295 | 2.6 | 1.5% | 22.0% |
| Run F, iteration 2400, another seed | standard | 1.73 ± 0.05 | 1,318 | 2.6 | 1.6% | 22.3% |
| Run G, iteration 1800 | standard | 1.66 ± 0.04 | 1,396 | 2.4 | 1.9% | 24.0% |
| Run G, iteration 1800, another seed | standard | 1.69 ± 0.04 | 1,348 | 2.4 | 1.6% | 22.8% |
| Run F, iteration 2400 | none | 1.80 ± 0.05 | 1,144 | 0.9 | 0.8% | 16.4% |
| Run G, iteration 1800 | none | 1.74 ± 0.04 | 1,134 | 1.0 | 1.0% | 17.4% |

- **The limited seats lose the five-type lobby by as much as before.** They place 5.20 against the free seats' 3.80, where runs E and F had 5.15 against 3.85. Of the seats that reach turn 13 the limited ones hold the slightly larger board (1,782 stats against 1,726), and 501 of them get there against 937 free seats. A fifth of run G's lobbies were five-type lobbies with the limit on half the seats, and the limited play did not learn to pay there.
- **The five-type game is still played with three types.** With no limit the network plays Dragon on 74% of the seats that could, Mech on 52% and Pirate on 19%, and each of the other seven types on 5% or less (Quilboar 2%, from 1%).
- **The yardstick is in the same band.** 1.9% and 1.6% against human boards on turn 13, against run F's 1.5% and 1.6%. The run's own checks average 1.7% over its last 200 iterations, where run F's averaged 1.7% too. Every school network since run B is between 1.2% and 1.9%.
- **For places it is a slightly better network.** It is 0.08 ± 0.08 ahead of run F's last network head to head, places 1.66 and 1.69 on the ladder (1.67 and 1.73) and 1.74 with no curve (1.80). Against iteration 1870 it is 0.16 ± 0.09 ahead, the same as run F's 0.20 ± 0.08 within the noise.
- **The one-type boards are level or a little smaller.** One-type lobbies fell from 30% to 20% of the school lobbies, and the mean board with no limit is 2,206 stats against 2,304. Quilboar lobbies fell back (2,714 from 3,510, with 66% Quilboar boards from 73%) and Murloc lobbies gained (1,882 from 1,715). From turn 9 it takes more of the weak types' minions (9.0% from 6.6%), and most of that gain is in Tier 1 to 4 (6.9% from 3.9%).
- **The run dipped and recovered as every restart has.** Its checks average place 1.73 and 1.6% against human boards over the first 200 iterations, 1.80 and 1.1% over iterations 425 to 600, and 1.67 and 1.7% over the last 200.
- **So the buy limit has given what it can.** It was the way to make the network play a type's late game, and across runs E to G the network does play every type better when it is held to it. In every lobby size the free seat's game (the board of turn 8 plus Tavern spells) still wins by 0.8 to 1.4 places, and putting the limit into the five-type lobby did not change the five-type game. By the rule set before the run, the lever left on the pure path is the lobby's length, which the next part measures: longer lobbies give the limited boards time to outgrow the free ones, and the free seats still place ahead. What the network lacks is a judge of where a board is going, and that is what the solver tests after it look for.

**Longer lobbies give the boards time, and the free seats still win** (2026-11-28, run F's last network). If the minion game loses because a lobby ends about five turns after Tier 6, a lobby that lasts longer should pay for it. `LobbyConfig.flat_damage_cap` (engine: `flat_damage_cap`, a decision of the engine and not a rule of the game, §5 of `engine/docs/lobby_game.md`) caps combat damage at one number on every turn, in place of the game's caps. A game can have its own (`GameSpec.damage_cap`), and `freeseats.py --damage-cap N --turn 13,16,20,25` measures it. Four seats under the buy limit and four free seats in each of 200 lobbies, on the same seeds for every cap:

| Lobby | Damage cap | The lobby's last turn | Place of four limited seats, and of four free seats | Median board stats on turn 13: limited, free | Turn 16 | Turn 20 | Turn 25 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Two types | The game's | 15.4 | 4.88, 4.12 | 2,054, 1,970 | 3,930, 4,134 | | |
| Two types | 10 | 18.3 | 4.98, 4.02 | 1,818, 1,854 | 4,591, 4,111 | 10,177, 9,228 | |
| Two types | 5 | 28.2 | 4.88, 4.12 | 1,655, 1,794 | 3,778, 3,784 | 10,004, 8,441 | 27,054, 21,295 |
| Five types | The game's | 15.6 | 5.04, 3.96 | 1,665, 1,792 | 3,948, 4,070 | | |
| Five types | 10 | 18.6 | 5.15, 3.85 | 1,546, 1,583 | 4,135, 3,753 | 9,845, 7,549 | |
| Five types | 5 | 28.4 | 5.09, 3.91 | 1,302, 1,604 | 2,956, 3,171 | 8,218, 7,056 | 27,444, 16,030 |
| One type | 5 | 28.5 | 4.75, 4.25 | 1,617, 1,824 | 3,638, 3,873 | 10,078, 7,788 | 28,890, 16,524 |

(Boards of the seats alive on that turn. A cell is left empty where fewer than 30 seats of a side are alive. With the game's caps and one type the places are 4.92 and 4.08, over 400 lobbies.)

- **A cap of 5 nearly doubles the lobby, from 15 turns to 28, and the places do not move.** In lobbies of two and five types the free seats are ahead by the same 0.8 to 1.2 places at every cap.
- **Given the turns, the minion game does overtake.** The limited seats' boards pass the free seats' between turns 16 and 20, and on turn 25 they hold 1.3 to 1.7 times as much. But fewer of them are alive to show it: 210 of 800 against 310 in two-type lobbies, 189 against 344 in five-type lobbies. They took their damage on turns 8 to 13, where their boards are the smaller ones, and a smaller cap over more turns leaves that as it was.
- **Where the network has an engine, the longer lobby does pay.** In one-type Quilboar lobbies with a cap of 5 the limited seats place 4.05 against 4.95 (level under the game's caps) and their median board holds 100,458 stats on turn 25, and in Mech lobbies 4.42 against 4.58 with 62,503. In Pirate lobbies they are at 5.59, and over the ten types the limited seats gain 0.17 places on the game's caps.
- **Every board compounds at about a quarter a turn, at any cap.** From turn 13 to turn 25 the free seats' boards grow 20% to 23% a turn and the limited seats' 26% to 29%. A median human winner's board holds 52,039 stats on turn 13. The network's board passes that near turn 28 at the earliest, so it is not short of turns in the lobby: it grows too slowly in each of them. A longer lobby is a way to measure that and not a way to train it out.

**An endgame solver: exact projection in place of the critic** (2026-11-28, James's idea; run F's last network throughout). A chess engine does not judge an endgame it can solve. James asked for the like for scaling engines, with no human comps in it: at a late-game decision, measure by exact simulation what a move does to the board one, two or three turns on, through the combats in between. His examples were a Deathrattle board that lacks Titus Rivendare, a board that would run twice as fast with Drakkari Enchanter or Brann Bronzebeard, and one more Tier 5 or 6 Mech piece. The Stage 4 search already plays lines in exact copies of a seat's Tavern, but the critic judges them, and looking past the turn with it moved places by 0.07 at most. Here the judge is a measurement.

*The instrument* (`rl/seaglass_rl/strength.py`, `rl/scripts/review/project.py`, and `TavernGame.push_shop`, a binding for analysis that is no move of the game):

- **A board's strength** is the total stats of the sparring board it beats half the time. A sparring board is seven minions of equal Attack and Health with no text, and the combat simulator finds the one by bisection. A board of plain minions is as strong as its stats. Divine Shields, Deathrattles and Start of Combat effects make a board stronger than its stats.
- **A projection** copies a seat's Tavern as the seat knows it (`LobbyGame.belief_tavern`), puts a card in the shop, buys and plays it, and plays this turn and three more. A stand-in player that knows no card plays them: it takes the curve's upgrade, then whatever buy, play, Hero Power or Activate leaves the most stats on the board, and it rolls while it can afford a minion. After each turn the board fights a sparring board at 0.8 of its own strength, so that what a combat leaves behind (a Deathrattle, a "this game" effect, a Start of Combat gain) is in the next turn. The same turns are played on the same seeds with no card offered.
- **Nothing in it is learned, and no card is named.**

*What one card is worth.* Every Tier 5 and 6 minion of the lobby was offered to each of 329 Taverns at the start of turn 10, from 48 five-type lobbies of the network, two samples a board. The numbers are the strength of the board with the card over the board without it (two sigma is 3 to 10 points):

| Card | Boards | As turn 10 ends | One turn on | Two turns on | Three turns on |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Crimson Vindicator (Tier 6 Dragon) on Dragon boards | 76 | +41% | +42% | +41% | +39% |
| Hopebringer (Tier 5 Dragon) on Dragon boards | 75 | −2% | +3% | +11% | +13% |
| Utility Drone (Tier 6 Mech) on Mech boards | 61 | +10% | +18% | +20% | +26% |
| Resourceful Robot (Tier 5 Mech) on Mech boards | 60 | 0% | +3% | +4% | +6% |
| Falling Sky Golem (Tier 6 Mech) on Mech boards | 60 | +16% | +10% | +4% | +6% |
| Charging Czarina (Tier 5 Mech) on boards of no type | 47 | +3% | +9% | +15% | +20% |
| Hackerfin (Tier 5 Murloc) on every board | 179 | +9% | +5% | +2% | 0% |
| Drakkari Enchanter on every board | 280 | −7% | −7% | −6% | −6% |
| Brann Bronzebeard on every board | 280 | −8% | −9% | −8% | −10% |
| Titus Rivendare on every board | 280 | −8% | −10% | −11% | −12% |

The same on the boards of one-type lobbies (six lobbies and about 40 boards a type; two sigma is 5 to 10 points):

| The lobby's type | Card | As turn 10 ends | Three turns on |
| :--- | :--- | :--- | :--- |
| Mech | Utility Drone | +3% | +26% |
| Mech | Spark Snapper | −11% | +13% |
| Mech | Resourceful Robot | −8% | +9% |
| Mech | Drakkari Enchanter | −4% | +8% |
| Quilboar | Sanguine Champion | −7% | +18% |
| Quilboar | Veteran Brigand | +14% | +15% |
| Murloc | Hackerfin | +9% | +17% |
| Murloc | Sewer Escapee | −1% | +16% |
| Murloc | Brann Bronzebeard | −3% | +2% |
| Undead | Forsaken Weaver | −4% | +9% |
| Undead | Titus Rivendare | −7% | −5% |
| Aberration | N'raqi Frostcaller | −2% | +8% |
| Dragon | Crimson Vindicator | +32% | +11% |
| Dragon | Hopebringer | −4% | +3% |

- **An engine shows as a gain that grows with the turns, and one-shot power as a gain that fades.** Hopebringer (Start of Combat: give your minions +4/+3, improved for good whenever a friendly minion loses Divine Shield) costs 2% on the turn it is bought and is worth 13% three turns on. It is the card of James's early-game example, found with no name in the code. Utility Drone (end of turn: +4/+5 for each Magnetization), Resourceful Robot, Sanguine Champion (Blood Gems +2/+1 for the game) and Spark Snapper have the same shape. Hackerfin's Battlecry is worth 9% at once and nothing three turns on, and Crimson Vindicator is worth 40% at once and no more later.
- **An enabler is credited only next to its engine.** Titus, Brann and Drakkari are worth less than nothing on every kind of board the network builds, Undead and Beast boards included: those boards are no Deathrattle or Battlecry engines. The one exception is Drakkari Enchanter (end-of-turn effects trigger twice) on one-type Mech boards, which hold end-of-turn Mechs: −4%, then +8%.
- **One right piece is worth about one turn of growth.** With no card offered the board's strength grows 22% a turn (896, 1,106, 1,400 and 1,652 at the median). The best card of a kind of board adds 10% to 25% three turns on for most kinds (nothing on Demon and Pirate boards, 39% on Dragon boards), and 75 of the 85 cards are worth less than what the stand-in buys with the same Gold.

*What a second piece is worth* (`project.py --with CARD`: every board is given CARD first, in both arms; the one-type boards and seeds of the table above):

| Boards | They already hold | Card | As turn 10 ends | Three turns on | The card with no first piece: at once, three turns on |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Mech (32) | Utility Drone | Drakkari Enchanter | +11% | +44% | −4%, +8% |
| Mech (30) | Utility Drone | Spark Snapper | 0% | +15% | −11%, +13% |
| Murloc (30) | Brann Bronzebeard | Hackerfin | +26% | +26% | +9%, +17% |
| Murloc (30) | Brann Bronzebeard | Sewer Escapee | −1% | +15% | −1%, +16% |
| Beast (28) | Turquoise Skitterer | Titus Rivendare | −8% | −4% | −10%, −7% |
| Quilboar (28) | Sanguine Champion | Titus Rivendare | −7% | −7% | −7%, −14% |

- **This is James's Drakkari example, measured.** On a Mech board that holds Utility Drone, Drakkari Enchanter is worth 11% at once and 44% three turns on. The board with both is 1.8 times the board with neither after three turns (1.26 × 1.44), where the two cards taken one at a time would make 1.36 (1.26 × 1.08).
- **Brann pays the turn a Battlecry is played next to it,** and Hackerfin's goes from 9% to 26%.
- **Titus is still worth nothing.** One Deathrattle that lasts for the game (Turquoise Skitterer, Sanguine Champion) does not make the network's board a Deathrattle engine. His example needs a board the network does not build yet.
- **So projecting one card finds the next piece of an engine that is already on the board, and cannot credit the first of two.** A pair is worth far more than its two cards one at a time, and neither card alone shows it.

*The solver choosing real moves* (`rl/scripts/review/solver.py`). The question changes from what a card would be worth to what the solver would do with the shops it is dealt. 96 Taverns from the start of turn 10 (two seats from each of 48 five-type lobbies) were each copied and played to the end of turn 13 by every arm, on the same seeds and against the same sparring boards:

- **Plain**: the stand-in of the projection alone.
- **Plain, with the solver**: at each step every move open to the stand-in, a refresh and stopping are each tried on a copy, the stand-in plays the copy on to the end of turn 13, and the move with the strongest board there is made.
- **The net**: the network's own policy on the copy.
- **Search, judged by the critic**: the Stage 4 search as it was left (8 candidates, 32 lines to the end of the turn, the network playing the lines).
- **Search, judged by strength now**: the same search, each line scored by the measured strength of its board as the turn ends.
- **Search, judged by strength on turn 13**: the same search with lines that play on through the turns and the sparring combats to the end of turn 13, scored by the measured strength of the board there. This is the solver with the network as its stand-in (`SearchSpec.value = "strength"`, `SearchSpec.ahead`; `ladder versus --search-value strength --search-ahead K`).

Strength of each arm's board over the network's own board, board by board (geometric mean; two sigma on turn 13):

| Arm | As turn 10 ends | Turn 11 | Turn 12 | Turn 13 | Boards ahead of the network's on turn 13 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Plain stand-in | 0.91x | 0.85x | 0.74x | 0.66x ± 8% | 10% |
| Plain stand-in, its moves chosen by projection to turn 13 | 0.88x | 0.87x | 0.84x | 0.94x ± 7% | 42% |
| Search, judged by the critic | 1.02x | 1.04x | 1.09x | 1.08x ± 6% | 57% |
| Search, judged by strength now | 1.14x | 1.14x | 1.19x | 1.21x ± 7% | 78% |
| Search, judged by strength on turn 13 | 1.01x | 1.04x | 1.15x | 1.29x ± 8% | 75% |
| The network in the game itself (the seats still alive) | 0.97x | 0.94x | 0.98x | 0.95x | |

- **With the network as its stand-in, the solver beats the network.** Three turns of moves chosen by measured strength leave a board 1.29 times as strong as the network's own play leaves (median strength 3,234 against 2,590), on three boards in four. The same search judged by the critic leaves 1.08 times. A measurement is the better judge of what makes a board strong.
- **Looking three turns on gives up the present for it.** Judged by strength now, the search is 14% ahead at once and 21% ahead on turn 13. Judged on turn 13, it is level at once and 29% ahead there. The two differ by 1.08 ± 7% on turn 13, so most of the gain is the judge and a smaller part is the look-ahead.
- **The stand-in matters more than the solver.** The plain stand-in is at 0.66 of the network after three turns. A first solver built on it (every move open to the stand-in tried on a copy and projected to turn 13, two samples a move) is 1.44 ± 7% times its stand-in on turn 13 and still behind the network. The copy is a fair place to compare: the network's boards in the game itself are within 6% of its boards in the copies.
- **The gain is in the kind of board more than in its stats.** In stats the solver's board is 1.13 ± 6% times the network's. By the board's type the gain in strength is 1.64 on Mech boards (14), 1.32 on boards of no type (30), 1.20 on Dragon boards (26) and 1.10 on Pirate boards (17).
- **It builds on the engines the projection found, and starts no new one.** Hopebringer is on 24 of the solver's 96 last boards (20 of the network's own) and Resourceful Robot on 13 (7). The network and its three searches hold Titus, Brann or Drakkari on none of their 96 boards each.

*A solver seat in real lobbies* (Mac mini, 2026-11-28, 7:52 to 9:22 PM Pacific, code at `7afc4a4`). The copies start on turn 10 and fight sparring boards. In a lobby the seat chooses by measured strength from turn 1, against boards that are not its own, and pays for a weaker turn with Health. Four searching seats play four plain seats of run F's last network (`ladder versus NET NET --search-a --search-sims 32 --search-temperature 0`, both sides on the standard curve, the same seeds for every judge). The place is the searching side's: 4.5 is level, and the plain side is at 9 minus it. Each pair of numbers is the searching seats and then the plain seats, and the boards are medians over the seats alive on that turn:

| The search's judge | Lobbies | Searching side's place | Health on turn 10 | Seats alive on turn 13 | Board stats on turn 10 | Turn 13 | Turn 15 | Win rate against human boards, turn 13 | Seconds a lobby |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| The critic (the Stage 4 search) | 200 | 4.32 ± 0.12 | 21.7, 20.2 | 51%, 42% | 704, 637 | 1,937, 1,814 | 3,330, 3,666 | 3.2%, 3.1% | 4.4 |
| Measured strength as the turn ends | 200 | 4.12 ± 0.11 | 23.9, 18.2 | 53%, 39% | 622, 666 | 1,693, 1,804 | 3,078, 3,382 | 3.1%, 2.9% | 6.9 |
| Measured strength two turns on | 100 | 4.10 ± 0.18 | 21.9, 20.4 | 55%, 41% | 686, 653 | 2,072, 1,784 | 4,091, 3,468 | 3.7%, 2.7% | 31 |

- **Measured strength is the better judge in a real lobby too.** With it the searching side places 4.12, against 4.32 with the critic: 0.20 ± 0.16 places apart, lobby by lobby on the same seeds. At 4.12 the searching seats are 0.76 places ahead of the plain seats of the same network, which is what the critic's search was worth to iteration 1870 in Stage 4 (4.11 to 4.13). For this network the critic's search is worth half of that.
- **Judged as the turn ends, it wins on Health and not on the late board.** On turn 10 its seats hold 23.9 Health against 18.2, and 90% of them are alive against 83%. From turn 10 on its boards hold 3% to 11% fewer stats than the plain seats' (strength is not stats, and more of its weaker seats are still alive to be counted), and they win as often against human boards. It is a better player of each turn and not a builder.
- **Judged two turns on, it places the same and holds the larger board.** It places 4.10 ± 0.18, level with the judge of this turn on the same 100 lobbies (+0.04 ± 0.24). Its median board is 5% above the plain seats' on turn 10, 16% on turn 13 and 18% on turn 15, with more of its seats alive to be counted, and it wins 3.7% against human boards on turn 13 where the plain seats win 2.7%. With 100 lobbies (219 and 165 boards on turn 13) the board numbers are a first reading.
- **Looking ahead costs 4.5 times the search of one turn:** 31 seconds a lobby on six workers of the Mac mini, against 6.9, and 4.4 for the critic's search.

*Does the look-ahead search train in?* (Mac mini, 2026-11-28 11:31 PM to 2026-11-29 7:26 AM Pacific, code at `16da555`). `distill generate` played 800 five-type lobbies of run F's last network with four seats searching by measured strength two turns on (`--search-value strength --search-ahead 2 --search-sims 32 --search-temperature 0`): 526,201 decisions, 482,294 of them searched, in 7.8 hours on six workers. `distill train` then trained run F's last network toward the search's policy for two epochs, with the usual anchor to its starting policy, at three learning rates. Each student is judged without search against the network it started from (400 lobbies, four seats each, both sides on the standard curve) and on the fast ladder. The last two rows are students of the same data trained toward a softer target (`--target-step`, below), in the cloud at the lowest learning rate.

| Student | Cross-entropy to the search's policy, held-out games | Its first choice is the search's | Its first choice is the starting network's | Place against the start, no search | Board stats on turn 13 (student, start) | Fast ladder place | Win rate against human boards on the ladder, turn 13 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| The starting network (run F's last) | 1.286 | 70.2% | | 4.5 | | 1.67, 1.73 | 1.5%, 1.6% |
| Learning rate 3e-5 | 0.989 | 68.5% | 89.3% | 4.79 ± 0.09 | 1,753, 1,861 | 1.78 ± 0.05 | 1.4% |
| Learning rate 1e-4 | 0.971 | 68.7% | 90.2% | 4.84 ± 0.08 | 1,716, 1,876 | 1.74 ± 0.05 | 1.3% |
| Learning rate 3e-4 | 0.971 | 68.5% | 89.7% | 4.87 ± 0.09 | 1,720, 1,753 | 1.82 ± 0.06 | 1.3% |
| A tenth of the step toward the search (`--target-step 0.1`) | 1.280 | 70.1% | 98.5% | 4.49 ± 0.09 | 1,807, 1,829 | | |
| Three tenths of the step (`--target-step 0.3`) | 1.223 | 70.0% | 97.8% | 4.51 ± 0.09 | 1,853, 1,828 | | |

- **Trained toward the search's policy, the students are worse than the network they started from.** They lose 0.29 to 0.37 places to it with no search on either side, hold 2% to 9% fewer stats on turn 13, finish first 10% of the time where the starting network's seats finish first 15%, and are level or behind on the ladder.
- **They learned the spread of the search's picks, and not the picks.** The search's target puts 85% on one action on average, and more than 99% on 43% of decisions. The network's first choice is that action on 70.2% of held-out decisions. After training the students fit the targets better as distributions (cross-entropy 1.29 to 0.97) and their first choice is the search's less often (68.5% to 68.7%). Their policies are flatter: 4.5 to 4.7 legal actions hold more than 1% where the starting network has 2.9, and their first choice has 67% to 68% where it has 79%. A policy that is told on each decision that one action is certain, and a different one the next time the same position comes up, learns to hedge. A hedged policy plays worse.
- **A softer target takes the damage away and gives nothing.** `distill train --target-step K` moves the target only the share K of the way from the network's own policy to the search's (in log space, so the network keeps its own preferences among the actions the search did not look at). At a tenth and at three tenths of the step the students are level with the start (4.49 and 4.51 ± 0.09) with boards of the same size. Their first choice is still the search's no more often than the starting network's was. This is what Stage 4's distillation of the critic's search found too: the share of decisions on which the student agrees with the search never rises above the start's.
- **The search's pick is mostly the luck of the future it sampled.** `repeats.py` runs the search twice on the same decision with different seeds (64 Taverns of run F's last network copied at the start of turn 10, 382 decisions, 8 candidates and 32 lines, with nothing random in the search but the game itself):

| The search's judge | The two searches pick the same action | A search picks the network's first choice | Noise in one candidate's score | A candidate's score in one search against the other (correlation) | One search's pick over the network's first choice, judged by the other search |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Measured strength as the turn ends | 84.0% | 85.6% | 8% | 0.58 | +0.4% ± 0.3% of strength a decision |
| Measured strength two turns on | 67.0% | 76.2% | 15% | 0.16 | −0.4% ± 0.7% |

- **Two turns on, a search agrees with itself less often than with the network.** The lines that judge a candidate play two more turns of shops that nobody has seen yet, and with 32 lines a decision each candidate gets a handful. A candidate's score in one search says little about its score in the next (correlation 0.16), so most of what separates the candidates in one search is the shops its lines happened to draw. Where the network is unsure (less than 60% on its first choice) two searches agree on 42% of decisions. At the look-ahead's cost of 31 seconds a lobby, a pick as repeatable as the one-turn judge's would take about seven times the lines.
- **The gain in the lobby is real, and it is a small edge on many decisions.** The judge of this turn is worth 0.4% of strength a decision when a second search is the judge, and a seat makes about 20 decisions a turn from turn 8 on, which is the size of the gain on the copies (1.14 times in one turn). The look-ahead's edge is too small to see in 764 searches, and over a whole game its seats still hold boards 16% larger on turn 13. An edge of that size is found by averaging over many decisions. A student shown one noisy pick for each decision has nothing to average.
- **Many of the differences are between plays that end the same.** Plays are 41% of the network's first choices, and the search's pick differs on 41% of those. Where it does, the search prefers another play 94% of the time. Playing a card costs nothing, so most of these are likely the same cards in another order, slot or target, and the lines cannot tell them apart.

*A learned judge for the search* (2026-11-29, `rl/seaglass_rl/judge.py`; run F's last network throughout). The search stays on when the seat plays, and what is trained is the number its lines are scored by. The judge is a second network of the model's own shape with one output, read as a line's turn ends. The one-turn search scored by it (`--search-value judge`) costs what the search scored by strength as the turn ends costs, which is less than a quarter of the look-ahead's.

**The first judge was trained on the turn ends of ordinary games, and as the search's judge it added nothing.** `judge generate` played 3,000 lobbies of eight plain seats and kept every seat's turn end with the measured strength of its board then and two turns later (299,043 turn ends, 11 minutes on four cloud cores). The judge learned the growth between the two. On held-out lobbies it explains 80% of the variance of the growth, where the turn number alone explains 65%. Scoring the lines of the search with the strength now plus that growth changed the pick on 8% of the turn-10 decisions of `repeats.py`, and its candidate scores follow the look-ahead reference below no better than the strength now alone does (0.34 against 0.32).

**Inside one decision, most of a lead in strength now is gone two turns on.** `judge lines` plays ordinary lobbies and, at 15% of the seats' shopping decisions, copies the Tavern and runs the look-ahead search on the copy with every line traced: the state the line's first turn ended in, the strength measured then, and the strength measured two turns on. The lines of 120 lobbies (554,502 lines of 20,902 decisions, an hour on four cloud cores):

| Turns | Share of a lead in strength now that is kept two turns on, between the lines of one decision | The same between all the lines of a turn | Spread of the strength two turns on between the lines of one decision (log2) | The same between lines that end the turn at once, which share one state |
| :--- | :--- | :--- | :--- | :--- |
| 3 to 4 | 0.09 | 0.13 | 0.45 | 0.46 |
| 5 to 6 | 0.20 | 0.37 | 0.42 | 0.43 |
| 7 to 8 | 0.25 | 0.53 | 0.43 | 0.46 |
| 9 to 10 | 0.46 | 0.84 | 0.29 | 0.26 |
| 11 to 12 | 0.41 | 1.01 | 0.25 | 0.24 |
| 13 on | 0.51 | 1.08 | 0.21 | 0.19 |

- **Between seats a stronger board stays as much stronger, and between the lines of one decision it keeps half of its lead at most.** From turn 11 two boards of different seats that differ by 10% now differ by 10% two turns on. Two lines of one decision differ in one move and the rest of that turn, and of a 10% lead one of them has now, 1% to 5% is left two turns on. The first judge learned the first relation from turn ends and the search asks about the second, so that judge kept the strength now at its full weight. The strength now is what a line bought this turn, and much of it is spent tempo.
- **Most of the spread is the luck of two turns of shops.** Lines that end the turn at once all leave the same state behind, and two turns on their boards are spread as widely as the boards of all the lines of the decision. What a move changes about the board two turns on is small next to what the shops change, which is why one look-ahead search says so little.
- **The measurement has noise of its own.** One measurement of a board's strength is off by 4% to 7% (the spread of the strength now between lines that share one state).

**The judge as rebuilt predicts the strength two turns on from the strength now and the state** (`model.Judge`). Its prediction is a level for the turn, plus a share of the measured strength now for the turn, plus the network's value of the state the turn ended in. The shares start from the first column of the table. The loss is taken inside each decision (a line's strength two turns on against the mean of its decision's lines, plus a tenth of the plain loss to keep the level), because the search only ever compares the lines of one decision. Trained for four passes on the lines above with twelve lobbies held out (12 minutes on four cloud cores), on the held-out lobbies:

| Turns | A line's strength two turns on follows its strength now (correlation inside a decision) | It follows the judge |
| :--- | :--- | :--- |
| 3 to 4 | 0.19 | 0.28 |
| 5 to 6 | 0.13 | 0.24 |
| 7 to 8 | 0.13 | 0.19 |
| 9 to 10 | 0.27 | 0.39 |
| 11 to 12 | 0.24 | 0.32 |
| 13 on | 0.30 | 0.38 |
| All | 0.16 | 0.28 |

The judge also tells different states apart, which a longer horizon needs (below): of the differences between the held-out decisions of one turn it explains 56% (turns 3 to 4) to 93% (turn 13 on).

**One search by the judge follows the true look-ahead value as well as two look-ahead searches.** The reference is the look-ahead search run eight times on each of the 382 turn-10 decisions of `repeats.py` (`--ahead 2 --reps 8`). The mean of its last three searches is the judge of everything else: a candidate's score against the mean of its decision's candidates, over the candidates every search looked at (`repeats.py --summary ... --reference`). Three searches are still a noisy judge, so the numbers are low for every row and only their order counts.

| The search's judge | One search follows the reference | Two searches | The two searches pick the same action | A search picks the network's first choice |
| :--- | :--- | :--- | :--- | :--- |
| Measured strength two turns on (the look-ahead itself) | 0.28 | 0.38 (four: 0.46) | 67.0% | 76.2% |
| Measured strength as the turn ends | 0.32 | 0.37 | 84.0% | 85.6% |
| The first judge (turn ends) | 0.34 | 0.38 | 83.2% | 83.5% |
| The judge trained on lines | 0.37 | 0.42 | 90.3% | 89.5% |

- **One search by strength as the turn ends is already a better guide to the board two turns on than one look-ahead search.** The look-ahead asks the right question and drowns the answer in two turns of shops.
- **The judge is the best of the three at one search's cost.** One search by it is worth two look-ahead searches, which cost nine times as much, and its pick repeats nine times in ten.
- **Its scores are small, so its search stays close to the policy.** The judge's candidates differ by 0.08 log2 inside a search where strength now has 0.12, since it predicts an average, and the search adds a candidate's score to the policy's own preference. It picks the network's first choice on 89.5% of decisions. The copies test below runs it at the usual weight and at two, four and eight times the weight (`--search-c-scale`).
- **More lines did not change this.** A trial judge on 231,000 of the lines scored the same against the reference (0.37 and 0.42). Two searches by the judge agree with each other on a candidate's score only as far as two searches by strength now do (correlation 0.61 and 0.58), so what limits one search is the handful of lines a candidate gets within this turn, and not the judge.

**On the copies the judge's search builds the stronger board by turn 13 once the search gives its scores enough weight** (`solver.py --arms net,now,judge`: 200 Taverns copied at the start of turn 10 from 100 lobbies, each arm plays its copy to the end of turn 13; strength over the plain network playing the same copy, geometric mean, two sigma about 5%). The weight is the search's `c_scale` (`--search-c-scale`), which sets how far a candidate's score moves the pick away from the policy's own order. Every test before this one ran at weight 1.

| The search's judge | Weight | Turn 10 | Turn 11 | Turn 12 | Turn 13 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Strength as the turn ends | 1 | 1.13 | 1.16 | 1.20 | 1.22 |
| | 2 | 1.16 | 1.21 | 1.26 | 1.27 |
| | 4 | 1.19 | 1.23 | 1.26 | 1.24 |
| The judge | 1 | 1.09 | 1.14 | 1.16 | 1.20 |
| | 2 | 1.10 | 1.18 | 1.23 | 1.27 |
| | 4 | 1.14 | 1.22 | 1.25 | 1.30 |
| | 8 | 1.15 | 1.22 | 1.28 | 1.35 |
| The judge trained on the Mac mini's lines (below) | 8 | 1.14 | 1.21 | 1.31 | 1.39 |
| | 16 | 1.11 | 1.21 | 1.26 | 1.30 |
| The same judge with 64 lines a search (`--sims 64`) | 8 | 1.16 | 1.24 | 1.35 | 1.41 |

With the search on in turn 10 only and the plain network playing turns 11 to 13 (`--arms now1,judge1`), which is the judge's own question:

| The search of turn 10 | Weight | Turn 10 | Turn 11 | Turn 12 | Turn 13 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Strength as the turn ends | 1 | 1.13 | 1.09 | 1.06 | 1.06 |
| The judge | 1 | 1.09 | 1.06 | 1.04 | 1.05 |
| The judge | 2 | 1.10 | 1.07 | 1.07 | 1.08 |

- **A turn of search by strength now is worth 13% that turn and 6% two turns later.** This is the half that the lines kept, measured on whole turns.
- **The judge does what it was trained for, by a margin too small to see.** At weight 2 its turn gives up 2% of strength now and holds its lead (10% that turn, 7% two and three turns on, where strength now holds 6%). Against strength now two turns on that is 1.01 ± 0.03 on 200 boards.
- **Both searches were held too close to the policy.** At twice the weight the search by strength now builds boards 4% stronger from turn 11 (1.04 ± 0.02 on turn 11), and the judge's gains 6% by turn 12 (1.06 ± 0.03).
- **More weight makes the search by strength now greedier, and makes the judge's a builder.** From weight 1 to 4 the search by strength now gains on the turn it plays (1.13, 1.16, 1.19 on turn 10) and stops gaining on turn 13 (1.22, 1.27, 1.24). The judge's search gains at every weight tried and most on the last turn (1.20, 1.27, 1.30, 1.35 on turn 13). Its scores are an average and therefore small, so it needs the weight to be heard over the policy.
- **The weight has a best value near 8 for the judge.** The judge trained on five times the lines builds 1.39 at weight 8 on turn 13 and 1.30 at weight 16 (0.94 ± 0.05 of its own board at weight 8). Twice the lines a search adds nothing that shows: 1.02 ± 0.02 of the board at 32 lines on turn 10 and 1.01 ± 0.05 on turn 13, at twice the cost. The search is limited by the number its lines are scored with and not by how many lines it plays.
- **Each at its best weight, the judge's board is level on turn 10 and ahead on turn 13.** The judge at weight 8 against strength now at weight 2, board for board: 0.99 ± 0.03 on turn 10, 1.01 on turn 11, 1.02 on turn 12 and 1.06 ± 0.05 on turn 13 (against strength now at weight 4: 0.96 ± 0.03 on turn 10 and 1.08 ± 0.05 on turn 13). This is the shape the look-ahead search had at 4.5 times the cost (1.01 on turn 10 and 1.29 on turn 13 when it aimed every turn at turn 13). Seven settings were tried on the same 200 boards, so the 6% is a first reading until the lobbies confirm it.

**In real lobbies the judge's search beats the search by strength as the turn ends, at the same cost** (Mac mini, 2026-11-29, 9:03 AM to 12:25 PM Pacific, code at `385a3cd`). The judge for this test was trained on the Mac: `judge lines` on six processes traced 2,752,084 lines of 600 lobbies in 88 minutes, and `judge train --within` made four passes over them in 11 minutes on the GPU. On its held-out lobbies a line's strength two turns on follows this judge 0.30 and the strength now 0.15, and the same on the cloud's 554,502 lines, none of which it saw (0.30 and 0.15, where the cloud's judge had 0.28 on its own held-out lobbies). Five times the lines added 0.02.

Four seats search by the judge and four by strength as the turn ends, in the same 400 lobbies, with the same network, the same search (8 candidates, 32 lines, weight 1) and the standard curve on both sides (`ladder versus NET NET --search-a --search-b --search-value judge --search-b-set value=strength`). Every seat searches, so 4.5 is level. Boards are medians over the seats alive on that turn:

| | The judge's search | The search by strength as the turn ends |
| :--- | :--- | :--- |
| Place | 4.38 ± 0.09 | 4.62 ± 0.09 |
| Top four | 52% | 48% |
| First, eighth | 15%, 14% | 10%, 11% |
| Board stats on turn 7 | 159 | 152 |
| Turn 10 | 694 | 628 |
| Turn 13 | 1,934 | 1,731 |
| Turn 15 | 3,434 | 3,177 |
| Health on turn 7 | 31.6 | 33.1 |
| Turn 10 | 20.7 | 21.3 |
| Turn 13 | 18.0 | 17.0 |
| Seats alive on turn 10 | 86.4% | 88.8% |
| Turn 13 | 48.4% | 45.4% |
| Turn 15 | 25.6% | 20.4% |
| Win rate against human boards, turn 13 | 3.7% | 3.1% |
| Against human boards at a tenth of their stats, turn 13 | 34.4% | 31.1% |
| Actions a turn | 12.7 | 11.9 |

- **The judge's search is a quarter of a place ahead of the search it replaces.** Its seats place 4.38 and the other four 4.62, which is 0.12 ± 0.09 from level for each side, and they finish first 15% of the time against 10%. The search by strength as the turn ends was the best one-turn search before it: against plain seats it placed 4.12, which is 0.76 places ahead of them, where the critic's search placed 4.32.
- **It pays a little early and holds the larger board from turn 8.** Its boards are level to turn 6, 4% larger on turn 7, 9% on turn 8, 10% on turn 10 and 12% on turn 13. Its seats are 1.5 Health behind on turn 7 and fewer of them are alive on turn 10 (86.4% against 88.8%); from turn 12 more of them are alive, and on turn 15 a quarter are, against a fifth. They finish eighth more often as well (14% against 11%): the judge trades some safety for the board, and the trade pays on average.
- **This is the look-ahead search's shape at less than a quarter of its cost.** The search by measured strength two turns on held boards 16% larger than the plain seats' on turn 13 and was level in place with the search by strength as the turn ends (+0.04 ± 0.24 on 100 lobbies). The judge is trained on that search's lines, costs what the one-turn search costs (15 seconds a lobby with all eight seats searching on six workers), and is ahead in place on 400 lobbies.
- **Against human boards it is a step of the usual size.** On turn 13 its boards win 3.7% against 3.1%, and 34% against 31% when the human boards are cut to a tenth of their stats. One round of the judge moves the boards by a tenth where the gap is twenty to thirty times.

**The weight's gain on the copies does not show in the lobbies.** The same 400 lobbies again, with each search at its best weight on the copies: the judge at weight 8 against strength as the turn ends at weight 2 (`--search-c-scale 8 --search-b-set value=strength,c_scale=2`).

| | The judge's search, weight 8 | The search by strength as the turn ends, weight 2 |
| :--- | :--- | :--- |
| Place | 4.42 ± 0.09 | 4.58 ± 0.09 |
| First, eighth | 15%, 13% | 10%, 12% |
| Board stats on turn 7 | 167 | 152 |
| Turn 10 | 674 | 595 |
| Turn 13 | 1,809 | 1,615 |
| Seats alive on turn 10 | 85.3% | 87.5% |
| Turn 13 | 47.8% | 44.2% |
| Gold left as a turn ends | 0.54 | 0.32 |

- **The judge is ahead again, by as much as before within the noise:** 0.16 places between the two sides, where it was 0.24 at weight 1, and each number is good to 0.18. Its boards are 13% larger on turn 10 and 12% on turn 13.
- **At weight 8 the search starts to follow the noise of its lines.** Its seats leave 0.54 gold unspent a turn, where the same judge at weight 1 left 0.20: a search that follows its scores this far ends some turns early on what a handful of lines happened to draw. The copies have no opponents and no Health, and a gain of 4% to 6% on them is not a gain in places.

**And at weight 2 the search by strength now is the worse of its own two settings.** The same 400 lobbies a third time, the search by strength as the turn ends at weight 2 against itself at weight 1:

| | Strength as the turn ends, weight 2 | Weight 1 |
| :--- | :--- | :--- |
| Place | 4.60 ± 0.09 | 4.40 ± 0.09 |
| First, eighth | 11%, 13% | 14%, 12% |
| Board stats on turn 10 | 591 | 628 |
| Turn 13 | 1,584 | 1,646 |
| Seats alive on turn 13 | 44.4% | 47.4% |
| Gold left as a turn ends | 0.33 | 0.24 |

- **The weight that built the stronger board on the copies loses a fifth of a place in the lobbies.** On the copies weight 2 was 4% ahead from turn 11. In the lobbies its boards are 6% smaller on turn 10 and 4% on turn 13.
- **So the judge at weight 8 was 0.16 places ahead of an opponent that is itself 0.20 behind the search at weight 1.** Weight 1 is the setting for both searches from here on.
- **The copies overrate a search that follows its scores further.** A copy grades the board with the measure the search maximizes, the sparring board it beats half the time. A lobby grades it against the boards of seven other seats, and a search that trusts one measurement of 32 lines more also ends more turns with Gold unspent. A setting of the search is tested in lobbies from here on, and the copies are kept for comparing judges at one setting.

**Against plain seats the judge's search places 4.04** (Mac mini, 2026-11-29, 5:39 to 6:33 PM Pacific, code at `a56fe48`). The first lobby test again, now with the learned judge at weight 1 and no Health table: four searching seats against four plain seats, 400 lobbies on the seeds of the table under *A solver seat in real lobbies*, in that table's columns:

| The search's judge | Lobbies | Searching side's place | Health on turn 10 | Seats alive on turn 13 | Board stats on turn 10 | Turn 13 | Turn 15 | Win rate against human boards, turn 13 | Seconds a lobby |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| The learned judge | 400 | 4.04 ± 0.08 | 23.8, 19.1 | 54%, 39% | 676, 656 | 1,825, 1,821 | 3,315, 3,498 | 3.3%, 3.0% | 8.2 |

- **It is the best of the four searches against plain seats, within the noise of the nearest two.** On the lobbies they share it is 0.30 ± 0.18 places better than the critic's search (200 lobbies), 0.10 ± 0.17 better than the search by strength as the turn ends (200), and level with the look-ahead of two turns (0.00 ± 0.26 on 100) at about a quarter of its time.
- **Against plain seats it wins early and on Health.** Its seats finish first 17% of the time and eighth 8%, and the plain seats the reverse. Its boards are 15% larger on turn 5, 11% on turn 7 and 3% on turn 10, it holds 4.7 more Health on turn 10, and 54% of its seats are alive on turn 13 against 39%. From turn 12 the boards are level, as medians over the seats alive, and its side has kept more of its weaker seats alive.

**A judge of four turns, made from lines of two, predicts better and builds the weaker board from turn 10** (`judge train --bootstrap`). Each traced line keeps the state it reached two turns on. The two-turn judge scores that state, and a new judge learns to predict the score from the state the line's first turn ended in. It looks four turns ahead with no line played past two, and the luck of the last two turns is already averaged out of its targets. It was trained in the cloud on 279,204 lines of 60 lobbies (four passes, four minutes) and checked against 138,270 lines of 30 other lobbies that were played four turns on (`judge lines --ahead 4`, `judge check`):

| Turns | A line's strength four turns on follows its strength now (correlation inside a decision) | It follows the two-turn judge | It follows the four-turn judge |
| :--- | :--- | :--- | :--- |
| 3 to 4 | 0.033 | 0.110 | 0.140 |
| 5 to 6 | 0.020 | 0.149 | 0.175 |
| 7 to 8 | 0.051 | 0.166 | 0.180 |
| 9 to 10 | 0.123 | 0.282 | 0.311 |
| 11 to 12 | 0.178 | 0.269 | 0.284 |
| 13 on | 0.218 | 0.337 | 0.356 |
| All | 0.051 | 0.202 | 0.227 |

- **Four turns on, the strength now says almost nothing about which line of a decision is ahead** (0.05, against 0.15 two turns on).
- **Bootstrapping works as a way to look further.** The four-turn judge is ahead of the two-turn judge in every band. A judge trained directly on half of the four-turn lines reaches 0.215 on the other half, where the bootstrapped judge has 0.230 and the two-turn judge 0.204, and a line of four turns costs twice a line of two to play.
- **On the copies its board is the weaker one through turn 13.** At weight 8, over the plain network on turns 10 to 13: the two-turn judge 1.14, 1.21, 1.31, 1.39 and the four-turn judge 1.05, 1.15, 1.22, 1.29, which is 0.92 ± 0.03 to 0.93 ± 0.05 of the two-turn judge's board on the same copy. A judge that looks four turns on from turn 10 builds for turn 14. The copies end on turn 13, and in a lobby half the seats are out by then.

**What a place owes to the board now and to the board ahead** (`judge place`). The two results above ask the same question: how much of the board now should a seat give up for the board later. The answer is in the final places of ordinary games. `judge generate` had played 3,000 lobbies of plain seats and kept every turn end with the strength measured then, two turns on and four turns on, and the seat's final place (299,043 turn ends). All eight seats are the same network, so what differs between them is luck. For the seats of one turn and Health band, `place_fit` takes the worth of the strength now as what it changes before the horizon (the chance of being knocked out, or of winning, times the places that means, plus its slope among the seats alive at the horizon), and the worth of the strength at the horizon as its slope among those seats times the share alive. Both are places per doubling of strength. The table is the first as a share of their sum, for the two-turn horizon (Health includes Armor; an empty cell has under 600 seats):

| Turn | Health to 10 | 11 to 20 | 21 to 30 | Above 30 |
| :--- | :--- | :--- | :--- | :--- |
| 5 | | | 0.12 | 0.06 |
| 6 | | | 0.16 | 0.06 |
| 7 | | 0.37 | 0.23 | 0.12 |
| 8 | 0.60 | 0.46 | 0.36 | 0.16 |
| 9 | 0.66 | 0.54 | 0.40 | 0.13 |
| 10 | 0.72 | 0.62 | 0.46 | 0.24 |
| 11 | 0.76 | 0.65 | 0.49 | 0.26 |
| 12 | 0.80 | 0.66 | 0.47 | 0.31 |
| 13 | 0.80 | 0.71 | 0.48 | 0.45 |

- **A healthy seat should play for the board two turns on, and a seat low on Health for the board it has.** Above 30 Health on turn 9 nobody is knocked out within two turns: a doubling of strength two turns on is worth 1.48 places and a doubling now 0.23. At 10 Health or less on the same turn, 65% are knocked out within two turns, a doubling now is worth 1.24 places and a doubling two turns on 0.63.
- **This is the judge's record in the lobbies.** Its seats hold the larger board and finish first half again as often, and they also finish eighth more often (14% against 11%). The judge plays for turn 12 with 8 Health left on turn 10.
- **Four turns on, the board now counts for half or more from turn 8 at any Health** (0.49 to 1.0 in the same fit for the four-turn horizon, and 0.04 to 0.34 through turn 6). A four-turn judge has something to add in the first six turns only, which is what the copies from turn 10 showed.
- **The judge now carries the table** (`Judge.tempo`, `Judge.scoring`): the search scores a line by the table's share of its measured strength now, for the seat's turn and Health, and the rest of the judge's prediction. A judge with no table scores as before.

**In the lobbies the table is level with the judge without it** (Mac mini, 2026-11-29, 4:01 PM to 5:39 PM Pacific, code at `a56fe48`). The table was fitted again on the Mac mini from 299,456 turn ends of 3,000 lobbies (`judge_place_school-f-iter2400_mac.txt`; on turn 10 the strength now's share is 0.75, 0.75, 0.48 and 0.20 from the lowest Health band to the highest). Four seats searching by the judge with the table against four searching by the judge without, both at weight 1, in the 400 lobbies of the earlier tests:

| | The judge with the Health table | The judge without |
| :--- | :--- | :--- |
| Place | 4.46 ± 0.09 | 4.54 ± 0.09 |
| First, eighth | 11.9%, 11.6% | 13.1%, 13.4% |
| Health on turn 9 | 24.7 | 23.8 |
| Seats alive on turn 10 | 87.4% | 85.6% |
| Turn 11 | 75.1% | 72.8% |
| Turn 13 | 47.8% | 46.9% |
| Board stats on turn 10 | 691 | 692 |
| Turn 13 | 1,894 | 1,918 |
| Turn 15 | 3,175 | 3,542 |

- **The place is level:** the side with the table is 0.04 ± 0.09 better than 4.5.
- **It moves both ends of the judge's record toward the middle.** Against the search by strength now, the judge finished first more often and eighth more often. With the table its seats finish eighth 185 times against 215 and first 190 times against 210, hold half a point to a point more Health on turns 8 to 10, and two more in a hundred are alive on turns 10 and 11. Each of these is inside its own error, and the mean place barely moves.
- **The boards are the same through turn 13** (within 2.5%), and 6% to 10% smaller on turns 14 and 15, where a third to a quarter of the seats are still alive.
- **The judge with the table is kept as the standard.** It costs nothing and did not place worse. How the score is split by Health is not where the places are: what is left is what the judge can see ahead, which is set by who plays the futures of its lines.

**With the four-turn judge as a third term** (`judge place --far`). The same fit with three boards: now, two turns on and four turns on. The seats alive two turns on go on in the same three ways to the fourth turn, the strength now and the strength two turns on are each worth what they change of that, and the strength four turns on is worth its slope among the seats alive then. Each cell is the share of the score for the strength now, and then the four-turn board's share of the rest:

| Turn | Above 30 Health | 21 to 30 | 11 to 20 |
| :--- | :--- | :--- | :--- |
| 3 | 0.03, 0.90 | | |
| 4 | 0.08, 0.86 | | |
| 5 | 0.10, 0.75 | 0.12, 0.65 | |
| 6 | 0.14, 0.66 | 0.16, 0.54 | |
| 7 | 0.18, 0.59 | 0.24, 0.45 | 0.36, 0.44 |
| 8 | 0.21, 0.46 | 0.36, 0.38 | 0.46, 0.35 |
| 9 | 0.19, 0.41 | 0.41, 0.35 | 0.55, 0.33 |
| 10 | 0.24, 0.45 | 0.46, 0.34 | 0.61, 0.27 |
| 11 | 0.19, 0.36 | 0.45, 0.33 | 0.63, 0.20 |
| 12 | 0.22, 0.36 | 0.44, 0.32 | 0.68, 0.19 |

- **Through turn 7 a healthy seat's place is owed mostly to its board four turns on.** Above 30 Health on turn 5, a doubling of strength four turns on is worth 1.85 places, a doubling two turns on 0.61 with the later board held the same, and a doubling now 0.27. A board that will scale is one that is not yet ahead two turns on, so this is the term that can pay for an engine's first piece.
- **The four-turn judge was the wrong judge on its own and from turn 10.** There it is owed a third to a half of what is left after the strength now, and a seat under 20 Health has little left: the four-turn board gets a tenth of its score on turn 10.
- **The judge can carry it** (`Judge.far`, `Judge.far_share`): its prediction is mixed with the four-turn judge's by the fitted share for the seat's turn and Health, before the strength now takes its share.
- **On copies from turn 5 the four-turn term gives up a twentieth of the board for three turns and is level after.** 200 boards from the start of turn 5 played to turn 9, searches at weight 1, over the plain network's own play: the search by strength as the turn ends 1.23, 1.33, 1.29, 1.21, 1.22; the judge with the Health table 1.07, 1.17, 1.17, 1.16, 1.22; the judge with the four-turn term as well 1.02, 1.11, 1.12, 1.18, 1.24. With the term the board is 0.95 to 0.96 ± 0.03 of the judge's without it on turns 5 to 7 and 1.02 ± 0.05 on turns 8 and 9. All three are level on turn 9, and both judges have held a board 9% to 17% smaller than the search by strength now on turns 5 to 7 to get there. The copies do not charge a seat the Health that a smaller board loses, so the lobby test decides.

**In the lobbies the four-turn term is level too** (Mac mini, 2026-11-29, 10:22 PM to 12:02 AM Pacific, code at `f925d5e`). The four-turn judge was trained again on the Mac mini, by bootstrapping from 2,742,971 new two-turn lines of 600 lobbies (`judge_train_lines2_four-turns_school-f-iter2400_mac.txt`: inside a held-out decision its target follows the strength now at 0.08 and the judge at 0.36), and the three-board table was fitted on the same 299,456 turn ends (`judge_place_far_school-f-iter2400_mac.txt`: above 30 Health on turn 5 the strength now has 0.10 of the score and the four-turn board 0.75 of the rest). Four seats searching by the judge with the term against four searching by the judge with the Health table alone, both at weight 1, in the same 400 lobbies:

| | The judge with the four-turn term | The judge with the Health table alone |
| :--- | :--- | :--- |
| Place | 4.46 ± 0.09 | 4.54 ± 0.09 |
| First, eighth | 12.8%, 12.6% | 12.2%, 12.4% |
| Board stats on turn 6 | 103 | 107 |
| Turn 10 | 720 | 673 |
| Turn 12 | 1,368 | 1,318 |
| Turn 14 | 2,573 | 2,671 |
| Health on turn 8 | 27.8 | 29.1 |
| Turn 10 | 20.5 | 21.5 |
| Seats alive on turn 10 | 88.6% | 89.4% |
| Turn 13 | 48.1% | 45.6% |

- **The place is level:** the side with the term is 0.04 ± 0.09 better than 4.5. It finishes in the first three places 620 times against 580, and first and eighth as often as the other side.
- **It plays as the copies said, and the Health it gives up is small.** Its board is about 3% smaller on turns 5 to 7, it is a point of Health down from turn 7 to turn 10, and its board is 4% to 7% larger on turns 9 to 12 and within 4% from turn 13.
- **Two changes to how the judge's score is split, and each is 0.04 ± 0.09 better than the judge before it:** the Health table over the two-turn judge alone, and the four-turn term over the table. Neither is outside its error, and the two ends were not played against each other. Together they are worth at most about a tenth of a place, where the judge's search has 0.46 over plain seats, so the split between now and later is not where most of the places are.
- **The judge with the Health table stays the standard.** The term is in the code (`Judge.far`, `judge place --far`) and costs about 3% more time (6,014 s against 5,862 s for the 400 lobbies). It is worth a larger test once a judge sees further than the plain network's futures.

**What the search's lines say about each card and each pair** (`rl/scripts/review/engines.py`). The lines the judge is trained on also answer the solver's first question for every card at once, with no card named: what one more piece does to the board two turns on. Each line of a decision is one way of playing the same turn from the same Tavern, so the boards the lines end on differ only in what the turn did. Over the 3,575,289 two-turn lines traced so far (135,122 decisions in 780 lobbies), the strength now and the strength two turns on are each regressed on the count of every card on the board as the turn ends, the Tavern Tier and the Gold left, inside each decision. 236 cards differ between the lines of 150 decisions or more. A row is what one copy of the card adds to the board's strength, with two standard errors:

| On the board as the turn ends | Tier and type | Now | Two turns on |
| :--- | :--- | :--- | :--- |
| Hopebringer | 5, Dragon | +10.6% | +20.5% ± 0.7 |
| Crimson Vindicator | 6, Dragon | +31.5% | +19.7% ± 0.8 |
| Charging Czarina | 5, Mech | +13.7% | +15.4% ± 0.6 |
| Utility Drone | 6, Mech | +14.8% | +14.6% ± 0.8 |
| Timecap'n Hooktail | 3, Dragon and Pirate | +9.7% | +10.7% ± 0.4 |
| Resourceful Robot | 5, Mech | +7.7% | +10.3% ± 0.7 |
| Rescue Bot | 3, Mech | +2.9% | +9.3% ± 0.6 |
| Runic Arcanist | 4, Dragon | +24.5% | +8.5% ± 0.4 |
| Bronze Warden | 2, Dragon | +25.6% | +7.2% ± 0.5 |
| Titus Rivendare (270 decisions) | 5 | +6.2% | +5.3% ± 2.7 |
| Drakkari Enchanter (159) | 5 | +3.9% | +4.6% ± 3.8 |
| Brann Bronzebeard (106) | 5 | +2.0% | +5.7% ± 5.9 |
| Kalecgos, Arcane Aspect (1,053) | 5, Dragon | +6.2% | +1.0% ± 1.3 |
| A Tavern upgrade ahead of the curve | | −19.9% | +3.1% ± 0.5 |

- **The lines rank the engines the first projection test found, now for every card and to within a point.** Hopebringer is the largest two turns on of the cards of Tiers 1 to 6, and it adds twice what it adds now. The Mech pieces follow. Bodies and one-shot power are the reverse: Bronze Warden adds 26% now and 7% two turns on, and the Tier 1 and 2 minions add 16% to 34% now and under 5% two turns on.
- **An engine is worth most early.** Hopebringer adds 35% two turns on when it is on the board on turns 8 to 9, 17.5% on turns 10 to 12 and 8% from turn 13.
- **A Tavern upgrade ahead of the curve costs a fifth of the board now and is 3% ahead two turns on.** The seats are on the standard curve, so the upgrades that differ between the lines of a decision are the few a seat takes early. On turns 6 to 7 one costs 30% now and is 3.5% ahead two turns on, and 12% ± 9 ahead four turns on in the smaller set of four-turn lines.
- **With a term for each pair, the lines find the packages.** A second fit adds a term for every pair that is on the board together in some lines and not in others of 800 decisions or more (887 pairs): what the two add two turns on beyond what each adds alone. Hopebringer improves for good whenever a friendly minion loses a Divine Shield, and the pairs at the top are Hopebringer with the Dragons that hand out or carry a Divine Shield or keep what they gain in combat: Amber Guardian (+12.6% ± 1.1), Persistent Poet (+12.5%), Heroic Broodmother (+11.6%), Bronze Warden (+7.3%), Tarecgosa (+7.0%). Then the Blood Gem pieces around Razorfen Flapper (Fearless Foodie +11.3%, Gem Rat +11.1%), Eternal Knight with Eternal Summoner (+7.0%), and Conveyor Construct and Spark Snapper with Utility Drone (+6%). Two engines that want the same spells or the same slots are worth less together: Charging Czarina with Hopebringer −5.1%, Felfire Conjurer with Hopebringer −7.1%.
- **The pieces that people build around show little, and they are rarely there.** Titus, Drakkari and Brann are on the board in 106 to 270 of the 135,122 decisions and add about 5% two turns on, within two errors of nothing for two of the three. Kalecgos is there more often and adds 1%. The futures of every line are played by the plain network, so a card is worth here what that network goes on to do with it.
- **The size is the size of the search's gain.** The best piece adds a fifth in two turns and the best pair a third. This is what the judge learns from, and it is why one round of its search moves the board by a tenth.

**The best of several whole-turn plans** (`solver.py --arms plan8,plan32,seen32`; `judge lines --future-plans N`). A second round needs the later turns of every traced line played by something better than the plain network, and the judge's search costs 130 times a turn of the network. A cheaper player with the same judge: the turn is played N times over on copies, the first by the policy's top choices and the rest sampled, the judge scores the board each plan ends on, and the actions of the best plan are made. The copies roll with another luck than the seat's own, so the seat follows the plan until it sees something the plan did not (after a refresh, a Discover or any other draw) and plans again from there. On the 200 boards from the start of turn 10, strength over the plain network's own play on the same copy:

| A turn played by | Turn 10 | 11 | 12 | 13 | Time for a turn |
| :--- | ---: | ---: | ---: | ---: | ---: |
| The plain network | 1 | 1 | 1 | 1 | 0.029 s |
| The best of 8 plans | 1.05 | 1.08 | 1.11 | 1.14 | 0.46 s |
| The best of 32 plans | 1.09 | 1.12 | 1.14 | 1.20 | 1.31 s |
| The judge's search at each decision (weight 8) | 1.14 | 1.21 | 1.31 | 1.39 | 3.86 s |
| The best of 32 plans that know the turn's own luck (an upper bound) | 1.15 | 1.22 | 1.32 | 1.40 | 0.27 s |

- **Plans are a player between the network and the search.** The best of 8 builds a board 5% to 14% larger than the network's at 16 times the time of its turn, and the best of 32 a board 9% to 20% larger at 45 times. The search at each decision is ahead of both (the best of 32 holds 0.95 ± 0.03 of its board on turn 10 and 0.86 ± 0.05 on turn 13) at 130 times.
- **What a plan cannot have is the roll.** Plans that are given the turn's own luck end level with the search (1.00 to 1.01 of its board). So the search's gain over a plan is what it gets from choosing again after each draw, with all of its lines spent on the decision in front of it.
- **It is built into the lines** (`SearchSpec.future_plans`, `judge lines --future-plans N`): a traced line plays its first turn as before and its later turns by the best of N plans, each planned again after a draw. With one plan the lines are the plain look-ahead's, number for number. It has not been run at scale: a student that learns the judge's search (the distillation with the judge's search as the teacher, on the Mac mini as this is written) would play the later turns better at the network's own cost, so that result comes first.

**The judge's search as the teacher: one small gain trains in** (Mac mini, 2026-11-29, 6:33 PM to 10:06 PM Pacific, code at `a56fe48`; the long lobby tests in the cloud at `aa4ae63`). `distill generate` again, now with four seats searching by the judge (8 candidates, 32 lines): 543,769 decisions of 800 lobbies, 499,371 of them searched, in 1.9 hours, a quarter of the look-ahead's time. This teacher stays nearer to the network than the look-ahead did. The network's first choice is already the search's on 86.3% of held-out decisions, where it was 70.2%, and the search's policy has 82% on one action on average. Students are the starting network trained for two epochs, and each meets it with no search on either side:

| Student | Cross-entropy to the search's policy, held-out games | Its first choice is the search's | Place against the start, both sampling, 400 lobbies | Board stats on turn 13 (student, start) |
| :--- | :--- | :--- | :--- | :--- |
| The starting network | 0.618 | 86.3% | 4.5 | |
| Toward the search's policy, learning rate 3e-5 (student a) | 0.602 | 86.3% | 4.46 ± 0.08 | 1,829, 1,935 |
| Three tenths of the step, 3e-5 | 0.614 | 86.2% | 4.52 ± 0.08 | 1,866, 1,876 |
| Three tenths of the step, 1e-4 | 0.615 | 86.1% | 4.52 ± 0.09 | 1,768, 1,890 |
| Toward the search's pick alone (a one-hot target), four epochs at 1e-4 | | 85.4% | 4.50 ± 0.08 | |
| The same at 3e-4 | | 84.3% | 4.41 ± 0.09 | |

- **In 400 lobbies every student is level with the start, and none is hurt.** The look-ahead's students lost 0.29 to 0.37 places at the same settings.
- **The pick still does not train in as a pick.** With the search's pick as a certain target, a student's first choice is the search's less often on held-out games after four epochs (85.4% and 84.3%, from 86.3%). Every teacher so far has ended there.
- **Plain lobbies are cheap enough to see a twentieth of a place, and at that size there is a gain.** A lobby with no search takes a twentieth of a second on the Mac mini, so student a met the start again in 8,000 lobbies. With both sides sampling as in training it is level (0.005 ± 0.020 places better than 4.5). With both sides taking their network's most likely action (`ladder versus --greedy-a --greedy-b`) it is 0.042 ± 0.019 better, and 0.035 ± 0.022 in the last 6,000 lobbies alone. The same network on both sides is level in those 6,000 lobbies (0.01 ± 0.02 the other way).
- **Taking the most likely action is worth little by itself.** The plain network that way is 0.04 ± 0.04 places better than itself sampled over 2,000 lobbies. So the searches' lead over plain seats is not owed to it.
- **A test of 400 lobbies cannot see any of this.** It is good to 0.08 places, and the first 400 lobbies of the two tests above had said 0.11 and 0.16. Tests with no search are 2,000 lobbies or more from here on.
- **It is a twelfth of the teacher's lead, and the first of any search's lead to train in.** The judge's search is 0.46 places better than 4.5 against plain seats, and its student 0.04. That is worth having only if a second round adds a second one, which the rounds below test.

**More rounds do not add to the first, and the third takes it away** (Mac mini, 2026-11-30). Each round plays 800 lobbies with four seats searching by the judge, with the last round's student as the network under the search and the same judge throughout, and trains that student toward the search's policy as student a was trained. Each student then meets the first start in 6,000 lobbies with no search (seed 7400000). Places better than 4.5, a minus sign for worse:

| Student | Its first choice is the search's before training | Both take their most likely action | Both sample |
| :--- | :--- | :--- | :--- |
| Round 1 (student a) | 86.3% | 0.04 ± 0.02 | -0.01 ± 0.02 |
| Round 2 | 86.2% | 0.01 ± 0.02 | -0.01 ± 0.02 |
| Round 3 | 84.7% | -0.02 ± 0.02 | -0.07 ± 0.02 |

- **The rounds do not add up.** Round 2 is level with the start both ways, and round 3 is 0.07 places behind it when both sides sample. Rounds 4 and 5 were not run.
- **Each round's search agrees less with the network under it.** The judge was trained on lines that the first network played out. By round 3 the network's first choice is that search's on 84.7% of held-out decisions, from 86.3%, and its cross-entropy against the search's policy is 0.720 from 0.618. A likely reason is that each student is further from the network the judge knows, so the judge's search asks for more and gets it wrong more often.
- **So imitation of this search is spent.** One round gave a twelfth of the search's lead, and no setting, amount of data, form of the network or number of rounds has given more.

**Half of the search's policy is noise, and the network takes in a quarter of the rest** (`rl/scripts/review/target_noise.py`, `student_fit.py`; cloud, 2026-11-30). Two tests of why the student has a twelfth. On the held-out games of the round's data the search's policy has an entropy of 0.476 nats and the starting network's cross-entropy against it is 0.618, so the KL from the search's policy to the network's is 0.142. Student a ends at 0.602: it closed 0.016 of it.

The first test searched the same decision four times, as the data's generation searches it (8 candidates, 32 lines, Gumbel noise at the root): two seats' first ten decisions of one turn in 30 lobbies, for four turns. The KL from one search's policy to the network's splits into the KL from the searches to their own mean, which is noise, and the rest, which a student could learn:

| Turn | Decisions | KL from one search to the network | Noise between searches | Left to learn | Two searches pick the same action |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 4 | 414 | 0.096 | 0.011 (11%) | 0.086 | 86% |
| 7 | 521 | 0.113 | 0.046 (40%) | 0.068 | 75% |
| 10 | 591 | 0.223 | 0.122 (55%) | 0.101 | 73% |
| 13 | 589 | 0.148 | 0.083 (56%) | 0.066 | 68% |
| All | 2,115 | 0.150 ± 0.016 | 0.070 ± 0.007 (47%) | 0.080 | 75% |

The second test trained the starting network on the same data for longer, with no anchor to the start and no place term, and followed the KL on the held-out games and on a sample of the games it trained on:

| Trained on | Passes | KL on held-out games | KL on its own games |
| :--- | :--- | :--- | :--- |
| All 760 games | 3 | 0.142 to 0.124 | 0.160 to 0.133 |
| A quarter of them | 12 | 0.142 to 0.126 at best (9 passes), 0.129 at the end | 0.150 to 0.118 |
| A tenth, at three times the rate | 20 | 0.142 to 0.136 at best (4 passes), 0.148 at the end | 0.148 to 0.102 |

- **About half of what the search changes is the same from search to search** (0.080 of 0.150 nats; the sample's 0.150 is the data's 0.142 within its error). An early turn's search is nearly all signal. From turn 10 more than half is noise, and where there are more than 30 legal actions two searches pick the same one a third of the time.
- **So there is about 0.075 to learn in this data, and student a learned a fifth of it** for a twelfth of the search's places.
- **Longer training closes a quarter and stops.** On all the data the held-out KL has 0.015 of its 0.018 after half a pass and is flat from a pass and a half (0.1250, 0.1249, 0.1237, 0.1242).
- **More data of this kind would add little.** A quarter of the games reaches 0.126 and all of them 0.124. On a quarter and on a tenth, the KL on the network's own games keeps falling while the held-out KL turns up: past the first few hundred steps it is memorising.
- **What limits the student is not the amount of search.** It is what this network (176k parameters) takes from a state about the search's choice, or how it is trained. Rounds of the same recipe should then add little, which the Mac mini's rounds test directly (below). A deeper student on the same data is the test of the network's size (below, after what the search changes).

**What the search changes is mostly where a card is played** (`rl/scripts/review/search_changes.py`; cloud, 2026-11-30). The same held-out decisions, read by kind. The search's pick, the top of its policy, is the network's first choice on 86.3% of the 25,673. The rest:

| Where the search's pick is not the network's first choice | Share of all decisions | Share of the KL |
| :--- | :--- | :--- |
| Both play a card: a minion to another place on the board | 2.9% | 11.7% |
| Both play a card: a spell on another target | 1.8% | 7.2% |
| Both play a card: a Magnetic minion onto another Mech | 0.8% | 2.6% |
| Both play a card: another card first | 2.9% | 10.4% |
| Another choice of the same kind (a Discover, a trinket, a purchase, a sale) | 2.1% | 11.8% |
| Another kind of action (a purchase where the network refreshes, and the like) | 3.3% | 23.4% |
| All | 13.7% | 67.0% |

- **Six changes in ten are about a card that both would play.** The search keeps the network's purchase on 93% of the decisions where the network would buy, its refresh on 93%, its sale on 91% and the end of its turn on 96%. It keeps a play on 78%.
- **A purchase, a sale, a refresh or the end of the turn changes on one decision in thirty,** about six times in a seat's game. Whatever a searching seat gains in what it builds comes from those.
- **The network scores a place without looking at it.** A Play is scored from the card's own token, the player's token and a number for the board position (`transformer.py`). The minion that stands there, which a spell would be cast on or a Magnetic minion played onto, reaches the score only through what the card's token has gathered about the whole board. A purchase, a sale and a Discover are each scored from the token of the card they are about.

**A network that looks at the place it plays to learns no more of it, and neither does a deeper one** (`student_fit.py --play-target`, `--deeper`; cloud, 2026-11-30). Two students on the same data, each starting as the same function as the network. One adds the minion at a Play's place and the minion before it to the Play's score (`EntityTransformer(play_target=True)`, `with_play_target`). The other has three more layers that start as the identity (`with_more_layers`, 0.28M parameters). Each trained for a pass and a half at the rate of the longest run above, the new weights at 10 and 3 times that rate. The held-out KL from the search's policy, and its two parts by what the search picks:

| Student | Held-out KL | Where the search's pick plays a card (40% of decisions) | Where it is another action |
| :--- | :--- | :--- | :--- |
| The starting network | 0.142 | 0.180 | 0.117 |
| The network as it is | 0.1250 | | |
| With the place's minion in a Play's score | 0.1249 | 0.174 | 0.093 |
| With three more layers | 0.1249 | 0.174 | 0.093 |

- **All three stop at the same KL.** Neither what a Play's score reads nor the network's depth is what stops the student.
- **What trains in is the search's other choices.** Where the search picks a purchase, a sale, a refresh, a Discover or the end of the turn, the students close a fifth of the KL (0.117 to 0.093). Where it picks a play they close a thirtieth (0.180 to 0.174).
- **The plays are where the search's policy is noise.** In the repeated searches, where the network's first choice plays a card, 63% of the KL is noise between searches and two searches pick the same action 63% of the time. For the other actions it is 33% and 82%. The mean of four searches has the network's own purchase, sale or refresh on top 95% to 96% of the time, and its own play 83%.
- **So most of what the search changes is the kind of choice a policy cannot take from it.** Six of its ten changes are where or in what order cards are played. The search makes them from the lines it happened to play, differently each time, and a student sees them as noise around what it already does. How much of the search's gain those changes carry is the next test.

**On the copies, most of the search's gain is where and in what order it plays cards** (`SearchSpec.accept`, `solver.py --arms judgeplace,judgeother`; cloud, 2026-11-30). The search can be run as ever and its pick made only for one kind of change: only where it and the network's first choice both play a card (`accept="place"`), or only where they do not (`accept="other"`). Elsewhere the seat makes the network's first choice. 200 boards copied at the start of turn 10 and played to turn 13 on the same seeds, the search at weight 1. Strength over the plain network's board, board by board:

| Played by | Turn 10 | 11 | 12 | 13 |
| :--- | :--- | :--- | :--- | :--- |
| The network's most likely action, no search | 1.01 ± 0.02 | 1.00 ± 0.03 | 1.01 ± 0.04 | 0.99 ± 0.04 |
| The judge's search | 1.08 ± 0.02 | 1.13 ± 0.03 | 1.16 ± 0.04 | 1.21 ± 0.05 |
| Its picks made only where both play a card | 1.06 ± 0.02 | 1.10 ± 0.03 | 1.14 ± 0.04 | 1.16 ± 0.05 |
| Its picks made only elsewhere | 1.04 ± 0.02 | 1.05 ± 0.03 | 1.07 ± 0.04 | 1.09 ± 0.05 |

- **Where and in what order cards are played carries about three quarters of the gain** (1.16 of 1.21 on turn 13), and what is bought, sold and refreshed carries under half (1.09). The two multiply to about the whole.
- **This network cannot move a minion once it is played.** Every run since Stage 2 trains with `--no-reposition`, so the place a minion is played to is its place in the fight, and a spell's or a Magnetic minion's target is for good. The search reads the fights and puts each card where the board fights best. The network scores a place from a number for the position alone.
- **The copies start on turn 10 and measure the late board.** The same split over whole lobbies follows, and there the shares turn round.

**In real lobbies the search's purchases carry more of its places than its plays, and they win them early** (`ladder versus --search-b --search-b-set accept=place` and `accept=other`; Mac mini, 2026-11-30). 400 lobbies each on the seeds of the full search's test: four seats search and make the search's pick only for one kind of change, four play the plain network. Median board stats and mean Health are for the searching seats and then the plain seats:

| The search's pick is made | Place of the searching seats | Places better than 4.5 | Board on turn 7 | Board on turn 13 | Health on turn 9 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Everywhere (the full search) | 4.04 ± 0.08 | 0.46 | 160 and 144 | 1,825 and 1,821 | 26.9 and 21.8 |
| Only where both play a card | 4.34 ± 0.09 | 0.16 | 146 and 144 | 1,968 and 1,877 | 24.7 and 23.8 |
| Only elsewhere | 4.22 ± 0.08 | 0.28 | 159 and 143 | 1,910 and 1,910 | 25.8 and 22.6 |

- **The two kinds add up to the whole:** 0.16 and 0.28 against 0.46. The gap between them, 0.12 ± 0.12, is at the edge of its error, so the order of the two is likely and not certain. That neither is the whole is certain.
- **What the search buys, sells and refreshes makes an early board.** With those picks alone the board is a tenth larger on turns 5 to 7, the seat holds 3 more Health by turn 9, and the boards are level again from turn 11. That is the full search's own course turn by turn, and it carries six tenths of its places.
- **Where and in what order it plays cards makes a later board.** With those picks alone the board is the plain seat's to turn 11 and 5% larger from turn 12. That is worth a third of the places.
- **The copies and the lobbies agree.** The copies start on turn 10, after the purchases that win places are made, and they measure strength on turns 10 to 13, where the plays count most. The lobby pays for the board of turns 5 to 11, and there the purchases count most.
- **So most of what this search wins in a lobby is tempo.** It is the early board the lobby already pays for, not a late board the network could not build. The purchases are also the part that trains in a little, which is the likely source of round 1's 0.04 places: a seventh of the 0.28.

**The order of the finished board alone is worth nothing** (`ladder versus --position-a`, `positioning.py`; cloud, 2026-11-30). The gain where both play a card could be the place a minion takes in the fight, or it could be the order and the targets of the plays that build the board. The first can be tested alone. One side's boards are put in order by search as each of its turns ends: the orders tried are scored by fights against the opponent boards the seat has met in the lobby (filled up with reference boards of that turn), the best is applied, and nothing else in the side's play changes. Run F's last network that way against itself as it is, 2,000 lobbies each on the same seeds:

| The side's boards are ordered by | Its place | The plain side |
| :--- | :--- | :--- |
| 16 orders a turn, 2 fights each against 4 boards | 4.54 ± 0.04 | 4.46 |
| 48 orders a turn, 8 fights each against 8 boards | 4.52 ± 0.04 | 4.48 |

- **A search over the board's order gains no places,** as it gained none for the cloned network early in the sprint (5.21 against 5.22). The network's own places for its minions are as good as a search over orders finds against the boards it has met.
- **So the search's gain where it plays a card is most likely in what the play does to the board:** which card comes first, which Mech a Magnetic minion joins, which minion a spell lands on. Those change the board's stats, and no reordering afterwards can make them. This is a reading by elimination. The split above was not made finer than plays against other actions.

**With every card on offer the solver finds the pieces people build around, and the network from real shops is level with it** (`rl/scripts/review/openshop.py`; cloud, 2026-11-30). The first projection test offered a board one Tier 5 or 6 minion and let the stat-greedy stand-in play on from real shops, and Drakkari Enchanter, Brann and Titus measured as a loss. This test takes shop luck out of the question. In each of 24 five-type lobbies of run F's last network, two living seats' Taverns are copied at the start of turn 8, and each copy is played to the end of turn 13 on the standard curve, on the same seeds, by each of these:

- **The network** itself, from the real shops.
- **The stand-in** from the real shops: the move that leaves the most stats.
- **The stand-in with an open shop.** Besides the real shop it can buy any minion of the lobby's types at or under its Tavern Tier, one of a card a turn, and it judges a move by the board's stats as the turn would end.
- **The solver.** The open-shop player, and before each turn's shopping one piece chosen by projection: every card of the open shop is bought and played on a copy, the open-shop player plays that turn and two more on two seeds, and the card whose board is strongest then is bought and never sold (at most five pieces). A board's strength counts there as at most twice its stats, because a Venomous board beats any sparring board.
- **One piece a turn offered to a seat that plays on from real shops,** chosen the same way out of every card of the open shop. Once for the stand-in, with the stand-in playing the turns of the projection, and once for the network, with the network playing them.

Nothing but the network is learned and no card is named. Median board stats as the turn ends, with the median strength on turn 13, for the 46 boards alive to turn 13 under every player:

| Played by | Shops | Turn 8 | 10 | 12 | 13 | Turn 13 over the network's board |
| :--- | :--- | ---: | ---: | ---: | :--- | :--- |
| The network | real | 256 | 692 | 1,210 | 1,502 (2,310) | 1 |
| The network, offered one piece a turn | real | 251 | 693 | 1,534 | 2,021 (2,828) | 1.14 (0.99 to 1.31) |
| The stand-in | real | 226 | 382 | 494 | 628 (714) | 0.41 (0.35 to 0.49) |
| The stand-in, offered one piece a turn | real | 233 | 454 | 900 | 1,225 (1,544) | 0.73 (0.61 to 0.87) |
| The stand-in with the open shop | open | 254 | 560 | 986 | 1,184 (1,400) | 0.76 (0.65 to 0.89) |
| The solver | open | 256 | 570 | 1,189 | 1,800 (2,504) | 1.09 (0.88 to 1.35) |

A second set on the same boards opens every Tavern Tier up to 6 from turn 8, three of a card a turn (47 boards alive under every player):

| Played by | Shops | Turn 8 | 10 | 12 | 13 | Turn 13 over the network's board |
| :--- | :--- | ---: | ---: | ---: | :--- | :--- |
| The network | real | 257 | 695 | 1,227 | 1,508 (2,324) | 1 |
| The stand-in with every Tier open | open | 392 | 731 | 1,104 | 1,473 (1,904) | 0.96 (0.77 to 1.20) |
| The solver with every Tier open | open | 484 | 1,380 | 2,611 | 4,319 (5,054) | 2.20 (1.76 to 2.75) |

- **The solver picks the pieces people build around.** With every Tier open its most chosen pieces are Brann Bronzebeard (15 times), Drakkari Enchanter (13), Annoy-o-Module and Young Murk-Eye (11 each), Spark Snapper (9) and Resourceful Robot (7). Its boards of turn 13 hold Drakkari Enchanter on 22 of 47, Utility Drone on 16, Brann on 15 and Resourceful Robot on 13. The four largest (8,400 to 11,700 stats) are one comp: Drakkari Enchanter with two Utility Drones and two Resourceful Robots. Brann, Drakkari and Young Murk-Eye together are the engine of the yardstick's end-of-turn Murloc board, and the solver's largest Murloc board is those three with Hackerfins (6,589 stats). At the seat's own Tier the pieces come later (Drakkari on turn 10, with Tier 5) and the boards are the same kind: Drakkari on 23 of 46.
- **What changed from the first projection test is the future.** There the turns after the purchase were played from real shops by a player who counts stats now, and Drakkari, Brann and Titus cost 6% to 12%. Here the player after the purchase counts stats as the turn ends and can buy the second piece. Projection did not have to be told about a card. It needed a continuation that uses it.
- **The network plays a turn much better than the stand-in.** From the same real shops its board is 2.4 times the stand-in's by turn 13. So the stand-in with every card of its Tier on offer ends under the network (0.76), and the solver on top of it ends level with it (1.09, 0.88 to 1.35). Every projection of this stage that the stand-in played out understated the network.
- **Being handed the right piece is worth a fifth to the network.** One projected piece a turn out of every card of its Tier, with the network's own play as the future, makes its board 1.14 times in stats and 1.21 times in strength (1.05 to 1.40) by turn 13. The pieces chosen for it are the ones it already plays (Charging Czarina, Snarky Shark, Spark Snapper, Resourceful Robot, Razorfen Flapper, Utility Drone). Drakkari and Brann are not among the 25 most chosen: under the network's own play they are still worth nothing. The judge's search gets 1.14 to 1.39 times out of real shops on the copies of turn 10.
- **The same offer is worth two thirds to the stand-in** (1.66 times, 1.36 to 2.02), which leaves it at 0.73 of the network.
- **With no shop luck at all the solver is 2.2 times the network, and a fifth of a human board at best.** Every Tier open from turn 8 and three of a card a turn give a median of 4,319 stats on turn 13, 28% of the boards above 5,000 and three of 47 above 10,000 (the largest 11,736). The yardstick's end-of-turn Murloc board has 56,504 on turn 15, 47,000 of it on one Glambot. Its Mech boards have 56,668 and 168,062, both on Polarizing Beatboxer, a Tier 7 minion that this open shop does not hold.
- **So exact projection does find the engines, and that is not what the network lacks most.** The test gave away two things: the piece in the shop when it is wanted, and a player who goes on to use it. With the first alone the network gains a fifth. With both, a stat-greedy player reaches twice the network. What is left to a human board after both is five times and more, and it is not a matter of which minion to buy.

**A lobby that pays for the late board ("board school")** (`curriculum.py`, `GameSpec.final_turn`, `strength.round_robin`, `train_lobby --school-boards`, `ladder versus --final-turn`; cloud, 2026-11-30). Three readings point the same way. Places in these lobbies go to the board of turn 11, and a lobby ends about five turns after Tier 6. With every card of its Tier on offer, a player that builds an engine is behind the network to turn 12 and level with it on turn 13, and the network handed the right piece every turn is a fifth stronger by then. And nothing the search chooses trains into the policy. So an engine does not pay in the lobbies the network learns from, and no teacher can show it one. What is left is to pay the network for the thing the solver measures.

A board school lobby does that with no change to the reward:

- **It ends with one late turn's combats** (`GameSpec.final_turn`), under a flat damage cap of 1 (`GameSpec.damage_cap`), so no seat is knocked out on the way.
- **Its seats are placed by their boards as that turn's shopping ended.** Every pair of boards fights 16 times from each side in the combat simulator (`strength.round_robin`), and the places follow the results. No stats are counted and no card is named. A board that only looks large loses to the board that beats it.
- **The reward is the place, as in any lobby,** so the critic and the trainer are unchanged. The lobby's damage cap is one of the network's features, so it can tell a school lobby from the game.
- **`train_lobby --school-boards 12-16`** draws each school lobby's last turn from that range, so no seat knows which turn its board is judged on. `--school-boards-share` is the share of training lobbies that are school lobbies, and `--school-boards-cap` raises the damage again step by step, which is how the scaffold is taken away. `--pure` refuses it, and the trainer's checks are the game as it is.

`ladder versus --final-turn 16 --damage-cap 1` plays two networks head to head in such lobbies: which one builds the stronger board by turn 16. 200 lobbies each, every seat on the standard curve:

| Four seats each | Place by the boards of turn 16 | Median board on turn 13 | Turn 16 | Wins against the human boards on turn 16 |
| :--- | :--- | :--- | :--- | :--- |
| Run F's last network against itself | 4.46 and 4.54 ± 0.12 | 1,590 and 1,518 | 3,138 and 3,043 | 6.4% and 6.0% |
| Run F's last network | 4.15 ± 0.13 | 1,626 | 3,114 | 6.0% |
| against iteration 1870, from before the schools | 4.85 | 1,355 | 2,692 | 5.2% |

- **Left alone to turn 16 the network's board doubles from turn 13** (1,600 to 3,100 stats), and it beats the human boards 6% of the time.
- **The school runs moved the late board by a tenth to a sixth.** The network that came out of the curve, the type school and the buy limit holds 3,114 stats on turn 16 where the network from before them holds 2,692, and takes 0.35 ± 0.13 places from it when only that board counts. A first sample of 200 lobbies gave 3,036 against 2,760 and 0.32. In the game itself it is 0.20 ahead.
- **The first board school run (run H) started on the Mac mini at 6:05 AM Pacific on 2026-11-30:** from run F's last network, three quarters of the lobbies school lobbies ending on turns 12 to 16, 1,200 iterations. Its own reading is the learner's median board in the school lobbies, iteration by iteration, and then the school's network against run F's in lobbies of turn 13 and turn 16 and in the game as it is.
- **Either answer is worth having.** If the board grows severalfold, the network can scale when it is paid to, and the work that follows is bringing the damage back without losing that. If it does not, the reward was never what held the late game back: it is what this network and this trainer can learn of it, and no curriculum on the reward would have changed that.

**Paid for the late board, the network nearly doubles it, and it gives up the early board in every lobby** (run H on the Mac mini, `runs/school/h`, 2026-11-30, 1,200 iterations in 7 hours; `rl/scripts/review/lateboards.py`). Run H trains from run F's last network with three quarters of its lobbies as school lobbies ending on turns 12 to 16 under a damage cap of 1, and half of all its lobbies of one or two types as in runs F and G. Its last network against run F's last network, four seats each, 2,000 lobbies each on the Mac mini:

| Lobbies | Place of run H's network | Run F's | Median board of turn 13 (H and F) | Turn 16 | Wins against the human boards on the last turn judged |
| :--- | :--- | :--- | :--- | :--- | :--- |
| School lobbies of turn 16 | 3.35 ± 0.03 | 5.65 | 2,280 and 1,575 | 5,786 and 3,066 | 12.3% and 5.8% on turn 16 |
| School lobbies of turn 13 | 3.63 ± 0.03 | 5.37 | 2,280 and 1,575 | | 4.1% and 2.1% on turn 13 |
| The game as it is | 5.02 ± 0.04 | 3.98 | 2,501 and 1,739, of the seats alive | | 4.5% and 2.6% on turn 13 |

Through the run, its snapshots against run F's network in the cloud (school lobbies of turn 16: 400 lobbies, 800 for iteration 300; the game as it is: 1,000 lobbies, 2,000 for iteration 300). Run F's board in the same lobbies is 138 stats on turn 7 and about 3,070 on turn 16:

| Iteration | Place in school lobbies | Board on turn 7 | Turn 13 | Turn 16 | Turn 16 over run F's | Places behind run F's in the game as it is |
| ---: | :--- | ---: | ---: | ---: | :--- | :--- |
| 50 | 4.33 ± 0.08 | 126 | 1,700 | 3,460 | 1.12 | 0.06 ± 0.06 |
| 100 | 4.31 ± 0.08 | 114 | 1,720 | 3,488 | 1.12 | 0.16 ± 0.05 |
| 200 | 4.23 ± 0.08 | 102 | 1,662 | 3,505 | 1.13 | 0.54 ± 0.05 |
| 300 | 3.94 ± 0.06 | 97 | 1,870 | 4,088 | 1.35 | 0.69 ± 0.04 |
| 600 | 3.65 ± 0.08 | 91 | 2,002 | 4,801 | 1.57 | 0.74 ± 0.05 |
| 900 | 3.49 ± 0.08 | 82 | 2,152 | 5,432 | 1.79 | 0.70 ± 0.05 |
| 1,200 (the Mac's tests) | 3.35 ± 0.03 | 87 | 2,280 | 5,786 | 1.89 | 0.52 ± 0.04 |

- **What the lobby pays for was a limit.** Paid for the late board, the network's board of turn 16 is 1.9 times run F's and its board of turn 13 is 1.45 times. Against the human boards it wins 12.3% on turn 16, from 5.8%, and 74% against them at a tenth of their stats, from 48%. The schools before this one moved the late board by a tenth to a sixth in whole runs.
- **The board grows faster, and it was still growing when the run ended.** From turn 13 to turn 16 it grows 2.5 times where run F's grows 1.9 times: 42%, 36% and 32% a turn against 28%, 25% and 22%. The learner's median board in its school lobbies rose in every hundred iterations but one, from 2,140 stats in the first hundred to 2,960 in the last, where the annealed learning rate was near zero.
- **How it plays to get there.** It holds 3.1 minions of Tier 5 or 6 on turn 10 where run F's network holds 1.7, and 4.5 against 3.0 on turn 16. Late in the game it spends everything: 0.02 gold left a turn on turn 16 against 0.77, and 5.7 refreshes a turn against 3.1.
- **The larger boards are the comp it knew, on more boards.** Mech boards are 43% of its boards of turn 16 against 29% of run F's. In 400 more school lobbies with the boards read back from the replays (`lateboards.py`), Utility Drone is on 28% of its boards (13% of run F's), Resourceful Robot on 27% (15%), Auto Reveille on 27% (6%) and Spark Snapper on 24% (12%), and the boards that hold them have medians of 7,900 to 9,200 stats. A tenth of its boards are above 14,500 stats, a tenth of run F's above 6,800. New on its boards are Felboar (12% from 4%), Living Azerite (8% from 1%) and Sanguine Champion (5% from 1%). Gone are the early cards: Holy Vanguard (3% from 17%), Eternal Knight (0.3% from 11%), Timecap'n Hooktail (6% from 16%). Brann, Drakkari Enchanter, Titus and Young Murk-Eye are on at most one board in 500 on both sides: the school made more of what the network had and found no engine it did not have.
- **It pays with the early board, and in the game as it is too.** Its board is a third smaller on turn 7 (87 stats against 135), 6% smaller on turn 10 and larger from turn 11. The lobby's damage cap is one of the network's features and it hardly acts on it: in the game its board of turn 7 is 104 stats against 143, 72% of its seats are alive on turn 10 against 95% of run F's, and it is 0.52 places behind. The seats that live hold the larger board (2,501 stats against 1,739 on turn 13), and it wins more lobbies outright than run F's network (14% of its seats are first, against 11%) while fewer of its seats reach the top four (39% against 61%).
- **Most of that cost came early in the run, and some came back.** At iteration 50 the late board was up by 12% for 0.06 places in the game. To iteration 200 the early board went on shrinking and the cost grew to 0.54, with nothing added to the late board. The late board grew from there, the cost stopped at 0.7 from iteration 300 to 900, and it fell to 0.52 by the end as the late board began to pay in the game itself. Against the rule bots the fast check went from 1.68 at iteration 25 to 2.2 at the middle of the run and 1.98 at its end.
- **So this network scales when it is paid to, by a factor of two in one run and not yet by more.** That answers the question the run was built for. Twice the board is still a tenth of a human board at best, and it is the same Mech comp, so what the school teaches is to commit to the engine the network has and to spend for it, not to find another. And a school that pays nothing for the first ten turns has them spent: under a damage cap of 1 the early board costs nothing to give up, and the network gave it up in the game as well. The handover tests below show that it is spent on the late board and not forgotten.

**How much damage a school lobby can hold before the early board wins again** (`ladder versus --final-turn 16 --damage-cap N`; cloud, 2026-11-30). Run H's network against run F's last network in school lobbies of turn 16 under higher flat damage caps (200 lobbies each at iteration 300, 800 at a cap of 1; 400 each for the last network). A seat knocked out before turn 16 keeps the place the game gave it, behind every seat still in:

| Flat damage cap | Place of run H's network at iteration 300 | Its seats alive on turn 16, and run F's | Place of run H's last network | Its seats alive on turn 16, and run F's |
| :--- | :--- | :--- | :--- | :--- |
| 1 | 3.94 ± 0.06 | all | 3.35 ± 0.03 | all |
| 2 | 3.93 ± 0.12 | all | | |
| 3 | 3.93 ± 0.12 | 99.5% and 99.6% | | |
| 5 | 4.41 ± 0.13 | 78% and 92% | 3.81 ± 0.08 | 82% and 91% |
| 8 | 4.94 ± 0.13 | 39% and 60% | 4.75 ± 0.08 | 43% and 56% |
| The game's own damage, played to its end | 5.19 ± 0.04 | | 5.02 ± 0.04 | |

- **Caps up to 3 knock almost nobody out by turn 16,** so they pay for the early board no more than a cap of 1 does.
- **The cap at which the two styles are level rose through the run.** At iteration 300 the larger late board and the larger early board were worth the same at a cap of 5. The last network wins by 0.69 places at 5 and is 0.25 behind at 8. The lobbies in which a seat has to do both are the ones with caps of about 5 to 8.
- **The school can now draw each lobby's cap from a list** (`train_lobby --school-boards-cap 1,5,5,8,game`, where `game` is the game's own damage). The network sees its lobby's cap, so one run holds the whole range from the lobby that pays only for the late board to the game with its late places decided by the boards.
- **Run I is that run:** the same start, seed and settings as run H with the caps drawn from 1, 5, 5, 8 and the game's own. It started on the Mac mini at 1:13 PM Pacific on 2026-11-30. Its question is whether the early game holds while the late board grows.
- **At a quarter of its length run I has bought about half the late board for about half the price** (its snapshot of iteration 300 against run F's network, cloud). In the game as it is it is 0.36 ± 0.04 places behind where run H was 0.69 behind at the same point, and its board of turn 7 is 114 stats against run H's 97 and run F's 143. In school lobbies of turn 16 under a cap of 1 its board is 1.16 times run F's (3,641 stats against 3,131, place 4.17 ± 0.06) where run H's was 1.35 times. Under a cap of 5 it places 4.32 ± 0.09 with 81% of its seats alive against 90%, and the boards of the seats alive are 1.27 times run F's. Against the rule bots its fast check reads 1.88 where run H's read 2.06 to 2.09.

**The late board is made in the first nine turns, and that is where the places are lost** (`rl/seaglass_rl/phases.py`, `rl/scripts/review/lateboards.py --turn 7`, `rl/scripts/review/triples.py`; cloud, 2026-11-30). `phases.py` joins two networks into one player: one plays the turns before a given turn and the other plays on from the board it is handed. Run F's last network to a turn and run H's last network from it, against run F's network alone, four seats each in the game as it is (1,000 lobbies each, 2,000 for turn 10, and the Mac's 2,000 for the whole game):

| Run H's network plays from turn | Places behind run F's network in the game as it is |
| ---: | :--- |
| 1 (the whole game) | 0.52 ± 0.04 |
| 8 | 0.22 ± 0.05 |
| 9 | 0.15 ± 0.05 |
| 10 | 0.08 ± 0.04 |
| 11 | 0.05 ± 0.06 |
| 12 | 0.05 ± 0.06 |

The two halves of the game split at turn 10, each player against run F's network (school lobbies of turn 16 under a cap of 1: 400 lobbies each, and the Mac's 2,000 for run H's network alone):

| Turns 1 to 9 | Turns 10 on | Places behind in the game as it is | Place in school lobbies of turn 16 | Board on turn 16, and run F's | Ratio | Minions of Tier 5 or 6 on turn 10 |
| :--- | :--- | :--- | :--- | :--- | :--- | ---: |
| Run F's | Run H's | 0.08 ± 0.04 | 4.27 ± 0.08 | 3,695 and 3,234 | 1.14 | 1.8 |
| Run H's | Run F's | 0.47 ± 0.05 | 3.62 ± 0.08 | 4,830 and 3,058 | 1.58 | 3.1 |
| Run H's | Run H's | 0.52 ± 0.04 | 3.35 ± 0.03 | 5,786 and 3,066 | 1.89 | 3.1 |

- **Run H's late turns alone add a seventh to the board and win no places.** Handed run F's board on turn 10, run H's network builds 1.14 times run F's board by turn 16, and in the game it is 0.08 places behind. Handed the board on turn 11 or 12 it is level. No handover turn puts it ahead of run F's network.
- **Its first nine turns alone make most of the late board and lose nearly all of the places.** With run F's network playing on from turn 10, the board of turn 16 is 1.58 times run F's and the seat is 0.47 places behind in the game. The two halves multiply to the whole within a few percent (1.58 × 1.14 is 1.80, of 1.89) and their costs add up to it (0.47 and 0.08, against 0.52).
- **So the early board is spent, not forgotten.** Run H's network fills its first boards with minions that pay later. In 400 school lobbies ended on turn 7 its board is 87 stats against 138 and loses that turn's fights (place 5.91 against 3.09). Patient Scout, a 1/1 that Discovers a minion when it is sold and Discovers from a higher Tier each turn it is kept, is on 26% of its boards of turn 7 and on 2% of run F's. Intrepid Botanist (Tavern spells give more for the rest of the game) is on 28% against 13%, each of the three Volumizers (which make every Volumizer larger for the rest of the game) on 16% to 20% against 9% to 13%, and Lullabot (Magnetic, and it grows every turn) on 16% against 3%. Run F's boards of turn 7 hold the minions that are strong at once: Eternal Knight on 17% against 3%, Timecap'n Hooktail on 21% against 11%, Fruit Vendor on 12% against 2%. No card was named to either network.
- **By turn 10 it has paid.** In lobbies ended on turn 10 the two boards are level (574 stats against 603, place 4.52 against 4.48), and run H's holds 3.1 minions of Tier 5 or 6 against 1.7, with the Mech pieces of its late board on twice as many boards: Resourceful Robot on 20% against 9%, Spark Snapper on 19% against 8%, Utility Drone on 13% against 5%, Auto Reveille on 12% against 3%. On turn 6 it sells 0.26 minions where run F's network sells 1.17, and on turns 8 to 10 it takes 2.2, 1.9 and 2.0 Discovers a turn against 1.5, 1.2 and 1.1.
- **It does not hold its triples.** That was the first guess for where its early Tier 5 minions come from, and the replays say no (`triples.py`, 400 school lobbies of turn 16). Both networks play a golden minion and its reward on the turn they get them: 5% of run H's seats and 3% of run F's hold either in the hand over a combat. Run H's network plays more rewards, 2.72 a seat against 1.76, and the extra ones come late, at Tavern Tier 6 (1.70 against 0.89).
- **In the game the payment comes too late.** Its seats take the damage of turns 5 to 9: on turn 10, 72% of them are alive against 95% of run F's, and the ones alive are at 16 Health against 25.

**Among its own kind the scaling style still loses to the one seat that does not play it** (`ladder versus --seats-a N`; cloud, 2026-11-30; 2,000 lobbies with one seat on a side, 1,000 otherwise). Run H's last network on some of a lobby's eight seats and run F's last network on the rest, in the game as it is. 4.5 is level for a seat of either side:

| Seats of run H's network | Place of its seats | Place of run F's seats | Alive on turn 10, run H's seats and run F's | First places | Eighth places |
| ---: | :--- | :--- | :--- | :--- | :--- |
| 1 | 5.65 ± 0.12 | 4.34 ± 0.02 | 58% and 90% | 13.5% and 12.4% | 38% and 9% |
| 2 | 5.50 ± 0.10 | 4.17 ± 0.03 | 62% and 92% | 13.0% and 12.3% | 32% and 6% |
| 4 | 5.05 ± 0.05 | 3.95 ± 0.05 | 72% and 95% | 13.1% and 11.9% | 21% and 4% |
| 6 | 4.73 ± 0.03 | 3.80 ± 0.08 | 80% and 97% | 12.9% and 11.2% | 16% and 2% |
| 7 | 4.61 ± 0.01 | 3.74 ± 0.08 | 84% and 99% | 12.9% and 9.8% | 14% and 2% |

- **There is no lobby in which the scaling style is the better one by places.** One seat of run F's network among seven of run H's places 3.74, which is 0.87 ahead of the seats around it. One seat of run H's among seven of run F's places 5.65. The gap narrows as the lobby fills with scaling seats and does not close, so in a league of networks that play run H's way, one that kept the early board would take places from all of them.
- **The scaling seats win as many lobbies, and more of them among their own.** 13% of run H's seats finish first in every mix, and run F's fall from 12.4% to 9.8%. The cost is at the other end of the table: 38% of run H's seats finish eighth when alone and 14% among their own kind. Counted by first places alone the two styles are about level, and the scaling seats are ahead among their own kind. Counted by the places, which is this project's objective, the early board wins.
- **What that says about the school.** Under a cap of 1 the network found that lobby's answer, and it is the answer to a different game. In this form the late board is bought with turns 5 to 9, and the game charges more for those turns than the late board returns to these networks. For the game it has to come cheaper: from the same early board, where run H's late turns alone are worth a seventh more board and no places, or learned under damage, which is run I.
- **Run H2 asks how far the paid-for board goes.** It is run H again from run H's last network for 1,200 more iterations, queued on the Mac mini behind run I. Run H's board was still growing when it ended and held no engine the network did not have. If twice as long a school only adds to the same Mech boards, the school's limit is what the network explores, and if new pieces turn up on its boards, the lobby's reward can find engines and the open question is their price.

**With the damage back in its school lobbies, the network settles between the two styles and holds neither board in full** (run I on the Mac mini, `runs/school/i`, 2026-11-30, 1,200 iterations in 6 hours). Run I is run H with each school lobby's damage cap drawn from 1, 5, 5, 8 and the game's own. Its last network against run F's last network, four seats each, 2,000 lobbies each on the Mac mini:

| Lobbies | Place of run I's network | Run F's | Median board of turn 13 (I and F) | Turn 16 | Seats alive on turn 16 | Wins against the human boards |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| School lobbies of turn 16, cap 1 | 3.73 ± 0.04 | 5.27 | 2,012 and 1,584 | 4,630 and 3,100 | all | 9.2% and 6.0% on turn 16 |
| School lobbies of turn 16, cap 5 | 4.03 ± 0.04 | 4.97 | 1,975 and 1,556 | 4,652 and 3,134 | 84.5% and 88.2% | 9.3% and 6.3% on turn 16 |
| The game as it is | 4.89 ± 0.04 | 4.11 | 2,150 and 1,788, of the seats alive | | | 3.8% and 2.8% on turn 13 |

The two schools side by side, each network against run F's (run F's own numbers in the same lobbies in brackets):

| | Run H, cap 1 | Run I, caps 1 to the game's own |
| :--- | :--- | :--- |
| Board of turn 16 over run F's, cap 1 | 1.89 | 1.49 |
| Place in school lobbies of turn 16, cap 1 | 3.35 ± 0.03 | 3.73 ± 0.04 |
| Place in school lobbies of turn 16, cap 5 | 3.81 ± 0.08 (cloud, 400 lobbies) | 4.03 ± 0.04 |
| Places behind in the game as it is | 0.52 ± 0.04 | 0.39 ± 0.04 |
| Board of turn 7 in the game (142) | 104 | 115 |
| Seats alive on turn 10 in the game (95%) | 72% | 79% |
| Its first nine turns with run F's network from turn 10: board of turn 16, places behind | 1.58, 0.47 ± 0.05 | 1.35, 0.27 ± 0.05 |
| Run F's network to turn 9 and its turns from 10: board of turn 16, places behind | 1.14, 0.08 ± 0.04 | 1.10, 0.09 ± 0.04 |
| One seat of run F's network among seven of its own: that seat's place | 3.74 ± 0.08 | 3.97 ± 0.09 |
| One seat of its own among seven of run F's: that seat's place | 5.65 ± 0.12 | 5.15 ± 0.11 |

Run I through the run, its snapshots against run F's network (cloud; the last row is the Mac's):

| Iteration | Places behind in the game as it is | Place in school lobbies of turn 16, cap 1 | Board of turn 16 over run F's |
| ---: | :--- | :--- | :--- |
| 300 | 0.36 ± 0.04 | 4.17 ± 0.06 | 1.16 |
| 600 | 0.58 ± 0.05 | 4.07 ± 0.09 | 1.21 |
| 900 | 0.53 ± 0.05 | 3.85 ± 0.08 | 1.40 |
| 1,200 | 0.39 ± 0.04 | 3.73 ± 0.04 | 1.49 |

- **One network does not hold both.** Run I's network has half of run H's gain on the late board (49% more than run F's, against 89%) for three quarters of its cost in the game (0.39 places against 0.52). For each place given up it gets less board than run H's network does. Head to head in the game it is 0.25 ± 0.05 places ahead of run H's network and 0.39 behind run F's.
- **It is not better at the caps it was trained on.** In school lobbies under a cap of 5, which were two fifths of its school lobbies, it places 4.03. Run H's network, which never saw a cap above 1, places 3.81 there.
- **Its board is made the same way.** Joined by turn with run F's network, its first nine turns make 1.35 of its 1.49 times the late board and lose 0.27 of its 0.39 places, and its turns from 10 on run F's board add a tenth and lose 0.09. On turn 7 its board holds the Volumizers on 15% to 19% of boards (run F's 9% to 13%) and Patient Scout on 4% (run H's 26%), and it sells on turn 6 as run F's network does. Brann, Drakkari Enchanter, Titus and Young Murk-Eye are again on at most one board in 250. On turn 16 it is the same Mech pieces as run H's on fewer boards: Resourceful Robot on 23% (run F's 16%), Utility Drone on 21% (14%), Spark Snapper on 19% (12%), Auto Reveille on 15% (7%).
- **The same order holds in mixed lobbies.** A seat of run F's network among seven of run I's places 3.97, and a seat of run I's among seven of run F's places 5.15. Run I's seats finish first as often as anyone's (13% to 14%) and eighth more often (27% when alone).
- **In both runs the cost in the game peaked at the middle and fell by the end, while the late board went on growing.** Run H's was 0.69 to 0.74 places from iteration 300 to 900 and 0.52 at the end. Run I's was 0.58 at iteration 600 and 0.39 at the end. Both runs anneal the learning rate to zero. Either the network learns late in a run to buy the same late board for less, or its play in the game settles as the learning rate falls. Run H2 starts the learning rate again from run H's last network, so its snapshots say which: the cost rose again to the middle of the run and fell again by its end (0.97 at iteration 600, 0.67 at the end), so it follows the learning rate's schedule. A snapshot from the middle of a run reads worse at both ends than the network the run settles to.
- **So the school moves a network along a trade and does not move the trade.** Run F's network, run I's and run H's are three points on one line: more late board, fewer places. Where a network sits on it is set by what its lobbies pay for. A stronger player in the game has to be better at both ends at once, and a reward on the late board alone does not ask for that.

**A second set of human boards, saved the evening before the patch: the school's gain is one published comp, and what the networks lack is the same few cards in most of the others** (`rl/seaglass_rl/data/human_boards/hspulse-2026-11-30.json`, `ladder --yardstick NAME`, `lateboards.py --comps NAME`; cloud, 2026-11-30). The yardstick was to move from 13 published boards to boards from Max's own Season 14 games. Those logs will most likely not come (James, 2026-11-30), and Patch 37.2 lands on 2026-12-01, after which the pages describe another set of cards. So the pages were read once more while they still described the engine's patch: the first winner board of each of the 27 comps that hspulse.net lists for Patch 37.0.2, with what the page says of the comp (its place on the tier list, average place, first places, top fours, games counted) and its core cards.

- **The set.** 27 boards and 186 minions from turns 12 to 16, with a median of 27,470 stats (313 to 528,016). One minion is not in the engine's catalog (Magicfin Apprentice, a token) and is built as a plain Murloc under its name. A fix came with it: the engine keeps the comma of a card's name in a unit spec (`kalecgos,_arcane_aspect`) and `yardstick.py` dropped it, which no board of the first set had met.
- **What it is good for.** The pages were read by an automated reader and not checked by hand, the boards are showcase winners, and the pages print neither trinkets nor Hero Powers. Eight of the 27 boards hold under 12,000 stats, and a few of those keep their strength in what they summon (the Beast Beetle board has 396). So a network wins more often against this set than against the first, and the first set of 13 stays the yardstick's default so that earlier results compare. `--yardstick hspulse-2026-11-30` on `ladder rate` and `ladder versus` picks the new one. Both sets are of the engine's patch. When the engine moves to the Season 15 cards, a new set is read from the same pages in the same way.

The three networks against both sets, on the boards of turn 16 in school lobbies under a cap of 1 (the first set from the Mac's 2,000 lobbies of each test above, the second from 400 lobbies each in the cloud, seed 7500000, each network against run F's):

| Network | Wins against the 13 boards | Against the 27 boards, turn 13 | Turn 16 | Turn 16, at a tenth of the published stats |
| :--- | :--- | :--- | :--- | :--- |
| Run F's | 5.8% to 6.0% | 8.7% to 8.8% | 13.7% to 13.9% | 53.2% to 54.0% |
| Run I's | 9.2% | 10.7% | 18.1% | 66.8% |
| Run H's | 12.3% | 11.9% | 21.2% | 74.1% |

The core cards say which comps a network's boards are. `lateboards.py --comps` reads them from the set and counts, for each comp, the boards that hold every one of its core cards. No card is named in any training run, so a comp found this way was found by the reward. Boards of turn 16, 1,600 a side from 400 school lobbies of each test (seed 7800000; run F's network from its two tests; in brackets, the share of run H's boards that hold the card):

| Published comp (tier list, average place) | Core cards | Boards with all of them: run H's network | Run I's | Run F's |
| :--- | :--- | :--- | :--- | :--- |
| Mech APM (S, 3.24) | Spark Snapper, Auto Reveille | 14.7% | 7.8% | 2.8% |
| Undead Eternal Knight (C, 3.65) | Eternal Knight, Eternal Summoner | 0.0% | 0.6% | 4.2% to 4.8% |
| Mech Volumizer (C, 3.24) | Resourceful Robot (27%), Utility Drone (28%), Drakkari Enchanter (0.1%) | 0.0% | 0.0% | 0.0% |
| Dragon Shield (A, 2.83) | Persistent Poet (24%), Hopebringer (25%), Heroic Broodmother (17%), Nadina the Red (2%) | 0.2% | 0.0% | 0.0% |
| Dragon Spell Power (B, 3.74) | Persistent Poet (24%), Crimson Vindicator (26%), Runic Arcanist (13%), Brann Bronzebeard (none) | 0.0% | 0.0% | 0.0% |
| Each of the other 22 | | 0.4% at most | 0.1% | 0.1% |

- **The board school's gain is one comp that people play, from the page's top tier.** Mech APM has an average place of 3.24 on the page. Its two core cards were together on one of run F's boards in 36. Run I's network holds them on one board in 13 and run H's on one in 7, and those are among run H's larger boards: its boards with Auto Reveille have a median of 8,205 stats and those with Spark Snapper 9,152, against 5,654 for all its boards. So a reward on the late board does find a comp of the game with no card named. It found the one nearest to what the network had.
- **Run H dropped the one comp of the early board.** Eternal Knight with Eternal Summoner was on 4% to 5% of run F's boards and is on none of run H's. Eternal Knight is a Tier 2 minion and was on a sixth of run F's boards of turn 7.
- **Three more comps are one card short.** The networks hold the Mech Volumizer comp without Drakkari Enchanter, the Dragon Shield comp without Nadina the Red, and the Dragon spell comp without Brann. Each of the cards they do hold is on 13% to 28% of run H's boards, and Brann is on 2 of the 6,400 boards read.
- **The missing cards are the same in most of the list.** Brann Bronzebeard is a core card of 9 of the 27 comps, Balinda Stonehearth of 6, Drakkari Enchanter of 3 and Titus Rivendare of 2, and 15 comps have one of the four. Each of the four is on fewer than one board in 150 of every network. They are the cards that multiply what other cards do. Brann, Drakkari Enchanter and Titus are the three the projection tests measured as a loss on the network's boards, and Brann and Drakkari Enchanter the two the open-shop solver picked most once their partners were on offer. Neither board school run changed that.
- **Run H2 gets a number for its question.** Whether a longer school finds a piece the network did not have is now a row of this table: a comp other than Mech APM above a few boards in a hundred, or one of the four cards above one board in a hundred. Its answer is no: Mech APM is on 16.1% of its last network's boards, no other comp on more than 0.5%, and none of the four cards on more than 0.2%.

**Half the minions of Tier 5 and 6 are never bought, and bought one at a time none of them is a gain** (`rl/scripts/review/buyprobs.py`, `rl/scripts/review/forcebuy.py`, `rl/scripts/review/tryvalue.py`, `rl/seaglass_rl/explore.py`, `train_lobby --explore-cards`; cloud, 2026-11-30 and 2026-12-01). An earlier version of this part said that the network, made to buy Drakkari Enchanter, places better and builds more. That was one seed's luck, and the part is corrected below. Run H2 is run H's school for 1,200 more iterations from run H's last network, with the learning rate back at its start (`runs/school/h2`, seed 7; Mac mini, 2026-11-30 7:27 PM to 2026-12-01 2:25 AM Pacific, no lost plays). Its snapshots and its last network against run F's last network, four seats each. The snapshots were read in the cloud (1,000 lobbies of the game on seed 7700000, 400 school lobbies of turn 16 on seed 7500000) and the last network on the Mac mini (2,000 lobbies of each on seed 7700000). The last column is from 400 school lobbies against run H's last network (seed 7800000):

| Network | Places behind run F's in the game | Board of turn 16 against run F's | Mech APM on its boards of turn 16 |
| :--- | :--- | :--- | :--- |
| Run H's last | 0.52 | 1.89 times (5,786 against 3,066) | 12.6% to 14.7% |
| Run H2, iteration 100 | 0.69 ± 0.05 | | |
| Run H2, iteration 300 | 0.81 ± 0.05 | 1.67 times (5,178 against 3,106) | 11.6% |
| Run H2, iteration 600 | 0.97 ± 0.05 | | |
| Run H2, iteration 900 | 0.76 ± 0.05 | | |
| Run H2's last | 0.67 ± 0.04 | 2.40 times (7,277 against 3,035) | 16.1% |

- **Twice as long a school grew the paid-for board again, and it cost more of the game.** Run H2's last network holds 7,277 stats on turn 16 where run F's holds 3,035. Against run H's last network in school lobbies of turn 16 it places 4.05 ± 0.04 against 4.95 with 1.32 times the board (7,106 against 5,402). It wins 15.6% against the 13 human boards (run H's 12.3%) and 24.5% against the 27 (run H's 21.2%). In the game it is 0.67 ± 0.04 places behind run F's network, where run H's was 0.52 behind: its board is smaller on turn 7 (107 stats against 140) and larger from turn 10 (692 against 611, and 2,572 against 1,715 on turn 13). For each place given up it gets about as much board as run H's network did: its board is larger than run F's by 1.40 of run F's board for 0.67 places, and run H's was larger by 0.89 for 0.52. It is a point further along the same trade.
- **The middle of the run reads worse than its end, and my reading of the early snapshots was too soon.** At iteration 300 the snapshot was behind run H's last network at both ends: 0.15 ± 0.09 places behind it in school lobbies of turn 16 with a slightly smaller board (5,389 against 5,582), and 0.81 places behind run F's in the game. The cost in the game went on to 0.97 at iteration 600 and came back to 0.67. The learner's median board in its school lobbies, from the training log, was 2,972 over the first 100 iterations, 2,802 over iterations 301 to 400, 2,913 over 601 to 700, 3,203 over 901 to 1,000 and 3,438 over the last 100. Runs H and I had the same shape. So a run is judged by its last network, and a school run's snapshots under-read it until the learning rate has come down.
- **Part of the gain is in how it levels where damage does not count.** In school lobbies run H2's seats are at Tier 4.7 on turn 7, ahead of the forced curve, with 4.7 minions and 53 stats. Run H's are at Tier 4.0 with 6.7 minions and 87 stats, and with the lobby cut at turn 7 run H2's seats place 5.69 against 3.31. By turn 10 run H2's seats hold 3.9 minions of Tier 5 or higher against 3.0. In the game its seats level on the curve (Tier 4.0 on turn 7), and the cost there is the 0.67 places.
- **It is the same comp on larger boards, and no new piece.** Mech APM is on 16.1% of its boards of turn 16 against 12.6% of run H's in the same lobbies. No other published comp is on more than 0.5%. Brann is on 0.1% of its boards, Balinda Stonehearth on 0.2%, and Drakkari Enchanter and Titus on none of 1,600. The most common cards are the same on both sides. Run H2's boards hold 4.8 minions of Tier 5 or higher against 4.3, and its Mech boards are the larger ones: those with Utility Drone have a median of 9,910 stats against 8,320 for run H's, and those with Spark Snapper 10,226 against 8,374. The one shift is a little more Demon (Felfire Conjurer on 24% of boards against 18%, Flaming Enforcer on 23% against 15%, Felboar on 17% against 12%).

So the answer to run H2's question is the first of the two: twice as long a school adds to the same Mech boards, and the school's limit is what the network explores.

The reason is in what the policy samples. `buyprobs.py` plays eight seats of a network through 32 school lobbies and reads, at every decision from turn 9 at which a Buy is legal, the network's chance of buying each minion in the shop that it can afford (30,712 decisions for run H's network, seed 7950000). The chances are worked out from the inputs the lobby recorded at each decision, and they add up to the purchases that were made: 568 expected against 583 made for run H's network, 954 against 940 for run F's and 881 against 874 for run H2's. A first version of the script worked them out from the replay, without the lobby's part of the input. Its chances added up to 30% to 50% more purchases than were made, and its first column read 21, 43 and 41. Of the 87 minions of Tier 5 and higher that came up:

| Network | Mean chance of buying it under 1 in 10,000 | Under 1 in 1,000 | Under 1 in 100 | At 1 in 5 or more | Never bought in the 32 lobbies |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Run F's last | 12 | 26 | 51 | 7 | 26 |
| Run H's last | 36 | 45 | 59 | 5 | 44 |
| Run H2's last (85 came up) | 37 | 47 | 55 | 8 | 45 |

- **Run H's network buys five of them often and never bought half.** Crimson Vindicator, Hopebringer, Resourceful Robot, Charging Czarina and Utility Drone have a mean chance of a quarter to three quarters at the decisions they are on offer. Titus was on offer and affordable at 1,099 decisions, Drakkari Enchanter at 994, Leeroy at 944 and Brann at 884, and none of them was bought once: the median chance is under one in ten billion for each. Balinda Stonehearth was bought twice in 575 and Nadina the Red once in 450.
- **Nothing in the training reaches a card at that chance.** Self-play samples from the policy, so the card is never bought. The update's gradient on an action's logit scales with the action's chance, so no update revises it, and the entropy term is the same gradient. Whatever the card would be worth next to the boards the network builds now is not in the data.
- **The board school made this narrower.** Run F's network has 12 minions under one in 10,000, and run H's, trained from it, has 36. Run F's network still bought Titus, Brann, Leeroy and Balinda about once in a thousand offers. A reward that pays for one comp teaches the policy to stop looking at the rest.
- **Twice as long a school did not widen it.** Run H2's last network has 37 of 85 under one in 10,000 and never bought 45. Titus was on offer and affordable at 993 decisions, Drakkari Enchanter at 1,062, Leeroy at 1,088, Brann at 903, Balinda at 628 and Nadina at 549, and none was bought. It buys eight at one in five or more: run H's five, and Spark Snapper, Auto Reveille and Sanguine Champion, which run H's network bought at a mean chance of 7% to 9%.

`forcebuy.py` tests whether that matters. Four seats play run H's last network with a bonus of 25 nats on buying and playing one named card and against selling it, and four play it as it is, in 400 school lobbies of turn 16 (seed 7900000). The four seats then buy the card 0.4 to 0.7 times a game on whatever board they have (644 to 1,070 purchases in 1,600 seat-games) and mostly keep it. The card is named for the measurement and in no training run. One seed for each card:

| Card the four seats are made to buy | Their place | The plain seats' place | Their median board against the plain seats' | Their boards of turn 16 that hold it |
| :--- | :--- | :--- | :--- | :--- |
| Drakkari Enchanter | 4.40 ± 0.09 | 4.60 | 5,668 against 5,310 | 37% |
| Nadina the Red | 4.50 ± 0.09 | 4.50 | 5,393 against 5,438 | 36% |
| Leeroy the Reckless | 4.52 ± 0.09 | 4.48 | 5,264 against 5,646 | 38% |
| Titus Rivendare | 4.54 ± 0.09 | 4.46 | 5,456 against 5,488 | 37% |
| Balinda Stonehearth | 4.54 ± 0.09 | 4.46 | 5,538 against 5,484 | 34% |
| Brann Bronzebeard | 4.59 ± 0.08 | 4.41 | 5,356 against 5,514 | 38% |

Read on that one seed, Drakkari Enchanter looked like a gain of 0.20 places at a little over two standard errors. The first version of this part said so, and run J was built on it. With six cards tested on one seed each, one of them at two standard errors is what chance gives, so Drakkari Enchanter was run on three more seeds of 400 lobbies each:

| Seed | The four seats' place | The plain seats' place | Their median board against the plain seats' | Their boards with Utility Drone and Drakkari Enchanter against the plain seats' with Utility Drone | All their boards with Utility Drone against the plain seats' |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 7900000, the table's | 4.40 ± 0.09 | 4.60 | 5,668 against 5,310 | 9,190 against 7,346 | 8,736 against 7,346 |
| 7910000 | 4.57 ± 0.08 | 4.43 | 5,405 against 5,621 | 11,654 against 8,288 | 8,476 against 8,288 |
| 7920000 | 4.56 ± 0.09 | 4.44 | 5,399 against 5,532 | 9,829 against 7,706 | 8,416 against 7,706 |
| 7930000 | 4.54 ± 0.08 | 4.46 | 5,577 against 5,631 | 9,367 against 8,111 | 8,670 against 8,111 |

- **Made to buy Drakkari Enchanter, the network does not win places.** On the three fresh seeds its seats place 4.56 ± 0.05 against 4.44 with a slightly smaller board, and over all four seeds 4.52 ± 0.04. The first seed was luck. Two more tests cut the same seed's lobbies at turns 13 and 14 (4.42 and 4.40 against 4.58 and 4.60). They reuse its lobbies and are not separate evidence.
- **What holds on every seed is the pair.** A board with Utility Drone and Drakkari Enchanter has 1.15 to 1.41 times the stats of the plain seats' boards with Utility Drone, and with Resourceful Robot 1.11 to 1.32 times. All of the four seats' boards with Utility Drone, with the card beside it or not, are 2% to 19% larger than the plain seats'. That is the Mech Volumizer comp of the published list, which the networks held without its third card. But only 110 to 138 of the four seats' 1,600 boards hold both, and on the other boards the card takes a place and pays nothing.
- **Made to buy that comp's whole core, the network is level again.** With the bonus on Drakkari Enchanter, Utility Drone and Resourceful Robot together, on three more seeds of 400 lobbies (7980000, 7990000 and 8010000), the four seats place 4.52, 4.56 and 4.53 against 4.48, 4.44 and 4.47 (4.54 ± 0.05 over the three), with median boards of 5,690, 5,382 and 5,700 against 5,670, 5,608 and 5,443. The bonus hardly changes how often the two partners are held: Utility Drone is on 29% to 30% of the four seats' boards against 27% to 29% of the plain seats', and Resourceful Robot on 29% to 31% against 27% to 29%. With the bonus on the two partners alone, on the first of those seeds, the four seats place 4.52 ± 0.08 against 4.48 and hold Utility Drone on 30% of their boards against 28%. The network already takes the partners when it is shown them. What limits the pair is how often a seat is shown both, and that is not something a bonus on buying can change.
- **The other five were run on one seed each and read the same way.** The seats made to buy Nadina, Leeroy, Titus or Balinda give a place on the board to it in a third of their lobbies and are within the test's noise of the plain seats (0.08 places at most, where two standard errors of the difference are 0.18). Brann is 0.09 ± 0.08 from level, on the losing side, which one seed does not settle either. The plain seats are handed these cards by Discovers too, and sell them: 117 of the 123 Balindas they played, and all of the Branns and Tituses.
- **So the tests do not show the network's chances to be wrong.** Bought one at a time on the boards this network builds, none of the six cards wins places, and passing them by costs it nothing that these tests can see. What they do show is narrower. The enabler pays next to its partner. The network never has the two together, because it never buys the enabler, so nothing in its own games could tell it. The open-shop solver picked Drakkari Enchanter with the pieces on offer and a player that goes on to use them. Under the network's own play the card is level at best.

**The next run tries the cards the policy has stopped trying** (`train_lobby --explore-cards RATE`, `explore.py`). Every minion of Tier 5 or higher gets two numbers that the network adds to the logits of buying it and of playing it and takes from the logit of selling it (`EntityTransformer(card_bonus=True)`):

- **A bonus, set by the trainer by one rule for every card.** After each iteration a card's bonus rises while the learner buys it at fewer than RATE of the decisions at which it is on offer and affordable, and falls to zero once the network buys it that often by itself. The target holds for the first 0.6 of the run and falls to zero by 0.9.
- **A bias, learned.** It takes a bonus of nine nats on average, and up to seventeen, to bring one of these cards to a chance of 2%. That is further than a school run's learning rate moves the network's own logit from a few purchases an iteration. So each card that has had a bonus also has one weight of its own, trained by the same update at 100 times the rate (`--explore-lr`). It falls if the purchases lose places, and the card is dropped again when the bonus goes. It is kept above -5, so that no card falls out of the bonus's reach while the target is on.
- **A card that does well is tried more.** Two or three purchases of a card an iteration say little: a place in a lobby has a spread of about two, and a card that pays is worth a few tenths of a place a purchase at most. So a card's target grows with its bias, by a factor of e for each nat, up to ten times the base rate. A card whose purchases have gone well is bought more often, the evidence on it comes faster, and it either falls back or carries its bias up until the bonus has given way to it.
- **No card is named and the update stays on-policy.** The bonus is set from the run's own counts and the bias from the places the purchases led to. Both are part of the policy that plays and of the policy the update differentiates. The run is rated as, and ends as, the network with no bonus and the bias it learned.
- **What a bonus on single cards cannot do.** It tries each card on the boards the network builds now. Drakkari Enchanter pays there only next to Utility Drone or Resourceful Robot, on one board in thirteen. Brann pays with a board of Battlecries that this network does not build. So a card tried alone will most likely end dropped again, unless enough of its purchases fall on the boards with its partner for the bias to see it. A card adopted changes the boards, and that can change what the next card is worth, which is as far as this reaches.

Two trials in the cloud, from run H's last network with `--explore-cards 0.02` and 32 lobbies an iteration. In the first (40 iterations) about 59 minions had a bonus at a time and the rest were bought often enough already, the mean bonus settled at 8.7 nats after 20 iterations (the largest at 16.7), and the learner bought about one such card a seat-game. Its median board in the school lobbies was 2,846 over iterations 15 to 34, with the bonus at its full size, against 2,764 over the first ten. The second (77 iterations, the bias at a rate of 0.02 and every card held at the base rate) measured how a bias moves: as a random walk of 0.12 nats an iteration, with under two purchases of a card an iteration, and no card had left the noise by the end (the six cards of the table were between -2.1 and +0.6). At that pace a gain of a few tenths of a place a purchase is told from noise only late in a run of 1,200 iterations. That is why a card that does well is now tried more, and why the bias's rate is 0.005: by the trial's numbers noise alone then moves a bias by about one nat over a run on the Mac mini, and a card reaches ten times the base rate at 2.3. Neither number has been measured in a full run. A third trial put the rule under stress, with the bias at ten times that rate so that noise alone lifts many cards: with 18 or 19 cards tried more often at a time, the learner bought 1.9 such cards a seat-game where it had bought 1.3, and its median board in the school lobbies stayed where it was (2,827 over the first 25 iterations and 2,756 over the next 14).

Run J is that run on the Mac mini (started 2026-12-01 2:33 AM Pacific on commit `c640c1c`, after a short test on the GPU): run H2's command, from run H's last network on the same seed, with `--explore-cards 0.02`. It differs from run H2 only in the bonus and the bias, so the two last networks against each other are the test. It is read four ways: `buyprobs.py` (fewer than run H's 36 and run H2's 37 minions under one in 10,000), the run's `explore.json` (which cards' bias rose), `lateboards.py --comps` (a comp other than Mech APM above a few boards in a hundred, or Drakkari Enchanter, Brann, Balinda or Titus above one in a hundred), and the head-to-heads against run H2's and run F's last networks.

**Run J's first readings: the network sells again half of what it is made to try, and kept on the board the purchases earn less** (`rl/scripts/review/tryvalue.py`, `python -m seaglass_rl.explore keep`, `train_lobby --explore-keep`; run J's log on the Mac mini and its snapshot of iteration 80 in the cloud, 2026-12-01). By iteration 240 of 1,200 about 64 minions have a bonus, of 11 nats on average, and the learner buys 1.1 to 1.5 of them a seat-game. Its median board in the school lobbies is 2,610 to 2,680 over iterations 51 to 250, where run H2's was 2,740 to 2,950 over the same iterations: the trying costs 3% to 11% of the board while the bonus is on. The biases have spread as the cloud trial said they would by noise alone (a standard deviation across cards of 0.32 at iteration 50 and 0.54 at 125), and the cards the comps are missing are not among those that rose: at iteration 125 Drakkari Enchanter was at -0.65, Balinda at -0.51, Brann at -0.40, Nadina at -0.38 and Titus at +0.02, with Leeroy at +0.72. The largest were Unbound Tempest (+1.27), Victorious Geomant (+0.94) and Hooktusk (+0.75), and the lowest Tyrael (-1.88) and Cataclysmic Harbinger (-1.11).

`tryvalue.py` reads why from the trainer's side. Every seat of 1,000 lobbies, drawn as the run draws them, plays the snapshot of iteration 80 with its bonus on (seed 7960000; 1,620,283 decisions). For each decision the script works out the advantage the update would use, in units of its standard deviation, and compares the purchases of a card with the other decisions at which the same card was on offer and affordable. It also follows each purchase to the turn the card is sold:

| Purchases of | Purchases | Their mean advantage | The other offers' | Never sold | Sold the same turn |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Minions with a bonus | 11,205 | -0.02 ± 0.01 | -0.06 | 45% | 32% |
| Minions of Tier 5 and higher without one | 9,816 | -0.02 ± 0.01 | -0.07 | 59% | 26% |
| With a bonus, and 20 nats against selling them | 10,148 | -0.05 ± 0.01 | +0.07 | 93% | 2% |
| Without a bonus, in those lobbies | 8,932 | +0.06 ± 0.01 | +0.07 | 70% | 17% |

- **The network sells again more than half of what it is made to try, a third of it the same turn.** The bonus is as large against selling a card as for buying it, but it is sized by the purchases alone, and for many cards that is not enough to keep them. Brann is sold the same turn 63% of the time and kept to the end 15% of the time, Drakkari Enchanter 34% and 42%, Titus 24% and 53%. Leeroy and Nadina are kept (77% and 88%). A card sold as it is bought was tried as three gold spent for one back.
- **The trainer's credit for these purchases is level with passing them by.** Over the 57 minions with a bonus and 60 or more purchases, a purchase is 0.05 standard deviations above the card's other offers on average. Six cards are more than two standard errors above and none below, and the 25 minions without a bonus read +0.09 with ten above. The six cards of the forced tests are all inside their noise (Drakkari Enchanter -0.01 ± 0.04 against -0.04, Brann -0.01 ± 0.04 against -0.02, Leeroy +0.00 ± 0.03 against -0.01, Balinda +0.02 ± 0.05 against -0.01, Nadina -0.03 ± 0.06 against -0.03) but Titus, which is below (-0.11 ± 0.04 against -0.04). The cards that are above are ones the network already nearly bought, with a bonus under four nats: Air Revenant (+0.37 ± 0.08 against +0.05), Unbound Tempest (+0.36 ± 0.10 against +0.02), Hot-Air Surveyor (+0.31 ± 0.08 against -0.03) and Firelands Fugitive (+0.26 ± 0.07 against 0.00). The lever takes up cards at the margin.
- **Kept on the board, the purchases earn less, not more.** `explore keep` puts 20 nats against selling each tried card and nothing else, and the same lobbies were played again. The cards then stay (93% never sold) and their purchases fall to 0.12 below the card's other offers on average, with 23 of 55 cards more than two standard errors below and two above. The earlier the purchase, the more it costs: with five or more turns of a school lobby left, -0.32 against -0.15 for the other offers, and on its last turn +0.09 against +0.16. So selling them again was the network being right about these boards, and `--explore-keep` is in the trainer, off by default, and not in run J.
- **The pair does not show in the credit.** In 2,000 more lobbies with the cards kept (seed 7970000), Drakkari Enchanter was bought 53 times with Utility Drone on the board, at -0.02 ± 0.12 against -0.01 for its other offers there, and 68 times with Resourceful Robot, at -0.09 ± 0.09 against -0.06. That is too few purchases to rule a gain of a tenth or two in or out, and an iteration of the run sees far fewer.
- **What that said to expect of run J:** a few minor cards taken up, the six still dropped, and a last network close to run H2's. That is how it ended.

**Run J ended as run H2 with three minor cards added** (`runs/school/j`; Mac mini, 2026-12-01 2:33 AM to 9:26 AM Pacific, 1,200 iterations, no lost plays; its tests are 2,000 lobbies each on seed 7700000 on the Mac mini, and the card readings are from the cloud). Its last network has no bonus and keeps the biases it learned:

| Network | Board of turn 16 against run F's | Against the 13 human boards on turn 16 | Places behind run F's in the game | Minions of Tier 5 and 6 under 1 in 10,000 | Never bought in 32 lobbies | Mech APM on its boards of turn 16 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Run H's last | 1.89 times (5,786 against 3,066) | 12.3% | 0.52 | 36 of 87 | 44 | 12.6% to 14.7% |
| Run H2's last | 2.40 times (7,277 against 3,035) | 15.6% | 0.67 ± 0.04 | 37 of 85 | 45 | 16.1% |
| Run J's last | 2.10 times (6,373 against 3,041) | 13.8% | 0.62 ± 0.03 | 33 of 85 | 40 | 12.6% |

- **Against run H2's network it is the same trade once more.** Run J differs from run H2 only in the bonus and the bias. In school lobbies of turn 16 its network is 0.19 ± 0.04 places behind run H2's with 0.86 times the board (6,008 against 6,948), and in the game it is 0.07 ± 0.04 ahead. Against run F's it lies between runs H and H2 at both ends.
- **It took up three cards, at one or two purchases in a hundred offers.** Magicfin Mycologist (1.7%), Hooktusk (1.6%) and Bile Spitter (1.2%) went from a chance under one in 10,000 to above one in 100. Six more minions that run H's network never bought were bought one to four times in the 32 lobbies, and seven that it bought now and then were not bought at all (Hot-Air Surveyor, Victorious Geomant, Balinda and Nadina among them). None of the three is on more than 1% of its boards of turn 16.
- **None of the six.** Titus was on offer and affordable at 1,006 decisions, Drakkari Enchanter at 972, Leeroy at 806, Nadina at 582 and Balinda at 539, and none was bought. Brann has a mean chance of 0.08% over 958 and was not bought either. Their biases ended at +1.47 (Leeroy), +0.54 (Brann), -0.62 (Nadina), -1.14 (Drakkari Enchanter), -1.94 (Balinda) and -2.14 (Titus).
- **No bias came near what holds a card.** The bonus that brought a card to 2% of its offers was 9 to 13 nats on average through the run. The largest bias at the end is +1.96 (Hooktusk), and 31 of the 75 cards tried ended above zero. So in a run of this length the bias alone could not have carried a card, even one that paid: a card had to win its place in the network's own weights while the bonus held it there, as the three did a little. By the trainer's credit there was no card of the six to carry.
- **The trying cost board while it was on, and part of that was left at the end.** The learner's median board in its school lobbies was 2,535 over iterations 301 to 500 and 2,582 over 501 to 700, where run H2's was 2,802 over iterations 301 to 400 and 2,913 over 601 to 700. Over the last 100 iterations, with the bonus gone, it was 3,153 against run H2's 3,438.
- **The same comp.** Mech APM is on 12.6% of its boards of turn 16 against 16.2% of run H2's in the same 400 lobbies (seed 7800000), and no other published comp is on more than 0.2%. Brann is on none of its 1,600 boards, Drakkari Enchanter and Balinda on 0.1%, and it holds 4.3 minions of Tier 5 and higher against 4.7.

So trying single cards does not find a new piece, and the run ended as the forced tests and the trainer's credit read it a third of the way in. The lever works as built: the policy does try every card. What it tries is each card alone on the boards the network builds now, and on those boards the missing cards are worth nothing alone.

**The run after it takes the early turns out of the learner's hands** (`train_lobby --late-from TURN --early-net PATH`, `rl/seaglass_rl/phases.py`, `ppo.build_batch(first_turn=...)`; cloud, 2026-12-01). The board school's networks make their late board in the first nine turns and lose their places there, and a second school run moved further along that trade. The late school asks what the late turns can add when the early board is not theirs to spend:

- **A frozen copy of run F's network plays turns 1 to 9 for the learner's seats, and the learner plays, and learns, from turn 10.** Turn 10 is the turn after the forced curve reaches Tier 5, so every purchase at Tier 5 and 6 is the learner's, and every turn the joins of runs F and H measured as lost is run F's.
- **The run's network is the two as one player.** It plays the training lobbies, is rated by the checks and is saved, and earlier snapshots of it are the opponents. The learner starts as run F's network, so at iteration 0 the run's network is run F's, and every difference from it is learned on the late turns.
- **Only the learner's turns are in the update.** A decision's advantage depends only on what came after it, so the advantages are worked out on the whole lobby and the decisions before turn 10 are then left out. That is about half of a lobby's decisions (about 100 a seat-game of 200), so an iteration should take about 12 seconds on the Mac mini where run H's took 20.
- **The bar is what the school's late turns already give on run F's early board.** Run F's network to turn 9 and run H2's from turn 10, against run F's network (cloud, 1,000 school lobbies of turn 16 on seed 7500000 and 2,000 lobbies of the game on seed 7700000): 4.15 ± 0.05 against 4.85 in the school lobbies with 1.18 times the board (3,621 against 3,069), and 0.10 ± 0.04 places behind in the game. Run H's late turns gave 1.14 times and 0.08. Those late turns were trained on their own networks' early boards. A learner trained from run F's board of turn 9 is the direct test.
- **What it can show.** A late board well above 1.18 times run F's at no more cost in the game would mean that part of the late board does come without the early one. The handover could then move to an earlier turn, a step at a time, with a learner that already knows what a late board is worth: the endgame first, as an endgame table is built before the positions that lead to it. A board near 1.18 times would mean that in these lobbies the late board is made early whatever the late turns do, and the trade is the game's and not the training's.

Run K is that run: run H's command with `--early-net runs/school/f/latest.pt --late-from 10` and no `--init`, on the same seed, queued on the Mac mini behind run J. It is rated as run H2 was, against run F's last network in 2,000 school lobbies of turn 16 and 2,000 lobbies of the game.

**Run K: the late turns alone add a seventh to the late board, and it costs nothing in the game** (`runs/school/k`; Mac mini, 2026-12-01 9:36 AM to 2:22 PM Pacific, 1,200 iterations at 14.3 seconds each, no lost plays; its tests are 2,000 lobbies each on seed 7700000). The run's network is run F's to turn 9 and the learner from turn 10. Against run F's network:

| Turns 10 and later are played by | Board of turn 16 against run F's | Places in school lobbies of turn 16 | Places behind run F's in the game |
| :--- | :--- | :--- | :--- |
| Run H's network, joined to run F's (cloud) | 1.14 times | | 0.08 ± 0.04 |
| Run H2's network, joined to run F's (cloud) | 1.18 times (3,621 against 3,069) | 4.15 ± 0.05 against 4.85 | 0.10 ± 0.04 |
| Run K's learner, trained on those turns alone | 1.14 times (3,518 against 3,077) | 4.23 ± 0.04 against 4.77 | 0.02 ± 0.04 |
| For scale: run H2's network on every turn | 2.40 times (7,277 against 3,035) | 3.11 ± 0.03 against 5.89 | 0.67 ± 0.04 |

- **The late turns give about a seventh, whoever plays them.** A learner trained for 1,200 iterations on nothing but the turns from 10 reaches the late board that the schools' late turns already gave on run F's early board. Its median board in its own school lobbies went from 1,994 over the first 100 iterations to 2,165 over the last 100, a rise of 9% with none of run H's late climb (1,910 to 2,878).
- **It costs nothing in the game.** Run K's network is level with run F's there, 4.52 against 4.48, with the same board on turn 13 (1,850 against 1,824) and as many first places (13% against 12%). The schools' late turns cost 0.08 to 0.10 places on the same early board. From turn 10 the larger late board and the game's places do not pull against each other, and a learner that has only those turns finds the part that is free.
- **So the trade is in the first nine turns.** Of run H2's 2.40 times, 1.14 to 1.18 comes from turn 10 on. The rest is made before, on minions that pay later, and most of its 0.67 places go there (run H's first nine turns lost 0.47 of its 0.52). No run has moved that. A school twice as long went further along it, trying every card found no piece that changes it, and the late turns alone do not reach it.
- **What it changes on the board is small.** In 400 school lobbies against run F's network (seed 7800000) its boards hold 3.3 minions of Tier 5 and higher against 3.0: more Utility Drone (16% of boards against 12%), Auto Reveille (11% against 7%), Heroic Broodmother (15% against 9%) and Gatekeeper Amalgam (14% against 4%), and fewer Eternal Knight (6% against 10%). Mech APM is on 3.7% of its boards against 2.9%, and no other comp moved.
- **The cap on actions is not what holds the late board down.** Step 6d asks whether 80 decisions a turn are too few for the comps people play. Run H2's network against run F's in 400 school lobbies of turn 16 (seed 7700000, cloud) holds a median of 7,297 stats with at most 80 decisions a turn and 7,290 with at most 240, at the same places (3.13 and 3.12). It takes about 15 actions a turn and does not use the room it has.

**Where that leaves the late game.** Runs H, I, H2, J and K and the forced tests say one thing from five sides:

- **Paid for it, the network builds a late board of 1.5 to 2.4 times, and pays 0.4 to 0.7 places of the game for it.** The board is made in turns 1 to 9, it is the Mech comp the network already had, and among any mix of the two styles the tempo seats place better.
- **No missing card explains it.** Made to try every late minion, the network takes up three minor ones. Made to buy the enabler of a published comp, alone or with both its partners, it places no better.
- **Nor the late turns.** Trained alone they add a seventh.
- **Nor the cap on actions,** and a longer lobby does not make the boards grow faster: they grow 20% to 29% a turn at any cap.
- **The gap to people is in the rate.** A published winner's board holds 52,039 stats on about turn 13. Run H2's holds 7,277 on turn 16 and run F's 3,035. People get there by turn 13 on engines that multiply, and nothing here has made this network build one: every gain was the same additive board started sooner.

So with the reward on places and no human data on the training path, tempo is the right play in these lobbies for a network that scales this slowly, and the schools cannot make a slow engine pay. What would change that is an engine several times faster. The tests have not found a lever that leads the network to one, and what follows is James's choice.

**Runs L1 and L2 take the curve away** (step 6c). Every network since run B was leveled by the environment and is rated on that curve. A network to play against has to level by itself, whatever follows for the late game. Run L1 is run F's network trained on with half the seats on the curve (`--force-share 0.5`, no school boards and no buy limit, otherwise run H's settings), and run L2 trains on from L1 with none. Both ran all 1,200 iterations on the Mac mini on the code of commit `624f289`: L1 from 2:37 PM to 8:37 PM Pacific on 2026-12-01 at 18 s an iteration, L2 from 8:41 PM to 3:10 AM at 19.5 s. In L2 no seat is on the curve, the opponent pool's older networks included, so the plan's note to keep the school network in the pool on its curve was not run.

**The network that levels by itself is the strongest so far.** The trainer's own ratings on the fast ladder, the mean of the last four checks of 500 lobbies each (each check is good to ± 0.04):

| Network | Curve | Place | Tier on turns 7 / 10 / 13 | Median board stats, turn 13 | Tier 5 and 6 minions, turn 13 | Win rate against human boards, turn 13 | Same, human stats at 10% |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Run F's last | standard | 1.68 | 4.0 / 5.0 / 6.0 | 1,363 | 2.6 | 1.6% | 22.8% |
| Run F's last, one check of 500 lobbies | none | 1.80 ± 0.05 | 2.4 / 3.0 / 3.9 (head to head with run L2) | 1,144 | 0.9 | 0.8% | 16.4% |
| Run L1's last | none | 1.67 | 3.0 / 3.6 / 5.1 | 1,349 | 1.2 | 1.5% | 21.2% |
| Run L2's last | none | 1.64 | 2.9 / 3.5 / 4.8 | 1,478 | 1.6 | 2.0% | 24.4% |

Head to head in the game, four seats each over 2,000 lobbies (seed 7700000 on the Mac mini unless said; the gap is the first network's lead in places, ± 2σ):

| Four seats of | Against four seats of | Places | Lead |
| :--- | :--- | :--- | :--- |
| Run L1, no curve | Run F on its curve | 4.30 against 4.70 | 0.20 ± 0.04 |
| Run L1, no curve | Run F with no curve | 4.09 against 4.91 | 0.41 ± 0.04 |
| Run L1, no curve | Iteration 1870, at 80 decisions a turn and at 30 | 4.15 against 4.85, 4.17 against 4.83 | 0.35, 0.33 ± 0.04 |
| Run L2, no curve | Run F on its curve | 4.28 against 4.72 | 0.22 ± 0.04 |
| Run L2, no curve | Run F on its curve, a fresh seed (7710000, cloud) | 4.27 against 4.73 | 0.23 ± 0.04 |
| Run L2, no curve | Run F with no curve | 4.07 against 4.93 | 0.43 ± 0.04 |
| Run L2, no curve | Iteration 1870, at 80 decisions a turn and at 30 | 4.06 against 4.94, 4.10 against 4.90 | 0.44, 0.40 ± 0.04 |
| Run L2, no curve | Run L1, no curve (cloud) | 4.46 against 4.54 | 0.04 ± 0.04 |
| Run L2, no curve | Run L2 put back on the curve (cloud) | 4.13 against 4.87 | 0.37 ± 0.04 |
| Run L2, no curve, school lobbies of turn 16 (1,000, cloud) | Run F on its curve | 4.25 ± 0.06 against 4.75 | boards 3,469 against 3,149 (1.10 times) |

Iteration 1870 was trained with at most 30 decisions a turn and the school runs with 80, and `versus` refuses two networks under different move rules, so that test was run under each cap.

- **The gate is met on two of its three parts.** Run L2's network wins 2.0% of its fights against the human boards on turn 13 where run F's wins 1.6% on its curve, so the human win rate held. It beats iteration 1870 head to head by 0.40 to 0.44 places. It is on Tier 3.5 on turn 10, where the gate asked for 4.5.
- **It levels later than the curve and sooner than any network before the schools.** Head to head with run F it is on Tier 2.0 on turn 4, 2.9 on turn 7, 3.4 on turn 10, 4.2 on turn 13 and 5.5 on turn 16. Iteration 1870 is on 2.7, 3.0 and 3.4 on turns 7, 10 and 13, and run F's network with its curve taken away on 2.4, 3.0 and 3.9. It takes an upgrade on a third of its turns to turn 8, on one turn in eight from turn 9 to 11, and on up to half from turn 13.
- **For this network the curve is the worse play.** Put back on the curve, run L2's network loses 0.37 ± 0.04 places to itself. The review measured that cost at 0.51 to 0.57 for iteration 1870. It is smaller now and still there: a network that may choose still chooses to be a tier and a half below the curve on turn 10, and it is right to.
- **Its edge over run F on the curve is a larger board with more Health from turn 9.** Its median board holds 437, 712 and 2,055 stats on turns 9, 10 and 13 against 407, 644 and 1,830, with 23 Health against 21 on turn 10, and 1.6 minions of Tier 5 and higher on turn 13 against 2.6. Over iteration 1870 the board is 5% to 7% larger on turns 8 to 10 and the same from turn 12, with 24 Health against 21 on turn 10 and most of a tier more by turn 13. The stat count alone does not say where the rest of that lead comes from.
- **Half the seats on the curve already gives most of it.** Run L1's network is 0.20 ahead of run F on its curve and 0.04 ± 0.04 behind run L2. It keeps fewer first places than run F (11% against 14%) and far fewer eighths. Run L2 finishes first as often as run F (13% against 12%) and has the larger board on turn 13 (2,086 stats against L1's 1,944).
- **Both runs dipped and recovered, as every restart has.** Run L1 began as run F with no curve (place 1.74 at iteration 25, Tier 2.4 / 3.1 / 4.8) and was on its highest tiers at iteration 400 (3.0 / 3.9 / 5.6, place 1.82). Run L2 fell to 1.95 at iterations 300 and 400 and was back to 1.67 by iteration 900. Judge them by their last networks.
- **The late board did not shrink with the curve gone.** In school lobbies of turn 16 run L2's median board is 1.10 times run F's, on Tier 5.4, with 6.8% against the human boards where run F's wins 6.1%. It is the same family of boards: over 4,000 of them (1,000 school lobbies, seed 7700000, cloud) Charging Czarina, Hopebringer, Crimson Vindicator, Resourceful Robot and Utility Drone are each on 13% to 21%, and Brann, Drakkari and Titus on one board in a thousand.

**So Stage 6 leaves a network that needs no curve and is 0.44 places better than the one it started from.** Run F on its curve was 0.20 ahead of iteration 1870, and run L2 with no curve is 0.22 ahead of run F on its curve. The school and its removal each gave about half. The stage's own aim is not met: the late board is 1.1 times run F's, the gap to human boards is as it was, and nothing in step 6c changes the reading of runs H to K. The doc's note for a network that slides back and still wins (the balance of damage and tempo) half applies: this one slid half the way back, and put back on the curve it loses.

**Where the stage ends (2026-12-02).** James chose on 2026-12-01 to end the stage with the curve taken away, and on 2026-12-02 to carry the work on from run L2's network under a new plan drawn from a review of the Amber Eye article, in its own thread. This sprint's threads end here.

- **The network to carry forward** is run L2's last, `runs/school/l2/latest.pt` on the Mac mini. It plays with at most 80 decisions a turn, the positioning step, and no Reposition (`--no-reposition`), and it is rated with no curve: place 1.64 on the fast ladder.
- **Against the stage's gate** (with no forced leveling, the network levels and wins more against human winner boards) it meets the letter and not the aim. It is on Tier 2.9, 3.5 and 4.8 on turns 7, 10 and 13 where iteration 1870 is on 2.6, 2.9 and 4.0, and it wins 2.0% of its fights against the human boards on turn 13 where iteration 1870 wins 1.7% (24.4% against 21.7% at a tenth of their stats). A published winner's board holds 52,039 stats on about turn 13, and run L2's holds 2,055 head to head with run F.
- **By step:** 6a is built and every rating reports it. 6b's gate is not met: the schools grew the late board 1.5 to 2.4 times at a cost in places, on the one comp the network had. 6c is met on two of three parts. 6d's question is answered for the cap (80 decisions a turn do not bind, the network takes about 15) and for board order (ordering alone wins nothing in real lobbies).
- **What the stage leaves in the code:** the human yardstick and its two board sets, `versus` with school lobbies and seat counts, the type school and its buy limit, the board school, the late school, card exploration, the search's learned judge, exact projection, and the review scripts under `rl/scripts/review/`.

*What the tests say so far.*

- **The measurement is a sound judge of a piece.** With nothing learned and no card named it tells an engine from one-shot power, credits an enabler next to its engine, and as the judge of the network's own search it leaves the stronger board on the copies (1.29 times the network's, against 1.08 for the critic) and wins the real lobby by twice the critic's margin.
- **The horizon decides what the seat becomes.** Judged at the end of this turn, the search plays each turn better and builds nothing more. Judged two turns on, it wins as many places and its boards pull away from turn 10. A teacher for the late game has to be the one that looks ahead.
- **It does not judge a plan.** One-piece look-ahead adds to an engine that is on the board. It never starts one whose first piece pays only with a second: Titus, Brann and Drakkari are on none of the search's boards. That is James's early-game case, the stat pile with one engine card in the shop. The projection's stand-in does not go on to complete the engine, so the first piece is measured as a loss. Its worth has to be learned from boards that hold the second piece, or the look-ahead has to place two.
- **One pass is small against the gap.** It is 1.3 times on the copies and 1.16 times on turn 13 of a real lobby, and a human winner's board holds 30 times the network's (52,039 stats against 1,711 on the copies). A gain of that size matters only if it is trained in and repeated: the solver judges, the policy is trained toward its choices (the Stage 4 distillation path), and the next round's search then starts from a network that holds the engines the last round found, where the enablers start to measure positive. The first round of that loop did not train in.
- **One round does not train in from the search's picks.** Students of 480,000 searched decisions are worse than the network they started from when trained toward the search's policy, and level with it when trained toward a softer one. Two turns on, the search's pick repeats on two decisions in three, which is less often than it matches the network, so a single pick holds little for a policy to learn. The search's gain is a small edge on each of many decisions, and so far it shows only where the search itself plays. Stage 4's three distillations of the critic's search ended the same way.
- **The search's judge trains where the policy did not.** This is the shape of a chess engine with a learned evaluation: the search stays on when the seat plays, and what is trained is the number its lines are scored by. A judge trained on the look-ahead search's own lines is the average over the futures that each of those lines samples once. One search by it orders a decision's candidates as well as two look-ahead searches, its pick repeats nine times in ten, and in 400 lobbies its seats place 4.38 against 4.62 for the search by strength as the turn ends, with boards 12% larger on turn 13, at that search's cost. A larger weight for the search's scores builds the stronger board on the copies and places worse in the lobbies, for either judge.
- **What a seat should give up now for later depends on its Health, and the judge has to know it.** The four-turn judge predicts better and builds for a turn that most seats do not reach. The two-turn judge finishes first more often and eighth more often. The final places of ordinary games say what each board is worth: a healthy seat should play for the board ahead, and a seat under 20 Health mostly for the board it has. In 400 lobbies the judge with that table is level with the judge without (4.46 against 4.54 ± 0.09), with fewer eighth places and fewer firsts. With a four-turn judge mixed in by the same kind of table it is level again (4.46 against 4.54 ± 0.09): its board is a few percent smaller through turn 7 and a few percent larger on turns 9 to 12.
- **The lines hold the comps the network already plays, piece by piece and pair by pair.** Read card by card, the search's lines rank Hopebringer and the Mech pieces first, find the Dragons that go with Hopebringer and the Blood Gem pieces that go with each other, and show nothing for Titus, Drakkari, Brann or Kalecgos. No card was named, and the limit is the same as the judge's: the futures are the plain network's.
- **Then a second round needs a network that plays the first round's boards.** A judge is trained on lines that the plain network plays out, so it can only value what that network goes on to do with a board. The look-ahead search's picks did not train in, and they repeated on two decisions in three. The judge's picks repeat on nine in ten, so the same distillation is worth one more try with the judge's search as the teacher. One round moved the board by a tenth and the gap to human boards is twenty to thirty times, so the rounds have to add up. The first round's student is 0.04 ± 0.02 places better than its start when both take their most likely action, a twelfth of its teacher's lead, and level when both sample. Two more rounds did not add to it: the second is level with the start and the third 0.02 to 0.07 places behind it.
- **The search's edge is arithmetic on the board in front of it, and it has two parts.** Six of its ten changes to the network's choices are the place, the target or the order of a card both would play. They make the late board larger (three quarters of the gain on the copies of turn 10, 5% more board from turn 12 in the lobby) and are a third of its places. The rest are purchases, sales and refreshes. They make the board of turns 5 to 7 a tenth larger and are six tenths of its places. The plays differ from search to search, so a student sees noise there, and neither more data, more rounds, a deeper network nor one that reads the place it plays to learns more. The purchases train in a little. Either way the edge stays with the seat that searches, and most of it is tempo.
- **Exact projection does find the engines.** With every card on offer and a player that goes on to use what it buys, the solver picks Brann, Drakkari Enchanter, Young Murk-Eye, Utility Drone and Resourceful Robot with no card named, and builds twice the network's board. That was James's question, and the answer is yes. From real shops it is a different matter: the network handed the right piece every turn gains a fifth by turn 13, and under its own play Brann and Drakkari are still worth nothing.
- **So the late game is held back by what the lobby pays for.** An engine bought at Tier 5 pays from turn 12 or 13, and these lobbies are decided by then. The search's own places say the same: six tenths of them come from a larger board on turns 5 to 7. Every school so far changed what the network sees or may buy and left the reward on the board of turn 11. The board school changes the reward itself: the places of a school lobby go to the boards that win on turns 12 to 16.
- **Paid for it, the network scales: twice the board in one run.** Run H's network holds 5,786 stats on turn 16 where run F's holds 3,066, wins 12.3% against the human boards from 5.8%, and was still growing when the run ended. It is the Mech comp the network already had, on more boards and spent for harder, and no new engine. It cost the early board, in the game as well, where the network is 0.52 places behind run F's.
- **The late board is bought with the early one, and these lobbies do not pay it back.** Joined by turn, run H's first nine turns make most of its late board (1.58 of the 1.89 times) and lose nearly all of its places (0.47 of 0.52), on minions that pay later such as Patient Scout and the Volumizers. Its late turns on run F's board add a seventh and win nothing. A seat of run F's network among seven of run H's places 3.74, so the style does not hold even among its own kind, though it wins as many lobbies outright.
- **Under damage the late board does not come cheaper.** Run I trained on school lobbies with caps from 1 to the game's own damage, from the same start. Its network has half of run H's gain on the late board for three quarters of its cost in the game, made the same way in the first nine turns, and it is no better than run H's network at the caps it was trained on. The schools move a network along one trade between the early board and the late one. Run H2, run H's school for twice as long, went further along it: 2.4 times run F's late board for 0.67 places in the game, on the same comp.
- **Read against the comps people play, the school found one, and the rest wait on four cards.** A second set of human boards, one for each of the 27 published comps with its core cards, was saved the evening before the patch. Run H's network holds the core of Mech APM, a comp of the page's top tier, on 15% of its boards of turn 16 where run F's holds it on 3%, with no card named in training. No other comp is on more than one board in 250 in full. Fifteen of the 27 have Brann, Balinda Stonehearth, Drakkari Enchanter or Titus as a core card, and none of the networks plays any of the four.
- **The policy has stopped buying half the late pool, and bought one at a time none of the missing cards is a gain.** Run H's network gives 36 of the 87 minions of Tier 5 and higher a chance under one in 10,000 when they are on offer, three times as many as the network it was trained from, and a card at that chance is never sampled and never revised. Made to buy Drakkari Enchanter on 1,200 fresh lobbies, the same network places 4.56 against 4.44: a first reading of a gain was one seed's luck. Its boards that hold the card next to Utility Drone are a quarter larger on every seed, and they are one board in thirteen. Four more such cards are level when bought blind, and Brann is behind, on one seed each. Run H2, the same school for twice as long, ended with a larger board of the same comp for more of the game, and tries as few cards (37 of 85 under one in 10,000). Run J gave every such card a bonus that makes the policy try it, with no card named, and one learned weight that keeps what the purchases were worth. The network sold again half of what it was made to try, the trainer's credit for those purchases was level with passing them by, and keeping them on the board made it worse. The run ended between runs H and H2 on the same trade (2.1 times run F's late board, 0.62 places behind in the game), with three minor cards taken up at one or two purchases in a hundred offers and none of the six.
- **From turn 10 the late board comes free, and it is a seventh.** Run K's learner plays and learns only from turn 10, on run F's early board. It holds 1.14 times run F's late board and is level with it in the game (4.52 against 4.48), where the schools' own late turns gave the same board for 0.08 to 0.10 places. The rest of the schools' late board is made in the first nine turns, and that is where their places go. Raising the cap of 80 decisions a turn to 240 leaves run H2's late board where it is.
- **With the curve taken away the network is stronger, and it levels its own way.** Run L2 trained on with no seat on the curve. Its network is 0.22 ± 0.04 places ahead of run F's on its curve (0.23 on a fresh seed), 0.44 ahead of iteration 1870, and wins 2.0% against the human boards on turn 13 from 1.6%. It is on Tier 3.5 on turn 10, between iteration 1870's 3.0 and the curve's 5.0, and put back on the curve it loses 0.37 places to itself. Its late board is 1.10 times run F's, so this is the stronger network for places and no step toward the human boards.

Results are in [`docs/results/stage6/`](results/stage6/). The baselines were written on the code of commit `ab5b139` with only documentation uncommitted, which the files record as a dirty tree. The projection, solver, repeat and target tables (`project_*.txt`, `solver_*.txt`, `repeats_*.txt`, `targets_*.txt`) are the scripts' printed summaries: their raw files are large, and the same command on the same seeds writes them again. The two partial-step students were trained and rated in the cloud with `--target-step` not yet committed, which their files record as a dirty tree.

### Not in This Sprint

- Duos.
- Keeping a trained network useful across patches.
- Play-time speed.
- Grading human replays.

Difficulty levels and play-style variety are not planned at all.

## 3. Why This Order: the Critique

The direction of the repo is right and the order of work was wrong. It is building toward an AlphaZero-style learner, which suits a game with an exact combat simulator. It added search and hand-written evaluators before it could measure strength or train at scale.

### What Kind of Game This Is

Six properties decide what a training method has to be good at.

- **It is mostly eight solo games that meet in combat.** A player's shop, Gold and board are their own. Opponents matter through pairings, a shared card pool and a few Hero Powers. What self-play mainly supplies is the field: how strong boards are on each turn.
- **The signal per game is weak.** A seat makes about 100 decisions and gets one place out of 8. Shop rolls, Discover offers, pairings and combat rolls all add luck. Training needs many games, and so does telling two agents apart.
- **The key trade-off pays off late.** Levelling the Tavern or buying a scaling engine costs strength now and returns it 3 to 6 turns later, if the player survives. Buying the most stats each turn is a strong local optimum, and it is where RL gets stuck.
- **The content is large and changes every few weeks.** The engine has 252 minions, 110 heroes, 236 trinkets and 47 Dark Gifts. Anything written per card expires with the patch.
- **State and actions are sets of cards.** The board, hand and shop are variable-size sets, and most actions point at a card. That fits an attention encoder with per-card action scoring better than a flat vector with 330 fixed logits.
- **The simulator is exact where search needs it.** Inside a turn, buying, playing, selling and positioning are deterministic. Combat against a known board runs at about 40,000 fights per second. The cross-turn question of tempo against greed needs a learned value.

### What the Repo Does Today

There is no earlier roadmap document, so this is read off the code and its history.

| Layer | What it is | Where |
| :--- | :--- | :--- |
| RL pipeline | Behaviour cloning of a simple rule bot, then PPO in full lobbies against its own snapshots and that bot. A flat MLP by default, an entity transformer as an option. | `rl/seaglass_rl`, about 4,600 lines |
| Search bots | Beam search over the bot's own turn in a fair copy of its Tavern, scored by a hand-written evaluator, combat rollouts and a small value network. Three generations: Beam, Apex, Sovereign. | `bots/seaglass_bots`, about 18,000 lines |
| Architect experiments | 14 bot variants and 11 training scripts: composition planners, cloning the search bots into the transformer, PPO against Sovereign seats, an 8-way placement critic, Gumbel search with self-play. | `bots/seaglass_bots/architect`, about 22,000 lines |

Three facts about the current state shape the rest.

- **The strongest bots are not neural.** SovereignBot averaged place 1.40 against the rule bots. It scores states with a hand-tuned evaluator that names specific cards, and its value network is a small correction weighted 0.2.
- **No trained policy ships with the repo.** Checkpoints are git-ignored, and the only committed weights are five small value networks.
- **The experiments' own notes report the failures.** Docstrings record that search "Goodharts" the value network and that self-play PPO settles into low-tier tempo play. They also record held-out placement cross-entropy of 1.6 to 1.98, against 2.08 for a uniform guess.

### What It Gets Right

- **The engine.** It is deterministic, exact and fast, with a scenario file per card and tools that replay real game logs beside the engine's version. A whole 8-player game costs about 15 ms of engine time.
- **The boundary between rules and ML.** Python never reimplements a rule. Bots see only what a player sees, through `context` and `belief_tavern`.
- **The entity transformer.** It has one token per card and scores each action from the cards it involves.
- **Static card features.** Engine tags plus a rules-text embedding let rare and new cards borrow from similar ones. This is the main defence against patch churn.
- **Careful MDP choices.** These include per-turn discounting, the prior over action kinds, a separate positioning step and a zero-sum placement reward.
- **The right ingredients, already prototyped.** The Architect experiments contain a placement critic, auxiliary targets, turn-level GAE, positioning by simulation and on-policy search targets.

### Where It Goes Wrong

Six problems, ranked by cost. The first two cause most of the others.

**1. Results are judged on too few games, against too weak a baseline.**

- One seat's place has a standard deviation near 2.3, so a 96-game average is good to about ±0.45 places.
- HeuristicBot is the weak rule bot. It averaged place 4.29 in mixed lobbies against 3.13 for 9kgamerbot.
- The arena script defaults to 6 games. Commit claims such as "beating all existing bots" have no script, seeds or intervals behind them. The ladder here bears that claim out, but nothing in the repo could have shown it.
- Hard-coded priors rest on tiny samples. `architect/hybrid.py` scores trinkets from records like "41.7% 1st across n=12".

**2. Training runs are 100 to 10,000 times too small.**

- Value networks train on 64 to 320 games by default. The Architect PPO and Gumbel trainers play 1,000 to 19,000 games in all.
- A game gives each seat one outcome. 320 games are 2,560 outcomes, spread over 110 heroes, 236 trinkets and 252 possible tribe sets.
- The reported failures follow from this: search exploits value errors, and held-out cross-entropy barely beats a uniform guess.
- The runs were small because the teachers are slow. The search bots are over 1,000 times slower than the rule bots.

**3. The Python wrapper wastes the engine, and a GPU alone does not fix that.**

- Python feature encoding takes 59% of rollout time with the MLP and 43% with the transformer. The engine takes 3%.
- That gives 3.6 games per second per core with the MLP. The engine could supply about 20 times more.
- The "GPU-vectorised" Architect trainer reports 1,500 to 3,000 games an hour. That is slower than one CPU core of the plain pipeline, because one Python process encodes every observation.

**4. The RL setup leans toward the tempo trap.**

- Credit assignment is short, because λ decays per action.
- Shaping pays for raw stats.
- The warm start clones a bot that buys the biggest stats and plays everything.
- The opponent pool is the last 10 snapshots plus 30% HeuristicBots. If the learner drifts to tempo, so does its whole field, and greed never pays.
- Fixes exist in `architect/` but never came back to the `rl/` trainer.
- Positioning is learned from the final place through 42 Reposition logits, although the simulator can score an ordering directly.

**5. `bots/` has become hard to build on.**

- It is about 40,000 lines in three copy-forward generations, and 22,000 of them landed in one commit.
- Hand-written knowledge sits at its core: a composition registry, hero and trinket tier lists, and card names inside evaluators.
- None of it can produce data at the scale a network needs.

It is worth keeping for two jobs: a strong reference opponent, and a slow but strong teacher.

**6. The objective was unsettled.**

`rl/` rewards place linearly. The search bots use first-place-heavy tables, for example 2.20 for 1st, 0.55 for 2nd and -1.00 for 8th. Section 1 now settles this for the neural opponent: linear.

## 4. Measurements

The ± figures are one standard error.

### Where Rollout Time Goes

Share of single-core rollout time, by policy network.

| Share of rollout time | MLP | Transformer |
| :--- | :--- | :--- |
| Building the observation in Python | 59% | 43% |
| Network forward pass | 17% | 40% |
| Packing the trajectory | 8% | 5% |
| Engine calls | 3.5% | 2.8% |

| Workload on one core | Games per second |
| :--- | :--- |
| 8 HeuristicBots, nothing recorded | 41 |
| 8 HeuristicBots, observations recorded | 4.8 |
| 8 seats of the MLP policy | 3.6 |
| 8 seats of the transformer policy | 2.5 |

A PPO iteration of 48 games on four cores spent 4.9 seconds playing and 12.8 seconds on the update. The update was about 72% of an iteration on CPU.

### How the Rule Bots Rank

400 mixed lobbies with two seats per bot, shuffled every game.

| Bot | Average place | Top 4 | First |
| :--- | :--- | :--- | :--- |
| 9kgamerbot | 3.13 ± 0.06 | 73% | 25% |
| 9kgamerbot-tempo | 3.13 ± 0.06 | 76% | 21% |
| HeuristicBot | 4.29 ± 0.05 | 50% | 4% |
| Random | 7.46 ± 0.02 | 0% | 0% |

### How the Search Bots Rank

48 lobbies with one SovereignBot, one ApexBot and two each of the three rule bots.

| Bot | Average place | Top 4 | First |
| :--- | :--- | :--- | :--- |
| SovereignBot | 1.40 ± 0.08 | 100% | 62% |
| ApexBot | 1.98 ± 0.16 | 98% | 35% |
| 9kgamerbot-tempo | 5.14 ± 0.18 | 44% | 1% |
| 9kgamerbot | 5.43 ± 0.20 | 33% | 0% |
| HeuristicBot | 5.75 ± 0.17 | 24% | 0% |

The two search bots together used about 75 seconds of CPU per game. A rule bot uses well under a second.

### What the Documented Pipeline Produces

Average place over 400 games, with the agent in one seat.

| Agent | Against 7 HeuristicBots | Against 7 9kgamerbots |
| :--- | :--- | :--- |
| HeuristicBot itself | 4.50 by symmetry | 5.48 ± 0.09 |
| Clone of HeuristicBot (120 games) | 5.51 ± 0.12 | 6.14 ± 0.08 |
| PPO from the clone, iteration 20 | 5.29 ± 0.11 | 5.81 ± 0.09 |

- The clone matches its teacher on 91.4% of held-out decisions and still finishes last in 118 of 400 games. Small errors compound over about 100 decisions per game.
- Twenty PPO iterations, about 960 games, recovered a quarter of a place. The policy still sat on Tavern tier 2 through turn 5 and left 3.5 Gold unspent per turn.
- The trainer's own 96-game check scored that snapshot at 4.98 ± 0.23. The 400-game run put it at 5.29, so the built-in check was off by more than the whole gain.

### How These Were Taken

The scripts were throwaway and are not checked in. Stage 1 replaces them, and its first job is to reproduce these tables.

- **Speeds.** One process with `torch.set_num_threads(1)`, `play.play_games` on a default `LobbyConfig()`, eight seats of one controller. Shares come from `cProfile`.
- **Ladders.** `play.Player.play` with `GameSpec(seed=base + g, controllers=shuffled)` and `record=()`. The rule-bot ladder used base seed 5,000,000 and the search-bot ladder 6,000,000. Seats were shuffled with `random.Random(base)`.
- **Agent results.** `evaluate.evaluate(agent, [opponent], LobbyConfig(), games=400, agent_units=1, seed=2_000_000)`.
- **Clone.** `python -m seaglass_rl.pretrain --out runs/bc-solo.pt --games 120 --workers 4 --threads 4`.
- **PPO.** `python -m seaglass_rl.train_lobby --run-dir runs/solo --init runs/bc-solo.pt --lr 1e-4 --workers 4 --threads 4 --games 48 --eval-every 20`, stopped after iteration 20.

## 5. Caveats

- Every timing comes from a four-core cloud container. The ratios should carry over to other machines, and the absolute numbers will not.
- The search bots were rated on 48 games. The four-place gap is safe at that sample size, and the exact figures are not.
- The clone used 120 games because the documented 400 ran out of memory. The PPO run stopped at iteration 20. Both show where the pipeline starts, not its ceiling.
- The checkpoints that the `architect/` scripts refer to are not in the repo, so the neural policies they describe could not be rated.
- `bots/` was read through its entry points, trainers and docstrings, not every line.
- The sprint is a recommendation from measurements and code reading. None of its stages has been implemented or tested yet.
