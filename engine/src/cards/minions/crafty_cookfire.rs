//! `Crafty Cookfire` (`BG37_886`) — Tier 4 Elemental (`7/7`).
//!
//! **Mission:** Once friendly minions gain **Bonus Keywords** 8 times, get an (`two` if Golden)
//! `Elemental of Surprise`(s).

use crate::cards::{self, minions, BoardCtx, CardFlags, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, TavernState};

pub const ID: CardId = 464;
pub const NAME: &str = "Crafty Cookfire";
pub const KEYWORD_THRESHOLD: i32 = 8;

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 7, 7, 4)
        .with_tribe(Tribe::Elemental)
        .with_flags(CardFlags::MISSION)
        .on_bonus_keyword_gained(on_tavern_bonus_keyword)
        .on_combat_bonus_keyword_gained(on_combat_bonus_keyword)
        .on_post_combat(on_post_combat)
}

pub fn on_tavern_bonus_keyword(
    state: &mut TavernState,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    let unit = &mut state.board[self_idx];
    if unit.threshold_triggered {
        return;
    }
    unit.counter += 1;
    if unit.counter < KEYWORD_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let count = unit.golden_mult();
    for _ in 0..count {
        if let Some(tmpl) = cards::template(minions::elemental_of_surprise::ID) {
            state.add_to_hand(tmpl.instantiate());
        }
    }
}

pub fn on_combat_bonus_keyword(
    ctx: &mut BoardCtx<'_>,
    self_idx: usize,
    _target_idx: usize,
    _kw: Keyword,
) {
    let unit = &mut ctx.board[self_idx];
    if unit.threshold_triggered {
        return;
    }
    unit.counter += 1;
    if unit.counter < KEYWORD_THRESHOLD {
        return;
    }
    unit.threshold_triggered = true;
    let count = unit.golden_mult();
    for _ in 0..count {
        if let Some(tmpl) = cards::template(minions::elemental_of_surprise::ID) {
            ctx.add_to_hand(tmpl.instantiate());
        }
    }
}

pub fn on_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}
