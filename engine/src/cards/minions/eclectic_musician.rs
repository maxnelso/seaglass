//! `Eclectic Musician` (`BG37_318`) — Tier 5 Neutral (`6/6`).
//!
//! At the end of your turn, give a friendly minion of each type `+3/+3` (`+6/+6` if Golden) and
//! improve this.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};
use crate::types;

pub const ID: CardId = 557;
pub const NAME: &str = "Eclectic Musician";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 5)
        .with_tribe(Tribe::None)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, rng: &mut Rng) {
    let mult = state.board[self_idx].golden_mult();
    let buff = (3 + state.board[self_idx].stacks) * mult;
    for idx in types::select_menagerie_targets(&state.board, rng) {
        state.board[idx].add_stats(buff, buff);
    }
    state.board[self_idx].stacks += 1;
}
