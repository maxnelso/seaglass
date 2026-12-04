//! `Cunning Chameleon` (`BG37_321`) — Tier 4 Beast (`9/3`).
//!
//! **Activate (2):** **Discover** a (`2` if Golden) **Deathrattle** minion(s). Copy its
//! **Deathrattle** until next turn.

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 466;
pub const NAME: &str = "Cunning Chameleon";
pub const ACTIVATE_COST: u32 = 2;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 9, 3, 4)
        .with_tribe(Tribe::Beast)
        .with_activate_cost(ACTIVATE_COST)
        .on_activate(on_activate)
        .on_chosen(on_chosen)
}

fn draw_deathrattle_options(state: &TavernState, rng: &mut Rng) -> Vec<Unit> {
    let mut templates: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier <= state.tavern_tier && cards::is_deathrattle_minion(t.card_id))
        .collect();
    if templates.len() < 3 {
        templates = cards::game_templates(&state.auras)
            .iter()
            .filter(|t| cards::is_deathrattle_minion(t.card_id))
            .collect();
    }
    let mut opts = Vec::with_capacity(3);
    for _ in 0..3 {
        if templates.is_empty() {
            break;
        }
        let idx = if templates.len() == 1 {
            0
        } else {
            rng.below(templates.len())
        };
        let mut u = templates.remove(idx).instantiate();
        u.not_from_pool = true;
        opts.push(u);
    }
    opts
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    state.pending_choice_target = Some(MinionSlot::Board(source_pos));
    for _ in 0..count {
        let mut opts = draw_deathrattle_options(state, rng);
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
            opt.discover_callback = Some(ID);
            opt.pending = source_pos as u32;
        }
        state.push_discover(opts);
    }
}

pub fn on_chosen(state: &mut TavernState, chosen: &Unit, _: &mut CardPool, _: &mut Rng) {
    let target_pos = state
        .choice_target()
        .or_else(|| ((chosen.pending as usize) < state.board.len()).then_some(chosen.pending as usize));
    if let Some(pos) = target_pos {
        state.board[pos].temp_extra_deathrattles.push(chosen.card_id);
    }
}
