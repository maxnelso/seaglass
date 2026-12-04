//! `Redtusk Thornraiser` (`BG35_433`) — Tier 4 Quilboar (`3/7`).
//!
//! At the end of your turn, get a (`2` if Golden) **Blood Gem**(s) that also gives a Quilboar
//! **Reborn**.

use crate::cards::{tokens, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::tavern::TavernState;

pub const ID: CardId = 474;
pub const NAME: &str = "Redtusk Thornraiser";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 7, 4)
        .with_tribe(Tribe::Quilboar)
        .on_end_of_turn(|state, self_idx, _, _| on_end_of_turn(state, self_idx))
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize) {
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        state.add_to_hand(tokens::make_blood_gem_with_keyword(3));
    }
}
