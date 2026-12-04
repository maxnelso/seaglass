//! `Rot Hide Gnoll` (`BG25_013`) — Tier 1 Undead (`1/4`).
//! Has `+1` (`+2` if Golden) Attack for each friendly minion that died this combat.

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 127;
pub const NAME: &str = "Rot Hide Gnoll";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 4, 1)
        .with_tribe(Tribe::Undead)
        .on_combat_start(on_combat_start)
        .on_friendly_death(on_friendly_death)
}

pub fn on_combat_start(unit: &mut Unit) {
    unit.stacks = 0;
}

pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat {
        return;
    }
    ctx.board[self_idx].stacks += 1;
    let buff = ctx.board[self_idx].golden_mult();
    ctx.buff_unit(self_idx, buff, 0, NAME);
}
