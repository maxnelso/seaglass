//! `Invocation of Water` (`BG37_890`) — Tier 5 Tavern spell (`1` Gold).
//!
//! Give a minion +6/+6. If it's an Elemental, also give it **Divine Shield** until next turn.

use super::targeted_minion;
use crate::cards::{grant_board_keyword, CardHooks};
use crate::model::{Keyword, Tribe, Unit};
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
    let (atk, hp) = state.auras.spell_stat_buff(6, 6);
    match target {
        MinionSlot::Board(pos) => {
            if let Some(u) = state.board.get_mut(pos) {
                let is_elem = u.tribe.matches(Tribe::Elemental);
                u.add_stats(atk, hp);
                if is_elem {
                    grant_board_keyword(state, pos, Keyword::DivineShield, true, pool, rng);
                }
            }
        }
        MinionSlot::Shop(idx) => {
            if let Some(u) = state.shop.get_mut(idx) {
                u.add_stats(atk, hp);
                if u.tribe.matches(Tribe::Elemental) {
                    u.apply_temp_keyword(Keyword::DivineShield);
                }
            }
        }
    }
}
