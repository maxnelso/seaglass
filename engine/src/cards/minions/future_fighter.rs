//! `Future Fighter` (`BG37_009`) — Tier 2 Dragon (`2/2`).
//! At the end of your turn, reduce the cost of the next (`next two` if Golden) **Battlecry** minion(s) you buy by (1).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 240;
pub const NAME: &str = "Future Fighter";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 2, 2)
        .with_tribe(Tribe::Dragon)
        .on_end_of_turn(on_end_turn)
}

pub fn on_end_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let mult = state.board[self_idx].golden_mult() as u32;
    state.auras.next_battlecry_discounts += mult;
}
