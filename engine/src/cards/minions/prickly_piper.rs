//! `Prickly Piper` (`BG26_160`) — Tier 3 Quilboar (`5/1`).
//! **Deathrattle:** Your Blood Gems give an extra `+1` (`+2` if Golden) Attack this game.

use crate::cards::{CardTemplate, DeathrattleContext};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 357;
pub const NAME: &str = "Prickly Piper";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 5, 1, 3)
        .with_tribe(Tribe::Quilboar)
        .on_deathrattle(on_deathrattle)
}

pub fn on_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    ctx.auras.blood_gem_bonus_atk += dying.golden_mult();
}
