//! `Graveyard Skulker` (`BG37_870`) — Tier 3 Undead (`5/5`).
//! **Activate (0):** Destroy another friendly Undead to gain 2 (`4` if Golden) Gold.

use crate::cards::{ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 351;
pub const NAME: &str = "Graveyard Skulker";
pub const ACTIVATE_COST: u32 = 0;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 3)
        .with_tribe(Tribe::Undead)
        .with_activate_cost(ACTIVATE_COST)
        .with_activate_target(ActivateTargetKind::BoardOtherUndead)
        .on_activate(on_activate)
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len()
        || t_pos == source_pos
        || !state.board[t_pos].tribe.matches(Tribe::Undead)
    {
        return;
    }
    let gold = 2 * state.board[source_pos].golden_mult() as u32;
    state.destroy_board_unit(t_pos, pool, rng);
    state.gold += gold;
}
