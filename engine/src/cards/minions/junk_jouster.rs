//! `Junk Jouster` (`BG34_175`) — Tier 5 Mech (`5/5`).
//!
//! After you Magnetize a minion, give your minions `+5/+5` (`+10/+10` if Golden).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 564;
pub const NAME: &str = "Junk Jouster";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 5)
        .with_tribe(Tribe::Mech)
        .on_after_friendly_magnetize(after_friendly_magnetize)
}

pub fn after_friendly_magnetize(
    state: &mut TavernState,
    self_idx: usize,
    _: &Unit,
    _: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let buff = 5 * state.board[self_idx].golden_mult();
    for u in &mut state.board {
        u.add_stats(buff, buff);
    }
}
