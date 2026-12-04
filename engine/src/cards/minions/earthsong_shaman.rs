//! `Earthsong Shaman` (`BG35_431`) — Tier 6 Quilboar (`4/5`, Windfury).
//!
//! **Windfury.** At the end of your turn, this plays a (`2` if Golden) **Blood Gem(s)** on your
//! minions. Repeat for each **Bonus Keyword** this has.

use crate::cards::{self, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, BONUS_KEYWORDS};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 637;
pub const NAME: &str = "Earthsong Shaman";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 4, 5, 6)
        .with_tribe(Tribe::Quilboar)
        .with_keyword(Keyword::Windfury)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, rng: &mut Rng) {
    let shaman = &state.board[self_idx];
    let kw_count = BONUS_KEYWORDS
        .iter()
        .filter(|&&kw| shaman.has_keyword(kw))
        .count() as u32;
    let gems = (1 + kw_count) * shaman.golden_mult() as u32;
    for u in &mut state.board {
        u.play_blood_gems(gems, &state.auras);
    }
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}
