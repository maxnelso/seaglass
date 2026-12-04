//! `Crypt Crawler` (`BG37_042`) — Tier 3 Undead (`5/6`).
//! **Mission:** Once 18 friendly minions die, your Undead have `+10` (`+20` if Golden) Attack this game, wherever they are. *(18 left!)*

use crate::cards::{BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 345;
pub const NAME: &str = "Crypt Crawler";
pub const DEATH_THRESHOLD: i32 = 18;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 6, 3)
        .with_tribe(Tribe::Undead)
        .with_flags(CardFlags::MISSION)
        .on_friendly_death(on_friendly_death)
        .on_post_combat(on_post_combat)
}

pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    let unit = &mut ctx.board[self_idx];
    unit.counter += 1;
    if unit.threshold_triggered || unit.counter < DEATH_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let mult = unit.golden_mult();
    ctx.auras.undead_bonus_attack += 10 * mult;
    ctx.cast_ctx().sync_auras(NAME);
}

/// The Mission progress made in combat carries over to the Tavern copy.
pub fn on_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}
