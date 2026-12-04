//! `Tenacious Thorn-witch` (`BG37_037`) — Tier 3 Quilboar (`3/3`).
//! **Mission:** Once 8 spells are cast on this, your Blood Gems give an extra `+2/+3` (`+4/+6` if Golden) this game. *(8 left!)*

use crate::cards::{CardFlags, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 363;
pub const NAME: &str = "Tenacious Thorn-witch";
pub const SPELL_THRESHOLD: i32 = 8;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 3, 3)
        .with_tribe(Tribe::Quilboar)
        .with_flags(CardFlags::MISSION)
        .on_after_targeted_spell(after_targeted_spell)
}

pub fn after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if target != MinionSlot::Board(self_idx) {
        return;
    }
    let unit = &mut state.board[self_idx];
    unit.counter += 1;
    if unit.threshold_triggered || unit.counter < SPELL_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let mult = unit.golden_mult();
    state.auras.blood_gem_bonus_atk += 2 * mult;
    state.auras.blood_gem_bonus_hp += 3 * mult;
}
