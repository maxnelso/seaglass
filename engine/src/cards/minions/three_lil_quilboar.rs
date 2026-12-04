//! `Three Lil' Quilboar` (`BG26_867`) — Tier 5 Quilboar (`3/3`).
//!
//! **Deathrattle:** This plays 3 (`6` if Golden) Blood Gems on all your Quilboar.

use crate::cards::{self, CardTemplate, DeathrattleContext};
use crate::events::Event;
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 575;
pub const NAME: &str = "Three Lil' Quilboar";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 3, 5)
        .with_tribe(Tribe::Quilboar)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let gems = (3 * dying.golden_mult()) as u32;
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health > 0 && ctx.board[idx].tribe.matches(Tribe::Quilboar) {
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
