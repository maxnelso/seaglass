//! `Ossifier` (`BG37_110`) — Tier 4 Undead (`4/4`).
//!
//! Whenever you cast a spell on this, summon a (`two` if Golden) `1/1` Skeleton(s).
//! *(3 times per turn.)*

use crate::cards::{tokens, BoardCtx, CardTemplate};
use crate::model::{CardId, Side, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 472;
pub const NAME: &str = "Ossifier";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 4)
        .with_tribe(Tribe::Undead)
        .on_reset_turn_charges(|u| u.charges = 3)
        .on_after_targeted_spell(after_targeted_spell)
}

pub fn after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    if target != MinionSlot::Board(self_idx) {
        return;
    }
    if state.board[self_idx].charges == 0 {
        return;
    }
    state.board[self_idx].charges -= 1;
    let count = state.board[self_idx].golden_mult();
    let mut hand_summoned: Vec<bool> = state.hand.iter().map(|u| u.is_locked()).collect();
    let mut hand_given_by = vec![None; state.hand.len()];
    let mut beast_bonus_atk = 0;
    let mut pending_attacks = Vec::new();
    let mut dead = Vec::new();
    let mut next_id = 10_000u32;
    let mut events = Vec::new();
    let mut ctx = BoardCtx {
        side: Side::A,
        in_combat: false,
        board: &mut state.board,
        start_board: &[],
        teammate_board: &[],
        cursor: self_idx + 1,
        reserved_slots: usize::from(state.play_slot.is_some()),
        auras: &mut state.auras,
        hand: &mut state.hand,
        hand_summoned: &mut hand_summoned,
        hand_given_by: &mut hand_given_by,
        dead_aberrations: &[],
        dead: &mut dead,
        beast_bonus_atk: &mut beast_bonus_atk,
        hero_tier: state.tavern_tier,
        pending_attacks: &mut pending_attacks,
        destroys: Vec::new(),
        waiting: Vec::new(),
        deity_return_to_sleep: false,
        highest_hp_enemy_damage: Vec::new(),
        next_id: &mut next_id,
        rng,
        events: &mut events,
    };
    for _ in 0..count {
        let skel = tokens::make_skeleton(false, ctx.auras);
        ctx.summon_as(0, skel, NAME);
    }
    state.check_and_resolve_triple(tokens::TOKEN_SKELETON);
}
