//! `Ignition Specialist` (`BG28_595`) — Tier 5 Dragon (`8/8`).
//!
//! At the end of your turn, get 2 (`4` if Golden) random Tavern spells.

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 563;
pub const NAME: &str = "Ignition Specialist";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 8, 8, 5)
        .with_tribe(Tribe::Dragon)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, rng: &mut Rng) {
    let count = 2 * state.board[self_idx].golden_mult();
    let max_tier = state.tavern_tier.max(1).min(6);
    for _ in 0..count {
        if state.hand.len() >= 10 {
            break;
        }
        let spell = spells::draw_random_tavern_spell(max_tier, rng);
        state.add_to_hand(spell);
    }
}
