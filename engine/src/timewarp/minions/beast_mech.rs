//! Timewarped Tavern Beast and Mech minions (`docs/timewarp.md`, Patch 37.2).
//!
//! Covers 27 of the 28 Season 15 Beast & Mech Timewarped minions:
//! - Minor (12 implemented, 1 deferred):
//!   - `Timewarped Alleycat`, `Timewarped Annoy-o-Tron`, `Timewarped Boar`, `Timewarped Copter`,
//!     `Timewarped Cub`, `Timewarped Fruit Vendor`, `Timewarped Hyena`,
//!     `Timewarped Muscle-o-Tron`, `Timewarped Recyclebot`, `Timewarped Rylak`,
//!     `Timewarped Saurolisk`, `Timewarped Sensei`
//!   - Deferred: `Timewarped Mothership` (requires Protoss minion catalog, deferred with `Artanis`)
//! - Major (15 implemented, 0 deferred):
//!   - `Timewarped Bronze Gatekeeper`, `Timewarped Bubblebot`, `Timewarped Cage Gnawer`,
//!     `Timewarped Chameleon`, `Timewarped Clunker`, `Timewarped Goldrinn`,
//!     `Timewarped Hardlight`, `Timewarped Hawkstrider`, `Timewarped Immortal`,
//!     `Timewarped Interpreter`, `Timewarped Jungle King`, `Timewarped Sabercat`,
//!     `Timewarped Sanctifier`, `Timewarped Tamuzo`, `Timewarped Wargear`

use crate::cards::{
    self, spells, tokens, BoardCtx, CardFlags, CardTemplate, CombatCastCtx, Passive, Played,
};
use crate::combat::MAX_BOARD_SIZE;
use crate::events::Event;
use crate::model::{
    CardId, DarkGift, EffectDuration, Keyword, PlayerAuras, PlayerEffect, Tribe, Unit, UnitId,
    BONUS_KEYWORDS,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

// ---- Minor Timewarp Beast & Mech minions ----
pub const TIMEWARPED_ALLEYCAT: CardId = 126_343;
pub const TIMEWARPED_ANNOY_O_TRON: CardId = 126_239;
pub const TIMEWARPED_BOAR: CardId = 127_097;
pub const TIMEWARPED_COPTER: CardId = 127_517;
pub const TIMEWARPED_CUB: CardId = 136_232;
pub const TIMEWARPED_FRUIT_VENDOR: CardId = 136_230;
pub const TIMEWARPED_HYENA: CardId = 127_714;
pub const TIMEWARPED_MUSCLE_O_TRON: CardId = 135_007;
pub const TIMEWARPED_RECYCLEBOT: CardId = 136_276;
pub const TIMEWARPED_RYLAK: CardId = 136_228;
pub const TIMEWARPED_SAUROLISK: CardId = 127_126;
pub const TIMEWARPED_SENSEI: CardId = 127_245;

// ---- Major Timewarp Beast & Mech minions ----
pub const TIMEWARPED_BRONZE_GATEKEEPER: CardId = 136_292;
pub const TIMEWARPED_BUBBLEBOT: CardId = 136_298;
pub const TIMEWARPED_CAGE_GNAWER: CardId = 136_238;
pub const TIMEWARPED_CHAMELEON: CardId = 126_525;
pub const TIMEWARPED_CLUNKER: CardId = 136_294;
pub const TIMEWARPED_GOLDRINN: CardId = 128_111;
pub const TIMEWARPED_HARDLIGHT: CardId = 135_019;
pub const TIMEWARPED_HAWKSTRIDER: CardId = 128_211;
pub const TIMEWARPED_IMMORTAL: CardId = 127_773;
pub const TIMEWARPED_INTERPRETER: CardId = 127_739;
pub const TIMEWARPED_JUNGLE_KING: CardId = 126_548;
pub const TIMEWARPED_SABERCAT: CardId = 136_024;
pub const TIMEWARPED_SANCTIFIER: CardId = 136_296;
pub const TIMEWARPED_TAMUZO: CardId = 127_769;
pub const TIMEWARPED_WARGEAR: CardId = 129_109;

pub fn templates() -> Vec<CardTemplate> {
    vec![
        // ---- Minor ----
        super::base(TIMEWARPED_ALLEYCAT).on_end_of_turn(alleycat_end_of_turn),
        super::base(TIMEWARPED_ANNOY_O_TRON),
        super::base(TIMEWARPED_BOAR)
            .on_died(boar_died)
            .on_player_combat_space(boar_combat_space)
            .on_player_end_turn(boar_end_turn),
        super::base(TIMEWARPED_COPTER)
            .with_flags(CardFlags::AVENGE)
            .on_friendly_death(copter_friendly_death),
        super::base(TIMEWARPED_CUB).on_deathrattle(cub_deathrattle),
        super::base(TIMEWARPED_FRUIT_VENDOR).on_activate(fruit_vendor_activate),
        super::base(TIMEWARPED_HYENA).on_friendly_death(hyena_friendly_death),
        super::base(TIMEWARPED_MUSCLE_O_TRON)
            .with_flags(CardFlags::MISSION)
            .on_after_friendly_play(muscle_o_tron_after_play),
        super::base(TIMEWARPED_RECYCLEBOT).on_sell(recyclebot_on_sell),
        super::base(TIMEWARPED_RYLAK).on_deathrattle(rylak_deathrattle),
        super::base(TIMEWARPED_SAUROLISK)
            .on_summoned_self(saurolisk_summoned_self)
            .on_turn_start(saurolisk_turn_start)
            .on_after_action(saurolisk_after_action)
            .on_combat_start(saurolisk_combat_start)
            .on_combat_checkpoint(saurolisk_combat_checkpoint)
            .on_friendly_death(saurolisk_friendly_death)
            .on_sync_aura(saurolisk_sync_aura)
            .on_post_combat(saurolisk_post_combat)
            .on_merge_golden(saurolisk_merge_golden),
        super::base(TIMEWARPED_SENSEI).on_end_of_turn(sensei_end_of_turn),
        // ---- Major ----
        super::base(TIMEWARPED_BRONZE_GATEKEEPER),
        super::base(TIMEWARPED_BUBBLEBOT)
            .on_start_of_combat(bubblebot_start_of_combat)
            .on_gift_absorb_shield_hit(bubblebot_absorb_shield_hit),
        super::base(TIMEWARPED_CAGE_GNAWER).on_friendly_attack(cage_gnawer_friendly_attack),
        super::base(TIMEWARPED_CHAMELEON).on_start_of_combat(chameleon_start_of_combat),
        super::base(TIMEWARPED_CLUNKER).on_activate(clunker_activate),
        super::base(TIMEWARPED_GOLDRINN).on_deathrattle(goldrinn_deathrattle),
        super::base(TIMEWARPED_HARDLIGHT)
            .with_keyword(Keyword::DivineShield)
            .on_after_friendly_divine_shield_prevented(hardlight_shield_prevented),
        super::base(TIMEWARPED_HAWKSTRIDER).on_start_of_combat(hawkstrider_start_of_combat),
        super::base(TIMEWARPED_IMMORTAL).on_start_of_combat(immortal_start_of_combat),
        super::base(TIMEWARPED_INTERPRETER).on_after_friendly_play(interpreter_after_play),
        super::base(TIMEWARPED_JUNGLE_KING)
            .on_friendly_summon(jungle_king_friendly_summon)
            .on_after_spell_cast(jungle_king_after_spell_cast)
            .on_combat_spell_cast(jungle_king_combat_spell_cast),
        super::base(TIMEWARPED_SABERCAT).on_friendly_death(sabercat_friendly_death),
        super::base(TIMEWARPED_SANCTIFIER).on_end_of_turn(sanctifier_end_of_turn),
        super::base(TIMEWARPED_TAMUZO).on_friendly_summon(tamuzo_friendly_summon),
        super::base(TIMEWARPED_WARGEAR).on_magnetize_transfer(wargear_magnetize_transfer),
    ]
}

// =========================================================================
// Shared helpers
// =========================================================================

fn random_tribe_minion(auras: &PlayerAuras, tribe: Tribe, max_tier: u32, rng: &mut Rng) -> Option<Unit> {
    let tier_cap = max_tier.max(1);
    let mut cands: Vec<&CardTemplate> = cards::game_templates(auras)
        .iter()
        .filter(|t| t.tribe.matches(tribe) && t.tavern_tier <= tier_cap)
        .collect();
    if cands.is_empty() {
        cands = cards::game_templates(auras)
            .iter()
            .filter(|t| t.tribe.matches(tribe))
            .collect();
    }
    if cands.is_empty() {
        return None;
    }
    let idx = if cands.len() == 1 {
        0
    } else {
        rng.below(cands.len())
    };
    Some(cands[idx].instantiate())
}

/// Cast `Goldrinn's Blessing` in combat: your Beasts have +1/+1 (+ spell power) this game.
fn goldrinns_blessing_in_combat(ctx: &mut CombatCastCtx<'_>) {
    let (atk, hp) = cards::spell_stat_buff_on_board(ctx.board, ctx.auras, 1, 1);
    ctx.auras.beast_bonus_atk += atk;
    ctx.auras.beast_bonus_hp += hp;
    ctx.sync_auras("Goldrinn's Blessing");
}

// =========================================================================
// Minor Timewarp minions
// =========================================================================

/// `Timewarped Alleycat` — At the end of your turn, summon 1 (2 if Golden) Tabbycat with this
/// minion's stats.
fn alleycat_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, rng: &mut Rng) {
    let count = state.board[self_idx].golden_mult();
    let atk = state.board[self_idx].attack;
    let hp = state.board[self_idx].health;
    let aura_applied = state.board[self_idx].aura_applied;
    for _ in 0..count {
        let mut cat = tokens::make_tabbycat(false);
        cat.attack = atk;
        cat.health = hp;
        cat.max_attack = atk;
        cat.max_health = hp;
        cat.aura_applied = aura_applied;
        if state.board.len() >= MAX_BOARD_SIZE {
            cards::on_tavern_excess_summon(state, &cat, rng);
            continue;
        }
        let insert_pos = (self_idx + 1).min(state.board.len());
        state.board.insert(insert_pos, cat);
        cards::on_tavern_summon(&mut state.board, &mut state.auras, insert_pos);
        state.check_and_resolve_triple(tokens::TOKEN_TABBYCAT);
    }
}

/// `Timewarped Boar` — Whenever every third friendly Timewarped Boar dies, get 1 (2 if Golden)
/// random Golden Beast.
fn boar_died(dying: &Unit, auras: &mut PlayerAuras) {
    auras.add_counter(TIMEWARPED_BOAR, 1);
    if auras.counter(TIMEWARPED_BOAR) % 3 == 0 {
        auras.add_effect(
            TIMEWARPED_BOAR,
            dying.golden_mult() as u32,
            EffectDuration::Game,
        );
    }
}

fn boar_combat_space(ctx: &mut BoardCtx<'_>, effect: &mut PlayerEffect) {
    let count = std::mem::take(&mut effect.stacks);
    for _ in 0..count {
        if let Some(mut beast) = random_tribe_minion(ctx.auras, Tribe::Beast, ctx.hero_tier, ctx.rng)
        {
            beast.make_golden();
            ctx.add_to_hand(beast);
        }
    }
}

fn boar_end_turn(
    state: &mut TavernState,
    effect: &mut PlayerEffect,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let count = std::mem::take(&mut effect.stacks);
    for _ in 0..count {
        if let Some(mut beast) =
            random_tribe_minion(&state.auras, Tribe::Beast, state.tavern_tier, rng)
        {
            beast.make_golden();
            state.add_to_hand(beast);
        }
    }
}

/// `Timewarped Copter` — Divine Shield. Avenge (3): Get 1 (2 if Golden) random Mech.
fn copter_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(3) {
        return;
    }
    let count = ctx.board[self_idx].golden_mult();
    for _ in 0..count {
        if let Some(mech) = random_tribe_minion(ctx.auras, Tribe::Mech, ctx.hero_tier, ctx.rng) {
            ctx.add_to_hand(mech);
        }
    }
}

/// `Timewarped Cub` — Deathrattle: Get 1 (2 if Golden) Goldrinn's Blessing.
fn cub_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(spells::make_goldrinns_blessing());
    }
}

/// `Timewarped Fruit Vendor` — Activate (0): Get 3 (6 if Golden) Tavern Dish Bananas.
fn fruit_vendor_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let count = 3 * state.board[source_pos].golden_mult();
    for _ in 0..count {
        state.add_to_hand(spells::make_tavern_dish_banana());
    }
}

/// `Timewarped Hyena` — Whenever a friendly Beast dies, gain +2/+3 (+4/+6 if Golden) permanently.
fn hyena_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, dying: &Unit) {
    if !dying.tribe.matches(Tribe::Beast) {
        return;
    }
    let mult = ctx.board[self_idx].golden_mult();
    let atk = 2 * mult;
    let hp = 3 * mult;
    if ctx.in_combat {
        ctx.board[self_idx].perm_atk_gained += atk;
        ctx.board[self_idx].perm_hp_gained += hp;
    }
    ctx.buff_unit(self_idx, atk, hp, "Timewarped Hyena");
}

/// `Timewarped Muscle-o-Tron` — Mission: Magnetize 3 Mechs to this to double (triple if Golden)
/// this minion's stats.
fn muscle_o_tron_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.magnetized || played.board_pos != self_idx || !played.tribe.matches(Tribe::Mech) {
        return;
    }
    let unit = &mut state.board[self_idx];
    if unit.threshold_triggered {
        return;
    }
    unit.counter += 1;
    if unit.counter < 3 {
        return;
    }
    unit.threshold_triggered = true;
    let factor = unit.golden_mult(); // 1 -> +1x (doubles), 2 -> +2x (triples)
    let add_atk = unit.attack.saturating_mul(factor);
    let add_hp = unit.health.saturating_mul(factor);
    unit.add_stats(add_atk, add_hp);
}

/// `Timewarped Recyclebot` — When you sell this, get 1 (2 if Golden) Magnetic Satellite with this
/// minion's Bonus Keywords and stats.
fn recyclebot_on_sell(state: &mut TavernState, card: &Unit, _: &mut CardPool, _: &mut Rng) {
    let count = card.golden_mult();
    for _ in 0..count {
        let mut sat = tokens::make_satellite(false);
        sat.attack = card.attack;
        sat.health = card.health;
        sat.base_attack = card.attack;
        sat.base_health = card.health;
        sat.sync_max_stats();
        for kw in BONUS_KEYWORDS {
            if card.has_keyword(kw) {
                sat.apply_keyword(kw, kw == Keyword::DivineShield);
            }
        }
        state.add_to_hand(sat);
    }
}

/// `Timewarped Rylak` — Taunt. Deathrattle: Trigger the Battlecries of adjacent minions (twice if
/// Golden).
fn rylak_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    // When triggered in the Tavern without `with_distinct_board_ids`, board units have `id == 0`;
    // assign temporary ids only when needed so we don't clobber outer distinct board ids.
    let assign_temp_ids = !ctx.in_combat && ctx.board.iter().any(|u| u.id == 0);
    if assign_temp_ids {
        for (i, u) in ctx.board.iter_mut().enumerate() {
            u.id = (i + 1) as UnitId;
        }
    }

    let adj_indices: Vec<usize> =
        if let Some(pos) = ctx.board.iter().position(|u| u.id == dying.id && u.health > 0) {
            [
                pos.checked_sub(1),
                (pos + 1 < ctx.board.len()).then_some(pos + 1),
            ]
            .into_iter()
            .flatten()
            .collect()
        } else {
            [
                ctx.cursor.checked_sub(1),
                (ctx.cursor < ctx.board.len()).then_some(ctx.cursor),
            ]
            .into_iter()
            .flatten()
            .collect()
        };

    let adj_ids: Vec<UnitId> = adj_indices
        .into_iter()
        .filter_map(|i| {
            let u = ctx.board.get(i)?;
            (u.health > 0 && cards::hooks(u.card_id).battlecry.is_some()).then_some(u.id)
        })
        .collect();

    if adj_ids.is_empty() {
        if assign_temp_ids {
            for u in ctx.board.iter_mut() {
                u.id = 0;
            }
        }
        return;
    }

    let repeats = dying.golden_mult();
    let mut pool = CardPool::new(cards::game_templates(ctx.auras).to_vec());

    for _ in 0..repeats {
        for &adj_id in &adj_ids {
            let Some(adj_pos) = ctx
                .board
                .iter()
                .position(|u| u.id == adj_id && u.health > 0)
            else {
                continue;
            };

            let before_stats: Vec<(UnitId, i32, i32)> =
                ctx.board.iter().map(|u| (u.id, u.attack, u.health)).collect();

            let mut tmp = TavernState::new();
            tmp.tavern_tier = ctx.hero_tier.max(1);
            tmp.triples_deferred = true;
            tmp.board = ctx.board.clone();
            tmp.auras = ctx.auras.clone();

            cards::trigger_board_battlecry(&mut tmp, adj_pos, &mut pool, ctx.rng);

            // Auto-resolve any Discover/Choose-One prompts triggered during combat.
            while let Some(opts) = tmp.discover_pending.take() {
                if !opts.is_empty() {
                    let pick = if opts.len() == 1 {
                        0
                    } else {
                        ctx.rng.below(opts.len())
                    };
                    let chosen = opts[pick].clone();
                    if let Some(cb) = chosen.discover_callback {
                        if let Some(f) = cards::hooks(cb).choose {
                            f(&mut tmp, &chosen, &mut pool, ctx.rng);
                        }
                    } else if cards::hooks(chosen.card_id).has(CardFlags::CHOOSE_ONE_OPTION) {
                        if let Some(f) = cards::hooks(chosen.card_id).choose {
                            f(&mut tmp, &chosen, &mut pool, ctx.rng);
                        }
                    } else {
                        tmp.add_to_hand(chosen);
                    }
                }
                if tmp.discover_pending.is_none() && !tmp.discover_queue.is_empty() {
                    tmp.discover_pending = Some(tmp.discover_queue.remove(0));
                }
            }

            *ctx.auras = tmp.auras;

            // Sync newly summoned units and stat changes back onto `ctx.board`.
            for u in &mut tmp.board {
                if u.id == 0 {
                    if ctx.in_combat {
                        u.id = *ctx.next_id;
                        *ctx.next_id += 1;
                        if u.tribe.matches(Tribe::Beast) && *ctx.beast_bonus_atk != 0 {
                            u.add_stats(*ctx.beast_bonus_atk, 0);
                        }
                        ctx.events.push(Event::UnitSummoned {
                            side: ctx.side,
                            source: dying.id,
                            unit: u.id,
                            name: u.name.clone(),
                            attack: u.attack,
                            health: u.health,
                            reason: "Timewarped Rylak",
                        });
                    }
                } else if let Some(&(_, old_atk, old_hp)) =
                    before_stats.iter().find(|&&(id, _, _)| id == u.id)
                {
                    if u.attack != old_atk || u.health != old_hp {
                        ctx.events.push(Event::StatBuff {
                            side: ctx.side,
                            unit: u.id,
                            atk_delta: u.attack - old_atk,
                            hp_delta: u.health - old_hp,
                            attack: u.attack,
                            health: u.health,
                            reason: "Timewarped Rylak",
                        });
                    }
                }
            }

            let old_len = ctx.board.len();
            *ctx.board = tmp.board;
            if ctx.board.len() > old_len {
                ctx.cursor = (ctx.cursor + ctx.board.len() - old_len).min(ctx.board.len());
            } else {
                ctx.cursor = ctx.cursor.min(ctx.board.len());
            }

            for card in tmp.hand.into_iter().chain(tmp.waiting_for_hand) {
                ctx.add_to_hand(card);
            }
        }
    }

    if assign_temp_ids {
        for u in ctx.board.iter_mut() {
            u.id = 0;
        }
    }
}

/// `Timewarped Saurolisk` — After you trigger a Deathrattle, gain +4/+3 (+8/+6 if Golden)
/// permanently.
///
/// Tracks `auras.deathrattles_triggered` via `counter` while on board (`charges == 1` in Tavern,
/// `charges == 2` in combat; `0` while in shop/hand so unplayed copies never trigger).
fn saurolisk_summoned_self(unit: &mut Unit, auras: &mut PlayerAuras, in_combat: bool) {
    unit.charges = if in_combat { 2 } else { 1 };
    unit.counter = auras.deathrattles_triggered as i32;
}

fn saurolisk_turn_start(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    state.board[self_idx].charges = 1;
    state.board[self_idx].counter = state.auras.deathrattles_triggered as i32;
}

fn saurolisk_after_action(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    if state.board[self_idx].charges != 1 {
        state.board[self_idx].charges = 1;
        state.board[self_idx].counter = state.auras.deathrattles_triggered as i32;
    }
}

fn saurolisk_combat_start(unit: &mut Unit) {
    unit.charges = 0;
    unit.perm_atk_gained = 0;
    unit.perm_hp_gained = 0;
}

fn saurolisk_combat_checkpoint(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let unit = &mut ctx.board[self_idx];
    if unit.charges != 2 {
        unit.charges = 2;
        unit.counter = ctx.auras.deathrattles_triggered as i32;
    } else {
        saurolisk_sync_aura(unit, ctx.auras);
    }
}

fn saurolisk_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    let expected = if ctx.in_combat { 2 } else { 1 };
    let unit = &mut ctx.board[self_idx];
    if unit.charges != expected {
        unit.charges = expected;
        unit.counter = ctx.auras.deathrattles_triggered as i32;
    }
}

fn saurolisk_sync_aura(unit: &mut Unit, auras: &PlayerAuras) {
    if unit.charges == 0 || unit.health <= 0 {
        return;
    }
    let cur = auras.deathrattles_triggered as i32;
    let delta = cur - unit.counter;
    if delta <= 0 {
        return;
    }
    unit.counter = cur;
    let mult = unit.golden_mult();
    let atk = 4 * mult * delta;
    let hp = 3 * mult * delta;
    unit.add_stats(atk, hp);
    if unit.charges == 2 {
        unit.perm_atk_gained += atk;
        unit.perm_hp_gained += hp;
    }
}

fn saurolisk_post_combat(_pre: &Unit, _post_units: &[Unit], tavern_unit: &mut Unit) {
    // Disarm until next turn start / action so Deathrattles that occurred after Saurolisk died in
    // combat are not re-counted when the Tavern re-syncs auras.
    tavern_unit.charges = 0;
}

fn saurolisk_merge_golden(_copies: &[Unit], golden: &mut Unit) {
    golden.charges = 0;
}

/// `Timewarped Sensei` — At the end of your turn, cast Repair Job on adjacent Mechs (twice if
/// Golden).
fn sensei_end_of_turn(state: &mut TavernState, self_idx: usize, pool: &mut CardPool, rng: &mut Rng) {
    let times = state.board[self_idx].golden_mult();
    let adj_mechs: Vec<usize> = [
        self_idx.checked_sub(1),
        (self_idx + 1 < state.board.len()).then_some(self_idx + 1),
    ]
    .into_iter()
    .flatten()
    .filter(|&i| state.board[i].tribe.matches(Tribe::Mech))
    .collect();
    for _ in 0..times {
        for &pos in &adj_mechs {
            if pos < state.board.len() {
                spells::cast_spell_by_effect(
                    state,
                    spells::make_repair_job(),
                    MinionSlot::Board(pos),
                    pool,
                    rng,
                );
            }
        }
    }
}

// =========================================================================
// Major Timewarp minions
// =========================================================================

/// `Timewarped Bubblebot` — Start of Combat: Give adjacent minions Divine Shield. If any already
/// have it, it takes 2 (3 if Golden) more hits to break.
fn bubblebot_start_of_combat(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(pos) = ctx.board.iter().position(|u| u.id == self_id) else {
        return;
    };
    let extra_hits = if is_golden { 3 } else { 2 };
    let neighbors: Vec<usize> = [
        pos.checked_sub(1),
        (pos + 1 < ctx.board.len()).then_some(pos + 1),
    ]
    .into_iter()
    .flatten()
    .collect();
    for adj_idx in neighbors {
        if ctx.board[adj_idx].divine_shield {
            ctx.board[adj_idx].dark_gifts.push(DarkGift {
                card_id: TIMEWARPED_BUBBLEBOT,
                counter: extra_hits,
                stacks: 0,
            });
        } else {
            cards::grant_combat_keyword(ctx, adj_idx, Keyword::DivineShield);
        }
    }
}

fn bubblebot_absorb_shield_hit(gift: &mut DarkGift) -> bool {
    if gift.counter > 0 {
        gift.counter -= 1;
        true
    } else {
        false
    }
}

/// `Timewarped Cage Gnawer` — Whenever another friendly Beast attacks, cast Goldrinn's Blessing
/// (twice if Golden).
fn cage_gnawer_friendly_attack(ctx: &mut BoardCtx<'_>, self_idx: usize, attacker_id: UnitId) {
    if ctx.board[self_idx].id == attacker_id {
        return;
    }
    let attacker_is_beast = ctx
        .board
        .iter()
        .any(|u| u.id == attacker_id && u.tribe.matches(Tribe::Beast));
    if !attacker_is_beast {
        return;
    }
    let casts = ctx.board[self_idx].golden_mult();
    let mut cast = ctx.cast_ctx();
    for _ in 0..casts {
        cards::cast_tavern_spell_in_combat(&mut cast, goldrinns_blessing_in_combat);
    }
}

/// `Timewarped Chameleon` — Start of Combat: Transform into a (Golden if Golden) copy of the
/// minion to the left of this.
fn chameleon_start_of_combat(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(pos) = ctx.board.iter().position(|u| u.id == self_id) else {
        return;
    };
    if pos == 0 {
        return;
    }
    let mut copy = ctx.board[pos - 1].clone();
    copy.id = self_id;
    if is_golden && !copy.is_golden {
        copy.make_golden();
    }
    if let Some(combat_start) = cards::hooks(copy.card_id).combat_start {
        combat_start(&mut copy);
    }
    cards::sync_board_unit_auras(&mut copy, ctx.auras);
    copy.sync_max_stats();
    cards::check_stat_thresholds(&mut copy);
    ctx.events.push(Event::UnitTransformed {
        side: ctx.side,
        unit: self_id,
        name: copy.name.clone(),
        attack: copy.attack,
        health: copy.health,
    });
    ctx.board[pos] = copy;
}

/// `Timewarped Clunker` — Activate (2): Discover 3 (6 if Golden) Magnetic Mechs.
fn clunker_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = 3 * state.board[source_pos].golden_mult();
    let is_mag_mech = |cid: CardId| {
        cards::template(cid).is_some_and(|t| t.magnetic && t.tribe.matches(Tribe::Mech))
    };
    for _ in 0..count {
        let mut opts = pool.draw_discover_filtered(state.tavern_tier, 3, is_mag_mech, rng);
        if opts.is_empty() {
            let mut templates: Vec<&CardTemplate> = cards::game_templates(&state.auras)
                .iter()
                .filter(|t| {
                    t.magnetic && t.tribe.matches(Tribe::Mech) && t.tavern_tier <= state.tavern_tier
                })
                .collect();
            if templates.is_empty() {
                templates = cards::game_templates(&state.auras)
                    .iter()
                    .filter(|t| t.magnetic && t.tribe.matches(Tribe::Mech))
                    .collect();
            }
            for _ in 0..3 {
                if templates.is_empty() {
                    break;
                }
                let idx = if templates.len() == 1 {
                    0
                } else {
                    rng.below(templates.len())
                };
                let mut u = templates.remove(idx).instantiate();
                u.not_from_pool = true;
                opts.push(u);
            }
        }
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
        }
        state.push_discover(opts);
    }
}

/// `Timewarped Goldrinn` — Deathrattle: Cast Goldrinn's Blessing twice (four times if Golden).
fn goldrinn_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let casts = 2 * dying.golden_mult();
    let mut cast = ctx.cast_ctx();
    for _ in 0..casts {
        cards::cast_tavern_spell_in_combat(&mut cast, goldrinns_blessing_in_combat);
    }
}

/// `Timewarped Hawkstrider` — Start of Combat: Trigger all friendly Deathrattles (twice if Golden).
fn hawkstrider_start_of_combat(ctx: &mut BoardCtx<'_>, _self_id: UnitId, is_golden: bool) {
    let triggers = if is_golden { 2 } else { 1 };
    let dr_ids: Vec<UnitId> = ctx
        .board
        .iter()
        .filter(|u| {
            u.health > 0
                && (cards::has_deathrattle(u) || !u.temp_extra_deathrattles.is_empty())
        })
        .map(|u| u.id)
        .collect();
    for _ in 0..triggers {
        for &id in &dr_ids {
            let Some(dr_idx) = ctx.board.iter().position(|u| u.id == id && u.health > 0) else {
                continue;
            };
            let dr_unit = ctx.board[dr_idx].clone();
            ctx.cursor = dr_idx + 1;
            let dr_mult = 1 + cards::board_passive(ctx.board, Passive::ExtraDeathrattles);
            let extra = if ctx.in_combat {
                crate::trinkets::extra_deathrattles(ctx.auras, &dr_unit)
            } else {
                0
            };
            for _ in 0..dr_mult + extra {
                cards::on_deathrattle(&dr_unit, ctx);
            }
        }
    }
}

/// `Timewarped Immortal` — Start of Combat: Gain the (double if Golden) stats of adjacent minions.
fn immortal_start_of_combat(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(pos) = ctx.board.iter().position(|u| u.id == self_id) else {
        return;
    };
    let mult = if is_golden { 2 } else { 1 };
    let mut add_atk = 0i32;
    let mut add_hp = 0i32;
    for adj_idx in [
        pos.checked_sub(1),
        (pos + 1 < ctx.board.len()).then_some(pos + 1),
    ]
    .into_iter()
    .flatten()
    {
        let adj = &ctx.board[adj_idx];
        if adj.health > 0 {
            add_atk = add_atk.saturating_add(adj.attack.saturating_mul(mult));
            add_hp = add_hp.saturating_add(adj.health.saturating_mul(mult));
        }
    }
    if add_atk != 0 || add_hp != 0 {
        ctx.buff_unit(pos, add_atk, add_hp, "Timewarped Immortal");
    }
}

/// `Timewarped Interpreter` — Whenever you play or Magnetize a Mech, give your Mechs +3/+3 (+6/+6
/// if Golden).
fn interpreter_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.tribe.matches(Tribe::Mech) {
        return;
    }
    let buff = 3 * state.board[self_idx].golden_mult();
    for u in &mut state.board {
        if u.tribe.matches(Tribe::Mech) {
            u.add_stats(buff, buff);
        }
    }
}

/// `Timewarped Jungle King` — Stealth. After you summon a Beast, give it +4/+3 (+8/+6 if Golden).
/// Improves after you cast a spell.
fn jungle_king_friendly_summon(unit: &mut Unit, summoned: &mut Unit, _in_combat: bool) {
    if !summoned.tribe.matches(Tribe::Beast) {
        return;
    }
    let mult = unit.golden_mult();
    let atk = (4 + unit.stacks) * mult;
    let hp = (3 + unit.stacks) * mult;
    summoned.add_stats(atk, hp);
}

fn jungle_king_after_spell_cast(
    state: &mut TavernState,
    self_idx: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    state.board[self_idx].stacks += 1;
}

fn jungle_king_combat_spell_cast(ctx: &mut CombatCastCtx<'_>, self_idx: usize) {
    ctx.board[self_idx].stacks += 1;
}

/// `Timewarped Sabercat` — Whenever a friendly Deathrattle minion dies, your Tavern spells give an
/// extra +1 (+2 if Golden) Attack this game.
fn sabercat_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, dying: &Unit) {
    if !cards::has_deathrattle(dying) && dying.temp_extra_deathrattles.is_empty() {
        return;
    }
    ctx.auras.spell_bonus_atk += ctx.board[self_idx].golden_mult();
}

/// `Timewarped Sanctifier` — At the end of your turn, cast Sanctify (twice if Golden). Repeat for
/// each friendly minion with Divine Shield.
fn sanctifier_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let ds_count = state.board.iter().filter(|u| u.divine_shield).count();
    let casts = (1 + ds_count) * state.board[self_idx].golden_mult() as usize;
    for _ in 0..casts {
        spells::cast_spell_by_effect(
            state,
            spells::make_sanctify(),
            MinionSlot::Board(0),
            pool,
            rng,
        );
    }
}

/// `Timewarped Tamuzo` — After you summon a minion in combat, double (triple if Golden) its stats.
fn tamuzo_friendly_summon(unit: &mut Unit, summoned: &mut Unit, in_combat: bool) {
    if !in_combat {
        return;
    }
    let factor = unit.golden_mult(); // 1 -> +1x (doubles), 2 -> +2x (triples)
    let add_atk = summoned.attack.saturating_mul(factor);
    let add_hp = summoned.health.saturating_mul(factor);
    summoned.add_stats(add_atk, add_hp);
}

/// `Timewarped Wargear` — Magnetic. After you Magnetize this, double (triple if Golden) the
/// target's stats.
fn wargear_magnetize_transfer(source: &Unit, target: &mut Unit) {
    let factor = source.golden_mult(); // 1 -> +1x (doubles), 2 -> +2x (triples)
    let add_atk = target.attack.saturating_mul(factor);
    let add_hp = target.health.saturating_mul(factor);
    target.add_stats(add_atk, add_hp);
}

/// `Timewarped Hardlight` — Divine Shield. After a friendly Divine Shield prevents damage, gain
/// that much (twice that much if Golden) Attack.
fn hardlight_shield_prevented(ctx: &mut BoardCtx<'_>, self_idx: usize, amount: i32) {
    let gain = amount.saturating_mul(ctx.board[self_idx].golden_mult());
    if gain > 0 {
        ctx.buff_unit(self_idx, gain, 0, "Timewarped Hardlight");
    }
}
