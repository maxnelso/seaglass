//! `Greymist Infiltrator` (`BG37_863`) — Tier 3 Murloc (`4/6`).
//! **Mission:** Once this takes 20 damage, get a (`two` if Golden) `Big Brann Play`(s). *(20 left!)*

use crate::cards::{BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 353;
pub const NAME: &str = "Greymist Infiltrator";
pub const DAMAGE_THRESHOLD: i32 = 20;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 6, 3)
        .with_tribe(Tribe::Murloc)
        .with_flags(CardFlags::MISSION)
        .on_damage_taken_ctx(on_damage_taken_ctx)
        .on_post_combat(on_post_combat)
}

pub fn on_damage_taken_ctx(ctx: &mut BoardCtx<'_>, self_idx: usize, amount: i32) {
    let unit = &mut ctx.board[self_idx];
    unit.counter += amount;
    if unit.threshold_triggered || unit.counter < DAMAGE_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    for _ in 0..unit.golden_mult() {
        if let Some(prize) = crate::darkmoon::make_prize(crate::darkmoon::big_brann_play::ID) {
            ctx.add_to_hand(prize);
        }
    }
}

/// The damage counted in combat carries over to the Tavern copy.
pub fn on_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}
