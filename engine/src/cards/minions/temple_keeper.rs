//! `Temple Keeper` (`BG37_312`) — Tier 4 Neutral (`3/5`).
//!
//! **Activate (0):** Give another minion 2 (`4` if Golden) random **Bonus Keywords** until next
//! turn.

use crate::cards::{self, ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, BONUS_KEYWORDS};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 479;
pub const NAME: &str = "Temple Keeper";
pub const ACTIVATE_COST: u32 = 0;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 5, 4)
        .with_tribe(Tribe::None)
        .with_activate_cost(ACTIVATE_COST)
        .with_activate_target(ActivateTargetKind::BoardOther)
        .on_activate(on_activate)
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let count = 2 * state.board[source_pos].golden_mult();
    for _ in 0..count {
        if t_pos >= state.board.len() {
            break;
        }
        let missing: Vec<Keyword> = BONUS_KEYWORDS
            .into_iter()
            .filter(|&kw| !state.board[t_pos].has_keyword(kw))
            .collect();
        if missing.is_empty() {
            break;
        }
        let kw = if missing.len() == 1 {
            missing[0]
        } else {
            missing[rng.below(missing.len())]
        };
        cards::grant_board_keyword(state, t_pos, kw, true, pool, rng);
    }
}
