//! `Desert Duelist` (`BG37_888`) — Tier 6 Elemental (`6/6`).
//!
//! Whenever a friendly minion gains a **Bonus Keyword**, give your minions `+6/+6` (`twice` if
//! Golden).

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Keyword, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 636;
pub const NAME: &str = "Desert Duelist";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 6)
        .with_tribe(Tribe::Elemental)
        .on_bonus_keyword_gained(on_bonus_keyword_gained)
        .on_combat_bonus_keyword_gained(on_combat_bonus_keyword_gained)
}

pub fn on_bonus_keyword_gained(
    state: &mut TavernState,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let times = state.board[self_idx].golden_mult();
    for _ in 0..times {
        for u in &mut state.board {
            u.add_stats(6, 6);
        }
    }
}

pub fn on_combat_bonus_keyword_gained(
    ctx: &mut BoardCtx<'_>,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
) {
    let times = ctx.board[self_idx].golden_mult();
    for _ in 0..times {
        for idx in 0..ctx.board.len() {
            if ctx.board[idx].health > 0 {
                ctx.buff_unit(idx, 6, 6, NAME);
            }
        }
    }
}
