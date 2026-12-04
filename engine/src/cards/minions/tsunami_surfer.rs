//! `Tsunami Surfer` (`BG37_015`) — Tier 3 Elemental (`3/3`).
//! At the end of your turn, get a (`2` if Golden) random Elemental Invocation(s).

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 364;
pub const NAME: &str = "Tsunami Surfer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 3, 3)
        .with_tribe(Tribe::Elemental)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, rng: &mut Rng) {
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        let spell = spells::draw_random_elemental_invocation(rng);
        state.add_to_hand(spell);
    }
}
