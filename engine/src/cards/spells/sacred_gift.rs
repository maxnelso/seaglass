//! `Sacred Gift` — Tier 7 Tavern spell (`4` Gold).
//!
//! Give a minion Divine Shield.

use super::targeted_minion;
use crate::cards::CardHooks;
use crate::model::{Keyword, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    targeted_minion(cast)
}

/// `Sacred Gift`: give a minion Divine Shield.
pub fn cast(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    match target {
        MinionSlot::Board(pos) => {
            if pos < state.board.len() {
                crate::cards::grant_board_keyword(
                    state,
                    pos,
                    Keyword::DivineShield,
                    false,
                    pool,
                    rng,
                );
            }
        }
        MinionSlot::Shop(idx) => {
            if let Some(unit) = state.shop.get_mut(idx) {
                unit.apply_keyword(Keyword::DivineShield, false);
            }
        }
    }
}
