//! `Nonchalant Napper` (`BG37_006`) — Tier 5 Demon (`6/5`).
//!
//! **Resilient**. Whenever this is attacked, get a (`2` if Golden) random Tavern spell(s).

use crate::cards::{spells, BoardCtx, CardTemplate};
use crate::model::{CardId, Keyword, Tribe};

pub const ID: CardId = 568;
pub const NAME: &str = "Nonchalant Napper";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 5, 5)
        .with_tribe(Tribe::Demon)
        .with_keyword(Keyword::Resilient)
        .on_attacked(on_attacked)
}

pub fn on_attacked(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let count = ctx.board[self_idx].golden_mult();
    let max_tier = ctx.hero_tier.max(1).min(6);
    for _ in 0..count {
        if ctx.hand.len() >= 10 {
            break;
        }
        let spell = spells::draw_random_tavern_spell(max_tier, ctx.rng);
        ctx.add_to_hand(spell);
    }
}
