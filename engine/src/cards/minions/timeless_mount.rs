//! `Timeless Mount` (`BG37_304`) — Tier 4 Dragon (`4/6`).
//!
//! **Deathrattle** and **Rally:** Get an (`2` if Golden) `Echoing Roar`(s).

use crate::cards::{spells, CardTemplate, DeathrattleContext, RallyCtx};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 480;
pub const NAME: &str = "Timeless Mount";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 6, 4)
        .with_tribe(Tribe::Dragon)
        .on_deathrattle(on_deathrattle)
        .on_rally(on_rally)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(spells::make_echoing_roar());
    }
}

pub fn on_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let count = if ctx.is_golden { 2 } else { 1 };
    for _ in 0..count {
        ctx.generated_hand.push(spells::make_echoing_roar());
    }
    Vec::new()
}
