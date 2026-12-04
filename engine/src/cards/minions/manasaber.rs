//! `Manasaber` (`BG26_800`) — Tier 1 Beast (`4/1`).
//! **Deathrattle:** Summon two (`four` if Golden) `0/1` Cublings with **Taunt**.

use crate::cards::{tokens, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 125;
pub const NAME: &str = "Manasaber";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 1, 1)
        .with_tribe(Tribe::Beast)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let count = 2 * dying.golden_mult();
    for _ in 0..count {
        ctx.summon(dying.id, tokens::make_cubling());
    }
}
