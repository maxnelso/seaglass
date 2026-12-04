//! `Prototype Builder` (`BG37_018`) — Tier 3 Mech (`1/1`).
//! Once you have space each combat, summon an (`a Golden` if Golden) `Ancestral Automaton`.
//! Give it this minion's Bonus Keywords.

use crate::cards::{self, BoardCtx, CardTemplate};
use crate::combat::MAX_BOARD_SIZE;
use crate::model::{CardId, Keyword, Tribe, Unit, BONUS_KEYWORDS};

pub const ID: CardId = 358;
pub const NAME: &str = "Prototype Builder";
pub const ANCESTRAL_AUTOMATON_ID: CardId = 237;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 1, 3)
        .with_tribe(Tribe::Mech)
        .on_reset_turn_charges(reset_charges)
        .on_combat_start(reset_charges)
        .on_combat_checkpoint(on_combat_checkpoint)
}

pub fn reset_charges(unit: &mut Unit) {
    unit.charges = 1;
}

pub fn on_combat_checkpoint(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    if !ctx.in_combat || ctx.board[self_idx].charges == 0 || ctx.board.len() >= MAX_BOARD_SIZE {
        return;
    }
    ctx.board[self_idx].charges = 0;
    let source_id = ctx.board[self_idx].id;
    let is_golden = ctx.board[self_idx].is_golden;
    let bonus_kws: Vec<Keyword> = BONUS_KEYWORDS
        .iter()
        .copied()
        .filter(|&kw| ctx.board[self_idx].has_keyword(kw))
        .collect();

    let mut automaton = cards::template(ANCESTRAL_AUTOMATON_ID)
        .map(|t| t.instantiate())
        .unwrap_or_else(|| {
            Unit::new("Ancestral Automaton", 3, 4)
                .with_card_id(ANCESTRAL_AUTOMATON_ID)
                .with_tavern_tier(2)
                .with_tribe(Tribe::Mech)
        });
    if is_golden {
        automaton.make_golden();
    }
    ctx.cursor = self_idx + 1;
    if let Some(slot) = ctx.summon_as(source_id, automaton, NAME) {
        for kw in bonus_kws {
            cards::grant_combat_keyword(ctx, slot, kw);
        }
    }
}
