//! `Hammer Hero` (`BG37_019`) — Tier 4 Mech (`4/4`).
//!
//! After a friendly minion loses **Divine Shield**, give your minions `+1/+1` (`+2/+2` if Golden).
//! After you **Magnetize**, improve this.

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe};

pub const ID: CardId = 471;
pub const NAME: &str = "Hammer Hero";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 4)
        .with_tribe(Tribe::Mech)
        .on_after_friendly_divine_shield_lost(on_after_friendly_divine_shield_lost)
        .on_after_friendly_magnetize(|state, self_idx, _, _, _, _| {
            state.board[self_idx].stacks += 1;
        })
}

pub fn on_after_friendly_divine_shield_lost(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let unit = &ctx.board[self_idx];
    let buff = (1 + unit.stacks) * unit.golden_mult();
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health > 0 {
            ctx.buff_unit(idx, buff, buff, NAME);
        }
    }
}
