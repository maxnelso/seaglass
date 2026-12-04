//! `Deepwater Chieftain` (`BG35_143`) — Tier 4 Murloc (`3/2`).
//!
//! **Battlecry** and **Deathrattle:** Get a (`2` if Golden) `Deepwater Clan`(s).

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 467;
pub const NAME: &str = "Deepwater Chieftain";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 2, 4)
        .with_tribe(Tribe::Murloc)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
        .on_deathrattle(on_deathrattle)
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::make_deepwater_clan());
    }
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(spells::make_deepwater_clan());
    }
}
