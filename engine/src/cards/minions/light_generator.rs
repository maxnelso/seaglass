//! `Light Generator` (`BG37_178`) — Tier 6 Mech (`6/6`).
//!
//! After a friendly minion loses **Divine Shield**, your Tavern spells give an extra `+1` (`+2`
//! if Golden) Attack this game.

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe};

pub const ID: CardId = 641;
pub const NAME: &str = "Light Generator";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 6)
        .with_tribe(Tribe::Mech)
        .on_after_friendly_divine_shield_lost(after_friendly_divine_shield_lost)
}

pub fn after_friendly_divine_shield_lost(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    ctx.auras.spell_bonus_atk += ctx.board[self_idx].golden_mult();
}
