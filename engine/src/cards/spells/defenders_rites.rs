//! `Defender's Rites` — Tier 4 Tavern spell (`2` Gold).
//!
//! Give a minion +7/+7 and Taunt.

use super::targeted_minion;
use crate::cards::CardHooks;
use crate::model::{Keyword, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    targeted_minion(cast)
}

/// `Defender's Rites`: give a minion +7/+7 and Taunt.
pub fn cast(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let (atk, hp) = state.auras.spell_stat_buff(7, 7);
    match target {
        MinionSlot::Board(pos) => {
            if let Some(unit) = state.board.get_mut(pos) {
                unit.add_stats(atk, hp);
            }
            if pos < state.board.len() {
                crate::cards::grant_board_keyword(state, pos, Keyword::Taunt, false, pool, rng);
            }
        }
        MinionSlot::Shop(idx) => {
            if let Some(unit) = state.shop.get_mut(idx) {
                unit.add_stats(atk, hp);
                unit.apply_keyword(Keyword::Taunt, false);
            }
        }
    }
}
