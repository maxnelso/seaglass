//! `Primitive Painter` (`BG33_893`) — Tier 6 Murloc (`3/7`).
//!
//! After you play a card from Tier 3 or below, give your Murlocs `+4/+4` (`+8/+8` if Golden).

use crate::cards::{self, CardTemplate, Played};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 644;
pub const NAME: &str = "Primitive Painter";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 7, 6)
        .with_tribe(Tribe::Murloc)
        .on_after_friendly_play(after_friendly_play)
}

pub fn after_friendly_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.from_hand {
        return;
    }
    let tier = cards::template(played.card_id)
        .map(|t| t.tavern_tier)
        .or_else(|| state.board.get(played.board_pos).map(|u| u.tavern_tier));
    if !tier.is_some_and(|t| t <= 3) {
        return;
    }
    let buff = 4 * state.board[self_idx].golden_mult();
    for u in state
        .board
        .iter_mut()
        .filter(|u| u.tribe.matches(Tribe::Murloc))
    {
        u.add_stats(buff, buff);
    }
}
