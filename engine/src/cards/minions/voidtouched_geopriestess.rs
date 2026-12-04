//! `Voidtouched Geopriestess` (`BG37_034`) — Tier 5 Quilboar (`5/7`).
//!
//! Whenever a friendly minion gains a Bonus Keyword, this plays 2 (`4` if Golden) Blood Gems on
//! all your minions.

use crate::cards::{self, BoardCtx, CardTemplate};
use crate::events::Event;
use crate::model::{CardId, Keyword, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 579;
pub const NAME: &str = "Voidtouched Geopriestess";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 7, 5)
        .with_tribe(Tribe::Quilboar)
        .on_bonus_keyword_gained(on_bonus_keyword_gained)
        .on_combat_bonus_keyword_gained(on_combat_bonus_keyword_gained)
}

pub fn on_bonus_keyword_gained(
    state: &mut TavernState,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let gems = (2 * state.board[self_idx].golden_mult()) as u32;
    for u in &mut state.board {
        u.play_blood_gems(gems, &state.auras);
    }
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}

pub fn on_combat_bonus_keyword_gained(
    ctx: &mut BoardCtx<'_>,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
) {
    let gems = (2 * ctx.board[self_idx].golden_mult()) as u32;
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health > 0 {
            let (atk_delta, hp_delta) = cards::play_blood_gems_on_board_unit(
                ctx.board,
                idx,
                gems,
                ctx.auras,
                ctx.in_combat,
            );
            if atk_delta != 0 || hp_delta != 0 {
                let u = &ctx.board[idx];
                ctx.events.push(Event::StatBuff {
                    side: ctx.side,
                    unit: u.id,
                    atk_delta,
                    hp_delta,
                    attack: u.attack,
                    health: u.health,
                    reason: NAME,
                });
            }
        }
    }
    cards::resolve_pending_effects(ctx.board, ctx.auras, ctx.rng);
}
