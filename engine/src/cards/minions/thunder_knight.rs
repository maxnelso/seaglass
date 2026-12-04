//! `Thunder Knight` (`BG37_013`) — Tier 5 Elemental (`5/5`).
//!
//! When you sell this, get a (`2` copies of if Golden) `Command the Elements`.

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 576;
pub const NAME: &str = "Thunder Knight";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 5)
        .with_tribe(Tribe::Elemental)
        .on_sell(|state, sold, _, _| on_sell(state, sold))
}

pub fn on_sell(state: &mut TavernState, sold: &Unit) {
    for _ in 0..sold.golden_mult() {
        state.add_to_hand(spells::make_command_the_elements());
    }
}
