//! `Young Mukla` (`BG37_325`) — Tier 2 Beast (`1/1`).
//! **Battlecry:** Get 2 (`4` if Golden) `Tavern Dish Banana`s.

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 247;
pub const NAME: &str = "Young Mukla";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 1, 2)
        .with_tribe(Tribe::Beast)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..(2 * unit.golden_mult()) {
        state.add_to_hand(spells::make_tavern_dish_banana());
    }
}
