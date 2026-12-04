//! `Unholy Ritual` (`BG37_900`) — Tier 3 Tavern spell (`1` Gold).
//!
//! Give an Undead "**Deathrattle:** Summon two 1/1 Skeletons."

use super::{targeted_tribe, SPELL_UNHOLY_RITUAL};
use crate::cards::{tokens, CardHooks, DeathrattleContext};
use crate::model::{Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    targeted_tribe(Tribe::Undead, cast).on_deathrattle(granted_deathrattle)
}

pub fn cast(state: &mut TavernState, _: &Unit, target_pos: usize, _: &mut CardPool, _: &mut Rng) {
    if let Some(u) = state.board.get_mut(target_pos) {
        u.extra_deathrattles.push(SPELL_UNHOLY_RITUAL);
    }
}

fn granted_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..2 {
        ctx.summon(dying.id, tokens::make_skeleton(false, ctx.auras));
    }
}
