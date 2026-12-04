//! `Driftaway Djinni` (`BG37_887`) — Tier 3 Elemental (`6/5`).
//! Whenever a friendly minion gains a Bonus Keyword, gain `+3/+4` (`twice` if Golden).

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Keyword, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 347;
pub const NAME: &str = "Driftaway Djinni";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 5, 3)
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
    let mult = state.board[self_idx].golden_mult();
    for _ in 0..mult {
        state.board[self_idx].add_stats(3, 4);
    }
}

pub fn on_combat_bonus_keyword_gained(
    ctx: &mut BoardCtx<'_>,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
) {
    let mult = ctx.board[self_idx].golden_mult();
    for _ in 0..mult {
        ctx.buff_unit(self_idx, 3, 4, NAME);
    }
}
