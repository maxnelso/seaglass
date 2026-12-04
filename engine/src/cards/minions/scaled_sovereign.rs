//! `Scaled Sovereign` (`BG37_011`) — Tier 6 Dragon (`5/7`).
//!
//! **Activate (2):** Cast `Dragonstorm` (`twice` if Golden). After you play a Dragon, refresh
//! this.

use crate::cards::{spells, CardTemplate, Played};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 645;
pub const NAME: &str = "Scaled Sovereign";
pub const ACTIVATE_COST: u32 = 2;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 7, 6)
        .with_tribe(Tribe::Dragon)
        .with_activate_cost(ACTIVATE_COST)
        .on_activate(on_activate)
        .on_after_friendly_play(after_friendly_play)
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        spells::cast_spell_by_effect(
            state,
            spells::make_dragonstorm(),
            MinionSlot::Board(0),
            pool,
            rng,
        );
    }
}

pub fn after_friendly_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if played.from_hand && played.tribe.matches(Tribe::Dragon) {
        state.board[self_idx].activated_this_turn = false;
    }
}
