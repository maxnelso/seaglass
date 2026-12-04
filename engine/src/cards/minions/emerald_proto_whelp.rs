//! `Emerald Proto-Whelp` (`BG28_590`) — Tier 1 Dragon (`0/3`).
//! At the end of your turn, gain `+1/+1` (`+2/+2` if Golden).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 124;
pub const NAME: &str = "Emerald Proto-Whelp";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 0, 3, 1)
        .with_tribe(Tribe::Dragon)
        .on_end_of_turn(on_end_turn)
}

pub fn on_end_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let unit = &mut state.board[self_idx];
    let buff = unit.golden_mult();
    unit.add_stats(buff, buff);
}
