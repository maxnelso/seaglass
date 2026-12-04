//! `Peggy Sturdybone` (`BG25_032`) — Tier 3 Pirate (`2/2`).
//! Whenever a card is added to your hand, give another friendly Pirate `+2/+2` (`twice` if Golden).

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::TavernState;

pub const ID: CardId = 356;
pub const NAME: &str = "Peggy Sturdybone";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 2, 3)
        .with_tribe(Tribe::Pirate)
        .on_card_gained(on_card_gained)
        .on_combat_card_added_to_hand(on_combat_card_added_to_hand)
}

pub fn on_card_gained(state: &mut TavernState, self_idx: usize, card: &Unit) {
    let candidates: Vec<usize> = (0..state.board.len())
        .filter(|&i| i != self_idx && state.board[i].tribe.matches(Tribe::Pirate))
        .collect();
    if candidates.is_empty() {
        return;
    }
    let repeats = state.board[self_idx].golden_mult();
    let seed = ((state.turn as u64) << 32)
        ^ ((state.hand.len() as u64) << 16)
        ^ ((state.board.len() as u64) << 8)
        ^ (card.card_id as u64)
        ^ 0x5065_6767_79u64;
    let mut rng = Rng::new(seed);
    for _ in 0..repeats {
        let target = if candidates.len() == 1 {
            candidates[0]
        } else {
            candidates[rng.below(candidates.len())]
        };
        state.board[target].add_stats(2, 2);
    }
}

pub fn on_combat_card_added_to_hand(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let candidates: Vec<usize> = (0..ctx.board.len())
        .filter(|&i| {
            i != self_idx && ctx.board[i].health > 0 && ctx.board[i].tribe.matches(Tribe::Pirate)
        })
        .collect();
    if candidates.is_empty() {
        return;
    }
    let repeats = ctx.board[self_idx].golden_mult();
    for _ in 0..repeats {
        let target = if candidates.len() == 1 {
            candidates[0]
        } else {
            candidates[ctx.rng.below(candidates.len())]
        };
        ctx.buff_unit(target, 2, 2, NAME);
    }
}
