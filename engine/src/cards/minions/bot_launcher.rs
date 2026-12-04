//! `Bot Launcher` (`BG37_180`) — Tier 3 Mech (`3/1`).
//! **Divine Shield.** **Mission:** Once 5 friendly minions lose Divine Shield, get two (`four` if Golden) random Magnetic Mechs. *(5 left!)*

use crate::cards::{self, BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 344;
pub const NAME: &str = "Bot Launcher";
pub const SHIELD_THRESHOLD: i32 = 5;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 1, 3)
        .with_tribe(Tribe::Mech)
        .with_keyword(Keyword::DivineShield)
        .with_flags(CardFlags::MISSION)
        .on_after_friendly_divine_shield_lost(on_after_friendly_divine_shield_lost)
        .on_post_combat(on_post_combat)
}

pub fn on_after_friendly_divine_shield_lost(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let unit = &mut ctx.board[self_idx];
    unit.counter += 1;
    if unit.threshold_triggered || unit.counter < SHIELD_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let count = 2 * unit.golden_mult();
    let max_tier = ctx.hero_tier.max(6);
    let candidates: Vec<&CardTemplate> = cards::game_templates(ctx.auras)
        .iter()
        .filter(|t| t.magnetic && t.tribe.matches(Tribe::Mech) && t.tavern_tier <= max_tier)
        .collect();
    if candidates.is_empty() {
        return;
    }
    for _ in 0..count {
        let pick = ctx.rng.below(candidates.len());
        ctx.add_to_hand(candidates[pick].instantiate());
    }
}

/// The Mission progress made in combat carries over to the Tavern copy.
pub fn on_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}
