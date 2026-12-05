//! Timewarped Tavern neutral and All/dual-tribe minions (Batch 1: `neutral_all`, Patch 37.2).
//!
//! Implemented (26 of 27):
//! - Minor: `Timewarped Amalgam of the Deep`, `Timewarped Botani`, `Timewarped Chimera`,
//!   `Timewarped Clan Trainer`, `Timewarped Elise`, `Timewarped Graverobber`,
//!   `Timewarped Henchman`, `Timewarped Morchie`, `Timewarped Reflector`, `Timewarped Sr. Scout`,
//!   `Timewarped Tipper`, `Timewarped Traveler`, `Timewarped Winner`, `Timewarped Zerus`.
//! - Major: `Timewarped Amalgadon`, `Timewarped Ball of Minions`, `Timewarped Mecherel`,
//!   `Timewarped Mirror Mage`, `Timewarped Mythrax`, `Timewarped Nalaa`,
//!   `Timewarped Nether Construct`, `Timewarped Phalanx`, `Timewarped Scout`,
//!   `Timewarped Tide Razor`, `Timewarped Tour Group`, `Timewarped Wallow`.
//!
//! Deferred (1 of 27 — requires deferred Buddy subsystem):
//! - `Timewarped Lei` (`127790`): needs a Hero Buddy catalog and hero-power-to-buddy mapping.

use crate::cards::{
    self, spells, tokens, ActivateTargetKind, BoardCtx, CardFlags, CardTemplate,
    DeathrattleContext, Played,
};
use crate::dark_gifts::{self, GiftPool, OfferRules, TypeRule};
use crate::events::Event;
use crate::model::{CardId, Keyword, Tribe, Unit, UnitId};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};
use crate::timewarp::{self, TimewarpData, TIMEWARP_CARDS};
use crate::types;

use super::base;

// ---- Minor Timewarp minions ----
pub const TIMEWARPED_AMALGAM_OF_THE_DEEP: CardId = 136_151;
pub const TIMEWARPED_BOTANI: CardId = 127_767;
pub const TIMEWARPED_CHIMERA: CardId = 129_428;
pub const TIMEWARPED_CLAN_TRAINER: CardId = 135_908;
pub const TIMEWARPED_ELISE: CardId = 126_521;
pub const TIMEWARPED_GRAVEROBBER: CardId = 136_016;
pub const TIMEWARPED_HENCHMAN: CardId = 127_765;
pub const TIMEWARPED_MORCHIE: CardId = 136_064;
pub const TIMEWARPED_REFLECTOR: CardId = 135_970;
pub const TIMEWARPED_SR_SCOUT: CardId = 135_968;
pub const TIMEWARPED_TIPPER: CardId = 127_948;
pub const TIMEWARPED_TRAVELER: CardId = 127_962;
pub const TIMEWARPED_WINNER: CardId = 126_522;
pub const TIMEWARPED_ZERUS: CardId = 128_917;

// ---- Major Timewarp minions ----
pub const TIMEWARPED_AMALGADON: CardId = 136_139;
pub const TIMEWARPED_BALL_OF_MINIONS: CardId = 136_141;
pub const TIMEWARPED_MECHEREL: CardId = 135_750;
pub const TIMEWARPED_MIRROR_MAGE: CardId = 136_018;
pub const TIMEWARPED_MYTHRAX: CardId = 129_128;
pub const TIMEWARPED_NALAA: CardId = 127_168;
pub const TIMEWARPED_NETHER_CONSTRUCT: CardId = 135_898;
pub const TIMEWARPED_PHALANX: CardId = 136_137;
pub const TIMEWARPED_SCOUT: CardId = 127_510;
pub const TIMEWARPED_TIDE_RAZOR: CardId = 127_568;
pub const TIMEWARPED_TOUR_GROUP: CardId = 136_143;
pub const TIMEWARPED_WALLOW: CardId = 135_910;

pub fn templates() -> Vec<CardTemplate> {
    vec![
        // ---- Minor ----
        base(TIMEWARPED_AMALGAM_OF_THE_DEEP)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(amalgam_of_the_deep_activate),
        base(TIMEWARPED_BOTANI).on_end_of_turn(botani_end_of_turn),
        base(TIMEWARPED_CHIMERA).on_damage_taken_ctx(chimera_damage_taken),
        base(TIMEWARPED_CLAN_TRAINER).on_activate(clan_trainer_activate),
        base(TIMEWARPED_ELISE)
            .on_after_player_refresh(elise_after_player_refresh)
            .on_merge_golden(|copies, golden| {
                golden.stacks = copies.iter().map(|c| c.stacks).max().unwrap_or(0);
            }),
        base(TIMEWARPED_GRAVEROBBER)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(graverobber_activate)
            .on_deathrattle(graverobber_deathrattle)
            .on_turn_start_unit(|u| u.stitched_stored.clear()),
        base(TIMEWARPED_HENCHMAN)
            .on_combat_start(|u| u.counter = 0)
            .on_friendly_enemy_killed(henchman_friendly_enemy_killed),
        base(TIMEWARPED_MORCHIE).on_activate(morchie_activate),
        base(TIMEWARPED_REFLECTOR)
            .on_spell_cast(reflector_spell_cast)
            .on_after_targeted_spell(reflector_after_targeted_spell)
            .on_after_spell_cast(reflector_after_spell_cast),
        base(TIMEWARPED_SR_SCOUT)
            .on_turn_start_unit(sr_scout_turn_start)
            .on_sell(sr_scout_sell),
        base(TIMEWARPED_TIPPER).on_activate(tipper_activate),
        base(TIMEWARPED_TRAVELER)
            .with_flags(CardFlags::AVENGE)
            .on_friendly_death(traveler_friendly_death),
        base(TIMEWARPED_WINNER)
            .on_after_combat_survived(winner_after_combat_survived)
            .on_turn_start(winner_turn_start),
        base(TIMEWARPED_ZERUS)
            .with_activate_cost(0)
            .on_activate(zerus_activate)
            .on_chosen(zerus_chosen),
        // ---- Major ----
        base(TIMEWARPED_AMALGADON).on_deathrattle(amalgadon_deathrattle),
        base(TIMEWARPED_BALL_OF_MINIONS)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(ball_of_minions_activate),
        base(TIMEWARPED_MECHEREL)
            .on_after_friendly_divine_shield_lost(mecherel_after_divine_shield_lost),
        base(TIMEWARPED_MIRROR_MAGE).on_activate(mirror_mage_activate),
        base(TIMEWARPED_MYTHRAX).on_start_of_combat(mythrax_start_of_combat),
        base(TIMEWARPED_NALAA).on_end_of_turn(nalaa_end_of_turn),
        base(TIMEWARPED_NETHER_CONSTRUCT).on_activate(nether_construct_activate),
        base(TIMEWARPED_PHALANX)
            .on_after_friendly_play(phalanx_after_friendly_play)
            .on_deathrattle(phalanx_deathrattle),
        base(TIMEWARPED_SCOUT)
            .on_turn_start_unit(|u| u.counter += 1)
            .on_sell(scout_sell),
        base(TIMEWARPED_TIDE_RAZOR).on_deathrattle(tide_razor_deathrattle),
        base(TIMEWARPED_TOUR_GROUP)
            .on_after_friendly_play(tour_group_after_friendly_play)
            .on_spell_cast(tour_group_spell_cast)
            .on_after_spell_cast(tour_group_after_spell_cast),
        base(TIMEWARPED_WALLOW).on_activate(wallow_activate),
    ]
}

// -----------------------------------------------------------------------------
// Minor Timewarp minions
// -----------------------------------------------------------------------------

/// `Timewarped Amalgam of the Deep`: Activate (1): Choose another friendly minion.
/// Discover a (2 if Golden) minion(s) of the same type.
fn amalgam_of_the_deep_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let target_tribe = state.board[t_pos].tribe;
    if target_tribe == Tribe::None {
        return;
    }
    let count = state.board[source_pos].golden_mult();
    let max_tier = state.tavern_tier;
    for _ in 0..count {
        let mut opts = pool.draw_discover_by_tribe(target_tribe, max_tier, 3, rng);
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
        }
        if !opts.is_empty() {
            state.push_discover(opts);
        }
    }
}

/// `Timewarped Botani`: At the end of your turn, get a (two if Golden) random minion(s) of your
/// Tier.
fn botani_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[self_idx].golden_mult();
    let tier = state.tavern_tier;
    for _ in 0..count {
        if let Some(mut u) = pool.draw_from_pool_in(tier, tier, rng) {
            state.apply_global_unit_auras(&mut u);
            state.add_pool_card_to_hand(u, pool);
        } else {
            let cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
                .iter()
                .filter(|t| t.tavern_tier == tier)
                .collect();
            if cands.is_empty() {
                continue;
            }
            let pick = if cands.len() == 1 {
                0
            } else {
                rng.below(cands.len())
            };
            let mut u = cands[pick].instantiate();
            u.not_from_pool = true;
            state.apply_global_unit_auras(&mut u);
            state.add_to_hand(u);
        }
    }
}

/// `Timewarped Chimera`: Whenever this takes damage, give a friendly minion of each type +2/+1
/// permanently (twice if Golden).
fn chimera_damage_taken(ctx: &mut BoardCtx<'_>, self_idx: usize, _amount: i32) {
    let repeats = ctx.board[self_idx].golden_mult();
    for _ in 0..repeats {
        let targets = types::select_menagerie_targets(ctx.board, ctx.rng);
        for idx in targets {
            if ctx.in_combat {
                ctx.board[idx].perm_atk_gained += 2;
                ctx.board[idx].perm_hp_gained += 1;
            }
            ctx.buff_unit(idx, 2, 1, "Timewarped Chimera");
        }
    }
}

/// `Timewarped Clan Trainer`: Activate (2): Double (Triple if Golden) the stats of your two
/// lowest-Attack minions.
fn clan_trainer_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let factor = state.board[source_pos].golden_mult();
    let mut remaining: Vec<usize> = (0..state.board.len()).collect();
    let mut picked = Vec::with_capacity(2);
    for _ in 0..2 {
        if remaining.is_empty() {
            break;
        }
        let min_atk = remaining
            .iter()
            .map(|&i| state.board[i].attack)
            .min()
            .unwrap();
        let tied: Vec<usize> = remaining
            .iter()
            .copied()
            .filter(|&i| state.board[i].attack == min_atk)
            .collect();
        let choice = if tied.len() == 1 {
            tied[0]
        } else {
            tied[rng.below(tied.len())]
        };
        picked.push(choice);
        remaining.retain(|&i| i != choice);
    }
    for idx in picked {
        let extra_atk = state.board[idx].attack.max(0) * factor;
        let extra_hp = state.board[idx].health.max(0) * factor;
        state.board[idx].add_stats(extra_atk, extra_hp);
    }
}

/// `Timewarped Graverobber`: Activate (0): Destroy another friendly minion to gain
/// "Deathrattle: Summon that minion (2 copies if Golden)" until next turn.
fn graverobber_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let count = state.board[source_pos].golden_mult();
    let copy = state.board[t_pos].clone();
    for _ in 0..count {
        state.board[source_pos].stitched_stored.push(copy.clone());
    }
    state.destroy_board_unit(t_pos, pool, rng);
}

fn graverobber_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    for stored in &dying.stitched_stored {
        ctx.summon(dying.id, stored.clone());
    }
}

/// `Timewarped Morchie`: Activate (4): Discover a (two if Golden) 2-Cost minion(s) from the Minor
/// Timewarp.
fn morchie_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        let opts = timewarp::draw_discover_matching(
            state,
            3,
            |c| !c.major && !c.is_spell && c.chronum_cost == 2,
            rng,
        );
        if !opts.is_empty() {
            state.push_discover(opts);
        }
    }
}

/// `Timewarped Reflector`: After you cast a Tavern spell on a friendly minion, this casts it on
/// the minion to the left of it (twice if Golden).
///
/// Uses `charges` to verify that the spell currently resolving is a Tavern spell (not a Blood Gem
/// or Spellcraft) and `pending` to prevent reflected casts from re-triggering any Reflector.
fn reflector_spell_cast(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    let reflecting = state
        .board
        .iter()
        .any(|u| u.card_id == TIMEWARPED_REFLECTOR && u.pending > 0);
    if !reflecting {
        state.board[self_idx].charges = 1;
    }
}

fn reflector_after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let reflecting = state
        .board
        .iter()
        .any(|u| u.card_id == TIMEWARPED_REFLECTOR && u.pending > 0);
    if reflecting || state.board[self_idx].charges == 0 {
        return;
    }
    state.board[self_idx].charges = 0;

    let MinionSlot::Board(pos) = target else {
        return;
    };
    if pos == 0 || pos >= state.board.len() {
        return;
    }
    let Some(spell_id) = state.auras.last_tavern_spell_cast else {
        return;
    };

    let repeats = state.board[self_idx].golden_mult();
    state.board[self_idx].pending = 1;

    let left_pos = pos - 1;
    let marker = state
        .board
        .iter()
        .map(|u| u.id)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
        .max(1_000_000);
    let orig_id = std::mem::replace(&mut state.board[left_pos].id, marker);

    for _ in 0..repeats {
        let Some(cur_left) = state.board.iter().position(|u| u.id == marker) else {
            break;
        };
        if let Some(spell) = spells::spell_by_id(spell_id) {
            spells::cast_spell_by_effect(state, spell, MinionSlot::Board(cur_left), pool, rng);
        }
    }

    if let Some(cur_left) = state.board.iter().position(|u| u.id == marker) {
        state.board[cur_left].id = orig_id;
    }
    for u in &mut state.board {
        if u.card_id == TIMEWARPED_REFLECTOR {
            u.pending = 0;
        }
    }
}

fn reflector_after_spell_cast(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    state.board[self_idx].charges = 0;
}

/// `Timewarped Sr. Scout`: When you sell this, Discover a (two if Golden) Tier 2 minion(s) with a
/// Dark Gift. (Improves each turn!)
fn sr_scout_turn_start(unit: &mut Unit) {
    if unit.counter < 4 {
        unit.counter += 1;
    }
}

fn sr_scout_sell(state: &mut TavernState, sold: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    let count = sold.golden_mult();
    let tier = (2 + sold.counter).clamp(2, 6) as u32;
    let rules = OfferRules {
        turn: state.turn.max(5),
        tiers: vec![tier],
        most_common: TypeRule::None,
        gifts: GiftPool::Turn,
        golden: false,
    };
    for _ in 0..count {
        dark_gifts::discover(state, pool, rng, &rules);
    }
}

/// `Timewarped Elise`: After you Refresh 5 times, make the highest-Tier (two highest-Tier if
/// Golden) minion(s) in the Tavern Golden.
fn elise_after_player_refresh(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    state.board[self_idx].stacks += 1;
    if state.board[self_idx].stacks < 5 {
        return;
    }
    state.board[self_idx].stacks = 0;
    let count = state.board[self_idx].golden_mult() as usize;
    for _ in 0..count {
        let Some(max_tier) = state
            .shop
            .iter()
            .filter(|u| !u.is_spell && !u.is_golden)
            .map(|u| u.tavern_tier)
            .max()
        else {
            break;
        };
        let cands: Vec<usize> = state
            .shop
            .iter()
            .enumerate()
            .filter(|(_, u)| !u.is_spell && !u.is_golden && u.tavern_tier == max_tier)
            .map(|(i, _)| i)
            .collect();
        if cands.is_empty() {
            break;
        }
        let pick = if cands.len() == 1 {
            cands[0]
        } else {
            cands[rng.below(cands.len())]
        };
        state.shop[pick].make_golden();
        cards::sync_unit_auras(&mut state.shop[pick], &state.auras);
    }
}

/// `Timewarped Henchman`: After you kill a second minion each combat, get a (2 if Golden) plain
/// copy(ies) of it.
fn henchman_friendly_enemy_killed(ctx: &mut BoardCtx<'_>, self_idx: usize, victim: &Unit) {
    ctx.board[self_idx].counter += 1;
    if ctx.board[self_idx].counter != 2 {
        return;
    }
    let copies = ctx.board[self_idx].golden_mult();
    for _ in 0..copies {
        let mut copy = cards::instantiate_plain_copy(victim);
        cards::sync_unit_auras(&mut copy, ctx.auras);
        ctx.add_to_hand(copy);
    }
}

/// `Timewarped Tipper`: Activate (1): Increase your maximum Gold by 1 (2 if Golden).
fn tipper_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    let gain = state.board[source_pos].golden_mult() as u32;
    state.auras.base_max_gold_bonus += gain;
    state.max_gold += gain;
}

/// `Timewarped Traveler`: Avenge (4): Get a (two if Golden) random 1-Cost card(s) from the Minor
/// Timewarp.
fn traveler_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(4) {
        return;
    }
    let count = ctx.board[self_idx].golden_mult();
    let cands: Vec<&'static TimewarpData> = TIMEWARP_CARDS
        .iter()
        .filter(|c| {
            !c.major
                && c.chronum_cost == 1
                && !c.casts_when_bought
                && timewarp::is_implemented(c.id)
                && c.assoc_tribes != [Tribe::Naga]
                && (!c.duos_only || ctx.auras.duos_game)
        })
        .collect();
    if cands.is_empty() {
        return;
    }
    for _ in 0..count {
        let pick = if cands.len() == 1 {
            0
        } else {
            ctx.rng.below(cands.len())
        };
        ctx.add_to_hand(cands[pick].instantiate());
    }
}

/// `Timewarped Winner`: Stealth. At the start of your turn, if this minion survived last combat,
/// get a (2 if Golden) Triple Reward(s).
fn winner_after_combat_survived(state: &mut TavernState, self_idx: usize) {
    state.board[self_idx].pending = 1;
}

fn winner_turn_start(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    if state.board[self_idx].pending == 0 {
        return;
    }
    state.board[self_idx].pending = 0;
    let count = state.board[self_idx].golden_mult();
    let tier = state.tavern_tier;
    for _ in 0..count {
        state.add_to_hand(tokens::make_triple_reward(tier));
    }
}

/// `Timewarped Zerus`: Once per turn, choose from 2 (Golden if Golden) Minor Timewarped minions
/// to transform into. Keep this minion's stats.
fn zerus_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let is_golden = state.board[source_pos].is_golden;
    state.pending_choice_target = Some(MinionSlot::Board(source_pos));
    let mut opts = timewarp::draw_discover_matching(
        state,
        2,
        |c| !c.major && !c.is_spell && c.id != TIMEWARPED_ZERUS,
        rng,
    );
    for opt in &mut opts {
        if is_golden && !opt.is_golden {
            opt.make_golden();
            opt.intrinsic_golden = true;
        }
        opt.discover_callback = Some(TIMEWARPED_ZERUS);
        opt.pending = source_pos as u32;
    }
    if !opts.is_empty() {
        state.push_discover(opts);
    }
}

fn zerus_chosen(state: &mut TavernState, chosen: &Unit, _pool: &mut CardPool, _rng: &mut Rng) {
    let target_pos = state.choice_target().or_else(|| {
        let p = chosen.pending as usize;
        (p < state.board.len()).then_some(p)
    });
    let Some(pos) = target_pos else {
        return;
    };
    let Some(tpl) = cards::template(chosen.card_id) else {
        return;
    };
    let old_atk = state.board[pos].attack;
    let old_hp = state.board[pos].health;
    let old_golden = state.board[pos].is_golden;

    let mut new_u = tpl.instantiate();
    new_u.not_from_pool = true;
    if old_golden && !new_u.is_golden {
        new_u.make_golden();
        new_u.intrinsic_golden = true;
    }
    new_u.attack = old_atk;
    new_u.health = old_hp;
    new_u.max_attack = old_atk;
    new_u.max_health = old_hp;
    state.board[pos] = new_u;
    state.sync_all_auras();
}

// -----------------------------------------------------------------------------
// Major Timewarp minions
// -----------------------------------------------------------------------------

/// `Timewarped Amalgadon`: Divine Shield, Taunt, Windfury, Venomous.
/// Deathrattle: Summon two (four if Golden) 1/1 Plants.
fn amalgadon_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let count = 2 * dying.golden_mult();
    for _ in 0..count {
        let plant = Unit::new("Plant", 1, 1)
            .with_tavern_tier(1)
            .with_tribe(Tribe::None);
        ctx.summon(dying.id, plant);
    }
}

/// `Timewarped Ball of Minions`: Activate (3): Give a different friendly minion this minion's
/// stats (double if Golden).
fn ball_of_minions_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let mult = state.board[source_pos].golden_mult();
    let atk = state.board[source_pos].attack.max(0) * mult;
    let hp = state.board[source_pos].health.max(0) * mult;
    state.board[t_pos].add_stats(atk, hp);
}

/// `Timewarped Mecherel`: Divine Shield. After another friendly minion loses Divine Shield, gain
/// Divine Shield.
fn mecherel_after_divine_shield_lost(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let self_id = ctx.board[self_idx].id;
    let popped_unit = ctx.events.iter().rev().find_map(|e| match *e {
        Event::DivineShieldPopped { unit } => Some(unit),
        _ => None,
    });
    if popped_unit == Some(self_id) {
        return;
    }
    cards::grant_combat_keyword(ctx, self_idx, Keyword::DivineShield);
}

/// `Timewarped Mirror Mage`: Activate (0): Get a (2 if Golden) plain copy(ies) of a random
/// friendly minion (except Timewarped minions).
fn mirror_mage_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let cands: Vec<usize> = state
        .board
        .iter()
        .enumerate()
        .filter(|(_, u)| timewarp::data(u.card_id).is_none())
        .map(|(i, _)| i)
        .collect();
    if cands.is_empty() {
        return;
    }
    let pick = if cands.len() == 1 {
        cands[0]
    } else {
        cands[rng.below(cands.len())]
    };
    let count = state.board[source_pos].golden_mult();
    let target = state.board[pick].clone();
    for _ in 0..count {
        let mut copy = cards::instantiate_plain_copy(&target);
        copy.not_from_pool = true;
        state.apply_global_unit_auras(&mut copy);
        state.add_to_hand(copy);
    }
}

/// `Timewarped Mythrax`: Start of Combat: Gain the (twice the if Golden) stats of 3 friendly
/// minions of different types (except Timewarped Mythrax).
fn mythrax_start_of_combat(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(self_pos) = ctx
        .board
        .iter()
        .position(|u| u.id == self_id && u.health > 0)
    else {
        return;
    };
    let mut masked: Vec<Unit> = ctx.board.to_vec();
    for u in &mut masked {
        if u.card_id == TIMEWARPED_MYTHRAX {
            u.tribe = Tribe::None;
        }
    }
    let mut targets = types::select_menagerie_targets(&masked, ctx.rng);
    let mut chosen = Vec::with_capacity(3);
    while chosen.len() < 3 && !targets.is_empty() {
        let idx = if targets.len() == 1 {
            0
        } else {
            ctx.rng.below(targets.len())
        };
        chosen.push(targets.remove(idx));
    }
    let mult = if is_golden { 2 } else { 1 };
    let mut atk_gain = 0i32;
    let mut hp_gain = 0i32;
    for idx in chosen {
        atk_gain += ctx.board[idx].attack.max(0) * mult;
        hp_gain += ctx.board[idx].health.max(0) * mult;
    }
    if atk_gain > 0 || hp_gain > 0 {
        ctx.buff_unit(self_pos, atk_gain, hp_gain, "Timewarped Mythrax");
    }
}

/// `Timewarped Nalaa`: At end of turn, give a friendly minion of each type +3/+3 (+6/+6 if Golden).
/// (Improved by each Tavern spell you've cast this turn!)
fn nalaa_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    let mult = state.board[self_idx].golden_mult();
    let buff = (3 + state.auras.tavern_spells_cast_this_turn as i32) * mult;
    for idx in types::select_menagerie_targets(&state.board, rng) {
        state.board[idx].add_stats(buff, buff);
    }
}

/// `Timewarped Nether Construct`: Activate (1): Double (Triple if Golden) the stats of minions in
/// the Tavern.
fn nether_construct_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    let factor = state.board[source_pos].golden_mult();
    for u in &mut state.shop {
        if !u.is_spell {
            let extra_atk = u.attack.max(0) * factor;
            let extra_hp = u.health.max(0) * factor;
            u.add_stats(extra_atk, extra_hp);
        }
    }
}

/// `Timewarped Phalanx`: Deathrattle: Give a friendly minion of each type +2/+2 (+4/+4 if Golden)
/// permanently. Improves after you play a minion with no type.
fn phalanx_after_friendly_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    if played.from_hand && played.tribe == Tribe::None {
        state.board[self_idx].stacks += 1;
    }
}

fn phalanx_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let buff = (2 + dying.stacks) * dying.golden_mult();
    for idx in types::select_menagerie_targets(ctx.board, ctx.rng) {
        if ctx.in_combat {
            ctx.board[idx].perm_atk_gained += buff;
            ctx.board[idx].perm_hp_gained += buff;
        }
        ctx.buff_unit(idx, buff, buff, "Timewarped Phalanx");
    }
}

/// `Timewarped Scout`: When you sell this, get 1 (2 if Golden) random minion(s) from Tier 7.
/// (Improves each turn!)
fn scout_sell(state: &mut TavernState, sold: &Unit, _pool: &mut CardPool, rng: &mut Rng) {
    let count = ((1 + sold.counter.max(0)) * sold.golden_mult()) as usize;
    let cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier == 7)
        .collect();
    if cands.is_empty() {
        return;
    }
    for _ in 0..count {
        let pick = if cands.len() == 1 {
            0
        } else {
            rng.below(cands.len())
        };
        let mut u = cands[pick].instantiate();
        u.not_from_pool = true;
        state.apply_global_unit_auras(&mut u);
        state.add_to_hand(u);
    }
}

/// `Timewarped Tide Razor`: Deathrattle: Summon and get 4 (8 if Golden) random Pirates.
fn tide_razor_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let count = 4 * dying.golden_mult();
    let cands: Vec<&CardTemplate> = cards::game_templates(ctx.auras)
        .iter()
        .filter(|t| t.tavern_tier <= 6 && t.tribe.matches(Tribe::Pirate))
        .collect();
    if cands.is_empty() {
        return;
    }
    for _ in 0..count {
        let pick = if cands.len() == 1 {
            0
        } else {
            ctx.rng.below(cands.len())
        };
        let tpl = cands[pick];
        ctx.summon(dying.id, tpl.instantiate());
        let mut hand_copy = tpl.instantiate();
        hand_copy.not_from_pool = true;
        ctx.add_to_hand(hand_copy);
    }
}

/// `Timewarped Tour Group`: Whenever you play a card, give friendly minions of its Tier or higher
/// +2/+2 (+4/+4 if Golden).
fn tour_group_buff(state: &mut TavernState, self_idx: usize, card_tier: u32) {
    let buff = 2 * state.board[self_idx].golden_mult();
    for u in &mut state.board {
        if u.tavern_tier >= card_tier {
            u.add_stats(buff, buff);
        }
    }
}

fn tour_group_after_friendly_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    if !played.from_hand {
        return;
    }
    let tier = cards::template(played.card_id)
        .map(|t| t.tavern_tier)
        .or_else(|| state.board.get(played.board_pos).map(|u| u.tavern_tier))
        .unwrap_or(1);
    tour_group_buff(state, self_idx, tier);
}

fn tour_group_spell_cast(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    state.board[self_idx].charges = 1;
    let tier = state
        .auras
        .last_tavern_spell_cast
        .and_then(spells::spell_by_id)
        .map_or(1, |s| s.tavern_tier);
    tour_group_buff(state, self_idx, tier);
}

fn tour_group_after_spell_cast(
    state: &mut TavernState,
    self_idx: usize,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    if state.board[self_idx].charges > 0 {
        state.board[self_idx].charges = 0;
        return;
    }
    // Non-Tavern spells (Blood Gems, Coins, Spellcraft, etc.) count as Tier 1.
    tour_group_buff(state, self_idx, 1);
}

/// `Timewarped Wallow`: Activate (3): Discover a (two if Golden) minion(s) of your most common
/// type from Tier 4 or above with a Dark Gift.
fn wallow_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    let max_tier = state.tavern_tier.clamp(4, 6);
    let tiers: Vec<u32> = (4..=max_tier).collect();
    let rules = OfferRules {
        turn: state.turn.max(5),
        tiers,
        most_common: TypeRule::All,
        gifts: GiftPool::Turn,
        golden: false,
    };
    for _ in 0..count {
        dark_gifts::discover(state, pool, rng, &rules);
    }
}
