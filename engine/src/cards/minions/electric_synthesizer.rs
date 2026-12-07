//! `Electric Synthesizer` (`BG26_963`) — Tier 2 Dragon (`3/4`).
//! **Battlecry and Start of Combat:** Give your other Dragons `+1/+1` (`+2/+2` if Golden).

use crate::cards::CardTemplate;
use crate::events::Event;
use crate::model::{CardId, Side, Tribe, Unit, UnitId};
use crate::tavern::TavernState;

pub const ID: CardId = 208;
pub const NAME: &str = "Electric Synthesizer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 4, 2)
        .with_tribe(Tribe::Dragon)
        .on_battlecry(|state, unit, board_pos, _, _| on_battlecry(state, unit, board_pos))
        .on_start_of_combat(|c, id, is_golden| {
            on_start_of_combat(c.side, c.board, id, is_golden, c.events)
        })
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, board_pos: usize) {
    let delta = if unit.is_golden { 2 } else { 1 };
    let self_pos = state.play_slot.is_none().then_some(board_pos);
    for (i, other) in state.board.iter_mut().enumerate() {
        if Some(i) != self_pos && other.tribe.matches(Tribe::Dragon) {
            other.add_stats(delta, delta);
        }
    }
}

pub fn on_start_of_combat(
    side: Side,
    board: &mut [Unit],
    source_id: UnitId,
    is_golden: bool,
    events: &mut Vec<Event>,
) {
    let delta = if is_golden { 2 } else { 1 };
    for idx in 0..board.len() {
        if board[idx].id != source_id && board[idx].tribe.matches(Tribe::Dragon) {
            crate::cards::buff_board_unit(
                side,
                board,
                idx,
                delta,
                delta,
                "StartOfCombat",
                true,
                events,
            );
        }
    }
}
