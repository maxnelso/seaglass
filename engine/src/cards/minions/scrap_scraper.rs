//! `Scrap Scraper` (`BG26_148`) — Tier 5 Mech (`6/5`).
//!
//! **Deathrattle:** Get a (`2` if Golden) random **Magnetic** Mech(s).

use crate::cards::{self, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 571;
pub const NAME: &str = "Scrap Scraper";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 5, 5)
        .with_tribe(Tribe::Mech)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let max_tier = ctx.hero_tier.max(1).min(6);
    let candidates: Vec<&CardTemplate> = cards::game_templates(ctx.auras)
        .iter()
        .filter(|t| t.magnetic && t.tribe.matches(Tribe::Mech) && t.tavern_tier <= max_tier)
        .collect();
    if candidates.is_empty() {
        return;
    }
    for _ in 0..dying.golden_mult() {
        if ctx.hand.len() >= 10 {
            break;
        }
        let pick = ctx.rng.below(candidates.len());
        ctx.add_to_hand(candidates[pick].instantiate());
    }
}
