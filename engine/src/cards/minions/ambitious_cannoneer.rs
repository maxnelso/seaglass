//! `Ambitious Cannoneer` (`BG37_314`) — Tier 2 Pirate (`1/7`).
//! **Mission:** End your turn with this at 7 Attack or higher to increase your maximum Gold by 1 (`2` if Golden).

use crate::cards::{CardFlags, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 236;
pub const NAME: &str = "Ambitious Cannoneer";
pub const ATTACK_THRESHOLD: i32 = 7;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 7, 2)
        .with_tribe(Tribe::Pirate)
        .with_flags(CardFlags::MISSION)
        .on_end_of_turn(on_end_turn)
}

pub fn on_end_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let unit = &mut state.board[self_idx];
    if unit.threshold_triggered || unit.attack < ATTACK_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let bonus = unit.golden_mult() as u32;
    state.auras.base_max_gold_bonus += bonus;
    state.max_gold += bonus;
}
