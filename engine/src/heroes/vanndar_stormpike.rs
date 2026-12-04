//! `Vanndar Stormpike` (`BG22_HERO_003`) — Armor 10 (Duos 8).
//!
//! Hero Power: `Stormpike Strength` (`BG22_HERO_003p`), 0 Gold: Once you have space each combat, summon a copy of your highest-Health minion. (Unlocks on Turn 7.)
//!
//! Passive. At each turn start (`hero_turn_start`) it reads the game's turn (`counter`); from the
//! 7th on, each combat is armed, however long the player has had it (Genn's, Nguyen's). Once per
//! combat (engine decision), as soon as there is room on the board (`hero_combat_space`: at Start
//! of Combat, or after a round of deaths), a copy of the friendly minion with the most Health (a
//! tie at random) is summoned at the right end: its current stats, keywords and state.

use crate::cards::{BoardCtx, CardHooks};
use crate::heroes::{arm_from_turn, summon_copy_of_best};
use crate::model::{CardId, HeroId};

pub const ID: HeroId = 80247;
pub const POWER: CardId = 80248;

/// The Hero Power's hooks, for the card registry.
pub fn behaviors() -> Vec<(CardId, CardHooks)> {
    vec![(
        POWER,
        CardHooks::EMPTY
            .on_hero_turn_start(arm_from_turn)
            .on_hero_combat_space(summon_copy),
    )]
}

/// Room opened: a copy of the highest-Health minion, once per combat.
fn summon_copy(ctx: &mut BoardCtx<'_>) {
    summon_copy_of_best(ctx, |u| u.health, "Stormpike Strength");
}
