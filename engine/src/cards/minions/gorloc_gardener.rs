//! `Gorloc Gardener` (`BG37_022`) — Tier 5 Murloc (`4/6`).
//!
//! After you play 3 minions, get a (`two` if Golden) random Tier 3 Tavern spell(s).

use crate::cards::{spells, CardTemplate, Played};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 561;
pub const NAME: &str = "Gorloc Gardener";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 6, 5)
        .with_tribe(Tribe::Murloc)
        .on_after_friendly_play(after_friendly_play)
}

pub fn after_friendly_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    if !played.from_hand {
        return;
    }
    let gardener = &mut state.board[self_idx];
    gardener.counter += 1;
    if gardener.counter < 3 {
        return;
    }
    gardener.counter -= 3;
    let count = gardener.golden_mult();
    let pool_spells: Vec<Unit> = spells::tier3_spells()
        .into_iter()
        .filter(|s| spells::is_pool_tavern_spell(s.card_id))
        .collect();
    if pool_spells.is_empty() {
        return;
    }
    for _ in 0..count {
        if state.hand.len() >= 10 {
            break;
        }
        let pick = rng.below(pool_spells.len());
        state.add_to_hand(pool_spells[pick].clone());
    }
}
