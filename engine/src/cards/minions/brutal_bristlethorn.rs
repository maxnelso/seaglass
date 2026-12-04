//! `Brutal Bristlethorn` (`BG37_038`) — Tier 4 Quilboar (`4/7`).
//!
//! After you spend 5 Gold, gain a (`two` if Golden) random **Bonus Keyword**(s) until next turn.

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, BONUS_KEYWORDS};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 462;
pub const NAME: &str = "Brutal Bristlethorn";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 7, 4)
        .with_tribe(Tribe::Quilboar)
        .on_gold_spent(on_gold_spent)
}

pub fn on_gold_spent(
    state: &mut TavernState,
    self_idx: usize,
    amount: u32,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let unit = &mut state.board[self_idx];
    unit.counter += amount as i32;
    let procs = unit.counter / 5;
    unit.counter %= 5;
    if procs == 0 {
        return;
    }
    let grants = procs * unit.golden_mult();
    for _ in 0..grants {
        let missing: Vec<Keyword> = BONUS_KEYWORDS
            .into_iter()
            .filter(|&kw| !state.board[self_idx].has_keyword(kw))
            .collect();
        if missing.is_empty() {
            break;
        }
        let kw = if missing.len() == 1 {
            missing[0]
        } else {
            missing[rng.below(missing.len())]
        };
        cards::grant_board_keyword(state, self_idx, kw, true, pool, rng);
    }
}
