//! `Auto Assembler` (`BG32_172`) — Tier 4 Mech (`2/2`, Magnetic).
//!
//! **Magnetic**. **Deathrattle:** Summon an (`a Golden` if Golden) `Ancestral Automaton`.

use crate::cards::{self, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 461;
pub const NAME: &str = "Auto Assembler";

const ANCESTRAL_AUTOMATON_ID: CardId = 237;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 2, 4)
        .with_tribe(Tribe::Mech)
        .with_keyword(Keyword::Magnetic)
        .on_deathrattle(on_deathrattle)
        .on_magnetize_transfer(|_, target| target.extra_deathrattles.push(ID))
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let mut automaton = cards::template(ANCESTRAL_AUTOMATON_ID)
        .map(|t| t.instantiate())
        .unwrap_or_else(|| {
            Unit::new("Ancestral Automaton", 3, 4)
                .with_card_id(ANCESTRAL_AUTOMATON_ID)
                .with_tavern_tier(2)
                .with_tribe(Tribe::Mech)
        });
    if dying.is_golden {
        automaton.make_golden();
    }
    ctx.summon(dying.id, automaton);
}
