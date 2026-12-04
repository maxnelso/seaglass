//! `Moon-Bacon Jazzer` (`BG26_159`) — Tier 2 Quilboar (`2/3`).
//! **Battlecry:** Your **Blood Gems** give an extra `+1` (`+2` if Golden) Health this game.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 243;
pub const NAME: &str = "Moon-Bacon Jazzer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 3, 2)
        .with_tribe(Tribe::Quilboar)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    state.auras.blood_gem_bonus_hp += unit.golden_mult();
}
