//! `Sewer Rat` (`BG19_010`) — Tier 2 Beast (`3/2`).
//! **Deathrattle:** Summon a `2/3` (`4/6` if Golden) Turtle with **Taunt**.

use crate::cards::{tokens, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 246;
pub const NAME: &str = "Sewer Rat";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 2, 2)
        .with_tribe(Tribe::Beast)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    ctx.summon(dying.id, tokens::make_half_shell(dying.is_golden));
}
