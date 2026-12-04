//! `Hardy Felhound` (`BG37_005`) — Tier 2 Demon (`1/4`).
//! **Resilient**.

use crate::cards::CardTemplate;
use crate::model::{CardId, Keyword, Tribe};

pub const ID: CardId = 241;
pub const NAME: &str = "Hardy Felhound";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 4, 2)
        .with_tribe(Tribe::Demon)
        .with_keyword(Keyword::Resilient)
}
