//! `Effusive Dancer` (`BG37_016`) — Tier 4 Elemental (`4/4`).
//!
//! **Battlecry** and **Deathrattle:** Get a (`2` if Golden) random **Elemental Invocation**(s).

use crate::cards::{spells, CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::TavernState;

pub const ID: CardId = 469;
pub const NAME: &str = "Effusive Dancer";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 4, 4)
        .with_tribe(Tribe::Elemental)
        .on_battlecry(|state, unit, _, _, rng| on_battlecry(state, unit, rng))
        .on_deathrattle(on_deathrattle)
}

pub fn on_battlecry(state: &mut TavernState, unit: &Unit, rng: &mut Rng) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::draw_random_elemental_invocation(rng));
    }
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for _ in 0..dying.golden_mult() {
        let spell = spells::draw_random_elemental_invocation(ctx.rng);
        ctx.add_to_hand(spell);
    }
}
