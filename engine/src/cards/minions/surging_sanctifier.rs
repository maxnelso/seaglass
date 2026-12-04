//! `Surging Sanctifier` (`BG37_173`) — Tier 6 Mech (`4/8`).
//!
//! After you cast a spell on this, cast `Sanctify` (`twice` if Golden).

use crate::cards::{spells, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 646;
pub const NAME: &str = "Surging Sanctifier";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 8, 6)
        .with_tribe(Tribe::Mech)
        .on_after_targeted_spell(after_targeted_spell)
}

pub fn after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if target != MinionSlot::Board(self_idx) {
        return;
    }
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        spells::cast_spell_by_effect(
            state,
            spells::make_sanctify(),
            MinionSlot::Board(0),
            pool,
            rng,
        );
    }
}
