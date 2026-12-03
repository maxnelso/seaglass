"""A board's strength, measured with the combat simulator.

The strength of a Tavern's board is the total stats of the sparring board it beats half the time. A
sparring board is seven minions of equal Attack and Health with no text. A board of plain minions is
about as strong as its stats; Divine Shields, Deathrattles, Start of Combat effects and the like make
a board stronger than its stats. Nothing here is learned, and no card is named.

It is the measure of the projection tools (`scripts/review/project.py`, `solver.py`) and of the
search when it is scored by strength (`search.SearchSpec.value`).
"""

from __future__ import annotations

import math
from typing import Any

import seaglass

FIGHTS = 12  # per comparison with one sparring board
SPAR = 0.8  # the sparring board of a projected turn's combat, as a share of the board's strength


def stats(board) -> int:
    """The total Attack and Health of `board`."""
    return sum(u.attack + u.health for u in board)


def sparring(x: int) -> list:
    """A sparring board: seven minions of `x` Attack and `x` Health."""
    return [seaglass.Unit("Sparring", x, x) for _ in range(7)]


def strength(t: Any, tier: int, seed: int, fights: int = FIGHTS) -> int:
    """The Attack (and Health) of each minion of the sparring board that the board of the Tavern `t`
    beats half the time (a draw counts as half a win), found by bisection on a log scale. Times 14 it
    is that board's total stats. 0 for an empty board, or one that loses to seven 1/1 minions."""

    def beats(x: int) -> bool:
        d = t.equity_against(sparring(x), tier, n=fights, base_seed=seed)
        return d.a_win_rate + 0.5 * d.draw_rate >= 0.5

    board = t.observe().board
    if not board:
        return 0
    lo = 1
    if not beats(lo):
        return 0
    hi = max(2, stats(board) // 14)
    while beats(hi) and hi < 1 << 24:
        lo, hi = hi, hi * 2
    for _ in range(7):
        mid = int(round(math.sqrt(lo * hi)))
        if mid in (lo, hi):
            break
        lo, hi = (mid, hi) if beats(mid) else (lo, mid)
    return lo


def fight_sparring(t: Any, x: int, tier: int, seed: int) -> bool:
    """`t`'s board fights the sparring board of a projected turn (`SPAR` of its strength `x`), with
    everything a combat leaves behind. False if the fight knocks the player out."""
    t.resolve_combat_against(sparring(max(1, round(SPAR * x))), tier, seed=seed)
    obs = t.observe()
    return obs.health + obs.armor > 0


def round_robin(taverns: list, boards: list, tiers: list[int], seed: int, fights: int = 16) -> list[float]:
    """Each board's mean result against every other board of the set, 0..1 (a draw counts as half a
    win): the boards of one lobby, ranked by fighting each other. `taverns[i]` is the Tavern whose
    board is `boards[i]`, on Tavern Tier `tiers[i]`. Every pair fights `fights` times from each side:
    a Tavern fights with everything it holds, and its opponent is a bare board
    (`TavernGame.equity_against`), so each board is the Tavern once and the bare board once. An empty
    board loses to any other and draws with another empty one. A pair whose fights the engine
    cannot finish (a panic) counts as drawn, so one bad fight does not lose a lobby. Nothing is
    learned, no card is named and no stats are counted: what beats what is the combat simulator's."""
    n = len(taverns)
    total = [0.0] * n
    for i in range(n):
        for j in range(n):
            if i == j:
                continue
            if not boards[i] or not boards[j]:
                won = 0.5 if not boards[i] and not boards[j] else float(bool(boards[i]))
            else:
                try:
                    d = taverns[i].equity_against(boards[j], tiers[j], n=fights, base_seed=seed + 1_009 * i + j)
                    won = d.a_win_rate + 0.5 * d.draw_rate
                except BaseException as e:
                    # A Rust panic is a `pyo3_runtime.PanicException`, which is not an `Exception`.
                    if type(e).__name__ != "PanicException":
                        raise
                    won = 0.5
            total[i] += won
            total[j] += 1.0 - won
    return [x / (2 * (n - 1)) if n > 1 else 0.5 for x in total]
