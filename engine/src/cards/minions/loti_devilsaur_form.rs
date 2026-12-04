//! `Loti, Devilsaur Form` (`BG37_324`) — Tier 5 Beast (`10/10`).
//!
//! **Mission:** Once this deals 60 damage, get a (`two` if Golden) random Tier 7 minion(s).

use crate::cards::{self, BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 566;
pub const NAME: &str = "Loti, Devilsaur Form";
pub const DAMAGE_THRESHOLD: i32 = 60;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 10, 10, 5)
        .with_tribe(Tribe::Beast)
        .with_flags(CardFlags::MISSION)
        .on_damage_dealt(on_damage_dealt)
        .on_post_combat(on_post_combat)
}

pub fn on_damage_dealt(ctx: &mut BoardCtx<'_>, self_idx: usize, amount: i32) {
    let unit = &mut ctx.board[self_idx];
    unit.counter += amount;
    if unit.threshold_triggered || unit.counter < DAMAGE_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let count = unit.golden_mult();
    let tier7 = cards::tier7_catalog();
    if tier7.is_empty() {
        return;
    }
    for _ in 0..count {
        if ctx.hand.len() >= 10 {
            break;
        }
        let pick = ctx.rng.below(tier7.len());
        ctx.add_to_hand(tier7[pick].instantiate());
    }
}

/// The damage counted in combat carries over to the Tavern copy.
pub fn on_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}
