//! `Nether Drake` (`BG24_003`) — Tier 5 Dragon (`4/12`).
//!
//! At the end of your turn, give your Dragons `+2/+2` (`+4/+4` if Golden) and improve this.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 567;
pub const NAME: &str = "Nether Drake";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 12, 5)
        .with_tribe(Tribe::Dragon)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let mult = state.board[self_idx].golden_mult();
    let buff = (2 + state.board[self_idx].stacks) * mult;
    for u in &mut state.board {
        if u.tribe.matches(Tribe::Dragon) {
            u.add_stats(buff, buff);
        }
    }
    state.board[self_idx].stacks += 1;
}
