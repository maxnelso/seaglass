//! `Dream Inquisitor` (`BG32_892`) — Tier 5 Demon (`5/5`).
//!
//! Whenever you cast a Tavern spell, deal 1 damage to your hero and give your Demons `+1/+1`
//! (`twice` if Golden).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 556;
pub const NAME: &str = "Dream Inquisitor";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 5)
        .with_tribe(Tribe::Demon)
        .on_spell_cast(on_spell_cast)
}

pub fn on_spell_cast(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let mult = state.board[self_idx].golden_mult();
    for _ in 0..mult {
        state.deal_hero_damage(1);
        for u in &mut state.board {
            if u.tribe.matches(Tribe::Demon) {
                u.add_stats(1, 1);
            }
        }
    }
}
