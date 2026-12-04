//! `Free Travel Winner` (`BG30_103`) — Tier 2 Neutral (`2/2`).
//! **Mission:** Once this minion survives combat, get a (`2` if Golden) Triple Reward(s).

use crate::cards::{tokens, CardFlags, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::tavern::TavernState;

pub const ID: CardId = 239;
pub const NAME: &str = "Free Travel Winner";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 2, 2)
        .with_tribe(Tribe::None)
        .with_flags(CardFlags::MISSION)
        .on_after_combat_survived(on_after_combat_survived)
}

pub fn on_after_combat_survived(state: &mut TavernState, self_idx: usize) {
    if state.board[self_idx].threshold_triggered {
        return;
    }
    state.board[self_idx].threshold_triggered = true;
    let mult = state.board[self_idx].golden_mult();
    let tier = state.tavern_tier;
    for _ in 0..mult {
        state.add_to_hand(tokens::make_triple_reward(tier));
    }
}
