//! `Ambitious Recruit` (`BG37_864`) — Tier 4 Murloc (`6/6`).
//!
//! **Battlecry:** Give a minion in your hand `+6/+6` (`+12/+12` if Golden).
//! *(Improved by Tavern spells you've cast this turn!)*

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::TavernState;

pub const ID: CardId = 459;
pub const NAME: &str = "Ambitious Recruit";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 4)
        .with_tribe(Tribe::Murloc)
        .on_battlecry(|state, unit, _, _, rng| on_battlecry(state, unit, rng))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, rng: &mut Rng) {
    let candidates: Vec<usize> = state
        .hand
        .iter()
        .enumerate()
        .filter(|(_, u)| !u.is_spell)
        .map(|(i, _)| i)
        .collect();
    if candidates.is_empty() {
        return;
    }
    let idx = if candidates.len() == 1 {
        candidates[0]
    } else {
        candidates[rng.below(candidates.len())]
    };
    let buff = (6 + state.auras.tavern_spells_cast_this_turn as i32) * unit.golden_mult();
    state.hand[idx].add_stats(buff, buff);
}
