//! `Bloodsnout Warlord` (`BG33_884`) — Tier 6 Quilboar (`5/5`).
//!
//! Whenever a friendly **Rally** minion attacks, this plays 3 (`6` if Golden) **Blood Gems** on
//! all your minions.

use crate::cards::{self, BoardCtx, CardTemplate};
use crate::events::Event;
use crate::model::{CardId, Tribe};

pub const ID: CardId = 634;
pub const NAME: &str = "Bloodsnout Warlord";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 6)
        .with_tribe(Tribe::Quilboar)
        .on_after_friendly_rally(after_friendly_rally)
}

pub fn after_friendly_rally(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let gems = 3 * ctx.board[self_idx].golden_mult() as u32;
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health <= 0 {
            continue;
        }
        let (atk_delta, hp_delta) =
            cards::play_blood_gems_on_board_unit(ctx.board, idx, gems, ctx.auras, ctx.in_combat);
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
    cards::resolve_pending_effects(ctx.board, ctx.auras, ctx.rng);
}
