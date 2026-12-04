//! `Ominous Ooze` (`BG37_514`) — Tier 5 Aberration (`5/3`).
//!
//! **Battlecry** and **Deathrattle:** Get a (`2` if Golden) `Growing Ooze`(s).

use crate::cards::{tokens, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 569;
pub const NAME: &str = "Ominous Ooze";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 3, 5)
        .with_tribe(Tribe::Aberration)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
        .on_deathrattle(on_deathrattle)
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(tokens::make_growing_ooze());
    }
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        if ctx.hand.len() >= 10 {
            break;
        }
        ctx.add_to_hand(tokens::make_growing_ooze());
    }
}
