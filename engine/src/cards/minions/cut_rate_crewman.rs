//! `Cut-rate Crewman` (`BG37_238`) — Tier 1 Pirate (`2/2`).
//! **Taunt**. This costs (2).

use crate::cards::{CardFlags, CardTemplate};
use crate::model::{CardId, Keyword, Tribe};

pub const ID: CardId = 123;
pub const NAME: &str = "Cut-rate Crewman";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 2, 1)
        .with_tribe(Tribe::Pirate)
        .with_keyword(Keyword::Taunt)
        .with_flags(CardFlags::COSTS_TWO)
}
