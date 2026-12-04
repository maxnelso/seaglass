//! `Twilight Traverser` (`BG37_012`) — Tier 4 Dragon (`3/5`).
//!
//! At the end of your turn, get a (`2` if Golden) random **Chromadrake**(s).

use crate::cards::tokens::{make_chromadrake, CHROMADRAKE_IDS};
use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::TavernState;

pub const ID: CardId = 481;
pub const NAME: &str = "Twilight Traverser";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 5, 4)
        .with_tribe(Tribe::Dragon)
        .on_end_of_turn(|state, self_idx, _, rng| on_end_of_turn(state, self_idx, rng))
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, rng: &mut Rng) {
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        if state.hand.len() < 10 {
            let cid = CHROMADRAKE_IDS[rng.below(CHROMADRAKE_IDS.len())];
            let mut drake = make_chromadrake(cid, false);
            state.apply_global_unit_auras(&mut drake);
            state.add_to_hand(drake);
        }
    }
}
