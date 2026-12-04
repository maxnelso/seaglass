//! `Scaretaker` (`BG37_871`) — Tier 4 Undead (`5/4`).
//!
//! **Activate (1):** Cast `Unholy Ritual` on another Undead (`twice` if Golden).

use crate::cards::{spells, ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 477;
pub const NAME: &str = "Scaretaker";
pub const ACTIVATE_COST: u32 = 1;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 4, 4)
        .with_tribe(Tribe::Undead)
        .with_activate_cost(ACTIVATE_COST)
        .with_activate_target(ActivateTargetKind::BoardOtherUndead)
        .on_activate(on_activate)
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len()
        || t_pos == source_pos
        || !state.board[t_pos].tribe.matches(Tribe::Undead)
    {
        return;
    }
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        if t_pos < state.board.len() {
            spells::cast_spell_by_effect(
                state,
                spells::make_unholy_ritual(),
                MinionSlot::Board(t_pos),
                pool,
                rng,
            );
        }
    }
}
