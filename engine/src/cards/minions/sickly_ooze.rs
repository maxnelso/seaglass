//! `Sickly Ooze` (`BG37_521`) — Tier 3 Aberration (`2/4`).
//! **Rally:** Get a (`2` if Golden) `Growing Ooze`(s).

use crate::cards::{tokens, CardTemplate};
use crate::model::{CardId, Tribe, Unit};

pub const ID: CardId = 361;
pub const NAME: &str = "Sickly Ooze";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 2, 4, 3)
        .with_tribe(Tribe::Aberration)
        .on_rally(|c| {
            on_rally(&c.board[c.attacker_pos], c.generated_hand);
            Vec::new()
        })
}

pub fn on_rally(attacker: &Unit, generated_hand: &mut Vec<Unit>) {
    for _ in 0..attacker.golden_mult() {
        generated_hand.push(tokens::make_growing_ooze());
    }
}
