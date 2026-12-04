//! `Void Pup Trainer` (`BG35_152`) — Tier 5 Demon (`7/7`).
//!
//! Battlecry: Give minions in the Tavern from Tier 3 and below `+3/+3` (`+6/+6` if Golden) this
//! game.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 578;
pub const NAME: &str = "Void Pup Trainer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 7, 7, 5)
        .with_tribe(Tribe::Demon)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    let buff = 3 * unit.golden_mult();
    state.auras.tavern_t3_below_atk += buff;
    state.auras.tavern_t3_below_hp += buff;
    for u in &mut state.shop {
        if !u.is_spell && u.tavern_tier <= 3 {
            u.add_stats(buff, buff);
        }
    }
}
