//! `Dauntless Adventurer` (`BG37_035`) — Tier 5 Quilboar (`4/4`).
//!
//! Battlecry: This plays 2 (`4` if Golden) Blood Gems on a friendly Quilboar. (Improved by each
//! different Bonus Keyword in your warband!)

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Tribe, Unit, BONUS_KEYWORDS};
use crate::rng::Rng;
use crate::tavern::TavernState;

pub const ID: CardId = 554;
pub const NAME: &str = "Dauntless Adventurer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 5)
        .with_tribe(Tribe::Quilboar)
        .on_battlecry_target(|state, _, _| {
            state
                .board
                .iter()
                .position(|u| u.tribe.matches(Tribe::Quilboar))
        })
        .on_battlecry(|state, unit, _, _, rng| on_battlecry(state, unit, rng))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, rng: &mut Rng) {
    let Some(target_pos) = cards::battlecry_target_pos(&state.board) else {
        return;
    };
    let distinct_kws = BONUS_KEYWORDS
        .iter()
        .filter(|&&kw| {
            state
                .board
                .iter()
                .chain(std::iter::once(unit))
                .any(|u| u.has_keyword(kw))
        })
        .count() as i32;
    let count = ((2 + distinct_kws) * unit.golden_mult()) as u32;
    state.board[target_pos].play_blood_gems(count, &state.auras);
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}
