//! `Murozond, Unbounded` (`BG34_HERO_000`) — Armor 12 (Duos 10).
//!
//! Hero Power: `Alternate Timeline` (`BG34_HERO_000p`), 0 Gold: On Turn 8, visit the Major Timewarp. (7 turns left!)
//!
//! Passive. At the start of Turn 8 (`hero_turn_start`), opens the Major Timewarp
//! (`timewarp::enter_timewarp(state, true, false, rng)`).

use crate::cards::{CardFlags, CardHooks};
use crate::heroes::power_mut;
use crate::model::{CardId, HeroId};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: HeroId = 127_696;
pub const POWER: CardId = 127_697;

const TRIGGER_TURN: u32 = 8;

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
    crate::timewarp::enter_timewarp(state, true, false, rng);
}
