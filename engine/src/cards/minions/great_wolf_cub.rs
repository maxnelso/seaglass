//! `Great Wolf Cub` (`BG37_322`) — Tier 3 Beast (`4/5`).
//! **Battlecry:** Get a (`2` if Golden) `Goldrinn's Blessing`(s).

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 352;
pub const NAME: &str = "Great Wolf Cub";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 5, 3)
        .with_tribe(Tribe::Beast)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::make_goldrinns_blessing());
    }
}
