//! `Patrolling Gargoyle` (`BG37_041`) — Tier 2 Undead (`3/3`).
//! **Battlecry:** Get an (`2` if Golden) `Unholy Ritual`(s).

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 245;
pub const NAME: &str = "Patrolling Gargoyle";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 3, 2)
        .with_tribe(Tribe::Undead)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::make_unholy_ritual());
    }
}
