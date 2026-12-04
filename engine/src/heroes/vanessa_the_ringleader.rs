//! `Vanessa the Ringleader` (`BG37_HERO_300`) — Armor 15 (Duos 15).
//!
//! Hero Power: `Strategic Edge` (`BG37_HERO_300p`), 2 Gold: Discover a Tier 1 minion. (Improved by each minion you've bought this turn!)
//! (Improved by each minion you've bought this turn!)
//!
//! Active, untargeted, once per turn: Discovers a minion from Tier `min(1 + minions_bought_this_turn, 6)`
//! (drawn from the shared pool).

use crate::cards::CardHooks;
use crate::model::{CardId, HeroId};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: HeroId = 136099;
pub const POWER: CardId = 136100;

/// The Hero Power's hooks, for the card registry.
pub fn behaviors() -> Vec<(CardId, CardHooks)> {
    vec![(POWER, CardHooks::EMPTY.on_hero_power(use_power))]
}

fn use_power(state: &mut TavernState, _: Option<usize>, pool: &mut CardPool, rng: &mut Rng) {
    let tier = (1 + state.auras.minions_bought_this_turn).min(6);
    let mut options = pool.draw_discover_options(tier, 3, rng);
    for opt in &mut options {
        crate::cards::sync_unit_auras(opt, &state.auras);
    }
    if !options.is_empty() {
        state.discover_pending = Some(options);
    }
}
