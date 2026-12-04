//! `Tainted Tormentor` (`BG37_049`) — Tier 5 Aberration (`4/9`).
//!
//! Whenever you summon an Aberration, give it `+3` (`+6` if Golden) Attack. (Improved by each card
//! you've discarded this game!)

use crate::cards::CardTemplate;
use crate::model::{CardId, PlayerAuras, Tribe, Unit};

pub const ID: CardId = 574;
pub const NAME: &str = "Tainted Tormentor";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 9, 5)
        .with_tribe(Tribe::Aberration)
        .on_friendly_summon_auras(on_friendly_summon_auras)
}

pub fn on_friendly_summon_auras(
    unit: &mut Unit,
    summoned: &mut Unit,
    auras: &mut PlayerAuras,
    _in_combat: bool,
) {
    if !summoned.tribe.matches(Tribe::Aberration) {
        return;
    }
    let bonus = (3 + auras.cards_discarded as i32) * unit.golden_mult();
    summoned.add_stats(bonus, 0);
}
