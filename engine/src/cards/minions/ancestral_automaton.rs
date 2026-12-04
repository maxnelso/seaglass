//! `Ancestral Automaton` (`BG_TTN_401`) — Tier 2 Mech (`3/4`).
//! Has `+3/+2` (`+6/+4` if Golden) for each other `Ancestral Automaton` you've summoned this game *(wherever this is)*.

use crate::cards::CardTemplate;
use crate::model::{CardId, PlayerAuras, Tribe, Unit};

pub const ID: CardId = 237;
pub const NAME: &str = "Ancestral Automaton";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 3, 4, 2)
        .with_tribe(Tribe::Mech)
        .on_summoned_self(on_summoned_self)
        .on_aura_bonus(aura_bonus)
}

/// Count this summon towards every `Ancestral Automaton`'s aura.
pub fn on_summoned_self(_unit: &mut Unit, auras: &mut PlayerAuras, _in_combat: bool) {
    auras.add_counter(ID, 1);
}

/// `+3/+2` (`+6/+4` if Golden) for each other `Ancestral Automaton` summoned this game.
pub fn aura_bonus(unit: &Unit, auras: &PlayerAuras) -> (i32, i32) {
    let others = (auras.counter(ID) - 1).max(0);
    let mult = unit.golden_mult();
    (3 * mult * others, 2 * mult * others)
}
