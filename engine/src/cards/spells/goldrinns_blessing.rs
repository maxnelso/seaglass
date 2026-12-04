//! `Goldrinn's Blessing` (`BG37_320`) — Tier 4 Tavern spell (`1` Gold).
//!
//! Your Beasts have +1/+1 this game (wherever they are).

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
    let (atk, hp) = state.auras.spell_stat_buff(1, 1);
    state.auras.beast_bonus_atk += atk;
    state.auras.beast_bonus_hp += hp;
    state.sync_all_auras();
}
