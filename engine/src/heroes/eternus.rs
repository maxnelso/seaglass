//! `Eternus` (`BG37_HERO_301`) — Armor 18 (Duos 18).
//!
//! Hero Power: `Dawn of the Infinite` (`BG37_HERO_301p`), 0 Gold: Skip your first turn to visit the Major Timewarp instead. Lock cards you buy until you spend 45 Gold. (45 left!)
//!
//! Passive. Turn 1 skips Bob's Tavern (`hero_skips_turn`) and opens a Major Timewarp
//! (`timewarp::enter_timewarp(state, true, true, rng)`) whose bought cards enter hand locked
//! (`Unit::locked = true`). Once the player spends 45 cumulative Gold (`hero_gold_spent`,
//! `counter`), all locked cards in hand unlock immediately (and check for Triples).

use crate::cards::{CardFlags, CardHooks};
use crate::heroes::power_mut;
use crate::model::{CardId, HeroId};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: HeroId = 136_236;
pub const POWER: CardId = 136_237;

const GOLD: i32 = 45;

pub fn behaviors() -> Vec<(CardId, CardHooks)> {
    vec![(
        POWER,
        CardHooks::EMPTY
            .with_flags(CardFlags::NOT_DISCOVERABLE_POWER)
            .on_hero_skips_turn(|state| state.turn == 1)
            .on_hero_turn_start(turn_start)
            .on_hero_gold_spent(gold_spent),
    )]
}

fn turn_start(state: &mut TavernState, _: &mut CardPool, rng: &mut Rng) {
    if state.turn != 1 {
        return;
    }
    let Some(power) = power_mut(&mut state.auras).filter(|p| p.armed == 0) else {
        return;
    };
    power.armed = 1;
    crate::timewarp::enter_timewarp(state, true, true, rng);
}

fn gold_spent(state: &mut TavernState, amount: u32) {
    let Some(power) = power_mut(&mut state.auras) else {
        return;
    };
    if power.armed != 1 {
        return;
    }
    power.counter += amount as i32;
    if power.counter < GOLD {
        return;
    }
    power.armed = 2;
    let mut unlocked = Vec::new();
    for u in &mut state.hand {
        if u.locked {
            u.locked = false;
            if !u.is_spell {
                unlocked.push(u.card_id);
            }
        }
    }
    for cid in unlocked {
        state.check_and_resolve_triple(cid);
    }
}
