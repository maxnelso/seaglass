//! `Rescue Bot` (`BG36_854`) — Tier 4 Mech (`4/1`).
//! **Taunt**. **Battlecry and Deathrattle:** Get a (`2` if Golden) `Repair Job`(s).

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Keyword, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 328;
pub const NAME: &str = "Rescue Bot";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 1, 4)
        .with_tribe(Tribe::Mech)
        .with_keyword(Keyword::Taunt)
        .on_battlecry(|state, unit, _, _, _| on_battlecry(state, unit))
        .on_deathrattle(on_deathrattle)
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::make_repair_job());
    }
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let count = if dying.is_golden { 2 } else { 1 };
    for _ in 0..count {
        ctx.add_to_hand(spells::make_repair_job());
    }
}
