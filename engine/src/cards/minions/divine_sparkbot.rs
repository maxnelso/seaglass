//! `Divine Sparkbot` (`BG33_809`) — Tier 4 Mech (`4/1`, Taunt, Divine Shield).
//!
//! **Taunt**, **Divine Shield**. **Deathrattle:** Get a (`2` if Golden) `Sanctify`(ies).

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 468;
pub const NAME: &str = "Divine Sparkbot";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 1, 4)
        .with_tribe(Tribe::Mech)
        .with_keyword(Keyword::Taunt)
        .with_keyword(Keyword::DivineShield)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(spells::make_sanctify());
    }
}
