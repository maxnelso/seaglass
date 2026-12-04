//! `Morchie` (`BG34_HERO_004`) — Armor 8 (Duos 6).
//!
//! Hero Power: `Warped Conflux` (`BG34_HERO_004p`), 0 Gold: On Turn 5, visit the Minor Timewarp. (4 turns left!)
//!
//! Passive. At the start of Turn 5 (`hero_turn_start`), opens the Minor Timewarp
//! (`timewarp::enter_timewarp(state, false, false, rng)`).

use crate::cards::{CardFlags, CardHooks};
use crate::heroes::power_mut;
use crate::model::{CardId, HeroId};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: HeroId = 129_173;
pub const POWER: CardId = 129_174;

const TRIGGER_TURN: u32 = 5;

pub fn behaviors() -> Vec<(CardId, CardHooks)> {
    vec![(
        POWER,
        CardHooks::EMPTY
            .with_flags(CardFlags::NOT_DISCOVERABLE_POWER)
            .on_hero_turn_start(turn_start),
    )]
}

fn turn_start(state: &mut TavernState, _: &mut CardPool, rng: &mut Rng) {
    if state.turn < TRIGGER_TURN {
        return;
    }
    let Some(power) = power_mut(&mut state.auras).filter(|p| p.armed == 0) else {
        return;
    };
    power.armed = 1;
    crate::timewarp::enter_timewarp(state, false, false, rng);
}
