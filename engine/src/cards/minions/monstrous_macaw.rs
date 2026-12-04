//! `Monstrous Macaw` (`BGS_078`) — Tier 3 Beast (`4/3`).
//! **Rally:** Trigger your left-most Deathrattle (`twice` if Golden) (except this minion's).

use crate::cards::{self, BoardCtx, CardTemplate, Passive, RallyCtx};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 355;
pub const NAME: &str = "Monstrous Macaw";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 3, 3)
        .with_tribe(Tribe::Beast)
        .on_combat_start(|u| u.stacks = 0)
        .on_rally(on_rally)
        .on_after_friendly_rally(after_friendly_rally)
}

/// Mark that this Macaw's Rally fired so [`after_friendly_rally`] resolves its Deathrattle
/// trigger with full [`BoardCtx`] access (in combat and in the Tavern via `Sky-hatch Runaway`).
pub fn on_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    ctx.board[ctx.attacker_pos].stacks += 1;
    Vec::new()
}

pub fn after_friendly_rally(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let pending = std::mem::take(&mut ctx.board[self_idx].stacks);
    if pending <= 0 {
        return;
    }
    let self_id = ctx.board[self_idx].id;
    let triggers = pending * ctx.board[self_idx].golden_mult();
    let dr_mult = 1 + cards::board_passive(ctx.board, Passive::ExtraDeathrattles);
    for _ in 0..triggers {
        let Some(dr_idx) = ctx.board.iter().position(|u| {
            u.id != self_id
                && u.health > 0
                && (cards::has_deathrattle(u) || !u.temp_extra_deathrattles.is_empty())
        }) else {
            break;
        };
        let dr_unit = ctx.board[dr_idx].clone();
        ctx.cursor = dr_idx + 1;
        let extra = if ctx.in_combat {
            crate::trinkets::extra_deathrattles(ctx.auras, &dr_unit)
        } else {
            0
        };
        for _ in 0..dr_mult + extra {
            cards::on_deathrattle(&dr_unit, ctx);
        }
    }
}
