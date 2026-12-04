//! `Command the Elements` (`BG37_894`) — Tier 5 Tavern spell (`3` Gold).
//!
//! Get all 4 Elemental Invocations.

use super::{
    make_invocation_of_air, make_invocation_of_earth, make_invocation_of_fire,
    make_invocation_of_water, spell,
};
use crate::cards::CardHooks;
use crate::model::Unit;
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    spell(cast)
}

pub fn cast(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.add_to_hand(make_invocation_of_earth());
    state.add_to_hand(make_invocation_of_fire());
    state.add_to_hand(make_invocation_of_air());
    state.add_to_hand(make_invocation_of_water());
}
