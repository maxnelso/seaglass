//! `Fire-forged Evoker` (`BG32_822`) — Tier 6 Dragon (`8/6`).
//!
//! **Start of Combat:** Give your Dragons `+2/+2` (`+4/+4` if Golden). Improves permanently after
//! you cast a Tavern spell.

use crate::cards::{BoardCtx, CardTemplate, CombatCastCtx};
use crate::model::{CardId, Tribe, UnitId};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 639;
pub const NAME: &str = "Fire-forged Evoker";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 8, 6, 6)
        .with_tribe(Tribe::Dragon)
        .on_spell_cast(on_spell_cast)
        .on_combat_spell_cast(on_combat_spell_cast)
        .on_start_of_combat(on_start_of_combat)
}

pub fn on_spell_cast(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    state.board[self_idx].stacks += 1;
}

pub fn on_combat_spell_cast(ctx: &mut CombatCastCtx<'_>, self_idx: usize) {
    ctx.board[self_idx].stacks += 1;
}

pub fn on_start_of_combat(ctx: &mut BoardCtx<'_>, source_id: UnitId, is_golden: bool) {
    let Some(stacks) = ctx
        .board
        .iter()
        .find(|u| u.id == source_id && u.health > 0)
        .map(|u| u.stacks)
    else {
        return;
    };
    let mult = if is_golden { 2 } else { 1 };
    let buff = (2 + stacks) * mult;
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health > 0 && ctx.board[idx].tribe.matches(Tribe::Dragon) {
            ctx.buff_unit(idx, buff, buff, NAME);
        }
    }
}
