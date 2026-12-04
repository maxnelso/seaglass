//! `Flying Monkey` (`BG37_326`) — Tier 3 Beast (`4/4`).
//! **Deathrattle:** Get 2 (`4` if Golden) `Tavern Dish Banana`s.

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 350;
pub const NAME: &str = "Flying Monkey";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 3)
        .with_tribe(Tribe::Beast)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..2 * dying.golden_mult() {
        ctx.add_to_hand(spells::make_tavern_dish_banana());
    }
}
