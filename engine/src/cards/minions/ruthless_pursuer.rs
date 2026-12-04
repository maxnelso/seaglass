//! `Ruthless Pursuer` (`BG37_232`) — Tier 3 Pirate (`4/3`).
//! When you sell this, Refresh the Tavern with two (`four` if Golden) extra Bounties that cost (1).

use crate::cards::{spells, tokens, CardTemplate};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState, MAX_SHOP_SIZE};

pub const ID: CardId = 360;
pub const NAME: &str = "Ruthless Pursuer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 3, 3)
        .with_tribe(Tribe::Pirate)
        .on_sell(on_sell)
}

pub fn on_sell(state: &mut TavernState, sold: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    state.refresh_shop_free(pool, rng);
    let count = 2 * sold.golden_mult() as usize;
    for _ in 0..count {
        if state.shop.len() >= MAX_SHOP_SIZE {
            let drawn = |u: &Unit| !u.is_spell && u.card_id != tokens::TOKEN_DEMON_FODDER;
            if let Some(idx) = state.shop.iter().rposition(drawn) {
                let minion = state.shop.remove(idx);
                pool.return_unit(&minion);
            } else {
                break;
            }
        }
        let mut bounty = spells::draw_random_bounty(rng);
        bounty.shop_cost_discount = 1;
        state.shop.push(bounty);
    }
}
