//! `Defense Mechanism` (`BG37_182`) — Tier 5 Mech (`3/10`).
//!
//! **Taunt**. Whenever this is attacked, give a (`2` if Golden) different friendly minion(s)
//! **Divine Shield**.

use crate::cards::{self, BoardCtx, CardTemplate};
use crate::model::{CardId, Keyword, Tribe};

pub const ID: CardId = 555;
pub const NAME: &str = "Defense Mechanism";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 10, 5)
        .with_tribe(Tribe::Mech)
        .with_keyword(Keyword::Taunt)
        .on_attacked(on_attacked)
}

pub fn on_attacked(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let count = ctx.board[self_idx].golden_mult() as usize;
    let mut candidates: Vec<usize> = ctx
        .board
        .iter()
        .enumerate()
        .filter(|&(i, u)| i != self_idx && u.health > 0 && !u.divine_shield)
        .map(|(i, _)| i)
        .collect();
    let mut picked_ids = Vec::with_capacity(count);
    for _ in 0..count {
        if candidates.is_empty() {
            break;
        }
        let pick = if candidates.len() == 1 {
            0
        } else {
            ctx.rng.below(candidates.len())
        };
        let idx = candidates.remove(pick);
        picked_ids.push(ctx.board[idx].id);
    }
    for tid in picked_ids {
        if let Some(pos) = ctx.board.iter().position(|u| u.id == tid && u.health > 0) {
            cards::grant_combat_keyword(ctx, pos, Keyword::DivineShield);
        }
    }
}
