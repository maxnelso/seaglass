//! `Shackled Shade` (`BG37_876`) — Tier 5 Undead (`4/8`).
//!
//! Whenever a friendly **Deathrattle** minion dies, your Undead have `+2` (`+4` if Golden) Attack
//! this game (wherever they are).

use crate::cards::{self, BoardCtx, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 572;
pub const NAME: &str = "Shackled Shade";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 8, 5)
        .with_tribe(Tribe::Undead)
        .on_friendly_death(on_friendly_death)
}

pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, dying: &Unit) {
    if !cards::has_deathrattle(dying) && dying.temp_extra_deathrattles.is_empty() {
        return;
    }
    let bonus = 2 * ctx.board[self_idx].golden_mult();
    ctx.auras.undead_bonus_attack += bonus;
}
