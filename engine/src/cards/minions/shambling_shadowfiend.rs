//! `Shambling Shadowfiend` (`BG37_052`) — Tier 5 Aberration (`4/8`).
//!
//! **Activate (0):** Discard a card and its neighbors. Gain 1 (`2` if Golden) Gold for each
//! discarded.

use crate::cards::{ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 573;
pub const NAME: &str = "Shambling Shadowfiend";
pub const ACTIVATE_COST: u32 = 0;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 8, 5)
        .with_tribe(Tribe::Aberration)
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
    let Some(t) = target_pos else {
        return;
    };
    if t >= state.hand.len() {
        return;
    }
    let gold_per_card = state.board[source_pos].golden_mult() as u32;
    let mut indices = Vec::with_capacity(3);
    if t > 0 && !state.hand[t - 1].is_locked() {
        indices.push(t - 1);
    }
    if !state.hand[t].is_locked() {
        indices.push(t);
    }
    if t + 1 < state.hand.len() && !state.hand[t + 1].is_locked() {
        indices.push(t + 1);
    }
    let mut discarded = 0u32;
    for idx in indices.into_iter().rev() {
        if state.discard_hand_card(idx, pool, rng).is_some() {
            discarded += 1;
        }
    }
    state.gold += discarded * gold_per_card;
}
