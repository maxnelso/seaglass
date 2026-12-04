//! `Wintergrasp Ghoul` (`BG34_694`) — Tier 5 Undead (`5/3`).
//!
//! **Deathrattle:** Get a (`2` if Golden) `Tomb Turning`(s).

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 581;
pub const NAME: &str = "Wintergrasp Ghoul";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 3, 5)
        .with_tribe(Tribe::Undead)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        if ctx.hand.len() >= 10 {
            break;
        }
        if let Some(spell) = spells::spell_by_id(spells::SPELL_TOMB_TURNING) {
            ctx.add_to_hand(spell);
        }
    }
}
