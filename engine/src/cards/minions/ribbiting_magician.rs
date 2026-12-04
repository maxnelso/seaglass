//! `Ribbiting Magician` (`BG37_323`) — Tier 5 Beast (`4/8`).
//!
//! **Avenge (4):** Your Tavern spells give an extra `+1/+2` (`+2/+4` if Golden) this game.

use crate::cards::{BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 570;
pub const NAME: &str = "Ribbiting Magician";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 8, 5)
        .with_flags(CardFlags::AVENGE)
        .with_tribe(Tribe::Beast)
        .on_friendly_death(on_friendly_death)
}

pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(4) {
        return;
    }
    let mult = ctx.board[self_idx].golden_mult();
    ctx.auras.spell_bonus_atk += mult;
    ctx.auras.spell_bonus_hp += 2 * mult;
}
