//! `Bloodfin Scholar` (`BG37_023`) — Tier 5 Murloc (`6/8`).
//!
//! At the end of your turn, cast a copy of the left-most Tavern spell in your hand (`twice` if
//! Golden) (targets this if possible).

use crate::cards::hooks::SpellTarget;
use crate::cards::{self, spells, CardTemplate};
use crate::model::{CardId, Tribe};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub const ID: CardId = 553;
pub const NAME: &str = "Bloodfin Scholar";

pub fn template() -> CardTemplate {
    CardTemplate::new(ID, NAME, 6, 8, 5)
        .with_tribe(Tribe::Murloc)
        .on_end_of_turn(on_end_of_turn)
}

pub fn on_end_of_turn(state: &mut TavernState, self_idx: usize, pool: &mut CardPool, rng: &mut Rng) {
    let Some(spell) = state
        .hand
        .iter()
        .find(|u| u.is_spell && spells::is_tavern_spell(u.card_id))
        .cloned()
    else {
        return;
    };
    let casts = state.board[self_idx].golden_mult();
    for _ in 0..casts {
        let Some(slot) = resolve_target(state, self_idx, spell.card_id, rng) else {
            continue;
        };
        spells::cast_spell_by_effect(state, spell.clone(), slot, pool, rng);
    }
}

fn resolve_target(
    state: &TavernState,
    self_idx: usize,
    spell_id: CardId,
    rng: &mut Rng,
) -> Option<MinionSlot> {
    let target_kind = cards::hooks(spell_id).spell_target;
    match target_kind {
        SpellTarget::None => Some(MinionSlot::Board(0)),
        SpellTarget::TavernMinion => {
            let cands: Vec<usize> = (0..state.shop.len())
                .filter(|&i| spells::can_target_in_shop(spell_id, &state.shop[i]))
                .collect();
            pick_slot(&cands, rng).map(MinionSlot::Shop)
        }
        SpellTarget::Minion
        | SpellTarget::Friendly
        | SpellTarget::FriendlyTribe(_)
        | SpellTarget::FriendlyTyped => {
            if state
                .board
                .get(self_idx)
                .is_some_and(|u| u.card_id == ID && spells::can_target(spell_id, u))
            {
                return Some(MinionSlot::Board(self_idx));
            }
            let board_cands: Vec<usize> = (0..state.board.len())
                .filter(|&i| spells::can_target(spell_id, &state.board[i]))
                .collect();
            if let Some(pos) = pick_slot(&board_cands, rng) {
                return Some(MinionSlot::Board(pos));
            }
            if target_kind == SpellTarget::Minion {
                let shop_cands: Vec<usize> = (0..state.shop.len())
                    .filter(|&i| spells::can_target_in_shop(spell_id, &state.shop[i]))
                    .collect();
                return pick_slot(&shop_cands, rng).map(MinionSlot::Shop);
            }
            None
        }
    }
}

fn pick_slot(cands: &[usize], rng: &mut Rng) -> Option<usize> {
    match cands.len() {
        0 => None,
        1 => Some(cands[0]),
        k => Some(cands[rng.below(k)]),
    }
}
