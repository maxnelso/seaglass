//! `Land Upheaver` (`BG37_014`) — Tier 6 Elemental (`8/3`).
//!
//! **Deathrattle:** Give your Elementals `+2/+2` (`twice` if Golden). *(Improved by each Elemental
//! you played this game!)*

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 640;
pub const NAME: &str = "Land Upheaver";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 8, 3, 6)
        .with_tribe(Tribe::Elemental)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let buff = 2 + ctx.auras.elementals_played as i32;
    let times = dying.golden_mult();
    for _ in 0..times {
        for idx in 0..ctx.board.len() {
            if ctx.board[idx].health > 0 && ctx.board[idx].tribe.matches(Tribe::Elemental) {
                ctx.buff_unit(idx, buff, buff, NAME);
            }
        }
    }
}
