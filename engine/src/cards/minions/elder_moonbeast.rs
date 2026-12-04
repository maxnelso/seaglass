//! `Elder Moonbeast` (`BG37_328`) — Tier 6 Beast (`9/9`).
//!
//! Whenever you cast a spell on this, give your Beasts `+2/+2` (`+4/+4` if Golden) this game
//! (wherever they are).

use crate::cards::CardTemplate;
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 638;
pub const NAME: &str = "Elder Moonbeast";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 9, 9, 6)
        .with_tribe(Tribe::Beast)
        .on_after_targeted_spell(after_targeted_spell)
}

pub fn after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if target != MinionSlot::Board(self_idx) {
        return;
    }
    let delta = 2 * state.board[self_idx].golden_mult();
    state.auras.beast_bonus_atk += delta;
    state.auras.beast_bonus_hp += delta;
    state.sync_all_auras();
}
