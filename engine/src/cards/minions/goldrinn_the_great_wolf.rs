//! `Goldrinn, the Great Wolf` (`BGS_018`) — Tier 6 Beast (`5/5`).
//!
//! Deathrattle: Your Beasts have `+5/+5` (`+10/+10` if Golden) this game (wherever they are).

use crate::cards::{CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 524;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, "Goldrinn, the Great Wolf", 5, 5, 6)
        .with_tribe(Tribe::Beast)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let bonus = if dying.is_golden { 10 } else { 5 };
    ctx.auras.beast_bonus_atk += bonus;
    ctx.auras.beast_bonus_hp += bonus;
}
