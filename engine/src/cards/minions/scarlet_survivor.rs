//! `Scarlet Survivor` (`BG35_814`) — Tier 1 Dragon (`3/3`).
//! **Mission:** Once this reaches `6` Attack, gain **Divine Shield** permanently.

use crate::cards::{CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 107;
pub const NAME: &str = "Scarlet Survivor";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 3, 1)
        .with_tribe(Tribe::Dragon)
        .with_flags(CardFlags::MISSION)
        .on_stat_threshold(check_threshold)
}

pub fn check_threshold(unit: &mut Unit) {
    if !unit.threshold_triggered && unit.attack >= 6 {
        unit.divine_shield = true;
        unit.inherent_divine_shield = true;
        unit.threshold_triggered = true;
    }
}
