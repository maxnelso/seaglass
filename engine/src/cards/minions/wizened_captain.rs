//! `Wizened Captain` (`BG33_826`) — Tier 6 Pirate (`6/6`).
//!
//! Whenever you cast a Tavern spell, give your Pirates `+3/+2` (`twice` if Golden).
//!
//! It also reacts to the Tavern spells your minions cast in combat (`Runic Arcanist`, `Crimson
//! Vindicator`; `docs/combat.md` §2), before each takes effect: those stats are for that combat
//! only.

use crate::cards::{CardTemplate, CombatCastCtx};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 647;
pub const NAME: &str = "Wizened Captain";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 6, 6)
        .with_tribe(Tribe::Pirate)
        .on_spell_cast(on_spell_cast)
        .on_combat_spell_cast(on_combat_spell_cast)
}

pub fn on_spell_cast(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let times = state.board[self_idx].golden_mult();
    for _ in 0..times {
        for u in state
            .board
            .iter_mut()
            .filter(|u| u.tribe.matches(Tribe::Pirate))
        {
            u.add_stats(3, 2);
        }
    }
}

pub fn on_combat_spell_cast(ctx: &mut CombatCastCtx<'_>, self_idx: usize) {
    let times = ctx.board[self_idx].golden_mult();
    for _ in 0..times {
        for idx in 0..ctx.board.len() {
            if ctx.board[idx].health > 0 && ctx.board[idx].tribe.matches(Tribe::Pirate) {
                ctx.buff_unit(idx, 3, 2, NAME);
            }
        }
    }
}
