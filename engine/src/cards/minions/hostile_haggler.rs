//! `Hostile Haggler` (`BG37_031`) — Tier 2 Pirate (`3/4`).
//! At the start of your turn, reduce the cost of two random cards in the Tavern by (1) (`(2)` if Golden).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 242;
pub const NAME: &str = "Hostile Haggler";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 4, 2)
        .with_tribe(Tribe::Pirate)
        .on_turn_start(on_turn_start)
}

pub fn on_turn_start(state: &mut TavernState, self_idx: usize, _: &mut CardPool, rng: &mut Rng) {
    let discount = state.board[self_idx].golden_mult();
    let mut indices: Vec<usize> = (0..state.shop.len()).collect();
    for _ in 0..2 {
        if indices.is_empty() {
            break;
        }
        let pick = if indices.len() == 1 {
            0
        } else {
            rng.below(indices.len())
        };
        let shop_idx = indices.remove(pick);
        state.shop[shop_idx].shop_cost_discount += discount;
    }
}
