//! Timewarped Tavern minions (`docs/timewarp.md`, Patch 37.2), organized by tribe group.

pub mod aberration_undead;
pub mod beast_mech;
pub mod dragon_elemental;
pub mod murloc_demon;
pub mod neutral_all;
pub mod pirate_quilboar;

use std::sync::OnceLock;

use crate::cards::CardTemplate;
use crate::model::CardId;

/// Helper to build a `CardTemplate` pre-populated with stats, tribe, printed keywords, and
/// Activate cost from `TIMEWARP_CARDS`.
pub(crate) fn base(id: CardId) -> CardTemplate {
    super::data(id)
        .unwrap_or_else(|| panic!("unknown Timewarped card id {id}"))
        .base_template()
}

fn all_ids() -> &'static [CardId] {
    static IDS: OnceLock<Vec<CardId>> = OnceLock::new();
    IDS.get_or_init(|| templates().into_iter().map(|t| t.card_id).collect())
}

/// Every implemented Timewarped minion `CardId`.
pub fn is_implemented(id: CardId) -> bool {
    all_ids().contains(&id)
}

/// All implemented Timewarped minion `CardTemplate`s.
pub fn templates() -> Vec<CardTemplate> {
    let mut out = Vec::new();
    out.extend(neutral_all::templates());
    out.extend(beast_mech::templates());
    out.extend(murloc_demon::templates());
    out.extend(dragon_elemental::templates());
    out.extend(aberration_undead::templates());
    out.extend(pirate_quilboar::templates());
    out
}
