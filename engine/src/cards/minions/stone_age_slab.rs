//! `Stone Age Slab` (`BG34_950`) — Tier 7 Elemental (`10/10`).
//!
//! **Activate (0):** Give the next minion you buy this turn `+20/+20` and double (`triple` if
//! Golden) its stats.

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe, Unit};
use crate::tavern::TavernState;

pub const ID: CardId = 711;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, "Stone Age Slab", 10, 10, 7)
        .with_tribe(Tribe::Elemental)
        .with_activate_cost(0)
        .on_activate(|state, source_pos, _, _, _| {
            state.board[source_pos].charges += 1;
        })
        .on_reset_turn_charges(|u| u.charges = 0)
        .on_minion_bought(on_minion_bought)
}

pub fn on_minion_bought(state: &mut TavernState, self_idx: usize, bought: &mut Unit) {
    let slab = &mut state.board[self_idx];
    if slab.charges == 0 {
        return;
    }
    slab.charges -= 1;
    let mult = if slab.is_golden { 3 } else { 2 };
    bought.add_stats(20, 20);
    let extra_atk = bought.attack.max(0) * (mult - 1);
    let extra_hp = bought.health.max(0) * (mult - 1);
    bought.add_stats(extra_atk, extra_hp);
}
