//! `Catacomb Crasher` (`BG30_129`) — Tier 6 Undead (`4/10`).
//!
//! Whenever you would summon an excess minion, give your minions `+2/+2` (`+4/+4` if Golden)
//! permanently.

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 635;
pub const NAME: &str = "Catacomb Crasher";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 10, 6)
        .with_tribe(Tribe::Undead)
        .on_excess_summon(on_excess_summon)
}

pub fn on_excess_summon(ctx: &mut BoardCtx<'_>, self_idx: usize, _excess: &Unit) {
    let delta = 2 * ctx.board[self_idx].golden_mult();
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health <= 0 {
            continue;
        }
        if ctx.in_combat {
            ctx.board[idx].perm_atk_gained += delta;
            ctx.board[idx].perm_hp_gained += delta;
        }
        ctx.buff_unit(idx, delta, delta, NAME);
    }
}
