//! `Thundering Abomination` (`BG30_124`) — Tier 5 Undead (`2/6`).
//!
//! Whenever you summon an Undead, gain `+2/+2` (`+4/+4` if Golden) permanently. (`+6/+6` /
//! `+12/+12` if it doesn't fit!)

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 577;
pub const NAME: &str = "Thundering Abomination";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 6, 5)
        .with_tribe(Tribe::Undead)
        .on_friendly_summon(on_friendly_summon)
        .on_excess_summon(on_excess_summon)
}

pub fn on_friendly_summon(unit: &mut Unit, summoned: &mut Unit, in_combat: bool) {
    if !summoned.tribe.matches(Tribe::Undead) {
        return;
    }
    let delta = 2 * unit.golden_mult();
    if in_combat {
        unit.perm_atk_gained += delta;
        unit.perm_hp_gained += delta;
    }
    unit.add_stats(delta, delta);
}

pub fn on_excess_summon(ctx: &mut BoardCtx<'_>, self_idx: usize, excess: &Unit) {
    if !excess.tribe.matches(Tribe::Undead) {
        return;
    }
    let delta = 6 * ctx.board[self_idx].golden_mult();
    if ctx.in_combat {
        ctx.board[self_idx].perm_atk_gained += delta;
        ctx.board[self_idx].perm_hp_gained += delta;
    }
    ctx.buff_unit(self_idx, delta, delta, NAME);
}
