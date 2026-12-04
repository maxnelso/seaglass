//! `Freedom Fighter` (`BG37_033`) — Tier 5 Pirate (`6/6`).
//!
//! Whenever you buy a card that costs (2) or less, give your Pirates `+4/+4` (`twice` if Golden).

use crate::cards::{self, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 559;
pub const NAME: &str = "Freedom Fighter";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 5)
        .with_tribe(Tribe::Pirate)
        .on_after_buy(after_buy)
}

pub fn after_buy(
    state: &mut TavernState,
    self_idx: usize,
    bought: &Unit,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let costs_two_or_less = bought.spell_cost <= 2
        || cards::hooks(bought.card_id).has(CardFlags::COSTS_TWO);
    if !costs_two_or_less {
        return;
    }
    let mult = state.board[self_idx].golden_mult();
    for _ in 0..mult {
        for u in &mut state.board {
            if u.tribe.matches(Tribe::Pirate) {
                u.add_stats(4, 4);
            }
        }
    }
}
