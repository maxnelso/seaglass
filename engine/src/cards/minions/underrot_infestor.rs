//! `Underrot Infestor` (`BG37_051`) — Tier 4 Aberration (`6/4`).
//!
//! **Deathrattle:** Summon two (`four` if Golden) `1/1` Tentacles. Give them this minion's Attack.

use crate::cards::{tokens, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 483;
pub const NAME: &str = "Underrot Infestor";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 4, 4)
        .with_tribe(Tribe::Aberration)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let count = 2 * dying.golden_mult();
    let atk_bonus = dying.attack;
    for _ in 0..count {
        let mut tentacle = tokens::make_aberrant_tentacle();
        tentacle.add_stats(atk_bonus, 0);
        ctx.summon(dying.id, tentacle);
    }
}
