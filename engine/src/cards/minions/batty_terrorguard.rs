//! `Batty Terrorguard` (`BG31_871`) — Tier 6 Demon (`6/2`).
//!
//! After you cast a Tavern spell, another friendly Demon consumes a minion in the Tavern to gain
//! its (`double` its if Golden) stats.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 633;
pub const NAME: &str = "Batty Terrorguard";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 2, 6)
        .with_tribe(Tribe::Demon)
        .on_spell_cast(on_spell_cast)
}

pub fn on_spell_cast(state: &mut TavernState, self_idx: usize, pool: &mut CardPool, rng: &mut Rng) {
    let other_demons: Vec<usize> = state
        .board
        .iter()
        .enumerate()
        .filter(|&(i, u)| i != self_idx && u.tribe.matches(Tribe::Demon))
        .map(|(i, _)| i)
        .collect();
    if other_demons.is_empty() {
        return;
    }
    let shop_minions: Vec<usize> = state
        .shop
        .iter()
        .enumerate()
        .filter(|(_, u)| !u.is_spell)
        .map(|(i, _)| i)
        .collect();
    if shop_minions.is_empty() {
        return;
    }
    let d_idx = if other_demons.len() == 1 {
        other_demons[0]
    } else {
        other_demons[rng.below(other_demons.len())]
    };
    let s_idx = if shop_minions.len() == 1 {
        shop_minions[0]
    } else {
        shop_minions[rng.below(shop_minions.len())]
    };
    let consumed = state.shop.remove(s_idx);
    pool.return_unit(&consumed);
    let mult = state.board[self_idx].golden_mult();
    state.board[d_idx].add_stats(consumed.attack * mult, consumed.health * mult);
    crate::trinkets::after_consume(state, MinionSlot::Board(d_idx), &consumed);
}
