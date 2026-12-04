//! `Kangor's Apprentice` (`BGS_012`) — Tier 5 Neutral (`3/6`).
//!
//! **Deathrattle:** Summon plain copies of your first 2 (`4` if Golden) Mechs that died this
//! combat.

use crate::cards::{self, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 565;
pub const NAME: &str = "Kangor's Apprentice";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 6, 5)
        .with_tribe(Tribe::None)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let count = (2 * dying.golden_mult()) as usize;
    let copies: Vec<Unit> = ctx
        .dead
        .iter()
        .filter(|u| u.tribe.matches(Tribe::Mech))
        .take(count)
        .map(cards::instantiate_plain_copy)
        .collect();
    for copy in copies {
        ctx.summon(dying.id, copy);
    }
}
