//! `Sanctify` (`BG33_817`) — Tier 4 Tavern spell (`1` Gold).
//!
//! Give your minions with **Divine Shield** +4 Attack.

use super::spell;
use crate::cards::CardHooks;
use crate::model::Unit;
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    spell(cast)
}

pub fn cast(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    let (atk, hp) = state.auras.spell_stat_buff(4, 0);
    for u in &mut state.board {
        if u.divine_shield {
            u.add_stats(atk, hp);
        }
    }
}
