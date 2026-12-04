//! `Reverber Drake` (`BG31_300`) — Tier 3 Dragon (`2/2`).
//! **Battlecry:** Cast `Echoing Roar` on a friendly Dragon (`twice` if Golden).

use crate::cards::{self, spells, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 359;
pub const NAME: &str = "Reverber Drake";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 2, 3)
        .with_tribe(Tribe::Dragon)
        .on_battlecry_target(|state, _, board_pos| pick_target(state, board_pos))
        .on_battlecry(|state, unit, _, pool, rng| on_battlecry(state, unit, pool, rng))
}

fn is_eligible(u: &Unit) -> bool {
    u.tribe.matches(Tribe::Dragon)
}

/// The friendly Dragon at `board_pos`, else the one to its left, else the first one.
fn pick_target(state: &TavernState, board_pos: usize) -> Option<usize> {
    let eligible = |pos: usize| state.board.get(pos).is_some_and(is_eligible);
    if eligible(board_pos) {
        Some(board_pos)
    } else if board_pos > 0 && eligible(board_pos - 1) {
        Some(board_pos - 1)
    } else {
        state.board.iter().position(is_eligible)
    }
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    for _ in 0..unit.golden_mult() {
        let Some(target) = cards::battlecry_target_pos(&state.board) else {
            return;
        };
        spells::cast_spell_by_effect(
            state,
            spells::make_echoing_roar(),
            MinionSlot::Board(target),
            pool,
            rng,
        );
    }
}
