//! `Patron Gatherer` (`BG37_400`) — Tier 1 Neutral (`2/3`).
//! **Mission:** Fill your warband to give your minions `+2/+1` (`+4/+2` if Golden) permanently.

use crate::cards::{CardFlags, CardTemplate};
use crate::combat::MAX_BOARD_SIZE;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 126;
pub const NAME: &str = "Patron Gatherer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 3, 1)
        .with_tribe(Tribe::None)
        .with_flags(CardFlags::MISSION)
        .on_after_action(on_after_action)
}

pub fn on_after_action(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    if state.board.len() < MAX_BOARD_SIZE || state.board[self_idx].threshold_triggered {
        return;
    }
    state.board[self_idx].threshold_triggered = true;
    let mult = state.board[self_idx].golden_mult();
    for unit in &mut state.board {
        unit.add_stats(2 * mult, mult);
    }
}
