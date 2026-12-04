//! `Pain Promoter` (`BG37_007`) — Tier 4 Demon (`6/3`).
//!
//! Has `+1/+2` (`+2/+4` if Golden) for each damage your hero has taken this game
//! *(wherever this is)*.

use crate::cards::CardTemplate;
use crate::model::{CardId, PlayerAuras, Tribe, Unit};

pub const ID: CardId = 473;
pub const NAME: &str = "Pain Promoter";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 3, 4)
        .with_tribe(Tribe::Demon)
        .on_aura_bonus(aura_bonus)
}

pub fn aura_bonus(unit: &Unit, auras: &PlayerAuras) -> (i32, i32) {
    let d = auras.hero_damage_taken as i32;
    let m = unit.golden_mult();
    (d * m, 2 * d * m)
}
