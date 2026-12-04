//! `Hog Watcher` (`BG33_888`) — Tier 5 Neutral (`5/5`).
//!
//! Battlecry: Get a (`2` if Golden) Blood Gem(s) that also give(s) a Quilboar **Divine Shield**.

use crate::cards::{tokens, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 562;
pub const NAME: &str = "Hog Watcher";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 5)
        .with_tribe(Tribe::None)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(tokens::make_blood_gem_with_keyword(2));
    }
}
