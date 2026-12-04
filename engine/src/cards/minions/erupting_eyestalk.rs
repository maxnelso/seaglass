//! `Erupting Eyestalk` (`BG37_050`) — Tier 3 Aberration (`1/6`).
//! Whenever you summon an Aberration, give this and your **Deity** `+2/+1` (`+4/+2` if Golden).

use crate::cards::CardTemplate;
use crate::model::{CardId, PlayerAuras, Tribe, Unit};

pub const ID: CardId = 348;
pub const NAME: &str = "Erupting Eyestalk";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 6, 3)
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
    let m = unit.golden_mult();
    unit.add_stats(2 * m, m);
    auras.deity.attack += 2 * m;
    auras.deity.health += m;
}
