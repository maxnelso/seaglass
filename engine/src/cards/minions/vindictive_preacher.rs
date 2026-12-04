//! `Vindictive Preacher` (`BG37_054`) — Tier 4 Aberration (`2/7`).
//!
//! **Avenge (3):** Give your Deity `+7/+7` (`+14/+14` if Golden).

use crate::cards::{BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 484;
pub const NAME: &str = "Vindictive Preacher";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 7, 4)
        .with_tribe(Tribe::Aberration)
        .with_flags(CardFlags::AVENGE)
        .on_friendly_death(on_friendly_death)
}

pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(3) {
        return;
    }
    let buff = 7 * ctx.board[self_idx].golden_mult();
    ctx.auras.deity.attack += buff;
    ctx.auras.deity.health += buff;
}
