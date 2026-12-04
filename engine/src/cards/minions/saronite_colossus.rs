//! `Saronite Colossus` (`BG37_039`) — Tier 4 Undead (`4/6`).
//!
//! Whenever you would summon an excess minion, give your highest-Health minion `+10/+10`
//! (`+20/+20` if Golden).

use crate::cards::{BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 476;
pub const NAME: &str = "Saronite Colossus";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 6, 4)
        .with_tribe(Tribe::Undead)
        .on_excess_summon(on_excess_summon)
}

pub fn on_excess_summon(ctx: &mut BoardCtx<'_>, self_idx: usize, _excess: &Unit) {
    let mut best_hp = i32::MIN;
    let mut candidates = Vec::new();
    for (idx, u) in ctx.board.iter().enumerate() {
        if ctx.in_combat && u.health <= 0 {
            continue;
        }
        if u.health > best_hp {
            best_hp = u.health;
            candidates.clear();
            candidates.push(idx);
        } else if u.health == best_hp {
            candidates.push(idx);
        }
    }
    if candidates.is_empty() {
        return;
    }
    let target = if candidates.len() == 1 {
        candidates[0]
    } else {
        candidates[ctx.rng.below(candidates.len())]
    };
    let buff = 10 * ctx.board[self_idx].golden_mult();
    ctx.buff_unit(target, buff, buff, NAME);
}
