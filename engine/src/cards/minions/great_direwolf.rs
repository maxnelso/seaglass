//! `Great Direwolf` (`BG37_327`) — Tier 4 Beast (`6/6`).
//!
//! **Rally:** Get a (`2` if Golden) `Goldrinn's Blessing`(s).

use crate::cards::{spells, CardTemplate, RallyCtx};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 470;
pub const NAME: &str = "Great Direwolf";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 4)
        .with_tribe(Tribe::Beast)
        .on_rally(on_rally)
}

pub fn on_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let count = if ctx.is_golden { 2 } else { 1 };
    for _ in 0..count {
        ctx.generated_hand.push(spells::make_goldrinns_blessing());
    }
    Vec::new()
}
