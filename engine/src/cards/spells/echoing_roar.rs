//! `Echoing Roar` (`BG28_814`) — Tier 3 Tavern spell (`2` Gold).
//!
//! Give a friendly minion "At the end of your turn, gain +3/+3."

use super::targeted;
use crate::cards::CardHooks;
use crate::model::Unit;
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    targeted(cast)
}

pub fn cast(state: &mut TavernState, _: &Unit, target_pos: usize, _: &mut CardPool, _: &mut Rng) {
    if let Some(u) = state.board.get_mut(target_pos) {
        u.end_of_turn_stats += 3;
    }
}
