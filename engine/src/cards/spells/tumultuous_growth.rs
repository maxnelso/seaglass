//! `Tumultuous Growth` (`BG37_901`) — Tier 4 Tavern spell (`2` Gold).
//!
//! Choose a minion. Cast 2 random Tavern spells (targeting it if possible).

use super::{
    cast_spell_on, draw_random_tavern_spell, targeted_minion, SpellTarget, SPELL_TUMULTUOUS_GROWTH,
};
use crate::cards::{hooks as card_hooks, CardHooks};
use crate::model::Unit;
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

/// Hooks registered for this spell in [`super::behaviors`].
pub fn hooks() -> CardHooks {
    targeted_minion(cast)
}

pub fn cast(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    for _ in 0..2 {
        let chosen = draw_random_tavern_spell(state.tavern_tier, rng);
        if chosen.card_id == SPELL_TUMULTUOUS_GROWTH {
            continue;
        }
        let h = card_hooks(chosen.card_id);
        let slot = match h.spell_target {
            SpellTarget::None => MinionSlot::Board(0),
            SpellTarget::Minion => target,
            SpellTarget::Friendly => match target {
                MinionSlot::Board(p) if p < state.board.len() => MinionSlot::Board(p),
                _ if !state.board.is_empty() => MinionSlot::Board(rng.below(state.board.len())),
                _ => continue,
            },
            SpellTarget::FriendlyTribe(tribe) => match target {
                MinionSlot::Board(p)
                    if state.board.get(p).is_some_and(|u| u.tribe.matches(tribe)) =>
                {
                    MinionSlot::Board(p)
                }
                _ => {
                    let cands: Vec<usize> = state
                        .board
                        .iter()
                        .enumerate()
                        .filter(|(_, u)| u.tribe.matches(tribe))
                        .map(|(i, _)| i)
                        .collect();
                    if cands.is_empty() {
                        continue;
                    }
                    MinionSlot::Board(cands[rng.below(cands.len())])
                }
            },
            SpellTarget::FriendlyTyped => match target {
                MinionSlot::Board(p)
                    if state.board.get(p).is_some_and(|u| u.tribe != crate::model::Tribe::None) =>
                {
                    MinionSlot::Board(p)
                }
                _ => {
                    let cands: Vec<usize> = state
                        .board
                        .iter()
                        .enumerate()
                        .filter(|(_, u)| u.tribe != crate::model::Tribe::None)
                        .map(|(i, _)| i)
                        .collect();
                    if cands.is_empty() {
                        continue;
                    }
                    MinionSlot::Board(cands[rng.below(cands.len())])
                }
            },
            SpellTarget::TavernMinion => match target {
                MinionSlot::Shop(i) if state.shop.get(i).is_some_and(|u| !u.is_spell) => {
                    MinionSlot::Shop(i)
                }
                _ => {
                    let cands: Vec<usize> = state
                        .shop
                        .iter()
                        .enumerate()
                        .filter(|(_, u)| !u.is_spell)
                        .map(|(i, _)| i)
                        .collect();
                    if cands.is_empty() {
                        continue;
                    }
                    MinionSlot::Shop(cands[rng.below(cands.len())])
                }
            },
        };
        cast_spell_on(state, chosen, slot, pool, rng);
    }
}
