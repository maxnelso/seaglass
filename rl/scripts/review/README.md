# Review Scripts (2026-11-27)

These are the scripts behind [`docs/review-2026-11-27.md`](../../../docs/review-2026-11-27.md), kept as they were run. They are analysis tools, not part of the trainer.

Two of them became features and are better used there:

- The fights against human winner boards (`metaprobe.py`) are now part of every ladder rating: [`seaglass_rl/yardstick.py`](../../seaglass_rl/yardstick.py).
- The forced leveling curve (`curve_exp.py`) is now an environment option with tests: [`seaglass_rl/curriculum.py`](../../seaglass_rl/curriculum.py), `train_lobby --force-curve`, `ladder rate --force-curve`.

## Running Them

Run from `rl/` with the package on the path. `REVIEW_DIR` is the folder the logs go to and are read from (default `review`), and `NET` is the checkpoint that plays (default `runs/capacity/small/latest.pt`).

```bash
cd rl
export PYTHONPATH=. REVIEW_DIR=review NET=runs/capacity/small/latest.pt
python scripts/review/watch.py allsearch 9200000 10 $REVIEW_DIR/games    # ten lobbies, every seat searching
python scripts/review/watch.py selfplain 9300000 200 $REVIEW_DIR/games   # 200 lobbies without search
python scripts/review/analyze.py selfplain                               # leveling, rolls, final boards
python scripts/review/show.py $REVIEW_DIR/games/allsearch_9200000.json winner
python scripts/review/metaprobe.py selfplain --scale 0.1
python scripts/review/curve_exp.py standard 9400000 200 $REVIEW_DIR/games
python scripts/review/shoptake.py 9500000 120 $REVIEW_DIR/shoptake.json --curve standard --cap 80
python scripts/review/whatwins.py 9700000 400 $REVIEW_DIR/whatwins.json --curve standard --cap 80 --turn 11
python scripts/review/bytype.py 9800000 400 $REVIEW_DIR/bytype.json --tribes 1 --curve standard --cap 80
python scripts/review/boardtypes.py 9850000 400 $REVIEW_DIR/boardtypes.json --tribes 2 --curve standard --cap 80
python scripts/review/freeseats.py 9870000 400 $REVIEW_DIR/freeseats.json --tribes 1 --curve standard --cap 80
python scripts/review/committed.py quilboar 9900000 160 $REVIEW_DIR/committed.json --from 8 --limit both --curve standard --cap 80
python scripts/review/freeseats.py 9870000 200 $REVIEW_DIR/freeseats_cap5.json --tribes 5 --curve standard --cap 80 --damage-cap 5 --turn 13,16,20,25
python scripts/review/project.py 9950000 12 $REVIEW_DIR/project.json --turn 10 --ahead 3 --samples 2
python scripts/review/project.py 9960000 6 $REVIEW_DIR/project_mech.json --tribes 1 --type mech --with "Utility Drone"
python scripts/review/solver.py 9970000 12 $REVIEW_DIR/solver.json --arms plain,net,critic,now,strength
python scripts/review/repeats.py 9990000 16 $REVIEW_DIR/repeats.json --turn 10 --ahead 2
python scripts/review/targets.py DATA $NET STUDENT.pt
python scripts/review/engines.py LINES_A,LINES_B --pairs 800                    # the output folders of `judge lines`
python scripts/review/target_noise.py 9810000 30 $REVIEW_DIR/noise_t10.json --turn 10 --reps 4
python scripts/review/student_fit.py --data DATA --init $NET --frac 0.25 --epochs 12
python scripts/review/search_changes.py DATA $NET
python scripts/review/openshop.py 9910000 6 $REVIEW_DIR/open_0.json --arms net,real,endturn,offered,open,solver,netoffered
python scripts/review/openshop.py --summary $REVIEW_DIR/open_*.json
python scripts/review/lateboards.py A.pt B.pt 7800000 400 $REVIEW_DIR/lateboards.json --turn 16   # what two nets' late boards are made of
python scripts/review/lateboards.py A.pt B.pt 7800000 400 $REVIEW_DIR/boards_t7.json --turn 7     # the same for an early board
python scripts/review/lateboards.py A.pt B.pt 7800000 400 $REVIEW_DIR/comps.json --comps hspulse-2026-11-30   # and which published comps the boards hold
python scripts/review/triples.py A.pt B.pt 7800000 400 $REVIEW_DIR/triples.json --turn 16        # when two nets cash in their triples
python scripts/review/buyprobs.py NET.pt 7800000 32 $REVIEW_DIR/buyprobs.json                      # the net's chance of buying each high-Tier minion on offer
python scripts/review/forcebuy.py NET.pt 7900000 400 $REVIEW_DIR/force.json --cards "Drakkari Enchanter" --partners "Utility Drone"   # what the net builds when made to buy a card
python scripts/review/tryvalue.py SNAPSHOT.pt 7960000 1000 $REVIEW_DIR/try.json                  # what the trainer's advantages say of the cards an --explore-cards run tries
python scripts/review/tryvalue.py --report $REVIEW_DIR/try.json --cards "Drakkari Enchanter"      # its tables again; --pairs FILE "Card" reads a card's purchases by what was on the board
```

`watch.py` writes one `MODE_SEED.json` (the per-turn log of all eight seats) and one `MODE_SEED.replay.pb` (the engine replay) per lobby. It runs one lobby at a time in one process, so start several with different seed ranges to use more cores.

| Script | What it does |
| :--- | :--- |
| `watch.py` | Plays lobbies (all-search, mixed, slow ladder, plain self-play, rule bots) and writes the per-turn log and the replay. |
| `analyze.py` | Tavern Tier, Gold, rolls, buys and board stats by turn; the first turn on each Tier; the most common cards on final boards. |
| `show.py` | Prints one seat's game turn by turn, or a lobby summary. |
| `origins.py` | Where the Tier 5 and 6 minions on a board came from; what a seat buys on each Tavern Tier; how often the engine cards appear. |
| `metaprobe.py` | Fights end-of-turn boards, read back from the replays, against the 13 human winner boards, with a `--scale` for the human stats and the win rate by comp. |
| `curve_exp.py` | The forced-leveling what-if: four seats forced onto a curve against four plain seats. |
| `temp_exp.py` | The greedy-play what-if: four seats at a given temperature against four sampling seats. |
| `shoptake.py` | What a net buys from the shops it is shown: minions offered and bought, by the seat's Tavern Tier and the minion's Tier, and by card. `--curve standard` plays it as endgame school does, and `--tribes 1` in lobbies of one minion type, with the offers split by the lobby's type. `--buys own` plays under type school's buy limit. |
| `whatwins.py` | What wins a place among the net's own seats: the average final place by the Tier 5 and 6 minions, the total stats and the minion type of a seat's board on one turn. |
| `bytype.py` | What the net builds in lobbies of one minion type (`--tribes 1`), type by type: board stats on turns 11 and 13, Tier 5 and 6 minions, the win rate against human boards, and how many boards are of the lobby's type. `--buys own` plays under type school's buy limit (only minions of the lobby's types can be bought). |
| `boardtypes.py` | Which minion type a seat plays when the lobby offers it: boards of each type among the seats alive on turn 13 in lobbies of `--tribes` types that have the type, with no buy limit. |
| `freeseats.py` | Four seats under type school's buy limit against four free seats of the same net in one lobby: both sides' average place and boards on turn 13 (`--turn`, which takes several turns), by the lobby's type. `--damage-cap N` plays the lobbies with a flat damage cap, so they last longer. |
| `committed.py` | What it costs a seat to commit to one minion type in a five-type lobby: two seats that from turn `--from` buy only that type's minions, no Tavern spells, or both (`--limit`), against six free seats of the same net. |
| `project.py` | What a Tier 5 or 6 card is worth to a board, by exact projection: the net's Taverns at the start of a turn are copied, the card is put in the shop, bought and played, and a greedy stand-in player plays three more turns with a sparring combat after each. It prints how much stronger the board is than without the card as each turn ends. Nothing in the projection is learned. `--tribes 1 --type TYPE` takes the boards of one-type lobbies, and `--with CARD` gives every board CARD first (pairs). |
| `solver.py` | How much stronger a board gets when projection picks the moves: the same Tavern copies are played three turns on by the stand-in, by the stand-in with every move chosen by projection, by the net, and by the net with the search of `search.py` scored by the critic, by the measured strength of the board now or some turns on, or by the checkpoint's judge (`--arms judge`), and by the best of N whole-turn plans as the judge scores them (`--arms plan8,plan32`, and `seen32` with the turn's own luck as an upper bound). The net's own boards in the game are measured next to them. |
| `repeats.py` | Whether the search's pick repeats: the same decisions of the net's Tavern copies are searched twice on different seeds, judged by measured strength as the turn ends (`--ahead 0`) or some turns on. It prints how often the two searches pick the same action, how often a search picks the net's first choice, the noise in a candidate's score, and what one search's pick is worth when the other is the judge. |
| `targets.py` | What a `distill generate` data set's targets look like on its held-out games, next to the net the search started from and the students trained on it: how sharp each distribution is, how often its first choice is the search's, and which kinds of action the search prefers where it differs. |
| `engines.py` | What each card on the board as the turn ends adds to the board's strength now and some turns on, read from the look-ahead search's traced lines (`judge lines`). The lines of one decision start from the same Tavern, so both strengths are regressed on the count of each card inside each decision, with errors clustered by lobby. `--turns LO-HI` reads a part of the game, `--cards NAME,...` prints the cards asked for, `--with NAME` reads each card with and without NAME beside it, and `--pairs N` adds a term for every pair that is together in some lines and not in others of N decisions or more. The futures are played by the network the lines were traced with, so a card it cannot use shows nothing. |
| `target_noise.py` | How much of the judge's search's policy is noise: the same decisions of the net's Tavern copies are searched four times as `distill generate` searches them, and the KL from one search's policy to the net's is split into the part that differs between searches and the part a student could learn. |
| `student_fit.py` | Learning curves of a student of a `distill generate` data set: the KL from the search's policy to the student on the held-out games and on its own, by passes, for a share of the games (`--frac`), a student of another size (`--student`), one that reads the board at a Play's position (`--play-target`) or a deeper one (`--deeper N`). Each report splits the held-out KL by whether the search's pick plays a card. |
| `search_changes.py` | What the search's policy changes in the net's, on the held-out games of a `distill generate` data set: how often the search's pick is not the net's first choice by kind of action, the share of the KL those decisions hold, and for plays whether it is another card or the same card to another place. |
| `openshop.py` | What a solver builds when the shop holds every card: Tavern copies from turn 8 played to turn 13 by the net, by the stat-greedy stand-in from real shops, with an open shop of every minion of the lobby's types, and with one piece a turn chosen by projecting two turns on (bought from the open shop for the stand-in or for the net). Nothing but the net is learned and no card is named. |
| `lateboards.py` | What two nets' late boards are made of, head to head in board school lobbies (`GameSpec.final_turn`): the boards of the last turn are read back from the replays, and for each side it prints the median board, the largest minion's share of it, and the minions most often on the boards with the stats of the boards that hold them. `--comps hspulse-2026-11-30` adds, for each published comp of that human board set, the share of each side's boards that hold all of the comp's core cards. |
| `triples.py` | When two nets cash in their triples, head to head in board school lobbies or the game (`--turn 0`): the Triple Rewards each side plays a seat, the Tavern Tier it plays them at (the reward Discovers from the Tier above), and the golden minions and rewards a seat holds in its hand over a combat, turn by turn. |
| `buyprobs.py` | How likely a net is to buy each minion of Tier 5 and higher when it is on offer and affordable, in board school lobbies of its own eight seats: the decisions with the card on offer, the mean and median chance of buying it, and how often it was bought. The chances are worked out from the inputs the lobby recorded at each decision, and a check line compares the purchases they add up to with the purchases made. A card at one in a million is never sampled in training (`explore.py`). |
| `forcebuy.py` | What a net builds when it is made to buy cards it never buys: four seats play with a bonus on buying and playing the named cards, four without, in board school lobbies. It prints each side's places and boards, the actions on the named cards, and the boards that hold each `--partners` card with and without a named card. A measurement only: the cards are named for the test, never in training. One seed of 400 lobbies is not enough to read a card by: a gain of 0.2 places for Drakkari Enchanter on the first seed was 0.06 the other way on three more. |
| `tryvalue.py` | What the trainer's own credit says of the cards an `--explore-cards` run is trying. Every seat of N lobbies, drawn as the run draws them from the snapshot's saved arguments, plays the snapshot with its bonus on. For each minion of `--tier` and higher it compares the advantages of the purchases, in units of their standard deviation, with the advantages of the other decisions at which the card was on offer and affordable, by lobby kind, turn and turns left, and it follows each purchase to the turn the card is sold. `--report` prints the tables again from the saved file, and `--pairs FILE "Card"` splits one card's purchases by each other card on the board. |
| `export.py` | Collects the numbers behind the review's two charts into `chartdata.json`. |
| `cardtext.py` | Pulls each card's rules text from the engine's doc comments. |

## Caveats

- A replay re-simulates only on the engine commit that recorded it. The review's replays were recorded at `63a22e1`.
- `watch.py` patches `play._apply` to log every action by name, so it follows `play.py`'s internals and may need care after changes there.
