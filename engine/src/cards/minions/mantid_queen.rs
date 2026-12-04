//! `Mantid Queen` (`BG22_402`) — Tier 6 Neutral (`5/5`, Venomous).
//!
//! **Venomous.** **Start of Combat:** For each of your minion types, gain `+5/+5` and a random
//! **Bonus Keyword** (`twice` if Golden).

use crate::cards::{self, BoardCtx, CardTemplate};
use crate::model::{CardId, Keyword, UnitId, BONUS_KEYWORDS};
use crate::types::menagerie_type_count;

pub const ID: CardId = 642;
pub const NAME: &str = "Mantid Queen";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 5, 6)
        .with_keyword(Keyword::Venomous)
        .on_start_of_combat(on_start_of_combat)
}

pub fn on_start_of_combat(ctx: &mut BoardCtx<'_>, source_id: UnitId, is_golden: bool) {
    if !ctx.board.iter().any(|u| u.id == source_id && u.health > 0) {
        return;
    }
    let types = menagerie_type_count(ctx.board);
    let mult = if is_golden { 2 } else { 1 };
    let triggers = types * mult;
    for _ in 0..triggers {
        let Some(pos) = ctx
            .board
            .iter()
            .position(|u| u.id == source_id && u.health > 0)
        else {
            return;
        };
        ctx.buff_unit(pos, 5, 5, NAME);
        let missing: Vec<Keyword> = BONUS_KEYWORDS
            .iter()
            .copied()
            .filter(|&kw| !ctx.board[pos].has_keyword(kw))
            .collect();
        if !missing.is_empty() {
            let kw = if missing.len() == 1 {
                missing[0]
            } else {
                missing[ctx.rng.below(missing.len())]
            };
            cards::grant_combat_keyword(ctx, pos, kw);
        }
    }
}
