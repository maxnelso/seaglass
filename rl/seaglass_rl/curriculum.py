"""Training scaffolds: the forced leveling curve ("endgame school"), lobbies of fewer minion
types ("type school") and lobbies placed by their boards on a late turn ("board school").

Self-play alone settled on Tavern Tiers 2 and 3 (`docs/review-2026-11-27.md`): leveling costs tempo
now, its payoff is several turns and several specific cards away, and nobody in the pool shows the
learner a board that scales. So the learner never visits the late game and never learns to play it.

The forced curve puts it there. A curve is a list of `(turn, Tavern Tier)` steps. On a forced seat,
whenever the seat is below the curve's Tier for the turn and the Tavern upgrade is legal, the
environment takes the upgrade (`play.PlayOptions.forced_curve`). It is an environment event: it is
not one of the policy's decisions and is not recorded in the trajectory, so PPO never trains on it.
With every model seat forced, the cost is the same for all of them and nobody is punished for it.

This is a human-written play rule, so it is scaffolding in the same sense as the rule-bot warm
start: `train_lobby --pure` refuses it, and the stage that uses it ends by removing it
(`--force-share` below 1, then no curve). A network counts as leveling only when it does so with no
curve.

The type school is the second scaffold. On the curve the learner reached Tier 6 and went on buying
the ten high-tier cards it knew, in three of the ten minion types (`docs/neural-opponents-sprint.md`,
Stage 6 Progress). A lobby of five types always offers it those. A lobby of one type does not: its
shop holds that type's minions and the typeless ones, so every seat has to make that type work, and
the seat that does wins the lobby. A mix is a list of `(minion types, share)`: that share of the
training lobbies is played with that many types (`GameSpec.tribes`), the rest as the lobby config
says. It changes which lobbies are played and no decision inside them, and the evaluation is not
changed by it.

A one-type shop alone did not do it: the network rolled past the lobby's minions and bought Tavern
spells and typeless minions for the board it already had. The buy limit (`PlayOptions.school_buys`,
`train_lobby --school-buys own`) closes that way out: a model seat of a school lobby can buy only
minions of the lobby's types, so no Tavern spell and no typeless minion. Every seat of the lobby is
limited alike, and the seat that makes the type's cards work wins it. The limit masks Buy actions,
so the policy still decides everything it does and PPO trains on those decisions as usual. It is a
hand-written rule on what a seat buys, so `train_lobby --pure` refuses it, and no evaluation has it.

Under the full limit the learner made two more types work and did not play them once it could buy
freely: the masked buys were never trained against the type's minions. `--school-buys-share` below 1
leaves each unit of a school lobby off the limit with that chance (`GameSpec.free_units`), next to
limited seats that play the type. That is how the limit is taken away again.

The board school is the third scaffold. Every school so far left the reward where it was, and in
these lobbies the reward goes to the board of turn 8 to 11: a lobby ends about five turns after Tier
6, so a board that would be twice the size on turn 14 never pays (`docs/neural-opponents-sprint.md`,
Stage 6 Progress). The solver tests measured what is missing as the board's strength some turns on.
A board school lobby pays for exactly that. It ends with one late turn's combats
(`GameSpec.final_turn`), under a flat damage cap of 1 so that nobody is knocked out on the way
(`GameSpec.damage_cap`), and the seats are placed by their boards as that turn's shopping ended: a
round robin of fights between them in the combat simulator (`strength.round_robin`). The reward is
the place, as in any lobby, so the critic and the trainer are unchanged, no stats are counted and
no card is named: the seat that builds the board that beats the other seats' boards wins. The
network sees the lobby's damage cap among its features, so it can tell a school lobby from the
game. Raising the cap brings the game's own pressure back, and that is how this scaffold is taken
away again: a seat knocked out before the last turn keeps the place the game gave it, behind every
seat still in, so a seat has to live to the turn its board is judged on. Under a cap of 1 the first
ten turns are free, and the first run gave them up in the game as well (run H), so a run may draw
each school lobby's cap from several, up to the game's own damage
(`train_lobby --school-boards-cap 1,5,8,game`). It changes what a lobby is won by, so `train_lobby --pure` refuses
it, and the trainer's checks are the game as it is. `ladder versus --final-turn` plays two
networks head to head in school lobbies: which one builds the stronger board by that turn.
"""

from __future__ import annotations

Curve = tuple[tuple[int, int], ...]

# name -> ((turn, Tavern Tier), ...): from that turn on, the seat should be on that Tier or higher.
CURVES: dict[str, Curve] = {
    # The standard curve of the leveling guides to Tier 4; Tiers 5 and 6 two turns apart after it.
    "standard": ((2, 2), (5, 3), (7, 4), (9, 5), (11, 6)),
    "fast": ((2, 2), (4, 3), (6, 4), (8, 5), (10, 6)),
    "slow": ((2, 2), (5, 3), (8, 4), (10, 5), (12, 6)),
    # The standard curve, stopping at Tier 4 or Tier 5.
    "to4": ((2, 2), (5, 3), (7, 4)),
    "to5": ((2, 2), (5, 3), (7, 4), (9, 5)),
    # The seat's own early game, then late levels only.
    "late": ((9, 4), (11, 5), (13, 6)),
}


def parse_curve(text: str | None) -> Curve | None:
    """A curve from its name in `CURVES`, or from `"turn:tier,turn:tier,..."`. None, "" and "off"
    are no curve."""
    if text is None or text in ("", "off", "none"):
        return None
    if text in CURVES:
        return CURVES[text]
    try:
        steps = tuple(sorted((int(a), int(b)) for a, b in (part.split(":") for part in text.split(","))))
    except ValueError:
        raise ValueError(f"not a curve: {text!r} (a name from {', '.join(CURVES)}, or turn:tier,turn:tier,...)")
    if not steps or any(turn < 1 or not 2 <= tier <= 6 for turn, tier in steps):
        raise ValueError(f"not a curve: {text!r} (turns start at 1, Tavern Tiers are 2..6)")
    return steps


TypeMix = tuple[tuple[int, float], ...]


def parse_type_mix(text: str | None) -> TypeMix:
    """A type school mix from `"types:share,types:share,..."`, for example `"1:0.5"` (half the
    lobbies have one minion type) or `"1:0.4,2:0.2"`. None, "" and "off" are no mix."""
    if text is None or text in ("", "off", "none"):
        return ()
    try:
        mix = tuple((int(a), float(b)) for a, b in (part.split(":") for part in text.split(",")))
    except ValueError:
        raise ValueError(f"not a type mix: {text!r} (types:share,types:share,..., for example 1:0.5)")
    if any(not 1 <= n <= 10 or not 0.0 < share <= 1.0 for n, share in mix) or sum(share for _, share in mix) > 1.0 + 1e-9:
        raise ValueError(f"not a type mix: {text!r} (1 to 10 minion types, and shares above 0 that add up to 1 at most)")
    if len({n for n, _ in mix}) != len(mix):
        raise ValueError(f"not a type mix: {text!r} (a number of minion types is listed twice)")
    return mix


def draw_types(mix: TypeMix, x: float) -> int | None:
    """The minion types of a lobby whose draw is `x` (uniform in 0..1): the mix's entry whose share
    `x` falls in, or None (the lobby config's own) past the last one."""
    for n, share in mix:
        if x < share:
            return n
        x -= share
    return None


def target_tier(curve: Curve, turn: int) -> int:
    """The Tavern Tier the curve asks for on `turn` (1 before its first step)."""
    target = 1
    for at, tier in curve:
        if turn >= at:
            target = max(target, tier)
    return target


def label(curve: Curve | None) -> str:
    """The curve's name in `CURVES`, or its steps."""
    if curve is None:
        return "off"
    for name, steps in CURVES.items():
        if steps == tuple(curve):
            return name
    return ",".join(f"{turn}:{tier}" for turn, tier in curve)
