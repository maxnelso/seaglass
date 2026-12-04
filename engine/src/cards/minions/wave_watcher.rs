//! `Wave Watcher` (`BG37_883`) — Tier 5 Elemental (`4/8`).
//!
//! At the end of your turn, give your Elementals `+3/+3` (`twice` if Golden). Repeat for each
//! different Bonus Keyword in your warband.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, BONUS_KEYWORDS};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 580;
pub const NAME: &str = "Wave Watcher";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 8, 5)
        .with_tribe(Tribe::Elemental)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let distinct_kws = BONUS_KEYWORDS
        .iter()
        .filter(|&&kw| state.board.iter().any(|u| u.has_keyword(kw)))
        .count() as i32;
    let mult = state.board[self_idx].golden_mult();
    let buff = 3 * (1 + distinct_kws) * mult;
    for u in &mut state.board {
        if u.tribe.matches(Tribe::Elemental) {
            u.add_stats(buff, buff);
        }
    }
}
