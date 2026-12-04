//! Old God Deities: `C'Thun`, `Y'Shaarj`, and `N'Zoth` (Patch 37.2).
//!
//! How summoning a Deity works (`docs/combat.md`, Patch 37.2):
//! - Each time a friendly non-Deity Aberration dies in combat, it advances your Deity's progress by 1.
//! - There are three Deities (`C'Thun`, `Y'Shaarj`, `N'Zoth`), all Tier 1 (`techLevel = 1`).
//! - `C'Thun` and `Y'Shaarj` require 4 friendly Aberration deaths; `N'Zoth` requires 3.
//!   Deities spawn in the position of the last dead Aberration (Patch 37.2).
//! - `C'Thun`: "Deity (4). After this awakens, give this minion's stats split amongst your other minions."
//!   (Golden: double this minion's stats split amongst your other minions.)
//! - `Y'Shaarj`: "Deity (4). Deathrattle: Summon your first 2 Aberrations that died this combat with
//!   their maximum stats (except Deities)." (Golden: first 4 Aberrations.)
//! - `N'Zoth`: "Deity (3), Taunt. Deathrattle: Return to sleep. Reawakens after 3 friendly
//!   Aberrations die (except Deities)."

use crate::cards::{push_stat_changes, stat_snapshot, BoardCtx, CardHooks};
use crate::model::{CardId, DeityKind, DeityState, Keyword, Tribe, Unit};
use crate::rng::Rng;

pub const CARD_CTHUN: CardId = 9901;
pub const CARD_YSHAARJ: CardId = 9902;
pub const CARD_NZOTH: CardId = 9903;

/// Number of friendly Aberration deaths required in a single combat to awaken `C'Thun` or `Y'Shaarj`.
pub const DEITY_SACRIFICE_REQUIREMENT: u32 = 4;

/// Number of friendly non-Deity Aberration deaths required to awaken `kind` (Patch 37.2: 3 for
/// `N'Zoth`, 4 for `C'Thun` and `Y'Shaarj`).
pub const fn deity_sacrifice_requirement(kind: DeityKind) -> u32 {
    match kind {
        DeityKind::NZoth => 3,
        DeityKind::None | DeityKind::CThun | DeityKind::YShaarj => DEITY_SACRIFICE_REQUIREMENT,
    }
}

/// Instantiate the player's Deity unit when it awakens in combat.
pub fn instantiate_deity(deity: &DeityState) -> Unit {
    let (card_id, name) = match deity.kind {
        DeityKind::None | DeityKind::CThun => (CARD_CTHUN, "C'Thun"),
        DeityKind::YShaarj => (CARD_YSHAARJ, "Y'Shaarj"),
        DeityKind::NZoth => (CARD_NZOTH, "N'Zoth"),
    };
    let mut u = Unit::new(name, deity.attack, deity.health)
        .with_card_id(card_id)
        .with_tavern_tier(1)
        .with_tribe(Tribe::Aberration)
        .with_golden(deity.is_golden);
    if deity.kind == DeityKind::NZoth {
        u = u.with_keyword(Keyword::Taunt);
    }
    u.base_attack = if deity.is_golden { 2 } else { 1 };
    u.base_health = if deity.is_golden { 2 } else { 1 };
    u.is_deity = true;
    u
}

/// Resolve `C'Thun`'s awakening effect:
/// "After this awakens, give this minion's stats split amongst your other minions."
/// (Golden: double this minion's stats split amongst your other minions.)
///
/// Each point of Attack and Health is distributed to a uniformly random other living
/// friendly minion on `board`. If there is only 1 other friendly minion, no RNG draws
/// are consumed; if there are 0 other friendly minions, nothing happens.
pub fn on_cthun_awaken(board: &mut [Unit], cthun_idx: usize, rng: &mut Rng) {
    if board.len() <= 1 {
        return;
    }
    let cthun = &board[cthun_idx];
    let mult = if cthun.is_golden { 2 } else { 1 };
    let total_atk = (cthun.attack.max(0)) * mult;
    let total_hp = (cthun.health.max(0)) * mult;

    // Candidate indices of other living minions on the friendly board (ordered left -> right).
    let candidates: Vec<usize> = (0..board.len()).filter(|&i| i != cthun_idx).collect();
    if candidates.is_empty() {
        return;
    }

    let in_combat = crate::cards::in_combat_resolution();
    for _ in 0..total_atk {
        let pick_idx = if candidates.len() == 1 {
            0
        } else {
            rng.below(candidates.len())
        };
        let target_pos = candidates[pick_idx];
        crate::cards::buff_board_unit_quiet(board, target_pos, 1, 0, in_combat);
    }

    for _ in 0..total_hp {
        let pick_idx = if candidates.len() == 1 {
            0
        } else {
            rng.below(candidates.len())
        };
        let target_pos = candidates[pick_idx];
        crate::cards::buff_board_unit_quiet(board, target_pos, 0, 1, in_combat);
    }
}

/// Build the resummoned minions for `Y'Shaarj`'s Deathrattle:
/// "Deathrattle: Summon your first 2 Aberrations that died this combat with their maximum stats (except Deities)."
/// (Golden: first 4 Aberrations.)
///
/// Each comes back as a copy of the original card: with its printed Divine Shield and Reborn,
/// even if the minion that died had already used them.
pub fn yshaarj_deathrattle_summons(is_golden: bool, dead_aberrations: &[Unit]) -> Vec<Unit> {
    let limit = if is_golden { 4 } else { 2 };
    dead_aberrations
        .iter()
        .filter(|u| !u.is_deity)
        .take(limit)
        .map(|orig| {
            let mut copy = orig.clone();
            copy.attack = orig.max_attack.max(orig.base_attack);
            copy.health = orig.max_health.max(1);
            copy.divine_shield = orig.inherent_divine_shield;
            copy.reborn = crate::cards::template(orig.card_id).map_or(orig.reborn, |t| t.reborn);
            copy
        })
        .collect()
}

/// Behaviour tables for the Deities (registered in the card registry).
pub fn behaviors() -> Vec<(CardId, CardHooks)> {
    vec![
        (CARD_CTHUN, CardHooks::EMPTY.on_awaken(cthun_on_awaken)),
        (
            CARD_YSHAARJ,
            CardHooks::EMPTY.on_deathrattle(yshaarj_on_deathrattle),
        ),
        (
            CARD_NZOTH,
            CardHooks::EMPTY.on_deathrattle(nzoth_on_deathrattle),
        ),
    ]
}

fn cthun_on_awaken(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let before = stat_snapshot(ctx.board);
    on_cthun_awaken(ctx.board, self_idx, ctx.rng);
    push_stat_changes(ctx.side, ctx.board, &before, "C'Thun Awakening", ctx.events);
}

fn yshaarj_on_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for token in yshaarj_deathrattle_summons(dying.is_golden, ctx.dead_aberrations) {
        ctx.summon(dying.id, token);
    }
}

fn nzoth_on_deathrattle(_dying: &Unit, ctx: &mut BoardCtx<'_>) {
    ctx.deity_return_to_sleep = true;
}
