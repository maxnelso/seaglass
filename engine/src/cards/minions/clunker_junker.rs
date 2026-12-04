//! `Clunker Junker` (`BG29_503`) — Tier 4 Mech (`3/4`).
//!
//! **Battlecry:** Choose a friendly Mech. **Discover** a (`2` if Golden) Mech(s) to **Magnetize**
//! to it.

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 463;
pub const NAME: &str = "Clunker Junker";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 4, 4)
        .with_tribe(Tribe::Mech)
        .on_battlecry_target(pick_target)
        .on_battlecry(on_battlecry)
        .on_chosen(on_chosen)
}

pub fn pick_target(state: &TavernState, _: &Unit, board_pos: usize) -> Option<usize> {
    if board_pos < state.board.len() && state.board[board_pos].tribe.matches(Tribe::Mech) {
        Some(board_pos)
    } else if board_pos > 0
        && board_pos - 1 < state.board.len()
        && state.board[board_pos - 1].tribe.matches(Tribe::Mech)
    {
        Some(board_pos - 1)
    } else {
        state
            .board
            .iter()
            .position(|u| u.tribe.matches(Tribe::Mech))
    }
}

fn draw_magnetic_mechs(state: &TavernState, pool: &mut CardPool, rng: &mut Rng) -> Vec<Unit> {
    let is_mag_mech = |cid: CardId| {
        cards::template(cid).is_some_and(|t| t.magnetic && t.tribe.matches(Tribe::Mech))
    };
    let mut opts = pool.draw_discover_filtered(state.tavern_tier, 3, is_mag_mech, rng);
    if opts.is_empty() {
        let mut templates: Vec<&CardTemplate> = cards::game_templates(&state.auras)
            .iter()
            .filter(|t| {
                t.magnetic && t.tribe.matches(Tribe::Mech) && t.tavern_tier <= state.tavern_tier
            })
            .collect();
        if templates.is_empty() {
            templates = cards::game_templates(&state.auras)
                .iter()
                .filter(|t| t.magnetic && t.tribe.matches(Tribe::Mech))
                .collect();
        }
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
    }
    opts
}

pub fn on_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    _board_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(target_pos) = cards::battlecry_target_pos(&state.board) else {
        return;
    };
    let target_after_insert = match state.play_slot {
        Some(insert_idx) if target_pos >= insert_idx => target_pos + 1,
        _ => target_pos,
    };
    state.pending_choice_target = Some(MinionSlot::Board(target_after_insert));
    let count = unit.golden_mult();
    for _ in 0..count {
        let mut opts = draw_magnetic_mechs(state, pool, rng);
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
            opt.discover_callback = Some(ID);
            opt.pending = target_after_insert as u32;
        }
        state.push_discover(opts);
    }
}

pub fn on_chosen(state: &mut TavernState, chosen: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    let target_pos = state
        .choice_target()
        .or_else(|| ((chosen.pending as usize) < state.board.len()).then_some(chosen.pending as usize));
    let Some(pos) = target_pos else {
        return;
    };
    let mut mag = chosen.clone();
    mag.pending = 0;
    cards::magnetize(state, &mut mag, pos, pool, rng);
}
