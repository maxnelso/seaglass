//! `U'cha the Mighty` (`BG37_330`) — Tier 4 Beast (`4/4`).
//!
//! **Deathrattle:** Summon a `2/2` (`4/4` if Golden) Monkey.
//! *(Improved by each Tavern spell you've cast this game!)*

use crate::cards::{tokens, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 482;
pub const NAME: &str = "U'cha the Mighty";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 4)
        .with_tribe(Tribe::Beast)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let base = (2 + ctx.auras.tavern_spells_cast as i32) * dying.golden_mult();
    ctx.summon(dying.id, tokens::make_monkey(base, base));
}
