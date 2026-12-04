//! `Obsessive Artisan` (`BG37_001`) — Tier 2 Neutral (`4/4`).
//! **Mission:** Buy 5 cards to **Discover** a (`two` if Golden) Tier 4 minion(s).

use crate::cards::{CardFlags, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 244;
pub const NAME: &str = "Obsessive Artisan";
pub const BUY_THRESHOLD: i32 = 5;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 2)
        .with_tribe(Tribe::None)
        .with_flags(CardFlags::MISSION)
        .on_after_buy(after_buy)
}

pub fn after_buy(
    state: &mut TavernState,
    self_idx: usize,
    _: &Unit,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let unit = &mut state.board[self_idx];
    if unit.threshold_triggered {
        return;
    }
    unit.counter += 1;
    if unit.counter < BUY_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let count = unit.golden_mult();
    for _ in 0..count {
        let mut opts = pool.draw_discover_options(4, 3, rng);
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
        }
        state.push_discover(opts);
    }
}
