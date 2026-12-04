//! `Dragonstorm` (`BG37_311`) — Tier 6 Tavern spell (`3` Gold).
//!
//! Give your Dragons "At the end of your turn, gain +2/+2."

use super::spell;
use crate::cards::CardHooks;
use crate::model::{Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    spell(cast)
}

pub fn cast(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    for u in &mut state.board {
        if u.tribe.matches(Tribe::Dragon) {
            u.end_of_turn_stats += 2;
        }
    }
}
