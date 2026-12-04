//! `Bristleback Bully` (`BG35_432`) — Tier 2 Quilboar (`3/2`).
//! **Taunt**. **Deathrattle:** Get a (`2` if Golden) **Blood Gem**(s) that also gives a Quilboar **Taunt**.

use crate::cards::{tokens, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 238;
pub const NAME: &str = "Bristleback Bully";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 2, 2)
        .with_tribe(Tribe::Quilboar)
        .with_keyword(Keyword::Taunt)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(tokens::make_blood_gem_with_keyword(1));
    }
}
