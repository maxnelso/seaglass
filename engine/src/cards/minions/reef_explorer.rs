//! `Reef Explorer` (`BG23_016`) — Tier 4 Neutral (`3/3`).
//!
//! **Battlecry:** **Discover** a (`2` if Golden) minion(s) of a type you don't control.

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Tribe, Unit, LOBBY_TRIBES};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 475;
pub const NAME: &str = "Reef Explorer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 3, 4)
        .with_tribe(Tribe::None)
        .on_battlecry(|state, unit, _, pool, rng| on_battlecry(state, unit, pool, rng))
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    let controlled: Vec<Tribe> = LOBBY_TRIBES
        .into_iter()
        .filter(|&t| state.board.iter().any(|u| u.tribe.matches(t)))
        .collect();
    let uncontrolled: Vec<Tribe> = LOBBY_TRIBES
        .into_iter()
        .filter(|&t| pool.lobby_has(t) && !controlled.contains(&t))
        .collect();
    let count = unit.golden_mult();
    for _ in 0..count {
        let mut opts = if uncontrolled.is_empty() {
            pool.draw_discover_filtered(state.tavern_tier, 3, |_| true, rng)
        } else {
            let strict = pool.draw_discover_filtered(
                state.tavern_tier,
                3,
                |cid| {
                    cards::template(cid).is_some_and(|t| {
                        t.tribe != Tribe::None
                            && uncontrolled.iter().any(|&u| t.tribe.matches(u))
                            && !controlled.iter().any(|&c| t.tribe.matches(c))
                    })
                },
                rng,
            );
            if strict.is_empty() {
                pool.draw_discover_filtered(
                    state.tavern_tier,
                    3,
                    |cid| {
                        cards::template(cid).is_some_and(|t| {
                            t.tribe != Tribe::None
                                && uncontrolled.iter().any(|&u| t.tribe.matches(u))
                        })
                    },
                    rng,
                )
            } else {
                strict
            }
        };
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
        }
        state.push_discover(opts);
    }
}
