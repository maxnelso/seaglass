//! `Invocation of Earth` (`BG37_891`) — Tier 2 Tavern spell (`1` Gold).
//!
//! Give a minion +3/+3. If it's an Elemental, also give it **Taunt** until next turn.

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
    let (atk, hp) = state.auras.spell_stat_buff(3, 3);
    match target {
        MinionSlot::Board(pos) => {
            if let Some(u) = state.board.get_mut(pos) {
                let is_elem = u.tribe.matches(Tribe::Elemental);
                u.add_stats(atk, hp);
                if is_elem {
                    grant_board_keyword(state, pos, Keyword::Taunt, true, pool, rng);
                }
            }
        }
        MinionSlot::Shop(idx) => {
            if let Some(u) = state.shop.get_mut(idx) {
                u.add_stats(atk, hp);
                if u.tribe.matches(Tribe::Elemental) {
                    u.apply_temp_keyword(Keyword::Taunt);
                }
            }
        }
    }
}
