//! `Shadowdancer` (`BG32_891`) — Tier 4 Demon (`4/3`, Taunt).
//!
//! **Taunt**. **Deathrattle:** Get a (`2` if Golden) `Staff of Enrichment`(s).

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 478;
pub const NAME: &str = "Shadowdancer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 3, 4)
        .with_tribe(Tribe::Demon)
        .with_keyword(Keyword::Taunt)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        if let Some(staff) = spells::spell_by_id(spells::SPELL_STAFF_OF_ENRICHMENT) {
            ctx.add_to_hand(staff);
        }
    }
}
