//! `Apprentice of Sefin` (`BG32_332`) — Tier 4 Murloc (`4/4`).
//!
//! At the end of your turn, gain `+2/+2` (`+4/+4` if Golden) and a (`two` if Golden)
//! random **Bonus Keyword**(s).

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, BONUS_KEYWORDS};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 460;
pub const NAME: &str = "Apprentice of Sefin";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 4)
        .with_tribe(Tribe::Murloc)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, pool: &mut CardPool, rng: &mut Rng) {
    let mult = state.board[self_idx].golden_mult();
    state.board[self_idx].add_stats(2 * mult, 2 * mult);
    for _ in 0..mult {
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
        cards::grant_board_keyword(state, self_idx, kw, false, pool, rng);
    }
}
