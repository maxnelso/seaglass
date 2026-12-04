//! `Imp-erial` (`BG37_008`) — Tier 3 Demon (`4/6`).
//! **Taunt**, **Resilient**. **Mission:** Once this is attacked 5 times, get a (`two` if Golden) random Golden Demon(s). *(5 left!)*

use crate::cards::{self, BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 354;
pub const NAME: &str = "Imp-erial";
pub const ATTACK_THRESHOLD: i32 = 5;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 6, 3)
        .with_tribe(Tribe::Demon)
        .with_keyword(Keyword::Taunt)
        .with_keyword(Keyword::Resilient)
        .with_flags(CardFlags::MISSION)
        .on_attacked(on_attacked)
        .on_post_combat(on_post_combat)
}

pub fn on_attacked(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let unit = &mut ctx.board[self_idx];
    unit.counter += 1;
    if unit.threshold_triggered || unit.counter < ATTACK_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let count = unit.golden_mult();
    let max_tier = ctx.hero_tier.max(6);
    let candidates: Vec<&CardTemplate> = cards::game_templates(ctx.auras)
        .iter()
        .filter(|t| t.tribe.matches(Tribe::Demon) && t.tavern_tier <= max_tier)
        .collect();
    if candidates.is_empty() {
        return;
    }
    for _ in 0..count {
        let pick = ctx.rng.below(candidates.len());
        let mut demon = candidates[pick].instantiate();
        demon.make_golden();
        ctx.add_to_hand(demon);
    }
}

/// The Mission progress made in combat carries over to the Tavern copy.
pub fn on_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}
