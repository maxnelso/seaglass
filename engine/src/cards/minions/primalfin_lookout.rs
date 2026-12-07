//! `Primalfin Lookout` (`BGS_020`) — Tier 5 Murloc (`3/2`).
//!
//! Battlecry: If you control another Murloc, Discover a (`2` if Golden) Murloc(s).
//!
//! It never Discovers a `Primalfin Lookout` (Golden or not).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 538;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, "Primalfin Lookout", 3, 2, 5)
        .with_tribe(Tribe::Murloc)
        .on_battlecry(|state, unit, board_pos, pool, rng| {
            on_battlecry(state, unit, board_pos, pool, rng)
        })
}

pub fn on_battlecry(
    state: &mut TavernState,
    unit: &Unit,
    board_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let self_pos = state.play_slot.is_none().then_some(board_pos);
    if !state
        .board
        .iter()
        .enumerate()
        .any(|(i, u)| Some(i) != self_pos && u.tribe.matches(Tribe::Murloc))
    {
        return;
    }
    let count = if unit.is_golden { 2 } else { 1 };
    for _ in 0..count {
        let mut opts =
            pool.draw_discover_by_tribe_except(Tribe::Murloc, Some(ID), state.tavern_tier, 3, rng);
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
        }
        if !opts.is_empty() {
            state.push_discover(opts);
        }
    }
}
