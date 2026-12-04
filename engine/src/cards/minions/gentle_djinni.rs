//! `Gentle Djinni` (`BGS_121`) — Tier 5 Elemental (`5/6`).
//!
//! **Taunt**. **Deathrattle:** Get a (`2` if Golden) random Elemental(s).

use crate::cards::{self, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Keyword, Tribe, Unit};

pub const ID: CardId = 560;
pub const NAME: &str = "Gentle Djinni";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 6, 5)
        .with_tribe(Tribe::Elemental)
        .with_keyword(Keyword::Taunt)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let max_tier = ctx.hero_tier.max(1).min(6);
    let candidates: Vec<&CardTemplate> = cards::game_templates(ctx.auras)
        .iter()
        .filter(|t| t.tribe.matches(Tribe::Elemental) && t.tavern_tier <= max_tier)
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
