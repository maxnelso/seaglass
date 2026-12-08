//! Non-RL, engine-driven Battlegrounds build finder.
//!
//! Discovers top diverse late-game warbands (both 5–6 unit + cycle-slot comps and 7-unit fixed
//! combat comps) purely by probing the `seaglass` Tavern and Combat engines:
//! 1. Exact closed-form shop appearance probabilities from [`CardPool`](seaglass::CardPool) tier
//!    copy counts and Tavern spell pools ([`pool`]).
//! 2. Deterministic 1-pass `TavernState` cycle probing & optimal turn-budget solver ([`cycle`]).
//! 3. Multi-turn `Tavern <-> Combat` physics rollouts (`start_turn` -> cycle -> `EndTurn` ->
//!    `resolve_combat_against`) + swap positioning optimization ([`rollout`]).
//! 4. Pairwise synergy probing -> Jaccard-niched beam search -> scarcity-weighted Golden pass ->
//!    all-pairs round-robin `simulate_batch` tournament ([`search`]).
//! 5. Markdown and JSON report formatting ([`report`]).

pub mod cycle;
pub mod pool;
pub mod report;
pub mod rollout;
pub mod search;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use seaglass::{CardId, DeityKind, Tribe};
use serde::{Deserialize, Serialize};

use crate::build_finder::pool::PoolModel;
use crate::build_finder::search::run_search;

/// Input card-pool specification for the build finder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardSetSpec {
    /// Explicit list of lobby tribes (typically 5, e.g. Undead, Beast, Dragon, Pirate, Quilboar).
    Tribes(Vec<Tribe>),
    /// Deterministically sample 5 lobby tribes from `LOBBY_TRIBES` using `seed`.
    RandomFiveTribes { seed: u64 },
    /// Explicit card names (case-insensitive) or numeric card IDs, plus Tavern spells up to max tier.
    CustomCards(Vec<String>),
    /// Full active Solo catalog (Tiers 1..=6, plus Tier 7 when `include_tier7` is true).
    FullCatalog { include_tier7: bool },
}

/// Configuration knobs for [`find_builds`].
#[derive(Clone, Debug)]
pub struct FinderConfig {
    pub card_set: CardSetSpec,
    /// Include Tier 7 Solo minions and Tier 7 Tavern spells in the pool (also implied by
    /// `CardSetSpec::FullCatalog { include_tier7: true }`).
    pub include_tier7: bool,
    /// Include implemented Solo Timewarped minions as core candidates (under realistic Minor/Major
    /// Chronum budgets; never rolled in Bob's Tavern shop).
    pub include_timewarp: bool,
    /// Start all core warband minions as Golden (cycled shop cards stay plain).
    pub golden_core: bool,
    /// Optional Old God Deity for Aberration builds (`DeityKind::None` by default).
    pub deity: DeityKind,
    /// Number of diverse top builds to return (default: 20).
    pub top_k: usize,
    /// Number of late-game scaling turns to simulate per candidate (default: 8, Turns 8..=15).
    pub rollout_turns: u32,
    /// Maximum cycle/spell actions executed in a single Tavern turn (bounds infinite-gold APM loops).
    pub max_apm_actions: usize,
    /// Maximum diverse candidates retained at each beam expansion depth (default: 180).
    pub beam_width: usize,
    /// Generations of full-board evolutionary search (1-card/2-card mutations & crossover) to jump
    /// across 3-4 piece synergy cliffs (default: 24; 0 disables).
    pub evo_generations: usize,
    /// Maximum multiset Jaccard similarity allowed between any two builds in the final `top_k` (default: 0.50).
    pub max_jaccard: f64,
    /// Maximum number of builds in the final `top_k` that may share any single minion card ID (default: 3).
    pub max_card_appearances: usize,
    /// Maximum Golden upgrades tested on each finalist build (default: 2).
    pub max_golden: usize,
    /// Number of Monte Carlo battles per pair in the final round-robin tournament (default: 64).
    pub tournament_battles: u32,
    /// Number of worker threads (`0` = `std::thread::available_parallelism()`).
    pub threads: usize,
    /// Master deterministic PRNG seed.
    pub seed: u64,
    /// Suppress progress output to stderr.
    pub quiet: bool,
}

impl Default for FinderConfig {
    fn default() -> Self {
        Self {
            card_set: CardSetSpec::FullCatalog {
                include_tier7: false,
            },
            include_tier7: false,
            include_timewarp: false,
            golden_core: false,
            deity: DeityKind::None,
            top_k: 20,
            rollout_turns: 8,
            max_apm_actions: 35,
            beam_width: 240,
            evo_generations: 24,
            max_jaccard: 0.50,
            max_card_appearances: 3,
            max_golden: 2,
            tournament_battles: 64,
            threads: 0,
            seed: 42,
            quiet: false,
        }
    }
}

impl FinderConfig {
    pub fn effective_threads(&self) -> usize {
        if self.threads > 0 {
            self.threads
        } else {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        }
    }
}

fn default_true() -> bool {
    true
}

/// Summary of one unit on a discovered warband (in optimal left-to-right combat order).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildUnitSummary {
    pub card_id: CardId,
    pub name: String,
    pub tavern_tier: u32,
    pub tribe: String,
    pub is_golden: bool,
    /// True if this unit was part of the initial core warband (false for mid-rollout triple rewards).
    #[serde(default = "default_true")]
    pub is_core: bool,
    pub final_attack: i32,
    pub final_health: i32,
    pub keywords: Vec<String>,
}

/// One recommended cycle card (minion or Tavern spell) for a build.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CycleCardStat {
    pub card_id: CardId,
    pub name: String,
    pub tavern_tier: u32,
    pub is_spell: bool,
    /// Expected copies offered per shop roll at the build's tavern tier.
    pub expected_per_roll: f64,
    /// Net gold spent per Buy -> Play -> Sell (negative means gold-positive!).
    pub net_gold_cost: f64,
    /// Marginal board + aura scaling delta per single cycle.
    pub marginal_value: f64,
    /// Expected number of times cycled per 10g turn under the optimal threshold policy.
    pub expected_plays_per_turn: f64,
}

/// Evaluated Golden upgrade on a core unit, weighted by pool-copy scarcity.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoldenUpgrade {
    pub slot_index: usize,
    pub card_id: CardId,
    pub name: String,
    pub tavern_tier: u32,
    pub base_pool_copies: u32,
    /// Raw combat winrate lift vs the gauntlet (in percentage points, `-1.0..=1.0`).
    pub raw_winrate_lift: f64,
    /// Scarcity-weighted lift accounting for tier pool copies.
    pub scarcity_weighted_lift: f64,
}

/// Per-turn scaling snapshot across the multi-turn rollout.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TurnSnapshot {
    pub turn_offset: u32,
    pub total_attack: i64,
    pub total_health: i64,
    pub cycle_actions: usize,
    pub tavern_growth: f64,
    pub eot_growth: f64,
    pub combat_perm_growth: f64,
}

/// High-level mechanical classification inferred purely from engine deltas & hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildArchetype {
    ApmCycle,
    EndOfTurn,
    CombatScaling,
    CombatDeathrattle,
    SpellScaling,
    Hybrid,
}

impl BuildArchetype {
    pub fn label(self) -> &'static str {
        match self {
            BuildArchetype::ApmCycle => "APM / Cycle",
            BuildArchetype::EndOfTurn => "End of Turn",
            BuildArchetype::CombatScaling => "Combat Permanent Scaling",
            BuildArchetype::CombatDeathrattle => "In-Combat Deathrattle / Token",
            BuildArchetype::SpellScaling => "Spell / Magnetic Scaling",
            BuildArchetype::Hybrid => "Hybrid Engine",
        }
    }
}

/// One discovered build in the final ranked leaderboard.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveredBuild {
    pub rank: usize,
    pub label: String,
    pub primary_tribe: String,
    pub required_tribes: Vec<String>,
    pub eval_lobby_tribes: Vec<String>,
    pub archetype: BuildArchetype,
    pub flex_slots: usize,
    /// Optional 7th core minion held in hand for early turns (`6+1c` upgrade window) before locking
    /// onto slot 7 on `ramp_in_lock_turn`, when that strictly outperforms locking all 7 on Turn 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_in_hold: Option<String>,
    #[serde(default)]
    pub ramp_in_lock_turn: u32,
    pub units: Vec<BuildUnitSummary>,
    /// Core hand-resident minions (`Flighty Scout`, `Bream Counter`) and/or held Tavern spells
    /// (`Bloodfin Scholar`) remaining in hand entering combat.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hand_units: Vec<BuildUnitSummary>,
    pub tournament_win_rate: f64,
    pub tournament_draw_rate: f64,
    pub tournament_mean_damage: f64,
    pub curve_win_rate: f64,
    #[serde(default)]
    pub effective_combat_scale: f64,
    pub total_final_stats: i64,
    pub expected_cycles_per_turn: f64,
    pub top_cycle_cards: Vec<CycleCardStat>,
    pub turn_trajectory: Vec<TurnSnapshot>,
    pub golden_upgrades: Vec<GoldenUpgrade>,
}

/// Complete output of a [`find_builds`] run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinderReport {
    pub pool_description: String,
    pub active_tribes: Vec<String>,
    pub minion_pool_size: usize,
    pub core_candidate_count: usize,
    pub spell_pool_size: usize,
    pub max_tier: u32,
    pub rollout_turns: u32,
    #[serde(default)]
    pub include_tier7: bool,
    #[serde(default)]
    pub include_timewarp: bool,
    pub golden_core: bool,
    pub max_apm_actions: usize,
    pub max_jaccard: f64,
    pub seed: u64,
    pub elapsed_ms: u64,
    pub stage0_pairs_evaluated: usize,
    pub stage1_boards_evaluated: usize,
    pub finalists_evaluated: usize,
    pub builds: Vec<DiscoveredBuild>,
}

/// Run the full multi-stage build finder pipeline and return the ranked report.
pub fn find_builds(cfg: &FinderConfig) -> Result<FinderReport, String> {
    let start = Instant::now();
    let pool_model = PoolModel::from_spec(&cfg.card_set, cfg.include_tier7, cfg.include_timewarp)?;
    let mut report = run_search(&pool_model, cfg)?;
    report.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(report)
}

/// Deterministic, order-preserving parallel map using `std::thread::scope` and an `AtomicUsize`
/// work-stealing index (zero external dependencies).
pub fn parallel_map<T, R, F>(items: &[T], threads: usize, f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    let worker_count = threads.max(1).min(n);
    if worker_count <= 1 {
        return items.iter().enumerate().map(|(i, x)| f(i, x)).collect();
    }

    let next_idx = AtomicUsize::new(0);
    let mut partials: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let next_ref = &next_idx;
            let f_ref = &f;
            handles.push(
                std::thread::Builder::new()
                    .stack_size(8 * 1024 * 1024)
                    .spawn_scoped(scope, move || {
                        let mut local = Vec::new();
                        loop {
                            let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                            if idx >= n {
                                break;
                            }
                            let res = f_ref(idx, &items[idx]);
                            local.push((idx, res));
                        }
                        local
                    })
                    .expect("spawn build_finder worker thread"),
            );
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("build_finder worker panicked"))
            .collect()
    });

    let mut slots: Vec<Option<R>> = (0..n).map(|_| None).collect();
    for chunk in partials.drain(..) {
        for (idx, val) in chunk {
            slots[idx] = Some(val);
        }
    }
    slots
        .into_iter()
        .map(|opt| opt.expect("every parallel_map slot filled"))
        .collect()
}
