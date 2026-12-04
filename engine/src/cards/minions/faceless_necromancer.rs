//! `Faceless Necromancer` (`BG37_512`) — Tier 3 Aberration (`5/1`).
//! **Reborn.** **Activate (0):** Discard a card to give your left-most Aberration (`2 left-most Aberrations` if Golden) **Reborn** until next turn.

use crate::cards::{self, ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Keyword, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 349;
pub const NAME: &str = "Faceless Necromancer";
pub const ACTIVATE_COST: u32 = 0;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 1, 3)
        .with_tribe(Tribe::Aberration)
        .with_keyword(Keyword::Reborn)
        .with_activate_cost(ACTIVATE_COST)
        .with_activate_target(ActivateTargetKind::HandCard)
        .on_activate(on_activate)
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(hand_idx) = target_pos else {
        return;
    };
    if hand_idx >= state.hand.len() {
        return;
    }
    let count = state.board[source_pos].golden_mult() as usize;
    state.discard_hand_card(hand_idx, pool, rng);
    let targets: Vec<usize> = state
        .board
        .iter()
        .enumerate()
        .filter(|(_, u)| u.tribe.matches(Tribe::Aberration))
        .map(|(i, _)| i)
        .take(count)
        .collect();
    for pos in targets {
        cards::grant_board_keyword(state, pos, Keyword::Reborn, true, pool, rng);
    }
}
