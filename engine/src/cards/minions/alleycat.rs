//! `Alleycat` (`BG_CFM_315`) — Tier 1 Beast (`1/1`).
//! **Battlecry:** Summon a `1/1` (`2/2` if Golden) Cat.

use crate::cards::{self, tokens, CardTemplate};
use crate::combat::MAX_BOARD_SIZE;
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::TavernState;

pub const ID: CardId = 122;
pub const NAME: &str = "Alleycat";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 1, 1, 1)
        .with_tribe(Tribe::Beast)
        .on_battlecry(|state, unit, board_pos, _, rng| on_battlecry(state, unit, board_pos, rng))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, board_pos: usize, rng: &mut Rng) {
    let mut cat = tokens::make_tabbycat(unit.is_golden);
    let reserved = usize::from(state.play_slot.is_some());
    if state.board.len() + reserved >= MAX_BOARD_SIZE {
        cards::on_tavern_excess_summon(state, &cat, rng);
        return;
    }
    let insert_pos = match state.play_slot {
        Some(slot) => slot.min(state.board.len()),
        None => (board_pos + 1).min(state.board.len()),
    };
    state.apply_global_unit_auras(&mut cat);
    state.board.insert(insert_pos, cat);
    cards::on_tavern_summon(&mut state.board, &mut state.auras, insert_pos);
}
