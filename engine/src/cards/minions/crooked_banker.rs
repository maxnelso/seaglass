//! `Crooked Banker` (`BG37_231`) — Tier 4 Pirate (`5/6`).
//!
//! **Activate (1):** Reduce the cost of cards in the Tavern by (1) (`(2)` if Golden).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::tavern::TavernState;

pub const ID: CardId = 465;
pub const NAME: &str = "Crooked Banker";
pub const ACTIVATE_COST: u32 = 1;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 6, 4)
        .with_tribe(Tribe::Pirate)
        .with_activate_cost(ACTIVATE_COST)
        .on_activate(|state, source_pos, _, _, _| on_activate(state, source_pos))
}

pub fn on_activate(state: &mut TavernState, source_pos: usize) {
    let discount = state.board[source_pos].golden_mult();
    for card in &mut state.shop {
        card.shop_cost_discount += discount;
    }
}
