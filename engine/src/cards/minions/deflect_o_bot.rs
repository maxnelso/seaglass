//! `Deflect-o-Bot` (`BGS_071`) — Tier 3 Mech (`3/2`).
//! **Divine Shield.** Whenever you summon a Mech during combat, gain `+2` (`+4` if Golden) Attack and **Divine Shield**.

use crate::cards::CardTemplate;
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 346;
pub const NAME: &str = "Deflect-o-Bot";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 2, 3)
        .with_tribe(Tribe::Mech)
        .with_keyword(Keyword::DivineShield)
        .on_friendly_summon(on_friendly_summon)
}

pub fn on_friendly_summon(unit: &mut Unit, summoned: &mut Unit, in_combat: bool) {
    if !in_combat || !summoned.tribe.matches(Tribe::Mech) {
        return;
    }
    unit.add_stats(2 * unit.golden_mult(), 0);
    unit.apply_keyword(Keyword::DivineShield, false);
}
