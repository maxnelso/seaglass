//! `Squirky` (`BG37_862`) — Tier 3 Murloc (`4/3`).
//! **Activate (0):** Choose a Tavern spell in your hand that gives stats. It gives an extra `+3/+3` (`+6/+6` if Golden).

use crate::cards::{spells, ActivateTargetKind, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 362;
pub const NAME: &str = "Squirky";
pub const ACTIVATE_COST: u32 = 0;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 3, 3)
        .with_tribe(Tribe::Murloc)
        .with_activate_cost(ACTIVATE_COST)
        .with_activate_target(ActivateTargetKind::HandCard)
        .on_activate(on_activate)
}

pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let Some(hand_idx) = target_pos else {
        return;
    };
    if hand_idx >= state.hand.len() {
        return;
    }
    let card = &state.hand[hand_idx];
    if !card.is_spell || !spells::is_tavern_spell(card.card_id) {
        return;
    }
    let bonus = 3 * state.board[source_pos].golden_mult();
    state.hand[hand_idx].spell_extra_atk += bonus;
    state.hand[hand_idx].spell_extra_hp += bonus;
}
