//! `Efficient Engineer` (`BG31_301`) — Tier 5 Dragon (`5/6`).
//!
//! **Activate (1):** Trigger another friendly minion's end of turn effects (`twice` if Golden).

use crate::cards::{self, ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 558;
pub const NAME: &str = "Efficient Engineer";
pub const ACTIVATE_COST: u32 = 1;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 6, 5)
        .with_tribe(Tribe::Dragon)
        .with_activate_cost(ACTIVATE_COST)
        .with_activate_target(ActivateTargetKind::BoardOther)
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
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let mult = state.board[source_pos].golden_mult() as u32;
    let total_triggers = mult * cards::end_of_turn_repeats(state);
    let target_cid = state.board[t_pos].card_id;
    state.with_deferred_triples(|state| {
        for _ in 0..total_triggers {
            if state
                .board
                .get(t_pos)
                .is_none_or(|u| u.card_id != target_cid)
            {
                break;
            }
            let eot_hp = state.board[t_pos].eot_health_bonus;
            if eot_hp > 0 {
                state.board[t_pos].add_stats(0, eot_hp);
            }
            let eot_stats = state.board[t_pos].end_of_turn_stats;
            if eot_stats != 0 {
                state.board[t_pos].add_stats(eot_stats, eot_stats);
            }
            if let Some(eot) = cards::hooks(target_cid).end_of_turn {
                eot(state, t_pos, pool, rng);
            }
            cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
        }
    });
}
