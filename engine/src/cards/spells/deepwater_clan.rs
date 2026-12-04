//! `Deepwater Clan` (`BG35_149`) — Tier 4 Tavern spell (`2` Gold).
//!
//! Give a minion +2/+2. Give your Murlocs +2/+2.

use super::targeted_minion;
use crate::cards::CardHooks;
use crate::model::{Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    targeted_minion(cast)
}

pub fn cast(state: &mut TavernState, _: &Unit, target: MinionSlot, _: &mut CardPool, _: &mut Rng) {
    let (atk, hp) = state.auras.spell_stat_buff(2, 2);
    if let Some(u) = state.minion_mut(target) {
        u.add_stats(atk, hp);
    }
    for u in &mut state.board {
        if u.tribe.matches(Tribe::Murloc) {
            u.add_stats(atk, hp);
        }
    }
}
