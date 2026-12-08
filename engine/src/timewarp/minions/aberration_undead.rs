//! Timewarped Tavern Aberration and Undead minions (`docs/timewarp.md`, Patch 37.2).
//!
//! Implements 24 of the 25 Aberration & Undead Timewarped minions:
//! - Minor (9 implemented, 1 deferred):
//!   - `Timewarped Deathswarmer` (`126761`)
//!   - `Timewarped Duke` (`136270`)
//!   - `Timewarped Necromancer` (`136264`)
//!   - `Timewarped Pillager` (`127132`)
//!   - `Timewarped Recycler` (`126762`)
//!   - `Timewarped Rot` (`136272`)
//!   - `Timewarped Soldier` (`136266`)
//!   - `Timewarped Tumor` (`136274`)
//!   - `Timewarped Willbreaker` (`136268`)
//!   - Deferred: `Timewarped Festergut` (`127735`) — requires Custom Undead creations
//!     (confirmed deferred in `docs/deferred.md` alongside `Professor Putricide` and
//!     `Putricide Sticker`).
//! - Major (15 implemented):
//!   - `Timewarped Anub'arak` (`126584`)
//!   - `Timewarped Caretaker` (`128177`)
//!   - `Timewarped Converter` (`136284`)
//!   - `Timewarped Eye of Go'rath` (`136308`)
//!   - `Timewarped Ghoul-acabra` (`128044`)
//!   - `Timewarped Hag` (`129119`)
//!   - `Timewarped Huhuran` (`136429`)
//!   - `Timewarped K'Thir` (`136280`)
//!   - `Timewarped Nightmare` (`136022`)
//!   - `Timewarped Replicator` (`135987`)
//!   - `Timewarped Sergeant` (`135906`)
//!   - `Timewarped Spawn of N'Zoth` (`136290`)
//!   - `Timewarped Sweet Tooth` (`136310`)
//!   - `Timewarped Voidpriest` (`136286`)
//!   - `Timewarped Warghoul` (`127443`)

use crate::cards::{
    self, spells, tokens, ActivateTargetKind, BoardCtx, CardFlags, CardTemplate, Passive, Played,
};
use crate::model::{
    CardId, DarkGift, Keyword, PlayerAuras, Tribe, Unit, UnitId, BONUS_KEYWORDS,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

// ---- Minor Timewarp ----
pub const TIMEWARPED_DEATHSWARMER: CardId = 126_761;
pub const TIMEWARPED_DUKE: CardId = 136_270;
pub const TIMEWARPED_NECROMANCER: CardId = 136_264;
pub const TIMEWARPED_PILLAGER: CardId = 127_132;
pub const TIMEWARPED_RECYCLER: CardId = 126_762;
pub const TIMEWARPED_ROT: CardId = 136_272;
pub const TIMEWARPED_SOLDIER: CardId = 136_266;
pub const TIMEWARPED_TUMOR: CardId = 136_274;
pub const TIMEWARPED_WILLBREAKER: CardId = 136_268;

// ---- Major Timewarp ----
pub const TIMEWARPED_ANUBARAK: CardId = 126_584;
pub const TIMEWARPED_CARETAKER: CardId = 128_177;
pub const TIMEWARPED_CONVERTER: CardId = 136_284;
pub const TIMEWARPED_EYE_OF_GORATH: CardId = 136_308;
pub const TIMEWARPED_GHOULACABRA: CardId = 128_044;
pub const TIMEWARPED_HAG: CardId = 129_119;
pub const TIMEWARPED_HUHURAN: CardId = 136_429;
pub const TIMEWARPED_KTHIR: CardId = 136_280;
pub const TIMEWARPED_NIGHTMARE: CardId = 136_022;
pub const TIMEWARPED_REPLICATOR: CardId = 135_987;
pub const TIMEWARPED_SERGEANT: CardId = 135_906;
pub const TIMEWARPED_SPAWN_OF_NZOTH: CardId = 136_290;
pub const TIMEWARPED_SWEET_TOOTH: CardId = 136_310;
pub const TIMEWARPED_VOIDPRIEST: CardId = 136_286;
pub const TIMEWARPED_WARGHOUL: CardId = 127_443;

pub fn templates() -> Vec<CardTemplate> {
    vec![
        // ---- Minor ----
        // Timewarped Deathswarmer: Whenever this takes damage, your Undead have +1 (+2) Attack
        // this game (wherever they are).
        super::base(TIMEWARPED_DEATHSWARMER).on_damage_taken_ctx(deathswarmer_damage_taken),
        // Timewarped Duke: Has +4/+4 (+8/+8) for each card you've discarded this game (wherever
        // this is).
        super::base(TIMEWARPED_DUKE)
            .on_aura_bonus(duke_aura_bonus)
            .on_after_friendly_discard(|state, _, _, _, _| state.sync_all_auras()),
        // Timewarped Necromancer: Reborn. Activate (0): Discard a card to give your left-most
        // Aberration (2 left-most Aberrations) Reborn.
        super::base(TIMEWARPED_NECROMANCER)
            .with_activate_target(ActivateTargetKind::HandCard)
            .on_activate(necromancer_activate),
        // Timewarped Pillager: Taunt, Reborn. Deathrattle: Get a (2) Tavern Coin(s).
        super::base(TIMEWARPED_PILLAGER).on_deathrattle(pillager_deathrattle),
        // Timewarped Recycler: Avenge (4): Increase your maximum Gold by 1 (2).
        super::base(TIMEWARPED_RECYCLER)
            .with_flags(CardFlags::AVENGE)
            .on_friendly_death(recycler_friendly_death),
        // Timewarped Rot: After you cast a spell on this, get a (2) Growing Ooze(s). (2 times
        // per turn.)
        super::base(TIMEWARPED_ROT)
            .on_reset_turn_charges(|u| u.charges = 2)
            .on_after_targeted_spell(rot_after_targeted_spell),
        // Timewarped Soldier: Whenever this gains stats, also give the (double the) stats to your
        // Deity.
        super::base(TIMEWARPED_SOLDIER)
            .on_summoned_self(soldier_summoned_self)
            .on_made_golden(soldier_sync_tavern_baseline)
            .on_merge_golden(|_, u| soldier_sync_tavern_baseline(u))
            .on_after_action(soldier_after_action)
            .on_combat_start(soldier_combat_start)
            .on_combat_checkpoint(soldier_combat_checkpoint),
        // Timewarped Tumor: Whenever you discard a minion, gain its Bonus Keywords and (double
        // its) stats.
        super::base(TIMEWARPED_TUMOR).on_after_friendly_discard(tumor_after_discard),
        // Timewarped Willbreaker: Activate (1): Get 3 (6) random Tavern spells. After you cast
        // one (two), discard the others.
        super::base(TIMEWARPED_WILLBREAKER)
            .with_activate_target(ActivateTargetKind::None)
            .on_activate(willbreaker_activate),
        // ---- Major ----
        // Timewarped Anub'arak: After you play an Undead, your Undead have an extra +3 (+6)
        // Attack this game.
        super::base(TIMEWARPED_ANUBARAK).on_after_friendly_play(anubarak_after_play),
        // Timewarped Caretaker: Deathrattle: Summon five (ten) 1/1 Skeletons. Any that don't fit
        // give your Undead +1 Attack this game (wherever they are).
        super::base(TIMEWARPED_CARETAKER).on_deathrattle(caretaker_deathrattle),
        // Timewarped Converter: Deathrattle: Give your Deity +4/+4 (+8/+8). (Improved by each
        // card you've discarded this game!)
        super::base(TIMEWARPED_CONVERTER).on_deathrattle(converter_deathrattle),
        // Timewarped Eye of Go'rath: Start of Combat: Gain the (double the) stats of your Deity.
        super::base(TIMEWARPED_EYE_OF_GORATH).on_start_of_combat(eye_of_gorath_soc),
        // Timewarped Ghoul-acabra: After you trigger a Deathrattle, give your minions +3/+2
        // (+6/+4) permanently.
        super::base(TIMEWARPED_GHOULACABRA)
            .on_summoned_self(ghoulacabra_summoned_self)
            .on_after_action(ghoulacabra_after_action)
            .on_combat_checkpoint(ghoulacabra_flush_combat)
            .on_after_friendly_rally(ghoulacabra_flush_combat)
            .on_friendly_death(|ctx, self_idx, _| ghoulacabra_flush_combat(ctx, self_idx))
            .on_post_combat(ghoulacabra_post_combat)
            .on_after_combat_survived(ghoulacabra_sync_tavern_counter)
            .on_turn_start(|state, self_idx, _, _| ghoulacabra_sync_tavern_counter(state, self_idx)),
        // Timewarped Hag: Start of Combat: Give the Undead to the right (adjacent Undead) Reborn
        // and "This is Reborn with full Health and enchantments".
        super::base(TIMEWARPED_HAG).on_start_of_combat(hag_soc),
        // Timewarped Huhuran: Whenever you play a Deathrattle or Rally minion, trigger its
        // Deathrattles and Rallies (twice).
        super::base(TIMEWARPED_HUHURAN).on_after_friendly_play(huhuran_after_play),
        // Timewarped K'Thir: Activate (0): Discard all cards in your hand. Give your minions
        // +5/+5 (+10/+10) for each discarded.
        super::base(TIMEWARPED_KTHIR)
            .with_activate_target(ActivateTargetKind::None)
            .on_activate(kthir_activate),
        // Timewarped Nightmare: Deathrattle: Give a different friendly Undead "Deathrattle:
        // Summon a (Golden) Timewarped Nightmare."
        super::base(TIMEWARPED_NIGHTMARE)
            .on_deathrattle(nightmare_deathrattle)
            .on_gift_deathrattle(nightmare_granted_deathrattle),
        // Timewarped Replicator: Deathrattle: Discard your 2 right-most cards to summon a
        // (Golden) Timewarped Replicator.
        super::base(TIMEWARPED_REPLICATOR).on_deathrattle(replicator_deathrattle),
        // Timewarped Sergeant: Deathrattle: Give your other minions +3 (+6) Health. (Improves
        // permanently after this gains Attack!)
        super::base(TIMEWARPED_SERGEANT)
            .on_stat_threshold(sergeant_stat_threshold)
            .on_made_golden(sergeant_made_golden)
            .on_merge_golden(|_, u| {
                u.counter = u.attack;
                u.charges = 1;
            })
            .on_summoned_self(sergeant_summoned_self)
            .on_turn_start_unit(|u| {
                if u.charges != 0 {
                    u.counter = u.attack;
                }
            })
            .on_combat_start(|u| {
                u.counter = u.attack;
                u.charges = 1;
            })
            .on_deathrattle(sergeant_deathrattle),
        // Timewarped Spawn of N'Zoth: Deathrattle: Give (double) this minion's maximum stats to
        // your Deity.
        super::base(TIMEWARPED_SPAWN_OF_NZOTH).on_deathrattle(spawn_of_nzoth_deathrattle),
        // Timewarped Sweet Tooth: Battlecry and Deathrattle: Get a (2) Corrupted Coin(s).
        super::base(TIMEWARPED_SWEET_TOOTH)
            .on_battlecry(|state, unit, _, _, _| sweet_tooth_battlecry(state, unit))
            .on_deathrattle(sweet_tooth_deathrattle),
        // Timewarped Voidpriest: After you discard a card, get a copy of it. (3 / 6 times per
        // turn.)
        super::base(TIMEWARPED_VOIDPRIEST)
            .on_reset_turn_charges(|u| u.charges = 3 * u.golden_mult() as u32)
            .on_made_golden(|u| u.charges += 3)
            .on_after_friendly_discard(voidpriest_after_discard),
        // Timewarped Warghoul: Taunt. Deathrattle: Trigger an adjacent minion's (adjacent
        // minions') Deathrattle(s) (except Timewarped Warghoul).
        super::base(TIMEWARPED_WARGHOUL).on_deathrattle(warghoul_deathrattle),
    ]
}

// ---------------------------------------------------------------------------
// Minor Timewarp implementations
// ---------------------------------------------------------------------------

fn deathswarmer_damage_taken(ctx: &mut BoardCtx<'_>, self_idx: usize, _amount: i32) {
    let delta = ctx.board[self_idx].golden_mult();
    ctx.auras.undead_bonus_attack += delta;
    let before = cards::stat_snapshot(ctx.board);
    cards::sync_combat_auras(ctx.board, ctx.hand, ctx.auras);
    cards::push_stat_changes(
        ctx.side,
        ctx.board,
        &before,
        "Timewarped Deathswarmer",
        ctx.events,
    );
}

fn duke_aura_bonus(unit: &Unit, auras: &PlayerAuras) -> (i32, i32) {
    let bonus = 4 * auras.cards_discarded as i32 * unit.golden_mult();
    (bonus, bonus)
}

fn necromancer_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(hand_idx) = target_pos else {
        return;
    };
    if hand_idx >= state.hand.len() {
        return;
    }
    let count = state.board[source_pos].golden_mult() as usize;
    if state.discard_hand_card(hand_idx, pool, rng).is_none() {
        return;
    }
    let targets: Vec<usize> = state
        .board
        .iter()
        .enumerate()
        .filter(|(_, u)| u.tribe.matches(Tribe::Aberration))
        .map(|(i, _)| i)
        .take(count)
        .collect();
    for pos in targets {
        cards::grant_board_keyword(state, pos, Keyword::Reborn, false, pool, rng);
    }
}

fn pillager_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(tokens::make_tavern_coin());
    }
}

fn recycler_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(4) {
        return;
    }
    ctx.auras.base_max_gold_bonus += ctx.board[self_idx].golden_mult() as u32;
}

fn rot_after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if target != MinionSlot::Board(self_idx) || state.board[self_idx].charges == 0 {
        return;
    }
    state.board[self_idx].charges -= 1;
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        state.add_to_hand(tokens::make_growing_ooze());
    }
}

/// Record Tavern baseline `(attack, max_health)` in `(counter, stacks)` when Soldier enters play
/// or turns Golden.
fn soldier_sync_tavern_baseline(unit: &mut Unit) {
    unit.counter = unit.attack;
    unit.stacks = unit.max_health;
    unit.charges = 1;
}

fn soldier_summoned_self(unit: &mut Unit, _auras: &mut PlayerAuras, in_combat: bool) {
    if in_combat {
        soldier_combat_start(unit);
    } else if unit.charges == 0 {
        soldier_sync_tavern_baseline(unit);
    }
}

fn soldier_after_action(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let u = &mut state.board[self_idx];
    let mult = u.golden_mult();
    let (prev_atk, prev_hp) = if u.charges == 0 {
        (4 * mult, 6 * mult)
    } else {
        (u.counter, u.stacks)
    };
    let d_atk = u.attack.saturating_sub(prev_atk).max(0);
    let d_hp = u.max_health.saturating_sub(prev_hp).max(0);
    u.counter = u.attack;
    u.stacks = u.max_health;
    u.charges = 1;
    if d_atk > 0 || d_hp > 0 {
        state.auras.deity.attack = state
            .auras
            .deity
            .attack
            .saturating_add(d_atk.saturating_mul(mult));
        state.auras.deity.health = state
            .auras
            .deity
            .health
            .saturating_add(d_hp.saturating_mul(mult));
    }
}

/// Combat uses `(counter, pending)` instead of `stacks` so `on_post_combat_unit` copying
/// `post.stacks` never overwrites the Tavern's `stacks` baseline.
fn soldier_combat_start(unit: &mut Unit) {
    unit.counter = unit.attack;
    unit.pending = unit.max_health.max(0) as u32;
}

fn soldier_combat_checkpoint(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let u = &mut ctx.board[self_idx];
    let prev_atk = u.counter;
    let prev_hp = u.pending as i32;
    let d_atk = u.attack.saturating_sub(prev_atk).max(0);
    let d_hp = u.max_health.saturating_sub(prev_hp).max(0);
    u.counter = u.attack;
    u.pending = u.max_health.max(0) as u32;
    if d_atk > 0 || d_hp > 0 {
        let mult = u.golden_mult();
        let g_atk = d_atk.saturating_mul(mult);
        let g_hp = d_hp.saturating_mul(mult);
        ctx.auras.deity.attack = ctx.auras.deity.attack.saturating_add(g_atk);
        ctx.auras.deity.health = ctx.auras.deity.health.saturating_add(g_hp);
        for idx in 0..ctx.board.len() {
            if ctx.board[idx].is_deity && ctx.board[idx].health > 0 {
                ctx.buff_unit(idx, g_atk, g_hp, "Timewarped Soldier");
            }
        }
    }
}

fn tumor_after_discard(
    state: &mut TavernState,
    self_idx: usize,
    discarded: &Unit,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if discarded.is_spell {
        return;
    }
    let mult = state.board[self_idx].golden_mult();
    let atk = discarded.attack.max(0).saturating_mul(mult);
    let hp = discarded.health.max(0).saturating_mul(mult);
    state.board[self_idx].add_stats(atk, hp);
    for kw in BONUS_KEYWORDS {
        if discarded.has_keyword(kw) {
            cards::grant_board_keyword(state, self_idx, kw, false, pool, rng);
        }
    }
}

fn willbreaker_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let is_golden = state.board[source_pos].is_golden;
    let spell_count = if is_golden { 6 } else { 3 };
    let casts_allowed = if is_golden { 2 } else { 1 };
    let group_id = state.next_willbreaker_group;
    state.next_willbreaker_group += 1;

    for _ in 0..spell_count {
        if state.hand.len() >= 10 {
            break;
        }
        let mut spell = spells::draw_random_tavern_spell(state.tavern_tier, rng);
        spell.willbreaker_group = group_id;
        spell.willbreaker_remaining = casts_allowed;
        state.add_to_hand(spell);
    }
}

// ---------------------------------------------------------------------------
// Major Timewarp implementations
// ---------------------------------------------------------------------------

fn anubarak_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.from_hand || !played.tribe.matches(Tribe::Undead) {
        return;
    }
    state.auras.undead_bonus_attack += 3 * state.board[self_idx].golden_mult();
    state.sync_all_auras();
}

fn caretaker_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let count = 5 * dying.golden_mult();
    let mut excess = 0;
    for _ in 0..count {
        let skel = tokens::make_skeleton(false, ctx.auras);
        if ctx.summon_as(dying.id, skel, "Deathrattle").is_none() {
            excess += 1;
        }
    }
    if excess > 0 {
        ctx.auras.undead_bonus_attack += excess;
        let before = cards::stat_snapshot(ctx.board);
        cards::sync_combat_auras(ctx.board, ctx.hand, ctx.auras);
        cards::push_stat_changes(
            ctx.side,
            ctx.board,
            &before,
            "Timewarped Caretaker",
            ctx.events,
        );
    }
}

fn converter_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let buff = (4 + ctx.auras.cards_discarded as i32) * dying.golden_mult();
    ctx.auras.deity.attack = ctx.auras.deity.attack.saturating_add(buff);
    ctx.auras.deity.health = ctx.auras.deity.health.saturating_add(buff);
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].is_deity && ctx.board[idx].health > 0 {
            ctx.buff_unit(idx, buff, buff, "Timewarped Converter");
        }
    }
}

fn eye_of_gorath_soc(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(pos) = ctx
        .board
        .iter()
        .position(|u| u.id == self_id && u.health > 0)
    else {
        return;
    };
    let mult = if is_golden { 2 } else { 1 };
    let d_atk = ctx.auras.deity.attack.max(0).saturating_mul(mult);
    let d_hp = ctx.auras.deity.health.max(0).saturating_mul(mult);
    if d_atk > 0 || d_hp > 0 {
        ctx.buff_unit(pos, d_atk, d_hp, "Timewarped Eye of Go'rath");
    }
}

fn ghoulacabra_summoned_self(unit: &mut Unit, auras: &mut PlayerAuras, _in_combat: bool) {
    unit.counter = auras.deathrattles_triggered as i32;
    unit.charges = 1;
}

fn ghoulacabra_sync_tavern_counter(state: &mut TavernState, self_idx: usize) {
    state.board[self_idx].counter = state.auras.deathrattles_triggered as i32;
    state.board[self_idx].charges = 1;
}

fn ghoulacabra_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.charges = post.charges;
    }
}

fn ghoulacabra_after_action(
    state: &mut TavernState,
    self_idx: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let cur = state.auras.deathrattles_triggered as i32;
    let u = &mut state.board[self_idx];
    let prev = if u.charges == 0 { 0 } else { u.counter };
    u.counter = cur;
    u.charges = 1;
    let delta = cur.saturating_sub(prev);
    if delta <= 0 {
        return;
    }
    let mult = u.golden_mult();
    let d_atk = 3i32.saturating_mul(delta).saturating_mul(mult);
    let d_hp = 2i32.saturating_mul(delta).saturating_mul(mult);
    for minion in &mut state.board {
        minion.add_stats(d_atk, d_hp);
    }
}

fn ghoulacabra_flush_combat(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let cur = ctx.auras.deathrattles_triggered as i32;
    let u = &mut ctx.board[self_idx];
    if u.charges == 0 {
        u.counter = cur;
        u.charges = 1;
        return;
    }
    let delta = cur.saturating_sub(u.counter);
    u.counter = cur;
    if delta <= 0 {
        return;
    }
    let mult = u.golden_mult();
    let d_atk = 3i32.saturating_mul(delta).saturating_mul(mult);
    let d_hp = 2i32.saturating_mul(delta).saturating_mul(mult);
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health <= 0 {
            continue;
        }
        if ctx.in_combat {
            ctx.board[idx].perm_atk_gained += d_atk;
            ctx.board[idx].perm_hp_gained += d_hp;
        }
        ctx.buff_unit(idx, d_atk, d_hp, "Timewarped Ghoul-acabra");
    }
}

fn hag_soc(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(pos) = ctx
        .board
        .iter()
        .position(|u| u.id == self_id && u.health > 0)
    else {
        return;
    };
    let mut targets = Vec::with_capacity(2);
    if is_golden {
        if let Some(left) = pos.checked_sub(1) {
            targets.push(left);
        }
    }
    if pos + 1 < ctx.board.len() {
        targets.push(pos + 1);
    }
    for t in targets {
        if ctx.board[t].health > 0 && ctx.board[t].tribe.matches(Tribe::Undead) {
            cards::grant_combat_keyword(ctx, t, Keyword::Reborn);
            if !ctx.board[t]
                .dark_gifts
                .iter()
                .any(|g| g.card_id == crate::dark_gifts::persisting_horror::ID)
            {
                ctx.board[t].dark_gifts.push(DarkGift {
                    card_id: crate::dark_gifts::persisting_horror::ID,
                    counter: 0,
                    stacks: 0,
                });
            }
        }
    }
}

fn huhuran_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if !played.from_hand || played.magnetized {
        return;
    }
    let pos = played.board_pos;
    if pos >= state.board.len() {
        return;
    }
    let has_dr = cards::has_deathrattle(&state.board[pos])
        || !state.board[pos].temp_extra_deathrattles.is_empty();
    let has_rally = cards::has_rally(&state.board[pos]);
    if !has_dr && !has_rally {
        return;
    }
    let times = state.board[self_idx].golden_mult();
    for _ in 0..times {
        if pos >= state.board.len() || state.board[pos].card_id != played.card_id {
            break;
        }
        if has_dr {
            cards::trigger_tavern_deathrattle(state, pos, pool, rng);
        }
        if pos >= state.board.len() || state.board[pos].card_id != played.card_id {
            break;
        }
        if has_rally {
            cards::trigger_tavern_rally(state, pos, pool, rng);
        }
    }
}

fn kthir_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let buff_per_card = 5 * state.board[source_pos].golden_mult();
    let initial_len = state.hand.len();
    let mut discarded = 0i32;
    for idx in (0..initial_len).rev() {
        if idx < state.hand.len() && state.discard_hand_card(idx, pool, rng).is_some() {
            discarded += 1;
        }
    }
    if discarded > 0 {
        let total = buff_per_card.saturating_mul(discarded);
        for u in &mut state.board {
            u.add_stats(total, total);
        }
    }
}

fn nightmare_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let candidates: Vec<usize> = ctx
        .board
        .iter()
        .enumerate()
        .filter(|(_, u)| u.health > 0 && u.id != dying.id && u.tribe.matches(Tribe::Undead))
        .map(|(i, _)| i)
        .collect();
    if candidates.is_empty() {
        return;
    }
    let pick = if candidates.len() == 1 {
        candidates[0]
    } else {
        candidates[ctx.rng.below(candidates.len())]
    };
    ctx.board[pick].dark_gifts.push(DarkGift {
        card_id: TIMEWARPED_NIGHTMARE,
        counter: i32::from(dying.is_golden),
        stacks: 0,
    });
}

fn nightmare_granted_deathrattle(dying: &Unit, gift: &DarkGift, ctx: &mut BoardCtx<'_>) {
    let mut summoned = super::base(TIMEWARPED_NIGHTMARE).instantiate();
    summoned.not_from_pool = true;
    if gift.counter != 0 {
        summoned.make_golden();
    }
    ctx.summon(dying.id, summoned);
}

fn replicator_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let discard_indices: Vec<usize> = ctx
        .hand
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, u)| !u.is_locked())
        .take(2)
        .map(|(i, _)| i)
        .collect();
    if discard_indices.len() < 2 {
        return;
    }
    for idx in discard_indices {
        let discarded = ctx.hand.remove(idx);
        if idx < ctx.hand_summoned.len() {
            ctx.hand_summoned.remove(idx);
        }
        if idx < ctx.hand_given_by.len() {
            ctx.hand_given_by.remove(idx);
        }
        ctx.auras.cards_discarded += 1;
        apply_combat_discard_effect(&discarded, ctx);
    }
    let mut summoned = super::base(TIMEWARPED_REPLICATOR).instantiate();
    summoned.not_from_pool = true;
    if dying.is_golden {
        summoned.make_golden();
    }
    ctx.summon(dying.id, summoned);
}

fn apply_combat_discard_effect(discarded: &Unit, ctx: &mut BoardCtx<'_>) {
    match discarded.card_id {
        tokens::TOKEN_GROWING_OOZE => {
            let mult = 1 + ctx.auras.counter(tokens::TOKEN_GROWING_OOZE);
            let atk = 2 * mult;
            let hp = mult;
            for idx in 0..ctx.board.len() {
                if ctx.board[idx].health > 0 {
                    ctx.buff_unit(idx, atk, hp, "Growing Ooze");
                }
            }
            ctx.auras.deity.attack = ctx.auras.deity.attack.saturating_add(atk);
            ctx.auras.deity.health = ctx.auras.deity.health.saturating_add(hp);
            ctx.auras.add_counter(tokens::TOKEN_GROWING_OOZE, 1);
        }
        spells::SPELL_CORRUPTED_COIN => {
            ctx.auras.base_max_gold_bonus += 2;
        }
        tokens::SPELL_SLUDGE_CORROSION => {
            for _ in 0..2 {
                let mut cast_ctx = ctx.cast_ctx();
                cards::cast_tavern_spell_in_combat(&mut cast_ctx, |c| {
                    let (atk, hp) = cards::spell_stat_buff_on_board(c.board, c.auras, 1, 1);
                    for idx in 0..c.board.len() {
                        if c.board[idx].health > 0 {
                            c.buff_unit(idx, atk, hp, "Sludge Corrosion");
                        }
                    }
                });
            }
        }
        spells::SPELL_ENERGIZING_CHAMBER => {
            for _ in 0..2 {
                let mut cast_ctx = ctx.cast_ctx();
                cards::cast_tavern_spell_in_combat(&mut cast_ctx, |c| {
                    let (atk, hp) = cards::spell_stat_buff_on_board(c.board, c.auras, 7, 7);
                    c.auras.deity.attack = c.auras.deity.attack.saturating_add(atk);
                    c.auras.deity.health = c.auras.deity.health.saturating_add(hp);
                    for idx in 0..c.board.len() {
                        if c.board[idx].is_deity && c.board[idx].health > 0 {
                            c.buff_unit(idx, atk, hp, "Energizing Chamber");
                        }
                    }
                });
            }
        }
        _ => {}
    }
}

fn sergeant_stat_threshold(unit: &mut Unit) {
    let prev = if unit.charges == 0 {
        8 * unit.golden_mult()
    } else {
        unit.counter
    };
    if unit.attack > prev {
        unit.stacks += 1;
        unit.counter = unit.attack;
        unit.charges = 1;
    } else if unit.charges != 0 {
        unit.counter = unit.attack;
    }
}

fn sergeant_made_golden(unit: &mut Unit) {
    // `make_golden` calls `add_stats(base_atk, base_hp)` after doubling `base_attack`.
    // If `charges` was already 1, `sergeant_stat_threshold` counted the Golden base-stat doubling
    // as an Attack gain — undo that one increment.
    if unit.charges != 0 && unit.stacks > 0 {
        unit.stacks -= 1;
    }
    unit.counter = unit.attack;
    unit.charges = 1;
}

fn sergeant_summoned_self(unit: &mut Unit, _auras: &mut PlayerAuras, _in_combat: bool) {
    if unit.charges == 0 {
        unit.counter = unit.attack;
        unit.charges = 1;
    }
}

fn sergeant_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let hp = 3i32
        .saturating_mul(1 + dying.stacks)
        .saturating_mul(dying.golden_mult());
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health > 0 && ctx.board[idx].id != dying.id {
            ctx.buff_unit(idx, 0, hp, "Timewarped Sergeant");
        }
    }
}

fn spawn_of_nzoth_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let mult = dying.golden_mult();
    let d_atk = dying
        .max_attack
        .max(dying.attack)
        .max(0)
        .saturating_mul(mult);
    let d_hp = dying
        .max_health
        .max(dying.health)
        .max(0)
        .saturating_mul(mult);
    ctx.auras.deity.attack = ctx.auras.deity.attack.saturating_add(d_atk);
    ctx.auras.deity.health = ctx.auras.deity.health.saturating_add(d_hp);
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].is_deity && ctx.board[idx].health > 0 {
            ctx.buff_unit(idx, d_atk, d_hp, "Timewarped Spawn of N'Zoth");
        }
    }
}

fn sweet_tooth_battlecry(state: &mut TavernState, unit: &Unit) {
    for _ in 0..unit.golden_mult() {
        if let Some(coin) = spells::spell_by_id(spells::SPELL_CORRUPTED_COIN) {
            state.add_to_hand(coin);
        }
    }
}

fn sweet_tooth_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        if let Some(coin) = spells::spell_by_id(spells::SPELL_CORRUPTED_COIN) {
            ctx.add_to_hand(coin);
        }
    }
}

fn voidpriest_after_discard(
    state: &mut TavernState,
    self_idx: usize,
    discarded: &Unit,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if state.board[self_idx].charges == 0 {
        return;
    }
    state.board[self_idx].charges -= 1;
    let mut copy = discarded.clone();
    copy.id = 0;
    copy.willbreaker_group = 0;
    copy.willbreaker_remaining = 0;
    copy.locked = false;
    copy.locked_turns = 0;
    copy.not_from_pool = true;
    state.add_to_hand(copy);
}

fn warghoul_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let assign_temp_ids = !ctx.in_combat && ctx.board.iter().any(|u| u.id == 0);
    let mut temp_assigned: Vec<UnitId> = Vec::new();
    if assign_temp_ids {
        let mut next = ctx
            .board
            .iter()
            .map(|u| u.id)
            .max()
            .unwrap_or(0)
            .max(100_000);
        for u in ctx.board.iter_mut() {
            if u.id == 0 {
                next = next.saturating_add(1);
                u.id = next;
                temp_assigned.push(next);
            }
        }
    }

    let (left_idx, right_idx) = if dying.id != 0 {
        if let Some(self_pos) = ctx.board.iter().position(|u| u.id == dying.id) {
            (
                self_pos.checked_sub(1),
                (self_pos + 1 < ctx.board.len()).then_some(self_pos + 1),
            )
        } else {
            (
                ctx.cursor.checked_sub(1),
                (ctx.cursor < ctx.board.len()).then_some(ctx.cursor),
            )
        }
    } else {
        (
            ctx.cursor.checked_sub(1),
            (ctx.cursor < ctx.board.len()).then_some(ctx.cursor),
        )
    };

    let eligible = |idx: usize| -> Option<UnitId> {
        let u = ctx.board.get(idx)?;
        if u.health > 0
            && u.card_id != TIMEWARPED_WARGHOUL
            && !u.extra_deathrattles.contains(&TIMEWARPED_WARGHOUL)
            && !u.temp_extra_deathrattles.contains(&TIMEWARPED_WARGHOUL)
            && (cards::has_deathrattle(u) || !u.temp_extra_deathrattles.is_empty())
        {
            Some(u.id)
        } else {
            None
        }
    };

    let mut targets: Vec<UnitId> = [left_idx, right_idx]
        .into_iter()
        .flatten()
        .filter_map(eligible)
        .collect();
    if targets.is_empty() {
        if !temp_assigned.is_empty() {
            for u in ctx.board.iter_mut() {
                if temp_assigned.contains(&u.id) {
                    u.id = 0;
                }
            }
        }
        return;
    }
    if !dying.is_golden && targets.len() > 1 {
        let pick = ctx.rng.below(targets.len());
        targets = vec![targets[pick]];
    }

    let mut warghoul_cursor = ctx.cursor;
    for target_id in targets {
        let Some(dr_idx) = ctx
            .board
            .iter()
            .position(|u| u.id == target_id && u.health > 0)
        else {
            continue;
        };
        let dr_unit = ctx.board[dr_idx].clone();
        let dr_mult = 1 + cards::board_passive(ctx.board, Passive::ExtraDeathrattles);
        let extra = if ctx.in_combat {
            crate::trinkets::extra_deathrattles(ctx.auras, &dr_unit)
        } else {
            0
        };
        let pre_len = ctx.board.len();
        ctx.cursor = dr_idx + 1;
        for _ in 0..dr_mult + extra {
            cards::on_deathrattle(&dr_unit, ctx);
        }
        let added = ctx.board.len().saturating_sub(pre_len);
        if dr_idx < warghoul_cursor {
            warghoul_cursor += added;
        }
    }
    ctx.cursor = warghoul_cursor.min(ctx.board.len());
    if !temp_assigned.is_empty() {
        for u in ctx.board.iter_mut() {
            if temp_assigned.contains(&u.id) {
                u.id = 0;
            }
        }
    }
}
