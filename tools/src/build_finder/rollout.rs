//! Multi-turn `Tavern <-> Combat` physics rollouts, hook-driven board positioning, and swap
//! hill-climbing optimization.

use seaglass::cards::hooks::CardFlags;
use seaglass::cards;
use seaglass::{
    shop_capacity, simulate_batch, CardId, CardPool, DeityKind, GameState, Keyword, PlayerAuras,
    Rng, TavernAction, TavernState, Unit,
};

use crate::build_finder::cycle::{
    board_and_aura_value, board_reads_hand_tavern_spell, cleanup_flex_and_generated_hand,
    drain_discovers, execute_cycle_action, fire_board_activates, hand_combat_summon_slots,
    is_hand_resident_card, materialize_turn_schedule, plan_turn_cycles, CycleExecutionKind,
    CyclePlan, ProbeMode,
};
use crate::build_finder::pool::PoolModel;
use crate::build_finder::{BuildArchetype, TurnSnapshot};

/// Result of simulating `K` consecutive late-game turns on a candidate core warband.
#[derive(Clone, Debug)]
pub struct RolloutResult {
    /// Resulting `TavernState` after `K` turns (board in combat order, grown stats, hand, auras).
    pub final_state: TavernState,
    /// Number of core board slots (`<= 7`).
    pub core_len: usize,
    /// Latest Turn `CyclePlan` discovered for this warband.
    pub final_cycle_plan: CyclePlan,
    /// Per-turn growth trace (`Turn +1 .. Turn +K`).
    pub trajectory: Vec<TurnSnapshot>,
    /// Cumulative value deltas attributed to each engine phase.
    pub total_tavern_growth: f64,
    pub total_eot_growth: f64,
    pub total_combat_perm_growth: f64,
    /// Composite score vs the calibrated curve gauntlet & in-combat power ladder (used for ranking).
    pub gauntlet_score: f64,
    pub curve_win_rate: f64,
    pub curve_mean_damage: f64,
    /// Empirical per-unit stat scale at which this warband fights ~50/50 in real combat
    /// (captures in-combat Deathrattle/Summon/Banana Slamma/Goldrinn/Rally/keyword power).
    pub effective_combat_scale: f64,
    /// Cumulative unrewound Tavern self-damage taken across the rollout.
    pub tavern_self_damage: i32,
}

/// A synthetic sparring / benchmark opponent board.
#[derive(Clone, Debug)]
pub struct BenchmarkBoard {
    pub units: Vec<Unit>,
    pub tier: u32,
}

/// Build a calibrated 7-minion curve sparring board for scaling Turn `turn_offset` (`1..=K`).
/// Uses 7 realistic mid-sized bodies (with front Taunt) so Deathrattle summoners reliably trade
/// and die—triggering `Catacomb Crasher` excess summons, `Avenge`, `Persistent Poet`, and
/// Undead/Beetle permanent combat persistence.
pub fn sparring_warband(turn_offset: u32, board_size: usize) -> Vec<Unit> {
    if board_size <= 2 {
        // Scaled-down 5-unit sparring warband for Stage 0 singleton/pair synergy probes so a
        // 2-unit Deathrattle/Crasher pair has enough turns for summoners to trade & die.
        let base = 9 + (turn_offset as i32) * 5;
        return vec![
            Unit::new("Sparring Guard", base, base + 4).with_keyword(Keyword::Taunt),
            Unit::new("Sparring Fighter A", base + 2, base + 2),
            Unit::new("Sparring Fighter B", base, base + 3),
            Unit::new("Sparring Fighter C", base + 1, base + 1),
            Unit::new("Sparring Backline", base - 2, base + 2),
        ];
    }

    let t = turn_offset.max(1) as i32;
    // Quadratic late-game curve across Turns 8..=15 (~26 -> 44 -> 68 -> 98 -> 134 -> 176 -> 224 -> 278)
    // so Deathrattle summoners keep trading and dying even as boards scale across 8 turns.
    let base = 14 + t * 9 + t * t * 3;
    vec![
        Unit::new("Curve Taunt", base, base + 12)
            .with_keyword(Keyword::Taunt)
            .with_tavern_tier(5),
        Unit::new("Curve Shield", base + 6, base)
            .with_keyword(Keyword::DivineShield)
            .with_tavern_tier(5),
        Unit::new("Curve Bruiser A", base + 8, base + 8).with_tavern_tier(5),
        Unit::new("Curve Bruiser B", base + 4, base + 10).with_tavern_tier(5),
        Unit::new("Curve Bruiser C", base, base + 6).with_tavern_tier(4),
        Unit::new("Curve Bruiser D", base - 2, base + 4).with_tavern_tier(4),
        Unit::new("Curve Backline", base - 4, base).with_tavern_tier(4),
    ]
}

/// Base curve gauntlet unit stat scale for `(rollout_turns, board_size)`.
pub fn base_curve_scale(rollout_turns: u32, board_size: usize) -> i32 {
    let rt = rollout_turns as i32;
    if board_size <= 2 {
        16 + rt * 10
    } else {
        24 + rt * 22 + rt * rt * 5 // 4 turns -> ~192, 8 turns -> ~520/520 baseline
    }
}

/// Diverse 4-opponent benchmark gauntlet scaled around `scale/scale` per unit.
pub fn curve_gauntlet_at_scale(scale: i32, board_size: usize) -> Vec<BenchmarkBoard> {
    let scale = scale.clamp(6, 50_000_000);
    let n = if board_size <= 2 { 5 } else { 7 };

    let mut b1 = Vec::with_capacity(n);
    for i in 0..n {
        let atk = scale.saturating_add((i as i32) * 4 - 8).max(4);
        let hp = scale.saturating_add((i as i32) * 4 - 4).max(4);
        let mut u = Unit::new(format!("StatStick {i}"), atk, hp).with_tavern_tier(5);
        if i == 0 {
            u = u.with_keyword(Keyword::Taunt);
        }
        b1.push(u);
    }

    let mut b2 = Vec::with_capacity(n);
    for i in 0..n {
        let atk = ((scale as i64) * 85 / 100).clamp(4, 50_000_000) as i32;
        let hp = ((scale as i64) * 80 / 100).clamp(4, 50_000_000) as i32;
        let mut u = Unit::new(format!("ShieldTempo {i}"), atk, hp).with_tavern_tier(5);
        if i < 3 {
            u = u.with_keyword(Keyword::DivineShield);
        }
        if i == n - 1 {
            u = u.with_keyword(Keyword::Taunt);
        }
        b2.push(u);
    }

    let mut b3 = Vec::with_capacity(n);
    for i in 0..n {
        let atk = ((scale as i64) * 70 / 100).clamp(4, 50_000_000) as i32;
        let hp = ((scale as i64) * 75 / 100).clamp(4, 50_000_000) as i32;
        let mut u = Unit::new(format!("SwarmReborn {i}"), atk, hp).with_tavern_tier(5);
        if i < 4 {
            u = u.with_keyword(Keyword::Reborn);
        }
        if i == 0 {
            u = u.with_keyword(Keyword::Taunt);
        }
        b3.push(u);
    }

    let mut b4 = Vec::with_capacity(n);
    for i in 0..n {
        let atk = ((scale as i64) * 115 / 100).clamp(6, 50_000_000) as i32;
        let hp = ((scale as i64) * 110 / 100).clamp(6, 50_000_000) as i32;
        let mut u = Unit::new(format!("TallScam {i}"), atk, hp).with_tavern_tier(6);
        if i == 0 || i == 1 {
            u = u.with_keyword(Keyword::Taunt);
        } else if i == n - 1 {
            u = Unit::new("Venomous Tech", 12, 12)
                .with_keyword(Keyword::Venomous)
                .with_tavern_tier(5);
        }
        b4.push(u);
    }

    vec![
        BenchmarkBoard { units: b1, tier: 6 },
        BenchmarkBoard { units: b2, tier: 6 },
        BenchmarkBoard { units: b3, tier: 6 },
        BenchmarkBoard { units: b4, tier: 6 },
    ]
}

/// Diverse 4-opponent benchmark gauntlet for evaluating a grown board after `rollout_turns` turns.
pub fn curve_gauntlet(rollout_turns: u32, board_size: usize) -> Vec<BenchmarkBoard> {
    curve_gauntlet_at_scale(base_curve_scale(rollout_turns, board_size), board_size)
}

/// Standardized ladder opponent at stat scale `scale/scale` per unit (with 1 Taunt, 2 Divine
/// Shields, and 2 Reborns) used to empirically measure true in-combat power across orders of
/// magnitude without saturating at the base 520/520 curve gauntlet.
fn ladder_opponent(scale: i32, board_size: usize) -> Vec<Unit> {
    let s = scale.clamp(4, 50_000_000);
    let n = if board_size <= 2 { 5 } else { 7 };
    let mut units = Vec::with_capacity(n);
    for i in 0..n {
        let mut u = Unit::new(format!("Ladder {i}"), s, s).with_tavern_tier(6);
        if i == 0 {
            u = u.with_keyword(Keyword::Taunt);
        }
        if i == 1 {
            u = u.with_keyword(Keyword::DivineShield);
        }
        if i == 2 {
            u = u.with_keyword(Keyword::Reborn);
        }
        units.push(u);
    }
    units
}

/// Empirically measure a warband's true in-combat per-unit stat equivalent (`S_eff`) by climbing a
/// geometric combat ladder (`2.5x`, `7.5x`, `22.5x`, ... up to `2,000,000/unit`) whenever the
/// board clears the base curve gauntlet (`base_wr >= 0.80`).
///
/// Captures 100% of real in-combat strength (`Goldrinn` mid-combat triggers, `Banana Slamma`,
/// Deathrattle/token swarms, Start-of-Combat, Rally, keywords, and positioning) purely from
/// `seaglass::simulate_batch` with zero card hardcoding.
pub fn measure_combat_power_rating(
    state: &TavernState,
    base_scale: i32,
    base_wr: f64,
    board_size: usize,
    battles_per_rung: u32,
    seed: u64,
) -> f64 {
    let base_f = (base_scale.max(4)) as f64;
    if base_wr < 0.80 || battles_per_rung == 0 {
        return base_f * base_wr.clamp(0.05, 1.0);
    }

    let board_a = combat_board_with_flex_filler(state);
    let gs = GameState {
        hero_tier_a: state.tavern_tier,
        hero_tier_b: 6,
        auras_a: state.auras.clone(),
        auras_b: PlayerAuras::default(),
        hand_a: state.hand.clone(),
        hand_b: Vec::new(),
    };

    const MAX_RUNG: f64 = 2_000_000.0;
    let mut prev_scale = base_f;
    let mut rung_scale = (base_f * 2.5).min(MAX_RUNG);

    for rung in 0..8u64 {
        let opp = ladder_opponent(rung_scale.round() as i32, board_size);
        let dist = simulate_batch(
            &board_a,
            &opp,
            &gs,
            seed ^ (rung + 1).wrapping_mul(0xD1B5_4A32_D192_ED03),
            battles_per_rung,
        );
        let wr = dist.a_win_rate + 0.5 * dist.draw_rate;
        if wr < 0.85 || rung_scale >= MAX_RUNG - 1.0 {
            if rung_scale >= MAX_RUNG - 1.0 && wr >= 0.85 {
                return MAX_RUNG * (1.0 + (wr - 0.85) * 4.0);
            }
            return prev_scale * (rung_scale / prev_scale).powf(wr.clamp(0.0, 1.0));
        }
        prev_scale = rung_scale;
        rung_scale = (rung_scale * 3.0).min(MAX_RUNG);
    }

    prev_scale
}

/// Order a board left-to-right purely from `seaglass::cards::hooks` and keywords (zero card hardcoding):
/// 1. Cleaves, Rallies, Windfury, immediate-attack Start-of-Combat units leftmost.
/// 2. Deathrattle / Reborn summoners early-middle (so they die while right-side engines live).
/// 3. Standard fighters & tribal units middle.
/// 4. Fragile passive multipliers (`Titus`, `Brann`, `Drakkari`) and combat observers
///    (`Catacomb Crasher`, `Avenge`, `friendly_death`, `friendly_summon`) protected rightmost.
/// 5. Neighbor-effect units (`post_combat_neighbor_mult` like `Persistent Poet`, or EoT adjacent
///    triggers) are nudged beside compatible tribal / Battlecry neighbors.
pub fn heuristic_order_board(board: &mut Vec<Unit>) {
    if board.len() <= 1 {
        return;
    }

    board.sort_by_key(|u| {
        let h = cards::hooks(u.card_id);
        let is_cleave_or_rally = h.flags.contains(CardFlags::CLEAVE)
            || h.flags.contains(CardFlags::EXCESS_DAMAGE_TO_NEIGHBORS)
            || h.rally.is_some()
            || h.rally_board_ctx.is_some()
            || h.attack_kill.is_some()
            || h.after_attack_damage.is_some()
            || u.windfury;
        let is_summoner = h.deathrattle.is_some()
            || !u.extra_deathrattles.is_empty()
            || u.reborn
            || h.died.is_some();
        let is_protected_engine = h.passive.is_some()
            || h.excess_summon.is_some()
            || h.friendly_death.is_some()
            || h.friendly_summon.is_some()
            || h.friendly_summon_auras.is_some()
            || h.flags.contains(CardFlags::AVENGE)
            || h.friendly_divine_shield_lost.is_some()
            || h.after_friendly_divine_shield_lost.is_some();

        let bucket: i32 = if is_cleave_or_rally && !is_protected_engine {
            0
        } else if is_summoner && !is_protected_engine {
            1
        } else if !is_protected_engine && h.end_of_turn.is_none() && h.after_friendly_play.is_none()
        {
            2
        } else if !is_protected_engine {
            3
        } else {
            4
        };

        // Within bucket: bigger attackers first in early buckets, lowest-HP/passive engines rightmost.
        let tie = if bucket <= 2 {
            -(u.attack + u.health)
        } else {
            u.attack + u.health
        };
        (bucket, tie, u.card_id)
    });

    // If any unit has `post_combat_neighbor_mult` (e.g. `Persistent Poet`), place it adjacent to
    // compatible tribal minions when possible.
    if board.len() >= 3 {
        if let Some(poet_idx) = board
            .iter()
            .position(|u| cards::hooks(u.card_id).post_combat_neighbor_mult.is_some())
        {
            let poet_tribe = board[poet_idx].tribe;
            let matching_pos: Vec<usize> = board
                .iter()
                .enumerate()
                .filter(|&(i, u)| i != poet_idx && u.tribe.matches(poet_tribe))
                .map(|(i, _)| i)
                .collect();
            if !matching_pos.is_empty() {
                let target_idx = matching_pos[0].min(board.len() - 2).max(1);
                let poet = board.remove(poet_idx);
                let insert_at = target_idx.min(board.len());
                board.insert(insert_at, poet);
            }
        }

        // If any unit has a Start-of-Combat hook (`Timewarped Immortal`, `Timewarped Bubblebot`,
        // `Timewarped Chameleon`, `Stitched Salvager`, `Timewarped Hag`, etc.) and is not already
        // one of the two largest bodies on board, flank it between the two largest bodies (index 1)
        // so neighbor-reading Start-of-Combat effects immediately see both biggest neighbors.
        if let Some(soc_idx) = board.iter().position(|u| {
            let h = cards::hooks(u.card_id);
            h.start_of_combat.is_some() || h.start_of_combat_action.is_some()
        }) {
            let mut others_by_stats: Vec<(usize, i32)> = board
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != soc_idx)
                .map(|(i, u)| (i, u.attack.saturating_add(u.health)))
                .collect();
            others_by_stats.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let soc_stats = board[soc_idx].attack.saturating_add(board[soc_idx].health);
            if others_by_stats.len() >= 2 && others_by_stats[1].1 > soc_stats {
                let top0 = others_by_stats[0].0;
                let top1 = others_by_stats[1].0;
                let mut reordered = Vec::with_capacity(board.len());
                reordered.push(board[top0].clone());
                reordered.push(board[soc_idx].clone());
                reordered.push(board[top1].clone());
                for (i, u) in board.iter().enumerate() {
                    if i != top0 && i != soc_idx && i != top1 {
                        reordered.push(u.clone());
                    }
                }
                *board = reordered;
            }
        }
    }
}

/// Instantiate a core warband from `(card_id, is_golden)` pairs using `pool_model`.
pub fn instantiate_core(core_spec: &[(CardId, bool)], pool_model: &PoolModel) -> Vec<Unit> {
    let mut units = Vec::with_capacity(core_spec.len());
    for &(cid, golden) in core_spec {
        if let Some(tmpl) = pool_model.template(cid) {
            let mut u = tmpl.instantiate();
            if pool_model.is_timewarp_card(cid) {
                u.not_from_pool = true;
            }
            if golden {
                u.make_golden();
                // Treat tripled Golden units as holding 3 pool copies for realistic pool depletion.
                if !u.intrinsic_golden {
                    u.golden_from_effect = false;
                }
            }
            units.push(u);
        }
    }
    units
}

/// Simulate `rollout_turns` consecutive late-game turns (`start_turn` -> cycle -> `EndTurn` ->
/// `resolve_combat_against`) on `core_units` and score the resulting board against the curve gauntlet.
#[allow(clippy::too_many_arguments)]
pub fn simulate_growth_turns(
    core_units: &[Unit],
    pool_model: &PoolModel,
    deity: DeityKind,
    rollout_turns: u32,
    max_apm_actions: usize,
    probe_mode: ProbeMode,
    gauntlet_battles: u32,
    seed: u64,
) -> RolloutResult {
    simulate_growth_turns_with_hold(
        core_units,
        None,
        pool_model,
        deity,
        rollout_turns,
        max_apm_actions,
        probe_mode,
        gauntlet_battles,
        seed,
    )
}

/// Like [`simulate_growth_turns`], optionally holding one 7th core unit in hand for turns
/// `1..lock_on_turn` (keeping slot 7 open for cycling permanent upgrades like Reborn/Windfury/DR)
/// and playing it onto slot 7 at the start of turn `lock_on_turn`.
#[allow(clippy::too_many_arguments)]
pub fn simulate_growth_turns_with_hold(
    core_units: &[Unit],
    held_unit: Option<(&Unit, u32)>,
    pool_model: &PoolModel,
    deity: DeityKind,
    rollout_turns: u32,
    max_apm_actions: usize,
    probe_mode: ProbeMode,
    gauntlet_battles: u32,
    seed: u64,
) -> RolloutResult {
    let mut board: Vec<Unit> = Vec::with_capacity(core_units.len());
    let mut hand_core: Vec<Unit> = Vec::new();
    for u in core_units {
        if is_hand_resident_card(u.card_id) {
            hand_core.push(u.clone());
        } else {
            board.push(u.clone());
        }
    }
    // Seat `combat_copies_from_hand` units (`Flighty Scout`) left-most in hand ahead of
    // `after_friendly_play_in_hand` units (`Bream Counter`) so left-most hand buffers (`Futurefin`,
    // `Twilight Tidehunter`) naturally pump the Start-of-Combat hand summoner first.
    hand_core.sort_by_key(|u| {
        let h = cards::hooks(u.card_id);
        usize::from(h.combat_copies_from_hand.is_none())
    });
    heuristic_order_board(&mut board);
    let mut core_len = board.len();
    let hand_core_count = hand_core.len();
    let mut kept_hand_minions = hand_core_count;

    let mut all_pool_units = board.clone();
    all_pool_units.extend(hand_core.iter().cloned());
    if let Some((held, _)) = held_unit {
        all_pool_units.push(held.clone());
    }
    let mut pool = pool_model.make_card_pool(&all_pool_units);
    let mut rng = Rng::new(seed);

    let mut state = TavernState::new();
    state.turn = 8; // Next `start_turn` begins Turn 9 (10 base gold).
    state.health = 40;
    state.tavern_tier = pool_model.shop_tier;
    state.upgrade_cost = 0;
    state.include_shop_spells = !pool_model.spells.is_empty();
    state.auras.deity.kind = deity;
    state.board = board;
    state.hand = hand_core;
    state.sync_all_auras();

    let mut keeps_hand_tavern_spell = board_reads_hand_tavern_spell(
        &state,
        core_len,
        &pool,
        &pool_model.spells,
        seed ^ 0x59E1_4A4D_0001,
    );

    let mut trajectory = Vec::with_capacity(rollout_turns as usize);
    let mut total_tavern_growth = 0.0f64;
    let mut total_eot_growth = 0.0f64;
    let mut total_combat_perm_growth = 0.0f64;
    let mut cached_plan = CyclePlan::default();
    let mut cumulative_tavern_self_dmg = 0i32;
    let mut pending_hold: Option<(Unit, u32)> = held_unit.map(|(u, lt)| (u.clone(), lt));

    let has_combat_scaler = all_pool_units.iter().any(|u| {
        let h = cards::hooks(u.card_id);
        h.excess_summon.is_some()
            || h.post_combat_neighbor_mult.is_some()
            || h.post_combat_keep_mult.is_some()
            || h.post_combat.is_some()
            || h.deathrattle.is_some()
            || h.friendly_death.is_some()
            || h.friendly_summon.is_some()
            || h.flags.contains(CardFlags::AVENGE)
    });

    const TAVERN_HP_BUDGET: i32 = 25;
    let mut last_fast_probe_fp: Option<(u32, u32, i32, i32, i32, i32, i32, i32, usize, u64)> =
        None;
    for t in 1..=rollout_turns {
        // Carry over unrewound Tavern self-damage across turns (so self-damage builds genuinely
        // need hero-damage rewind or safe HP), while keeping sparring combat losses from killing
        // the sandbox hero.
        let turn_start_hp = (TAVERN_HP_BUDGET - cumulative_tavern_self_dmg).max(0);
        if turn_start_hp <= 0 {
            break;
        }
        state.health = turn_start_hp;
        state.start_turn(&mut pool, &mut rng);

        // Drain free Spellcraft / generated hand cards before cycling.
        cleanup_flex_and_generated_hand(
            &mut state,
            core_len,
            0,
            keeps_hand_tavern_spell,
            kept_hand_minions,
            &mut pool,
            &mut rng,
        );

        // Lock in the held 7th unit once its ramp-in window ends.
        if let Some((_, lock_turn)) = pending_hold {
            if t >= lock_turn && state.board.len() < 7 {
                if let Some((held, _)) = pending_hold.take() {
                    let hand_idx = state.hand.len();
                    state.hand.push(held);
                    let act = TavernAction::Play {
                        hand_index: hand_idx,
                        board_pos: state.board.len(),
                    };
                    if state.is_legal(&act) {
                        let _ = state.step(act, &mut pool, &mut rng);
                        drain_discovers(&mut state, &mut pool, &mut rng);
                    } else if let Some(u) = state.hand.pop() {
                        state.board.push(u);
                        state.sync_all_auras();
                    }
                    core_len = state.board.len();
                    heuristic_order_board(&mut state.board);
                    optimize_eot_adjacency(&mut state, core_len, &pool, &mut rng);
                    keeps_hand_tavern_spell = board_reads_hand_tavern_spell(
                        &state,
                        core_len,
                        &pool,
                        &pool_model.spells,
                        seed ^ 0x59E1_4A4D_0002,
                    );
                    last_fast_probe_fp = None;
                }
            }
        }
        // On Turn 1, optimize EoT/Battlecry adjacency before firing board Activates so
        // EoT-triggering Activates (e.g. `Efficient Engineer` -> `Young Murk-Eye`) see optimal
        // neighbors right away (on Turns 2+, the board already carries the prior turn's order).
        if t == 1 {
            optimize_eot_adjacency(&mut state, core_len, &pool, &mut rng);
        }
        // Trigger profitable non-HandCard `Activate` abilities on core minions.
        fire_board_activates(&mut state, core_len, &mut pool, &mut rng);

        let v_turn_start = board_and_aura_value(&state, core_len);

        // Re-probe every turn in `Full` mode, or on odd turns (1, 3, 5, 7) in `Fast` mode ONLY
        // when gold, auras, or board hooks/stacks/keywords actually changed since the last probe.
        let turn_gold = (state.gold as f64) + (state.auras.free_refreshes as f64);
        let should_reprobe = if probe_mode == ProbeMode::Full {
            true
        } else if t == 1 || (t % 2 == 1) {
            let mut board_sig = 0u64;
            for u in state.board.iter().take(core_len) {
                board_sig = board_sig.wrapping_mul(31).wrapping_add(
                    ((u.stacks as u64) << 16)
                        ^ ((u.extra_deathrattles.len() as u64) << 8)
                        ^ (u64::from(u.resilient) << 7)
                        ^ (u64::from(u.stealth) << 6)
                        ^ (u64::from(u.reborn) << 5)
                        ^ (u64::from(u.divine_shield) << 4)
                        ^ (u64::from(u.windfury) << 3)
                        ^ (u64::from(u.venomous) << 2)
                        ^ (u64::from(u.taunt) << 1)
                        ^ u64::from(u.is_golden),
                );
            }
            let leftmost_spell_cid = state
                .hand
                .iter()
                .find(|c| c.is_spell && cards::spells::is_tavern_spell(c.card_id))
                .map_or(0u64, |c| c.card_id as u64);
            let hand_res_cnt = state
                .hand
                .iter()
                .filter(|c| !c.is_spell && is_hand_resident_card(c.card_id))
                .count() as u64;
            let board_sig = board_sig
                ^ leftmost_spell_cid.rotate_left(17)
                ^ hand_res_cnt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let fp = (
                state.gold,
                state.auras.free_refreshes,
                state.auras.tavern_all_atk + state.auras.tavern_all_hp,
                state.auras.spell_bonus_atk + state.auras.spell_bonus_hp,
                state.auras.blood_gem_bonus_atk + state.auras.blood_gem_bonus_hp,
                state.auras.undead_bonus_attack + state.auras.undead_bonus_health,
                state.auras.tavern_elemental_atk + state.auras.tavern_elemental_hp,
                state.auras.elementals_played as i32,
                state.board.len(),
                board_sig,
            );
            let changed = last_fast_probe_fp != Some(fp);
            if changed {
                last_fast_probe_fp = Some(fp);
            }
            changed
        } else {
            false
        };
        if should_reprobe {
            cached_plan = plan_turn_cycles(
                &state,
                core_len,
                pool_model,
                &pool,
                turn_gold,
                max_apm_actions,
                probe_mode,
                keeps_hand_tavern_spell,
                seed ^ ((t as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)),
            );
        }

        // Materialize deterministic stratified cycle schedule and execute with INCREMENTAL refresh
        // accounting (so refresh costs never starve initial purchases, and mid-turn gold refunds
        // from Pirates/Brann/Bounties flow directly into additional APM cycles!).
        let schedule = materialize_turn_schedule(&cached_plan, max_apm_actions, t);
        let mut actions_done = 0usize;
        let refreshes_per_play = if !schedule.is_empty() {
            cached_plan.expected_refreshes_per_turn / (schedule.len() as f64)
        } else {
            0.0
        };
        let mut refresh_debt = 0.0f64;

        if !schedule.is_empty() {
            let mut pass = 0usize;
            let mut kept_spell_this_turn = false;
            while actions_done < max_apm_actions && pass < 3 && state.health > 1 {
                let mut acted_this_pass = false;
                for item in &schedule {
                    if actions_done >= max_apm_actions
                        || state.board.len() < core_len
                        || state.health <= 1
                    {
                        break;
                    }
                    // Guard `KeepInHand` from buying redundant duplicates within a turn.
                    if item.exec_kind == CycleExecutionKind::KeepInHand {
                        if item.is_spell {
                            let already = state
                                .hand
                                .iter()
                                .find(|c| {
                                    c.is_spell && cards::spells::is_tavern_spell(c.card_id)
                                })
                                .is_some_and(|c| c.card_id == item.unit.card_id);
                            if kept_spell_this_turn || already {
                                continue;
                            }
                        } else {
                            let have_res = state
                                .hand
                                .iter()
                                .filter(|c| !c.is_spell && is_hand_resident_card(c.card_id))
                                .count();
                            if have_res >= 2 {
                                continue;
                            }
                        }
                    }
                    // Pay accrued fractional refresh fees incrementally between plays (first shop is free).
                    if actions_done > 0 {
                        refresh_debt += refreshes_per_play;
                        let whole = refresh_debt.floor() as u32;
                        if whole > 0 {
                            refresh_debt -= whole as f64;
                            let free = state.auras.free_refreshes.min(whole);
                            state.auras.free_refreshes -= free;
                            let paid = whole - free;
                            if state.gold < paid {
                                break;
                            }
                            state.gold -= paid;
                        }
                    }

                    // Trial on a snapshot when low HP so a player never voluntarily kills themselves
                    // in the Tavern with self-damaging plays (e.g. Dream Inquisitor without Rewinder).
                    if state.health <= 6 {
                        let mut chk_state = state.clone();
                        let mut chk_pool = pool.clone();
                        let mut chk_rng = rng.clone();
                        let ok = execute_cycle_action(
                            &mut chk_state,
                            core_len,
                            &item.unit,
                            item.exec_kind,
                            keeps_hand_tavern_spell,
                            &mut chk_pool,
                            &mut chk_rng,
                        );
                        if !ok || chk_state.health <= 0 || chk_state.board.len() < core_len {
                            continue;
                        }
                    }

                    if execute_cycle_action(
                        &mut state,
                        core_len,
                        &item.unit,
                        item.exec_kind,
                        keeps_hand_tavern_spell,
                        &mut pool,
                        &mut rng,
                    ) {
                        if item.exec_kind == CycleExecutionKind::KeepInHand {
                            if item.is_spell {
                                kept_spell_this_turn = true;
                            } else {
                                kept_hand_minions = (kept_hand_minions + 1).min(2);
                            }
                        }
                        actions_done += 1;
                        acted_this_pass = true;
                        // Re-fire any core Activate refreshed by this play (e.g. `Scaled Sovereign`).
                        fire_board_activates(&mut state, core_len, &mut pool, &mut rng);
                        cleanup_flex_and_generated_hand(
                            &mut state,
                            core_len,
                            0,
                            keeps_hand_tavern_spell,
                            kept_hand_minions,
                            &mut pool,
                            &mut rng,
                        );
                    }
                }
                // Only take another pass if mid-turn gold generation left plenty of gold to keep cycling.
                if !acted_this_pass || state.gold < 4 {
                    break;
                }
                pass += 1;
            }
        }
        cleanup_flex_and_generated_hand(
            &mut state,
            core_len,
            0,
            keeps_hand_tavern_spell,
            kept_hand_minions,
            &mut pool,
            &mut rng,
        );

        let v_before_eot = board_and_aura_value(&state, core_len);
        let tavern_growth = (v_before_eot - v_turn_start).max(0.0);
        total_tavern_growth += tavern_growth;

        // Populate a fresh buffed shop right before `EndTurn` so End-of-Turn shop consumers
        // (e.g. `Twisted Wrathguard`, `Batty Terrorguard`) always eat real `apply_shop_auras` units.
        refill_buffed_shop(&mut state, &mut pool, &mut rng);
        drain_discovers(&mut state, &mut pool, &mut rng);

        // Order board for combat first, then let `optimize_eot_adjacency` refine it before `EndTurn`
        // only when interleaving EoT/Battlecry minions strictly improves End-of-Turn value.
        // We keep that exact same order entering combat (in BG you cannot reorder between End of
        // Turn and Combat).
        heuristic_order_board(&mut state.board);
        optimize_eot_adjacency(&mut state, core_len, &pool, &mut rng);

        if state.is_legal(&TavernAction::EndTurn) {
            let _ = state.step(TavernAction::EndTurn, &mut pool, &mut rng);
        }
        drain_discovers(&mut state, &mut pool, &mut rng);

        // Record unrewound Tavern self-damage taken this turn (before sparring combat damage).
        let self_dmg_this_turn = (turn_start_hp - state.health).max(0);
        cumulative_tavern_self_dmg += self_dmg_this_turn;

        let v_after_eot = board_and_aura_value(&state, core_len);
        let eot_growth = (v_after_eot - v_before_eot).max(0.0);
        total_eot_growth += eot_growth;

        // Pad any board with < 7 units up to `7 - hand_combat_summon_slots(&state.hand)` so
        // `combat_copies_from_hand` minions (`Flighty Scout`) always keep their Start-of-Combat
        // summon slots open while normal boards still see a full 7-minion warband.
        let effective_core_len = (core_len + hand_core_count).min(7).max(1);
        let max_combat_len = 7usize.saturating_sub(hand_combat_summon_slots(&state.hand));
        let padded = state.board.len() < max_combat_len;
        if padded {
            pad_partial_board_for_combat(&mut state.board, &state.hand);
        }

        let sparring = sparring_warband(t, effective_core_len);
        let combat_seed = seed ^ 0xCAFE_BABE_0000_0000 ^ (t as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut filler_perm_gained = 0.0f64;
        if probe_mode == ProbeMode::Full && has_combat_scaler {
            // 3-seed median sparring combat reduces variance for combat-scaling boards (e.g. Crasher/Titus).
            let mut outcomes: Vec<(f64, f64, TavernState)> = (0..3u64)
                .map(|k| {
                    let mut st_copy = state.clone();
                    let _ = st_copy.resolve_combat_against(
                        &sparring,
                        pool_model.shop_tier,
                        &PlayerAuras::default(),
                        &[],
                        combat_seed ^ k.wrapping_mul(0xBF58_476D_1CE4_E5B9),
                    );
                    let f_perm = if padded && core_len < 6 {
                        st_copy
                            .board
                            .iter()
                            .filter(|u| u.card_id == 0)
                            .map(|u| ((u.attack - 2).max(0) + (u.health - 2).max(0)) as f64)
                            .sum()
                    } else {
                        0.0
                    };
                    if padded {
                        st_copy.board.retain(|u| u.card_id != 0);
                    }
                    let val = board_and_aura_value(&st_copy, core_len);
                    (val + f_perm, f_perm, st_copy)
                })
                .collect();
            outcomes.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (_, f_perm, chosen) = outcomes.remove(1);
            filler_perm_gained = f_perm;
            state = chosen;
        } else {
            let _battle = state.resolve_combat_against(
                &sparring,
                pool_model.shop_tier,
                &PlayerAuras::default(),
                &[],
                combat_seed,
            );
            if padded {
                if core_len < 6 {
                    // On partial boards (sizes 2..=5), measure permanent combat buffs landed on
                    // temporary `2/2` fillers before stripping them so board-wide permanent combat
                    // scalers aren't penalized 5x vs self-only scalers during Stage 0 / early search.
                    filler_perm_gained = state
                        .board
                        .iter()
                        .filter(|u| u.card_id == 0)
                        .map(|u| ((u.attack - 2).max(0) + (u.health - 2).max(0)) as f64)
                        .sum();
                }
                state.board.retain(|u| u.card_id != 0);
            }
        }

        let v_after_combat = board_and_aura_value(&state, core_len);
        let combat_perm_growth = (v_after_combat - v_after_eot).max(0.0) + filler_perm_gained;
        total_combat_perm_growth += combat_perm_growth;

        let total_atk: i64 = state.board.iter().map(|u| u.attack.max(0) as i64).sum();
        let total_hp: i64 = state.board.iter().map(|u| u.health.max(0) as i64).sum();
        trajectory.push(TurnSnapshot {
            turn_offset: t,
            total_attack: total_atk,
            total_health: total_hp,
            cycle_actions: actions_done,
            tavern_growth,
            eot_growth,
            combat_perm_growth,
        });
    }

    // Score the grown board against the diverse curve gauntlet + geometric in-combat power ladder
    // via `simulate_batch` so purely in-combat scalers (`Goldrinn`, `Banana Slamma`, token swarms,
    // Start-of-Combat, Rally, `Flighty Scout` hand summons) are ranked by their true combat
    // strength instead of saturating at the base 520/520 curve ceiling.
    let effective_core_len = (core_len + hand_core_count).min(7).max(1);
    let base_scale = base_curve_scale(rollout_turns, effective_core_len);
    let gauntlet = curve_gauntlet_at_scale(base_scale, effective_core_len);
    let (curve_win_rate, curve_mean_damage) =
        evaluate_against_gauntlet(&state, &gauntlet, gauntlet_battles, seed ^ 0x5151_5151);

    let ladder_battles = if probe_mode == ProbeMode::Full { 12 } else { 4 };
    let effective_combat_scale = measure_combat_power_rating(
        &state,
        base_scale,
        curve_win_rate,
        effective_core_len,
        ladder_battles,
        seed ^ 0x5151_C0BA,
    );

    // Combine real combat winrate, signed damage, and log empirical combat scale, with a light
    // tie-breaker on Tavern stats/growth (including hand-resident units) and a penalty for fatal
    // unrewound Tavern self-damage.
    let board_stats: f64 = state
        .board
        .iter()
        .map(|u| (u.attack.max(0) + u.health.max(0)) as f64)
        .sum();
    let open_slots = 7usize.saturating_sub(state.board.len());
    let hand_stats: f64 = state
        .hand
        .iter()
        .filter(|c| !c.is_spell && is_hand_resident_card(c.card_id))
        .map(|c| {
            let mult = cards::hooks(c.card_id)
                .combat_copies_from_hand
                .map_or(0.85, |f| (f(c) as usize).max(1).min(open_slots.max(1)) as f64);
            mult * ((c.attack.max(0) + c.health.max(0)) as f64)
        })
        .sum();
    let total_stats = board_stats + hand_stats;
    let combat_power_score = effective_combat_scale.max(1.0).ln() * 14.0;
    let scaling_tiebreak = (total_stats.max(1.0)).ln() * 1.5
        + (total_tavern_growth + total_eot_growth + total_combat_perm_growth + 1.0).ln() * 1.0;
    let self_dmg_penalty = if cumulative_tavern_self_dmg > 18 {
        2.5 * ((cumulative_tavern_self_dmg - 18) as f64)
    } else {
        0.0
    };
    let gauntlet_score = curve_win_rate * 100.0
        + curve_mean_damage * 1.4
        + combat_power_score
        + scaling_tiebreak
        - self_dmg_penalty;

    RolloutResult {
        final_state: state,
        core_len,
        final_cycle_plan: cached_plan,
        trajectory,
        total_tavern_growth,
        total_eot_growth,
        total_combat_perm_growth,
        gauntlet_score,
        curve_win_rate,
        curve_mean_damage,
        effective_combat_scale,
        tavern_self_damage: cumulative_tavern_self_dmg,
    }
}

/// Build the combat warband for `state`, padding a `6+1` cycle board (6 units) with 1
/// inconsequential neutral `2/2` filler body in combat so `6+1` builds fight as realistic 7-unit
/// warbands without altering the 6 core units in the report.
pub fn combat_board_with_flex_filler(state: &TavernState) -> Vec<Unit> {
    let mut board = state.combat_board();
    if board.len() == 6 && hand_combat_summon_slots(&state.hand) == 0 {
        pad_partial_board_for_combat(&mut board, &state.hand);
    }
    board
}

/// Evaluate `state` in batch combat against a slice of benchmark boards.
/// Returns `(mean_win_plus_half_draw, mean_signed_hero_damage)`.
pub fn evaluate_against_gauntlet(
    state: &TavernState,
    gauntlet: &[BenchmarkBoard],
    battles_per_opp: u32,
    seed: u64,
) -> (f64, f64) {
    if gauntlet.is_empty() || battles_per_opp == 0 {
        return (0.0, 0.0);
    }
    let board_a = combat_board_with_flex_filler(state);
    let mut sum_wr = 0.0f64;
    let mut sum_dmg = 0.0f64;

    for (i, opp) in gauntlet.iter().enumerate() {
        let gs = GameState {
            hero_tier_a: state.tavern_tier,
            hero_tier_b: opp.tier,
            auras_a: state.auras.clone(),
            auras_b: PlayerAuras::default(),
            hand_a: state.hand.clone(),
            hand_b: Vec::new(),
        };
        let dist = simulate_batch(
            &board_a,
            &opp.units,
            &gs,
            seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
            battles_per_opp,
        );
        sum_wr += dist.a_win_rate + 0.5 * dist.draw_rate;
        sum_dmg += dist.damage.mean;
    }

    let n = gauntlet.len() as f64;
    (sum_wr / n, sum_dmg / n)
}

/// Measure the single-turn End-of-Turn board/aura value delta of `board` using a fixed
/// template state, card pool, and RNG seed.
fn measure_eot_gain(
    board: &[Unit],
    template_state: &TavernState,
    eot_pool: &CardPool,
    eot_seed: u64,
) -> f64 {
    let mut trial = template_state.clone();
    trial.board = board.to_vec();
    let v_before = board_and_aura_value(&trial, board.len());
    let mut pool = eot_pool.clone();
    let mut rng = Rng::new(eot_seed);
    if trial.is_legal(&TavernAction::EndTurn) {
        let _ = trial.step(TavernAction::EndTurn, &mut pool, &mut rng);
        drain_discovers(&mut trial, &mut pool, &mut rng);
    }
    board_and_aura_value(&trial, board.len()) - v_before
}

/// Pairwise swap hill-climbing on `state.board` to find optimal left-to-right combat ordering
/// against `gauntlet` without breaking End-of-Turn adjacency (in Battlegrounds, your End-of-Turn
/// board order is your Combat board order).
pub fn optimize_positioning(
    state: &mut TavernState,
    pool_model: &PoolModel,
    gauntlet: &[BenchmarkBoard],
    battles_per_opp: u32,
    seed: u64,
) -> (f64, f64) {
    let n = state.board.len();
    let mut best = evaluate_against_gauntlet(state, gauntlet, battles_per_opp, seed);
    if n <= 1 {
        return best;
    }

    let has_eot = state
        .board
        .iter()
        .any(|u| cards::hooks(u.card_id).end_of_turn.is_some());
    let eot_guard = if has_eot {
        let mut eot_pool = pool_model.make_card_pool(&state.board);
        let mut eot_template = state.clone();
        let mut shop_rng = Rng::new(seed ^ 0xE070_5409);
        drain_discovers(&mut eot_template, &mut eot_pool, &mut shop_rng);
        refill_buffed_shop(&mut eot_template, &mut eot_pool, &mut shop_rng);
        let eot_seed = seed ^ 0xE070_1234;
        let base_eot = measure_eot_gain(&state.board, &eot_template, &eot_pool, eot_seed);
        (base_eot > 0.5).then_some((eot_template, eot_pool, eot_seed, base_eot))
    } else {
        None
    };
    let preserves_eot = |board: &[Unit]| -> bool {
        match &eot_guard {
            Some((tmpl, eot_pool, eot_seed, base_eot)) => {
                measure_eot_gain(board, tmpl, eot_pool, *eot_seed) >= *base_eot - 0.5
            }
            None => true,
        }
    };

    if best.0 >= 0.95 {
        // Curve gauntlet is saturated: optimize positioning via head-to-head mirror battles
        // against a frozen reference snapshot of `state` so high-stat boards never scramble
        // protective orderings (e.g. moving passive multipliers in front of Rally/Deathrattle).
        let ref_board = combat_board_with_flex_filler(state);
        let ref_gs = GameState {
            hero_tier_a: state.tavern_tier,
            hero_tier_b: state.tavern_tier,
            auras_a: state.auras.clone(),
            auras_b: state.auras.clone(),
            hand_a: state.hand.clone(),
            hand_b: state.hand.clone(),
        };
        let eval_mirror = |st: &TavernState, s: u64| -> (f64, f64) {
            let cand_board = combat_board_with_flex_filler(st);
            let dist = simulate_batch(&cand_board, &ref_board, &ref_gs, s, 48);
            (dist.a_win_rate + 0.5 * dist.draw_rate, dist.damage.mean)
        };
        let mut best_mirror = eval_mirror(state, seed ^ 0x3333_5555);
        for pass in 0..2 {
            let mut improved = false;
            for i in 0..n {
                for j in (i + 1)..n {
                    state.board.swap(i, j);
                    if !preserves_eot(&state.board) {
                        state.board.swap(i, j);
                        continue;
                    }
                    let score = eval_mirror(state, seed ^ 0x3333_5555 ^ ((pass as u64) << 16));
                    let is_better = score.0 > best_mirror.0 + 0.03
                        || ((score.0 - best_mirror.0).abs() <= 0.01 && score.1 > best_mirror.1 + 1.0);
                    if is_better {
                        best_mirror = score;
                        improved = true;
                    } else {
                        state.board.swap(i, j);
                    }
                }
            }
            if !improved {
                break;
            }
        }
        return evaluate_against_gauntlet(state, gauntlet, battles_per_opp, seed);
    }

    for pass in 0..2 {
        let mut improved = false;
        for i in 0..n {
            for j in (i + 1)..n {
                state.board.swap(i, j);
                if !preserves_eot(&state.board) {
                    state.board.swap(i, j);
                    continue;
                }
                let score = evaluate_against_gauntlet(
                    state,
                    gauntlet,
                    battles_per_opp,
                    seed ^ ((pass as u64) << 16),
                );
                let is_better = score.0 > best.0 + 0.005
                    || ((score.0 - best.0).abs() <= 0.005 && score.1 > best.1 + 0.15);
                if is_better {
                    best = score;
                    improved = true;
                } else {
                    state.board.swap(i, j);
                }
            }
        }
        if !improved {
            break;
        }
    }
    best
}

/// Classify a rolled-out build's archetype purely from its observed phase deltas and hooks.
pub fn infer_archetype(res: &RolloutResult) -> BuildArchetype {
    let tav = res.total_tavern_growth;
    let eot = res.total_eot_growth;
    let cbt = res.total_combat_perm_growth;
    let total = tav + eot + cbt;

    let has_dr_or_summon = res
        .final_state
        .board
        .iter()
        .filter(|u| {
            let h = cards::hooks(u.card_id);
            h.deathrattle.is_some() || u.reborn || h.excess_summon.is_some()
        })
        .count()
        >= 2;

    if total < 25.0 && has_dr_or_summon {
        return BuildArchetype::CombatDeathrattle;
    }
    if cbt >= 0.45 * total && cbt >= 15.0 {
        return BuildArchetype::CombatScaling;
    }
    if eot >= 0.50 * total && eot >= 15.0 {
        return BuildArchetype::EndOfTurn;
    }
    if tav >= 0.45 * total && tav >= 15.0 {
        if res.final_cycle_plan.spell_share >= 0.55 || res.core_len >= 7 {
            return BuildArchetype::SpellScaling;
        }
        return BuildArchetype::ApmCycle;
    }
    if has_dr_or_summon && res.curve_win_rate >= 0.55 {
        return BuildArchetype::CombatDeathrattle;
    }
    BuildArchetype::Hybrid
}

/// Pad a partial board (`< 7` units) with neutral vanilla `2/2` dummies (`card_id == 0`) inserted
/// just before the first protected backline engine so summoners attack first while the board is full.
pub fn pad_partial_board_for_combat(board: &mut Vec<Unit>, hand: &[Unit]) {
    let max_len = 7usize.saturating_sub(hand_combat_summon_slots(hand));
    let needed = max_len.saturating_sub(board.len());
    if needed == 0 {
        return;
    }
    let insert_pos = board
        .iter()
        .position(|u| {
            let h = cards::hooks(u.card_id);
            h.passive.is_some()
                || h.excess_summon.is_some()
                || h.friendly_death.is_some()
                || h.friendly_summon.is_some()
                || h.friendly_summon_auras.is_some()
                || h.flags.contains(CardFlags::AVENGE)
        })
        .unwrap_or(board.len());
    for _ in 0..needed {
        board.insert(insert_pos, Unit::new("Filler", 2, 2));
    }
}

/// Refill `state.shop` with fresh `apply_shop_auras`-buffed minions so End-of-Turn shop consumers
/// always have a full buffed Tavern to consume.
fn refill_buffed_shop(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    for old in state.shop.drain(..) {
        pool.return_unit(&old);
    }
    let cap = shop_capacity(state.tavern_tier);
    for _ in 0..cap {
        if let Some(mut drawn) = pool.draw_from_pool(state.tavern_tier, rng) {
            state.apply_shop_auras(&mut drawn);
            state.shop.push(drawn);
        }
    }
}

/// Pure pre-`EndTurn` adjacency optimizer: when a board contains both `end_of_turn` and
/// `battlecry` minions, empirically tests interleaving them (and rotating distinct Battlecry
/// minions into the shared center slot) on a trial `EndTurn`, committing the best arrangement iff
/// it strictly improves End-of-Turn value.
fn optimize_eot_adjacency(
    state: &mut TavernState,
    core_len: usize,
    pool: &CardPool,
    rng: &mut Rng,
) {
    let n = state.board.len();
    if n < 3 {
        return;
    }
    let mut eots: Vec<usize> = Vec::new();
    let mut bcs: Vec<usize> = Vec::new();
    let mut others: Vec<usize> = Vec::new();
    for (i, u) in state.board.iter().enumerate() {
        let h = cards::hooks(u.card_id);
        if h.end_of_turn.is_some() {
            eots.push(i);
        } else if h.battlecry.is_some() {
            bcs.push(i);
        } else {
            others.push(i);
        }
    }
    if eots.is_empty() || bcs.is_empty() {
        return;
    }
    // Keep Start-of-Combat units (e.g. `Timewarped Immortal`, `Timewarped Bubblebot`) interior
    // within `others` rather than stranded at the rightmost edge with only 1 neighbor.
    others.sort_by_key(|&i| {
        let h = cards::hooks(state.board[i].card_id);
        let is_soc = h.start_of_combat.is_some() || h.start_of_combat_action.is_some();
        (!is_soc, i)
    });

    let build_interleaved = |e_list: &[usize], b_list: &[usize], eot_first: bool| -> Vec<usize> {
        let mut order = Vec::with_capacity(n);
        let (mut ei, mut bi) = (0usize, 0usize);
        let mut take_eot = eot_first;
        while ei < e_list.len() || bi < b_list.len() {
            if take_eot {
                if ei < e_list.len() {
                    order.push(e_list[ei]);
                    ei += 1;
                } else if bi < b_list.len() {
                    order.push(b_list[bi]);
                    bi += 1;
                }
            } else if bi < b_list.len() {
                order.push(b_list[bi]);
                bi += 1;
            } else if ei < e_list.len() {
                order.push(e_list[ei]);
                ei += 1;
            }
            take_eot = !take_eot;
        }
        order.extend_from_slice(&others);
        order
    };

    // Build deterministic candidate permutations rotating BOTH distinct EoT minions AND distinct
    // Battlecry minions so multi-EoT boards (e.g. `Young Murk-Eye` + `Earthsong Shaman`) discover
    // both which Battlecry to flank AND which EoT must fire left-to-right first.
    let mut candidates: Vec<Vec<usize>> = Vec::new();
    let mut seen_eot_cids: Vec<CardId> = Vec::new();
    let mut eot_rotations: Vec<Vec<usize>> = Vec::new();
    for (pos_in_eots, &idx) in eots.iter().enumerate() {
        let cid = state.board[idx].card_id;
        if seen_eot_cids.contains(&cid) {
            continue;
        }
        seen_eot_cids.push(cid);
        let mut rot_eots = Vec::with_capacity(eots.len());
        rot_eots.push(eots[pos_in_eots]);
        for (j, &other_idx) in eots.iter().enumerate() {
            if j != pos_in_eots {
                rot_eots.push(other_idx);
            }
        }
        eot_rotations.push(rot_eots);
        if seen_eot_cids.len() >= 3 {
            break;
        }
    }

    let mut seen_bc_cids: Vec<CardId> = Vec::new();
    for (pos_in_bcs, &idx) in bcs.iter().enumerate() {
        let cid = state.board[idx].card_id;
        if seen_bc_cids.contains(&cid) {
            continue;
        }
        seen_bc_cids.push(cid);
        let mut rot_bcs = Vec::with_capacity(bcs.len());
        rot_bcs.push(bcs[pos_in_bcs]);
        for (j, &other_idx) in bcs.iter().enumerate() {
            if j != pos_in_bcs {
                rot_bcs.push(other_idx);
            }
        }
        let eot_first = eots.len() > rot_bcs.len();
        for rot_eots in &eot_rotations {
            candidates.push(build_interleaved(rot_eots, &rot_bcs, eot_first));
            if rot_eots.len() == rot_bcs.len() {
                candidates.push(build_interleaved(rot_eots, &rot_bcs, !eot_first));
            }
        }
        if seen_bc_cids.len() >= 3 {
            break;
        }
    }

    let probe_seed = rng.next_u64();
    let eval_order = |perm: Option<&[usize]>| -> f64 {
        let mut trial = state.clone();
        if let Some(p) = perm {
            trial.board = p.iter().map(|&i| state.board[i].clone()).collect();
        }
        let mut trial_pool = pool.clone();
        let mut trial_rng = Rng::new(probe_seed);
        if trial.is_legal(&TavernAction::EndTurn) {
            let _ = trial.step(TavernAction::EndTurn, &mut trial_pool, &mut trial_rng);
            drain_discovers(&mut trial, &mut trial_pool, &mut trial_rng);
        }
        board_and_aura_value(&trial, core_len)
    };

    let base_v = eval_order(None);
    let mut best_v = base_v;
    let mut best_perm: Option<Vec<usize>> = None;

    for perm in candidates {
        let v = eval_order(Some(&perm));
        if v > best_v + 0.5 {
            best_v = v;
            best_perm = Some(perm);
        }
    }

    if let Some(perm) = best_perm {
        state.board = perm.into_iter().map(|i| state.board[i].clone()).collect();
    }
}
