//! `Tichondrius` (`BG26_523`) — Tier 6 Demon (`4/8`).
//!
//! After your hero takes damage, give your Demons `+2/+2` (`+4/+4` if Golden).
//! At the end of your turn, improve this.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 550;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, "Tichondrius", 4, 8, 6)
        .with_tribe(Tribe::Demon)
        .on_hero_damage(on_hero_damage)
        .on_end_of_turn(on_end_turn)
}

pub fn on_hero_damage(state: &mut TavernState, self_idx: usize, _amount: i32) {
    let unit = &state.board[self_idx];
    let buff = (2 + unit.stacks) * unit.golden_mult();
    for u in state
        .board
        .iter_mut()
        .filter(|u| u.tribe.matches(Tribe::Demon))
    {
        u.add_stats(buff, buff);
    }
}

pub fn on_end_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    state.board[self_idx].stacks += 1;
}
