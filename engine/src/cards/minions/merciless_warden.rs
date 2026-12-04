//! `Merciless Warden` (`BG37_510`) — Tier 6 Aberration (`5/11`).
//!
//! **Avenge (4):** Deal damage equal to this minion's Attack to the highest-Health enemy minion
//! (`twice` if Golden).

use crate::cards::{BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 643;
pub const NAME: &str = "Merciless Warden";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 11, 6)
        .with_tribe(Tribe::Aberration)
        .with_flags(CardFlags::AVENGE)
        .on_friendly_death(on_friendly_death)
}

pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(4) {
        return;
    }
    let unit = &ctx.board[self_idx];
    let src_id = unit.id;
    let dmg = unit.attack;
    let times = unit.golden_mult();
    for _ in 0..times {
        ctx.highest_hp_enemy_damage.push((src_id, dmg));
    }
}
