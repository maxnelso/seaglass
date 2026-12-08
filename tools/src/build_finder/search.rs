//! 3-Stage Non-RL Build Search:
//! - Stage 0: Pairwise Engine Synergy Graph (`O(N^2)` filtered/full probe)
//! - Stage 1: Quality-Diversity (Jaccard-Niched) Beam Search (`2 -> 6` cycle & `7` fixed units)
//! - Stage 2: Full-Mode Re-Rollout, Swap Positioning, & Scarcity-Weighted Golden Upgrades
//! - Stage 3: All-Pairs Round-Robin `simulate_batch` Tournament & Final Top-K Diversity Selection

use std::collections::{BTreeMap, HashMap, HashSet};

use seaglass::cards::hooks::{CardFlags, Passive};
use seaglass::{
    base_copies_for_tier, cards, simulate_batch, CardId, GameState, Rng, Tribe, Unit,
};

use crate::build_finder::cycle::{is_hand_resident_card, ProbeMode};
use crate::build_finder::pool::PoolModel;
use crate::build_finder::rollout::{
    base_curve_scale, combat_board_with_flex_filler, curve_gauntlet, curve_gauntlet_at_scale,
    evaluate_against_gauntlet, infer_archetype, instantiate_core, measure_combat_power_rating,
    optimize_positioning, simulate_growth_turns, simulate_growth_turns_with_hold, RolloutResult,
};
use crate::build_finder::{
    parallel_map, BuildArchetype, BuildUnitSummary, DiscoveredBuild, FinderConfig, FinderReport,
    GoldenUpgrade,
};

/// Canonical multiset representation of a non-golden core warband (sorted `CardId`s).
type BoardKey = Vec<CardId>;

/// Scored candidate board carried between search stages.
#[derive(Clone)]
struct ScoredBoard {
    key: BoardKey,
    score: f64,
    primary_tribe: String,
    archetype: BuildArchetype,
}

/// Deterministic 64-bit hash of a sorted `BoardKey` (SplitMix64 mixing; independent of `HashMap`).
fn hash_board_key(key: &[CardId]) -> u64 {
    let mut h = 0x5EA6_1A55_9E37_79B9u64 ^ (key.len() as u64);
    for &cid in key {
        h ^= (cid as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 30)).wrapping_mul(0x94D0_49BB_1331_11EB);
    }
    h ^ (h >> 31)
}

/// Multiset Jaccard similarity in `[0.0, 1.0]` between two sorted `BoardKey`s.
pub fn multiset_jaccard(a: &[CardId], b: &[CardId]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let (mut i, mut j) = (0usize, 0usize);
    let mut inter = 0usize;
    let mut union = 0usize;
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            inter += 1;
            union += 1;
            i += 1;
            j += 1;
        } else if a[i] < b[j] {
            union += 1;
            i += 1;
        } else {
            union += 1;
            j += 1;
        }
    }
    union += (a.len() - i) + (b.len() - j);
    if union == 0 {
        0.0
    } else {
        (inter as f64) / (union as f64)
    }
}

/// Execute the full 3-stage search pipeline and return a populated [`FinderReport`].
pub fn run_search(pool_model: &PoolModel, cfg: &FinderConfig) -> Result<FinderReport, String> {
    let threads = cfg.effective_threads();
    let core_indices = &pool_model.core_candidate_indices;
    let n_core = core_indices.len();

    if !cfg.quiet {
        eprintln!(
            "[build_finder] Pool: {} | {} minions ({} core candidates), {} spells | threads={}",
            pool_model.description,
            pool_model.minions.len(),
            n_core,
            pool_model.spells.len(),
            threads
        );
    }

    // -------------------------------------------------------------------------
    // Stage 0: Singleton & Pairwise Engine Synergy Probe
    // -------------------------------------------------------------------------
    let stage0_turns = cfg.rollout_turns.clamp(1, 2);
    let stage0_apm = cfg.max_apm_actions.min(12);
    let stage0_battles = 6u32;

    let singleton_keys: Vec<BoardKey> = core_indices
        .iter()
        .map(|&idx| vec![pool_model.minions[idx].card_id])
        .collect();

    let singleton_results = parallel_map(&singleton_keys, threads, |_, key| {
        let units = instantiate_core(&[(key[0], cfg.golden_core)], pool_model);
        let seed = cfg.seed ^ 0x0000_0001_0000_0000 ^ hash_board_key(key);
        simulate_growth_turns(
            &units,
            pool_model,
            cfg.deity,
            stage0_turns,
            stage0_apm,
            ProbeMode::Fast,
            stage0_battles,
            seed,
        )
    });

    let mut singleton_score: HashMap<CardId, f64> = HashMap::with_capacity(n_core);
    let mut singleton_perm: HashMap<CardId, f64> = HashMap::with_capacity(n_core);
    let mut singleton_ranked: Vec<(usize, CardId, f64)> = Vec::with_capacity(n_core);
    for (local_i, (&pool_idx, res)) in core_indices.iter().zip(&singleton_results).enumerate() {
        let cid = pool_model.minions[pool_idx].card_id;
        singleton_score.insert(cid, res.gauntlet_score);
        singleton_perm.insert(
            cid,
            (res.total_combat_perm_growth + res.total_eot_growth).max(0.0),
        );
        singleton_ranked.push((local_i, cid, res.gauntlet_score));
    }
    singleton_ranked.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.1.cmp(&b.1)));

    // Generate ALL candidate pairs exhaustively (every same-tribe, cross-tribe, neutral, and
    // low-tier pair in the pool so obscure multi-tribe combos are never pruned before probing).
    let mut pair_keys: Vec<BoardKey> = Vec::with_capacity(n_core * (n_core + 1) / 2);
    for i in 0..n_core {
        let idx_a = core_indices[i];
        let tmpl_a = &pool_model.minions[idx_a];
        let role_a = &pool_model.roles[idx_a];
        for j in i..n_core {
            let idx_b = core_indices[j];
            let tmpl_b = &pool_model.minions[idx_b];

            // Enforce copy/multiplier/Timewarp-Chronum legality even at Stage 0.
            if (i == j && role_a.is_non_stacking_multiplier)
                || !can_add_copy(&[tmpl_a.card_id], tmpl_b.card_id, pool_model)
            {
                continue;
            }
            let mut key = vec![tmpl_a.card_id, tmpl_b.card_id];
            key.sort_unstable();
            pair_keys.push(key);
        }
    }
    pair_keys.sort();
    pair_keys.dedup();
    let stage0_pairs_evaluated = pair_keys.len();

    if !cfg.quiet {
        eprintln!("[build_finder] Stage 0: probing {stage0_pairs_evaluated} candidate pairs...");
    }

    let pair_scored: Vec<(ScoredBoard, f64)> = parallel_map(&pair_keys, threads, |_, key| {
        let spec: Vec<(CardId, bool)> = key.iter().map(|&c| (c, cfg.golden_core)).collect();
        let units = instantiate_core(&spec, pool_model);
        let seed = cfg.seed ^ 0x0000_0002_0000_0000 ^ hash_board_key(key);
        let res = simulate_growth_turns(
            &units,
            pool_model,
            cfg.deity,
            stage0_turns,
            stage0_apm,
            ProbeMode::Fast,
            stage0_battles,
            seed,
        );
        let s_a = singleton_score.get(&key[0]).copied().unwrap_or(0.0);
        let s_b = singleton_score.get(&key[1]).copied().unwrap_or(0.0);
        let p_a = singleton_perm.get(&key[0]).copied().unwrap_or(0.0);
        let p_b = singleton_perm.get(&key[1]).copied().unwrap_or(0.0);
        let synergy = res.gauntlet_score - (s_a.max(s_b) + 0.30 * s_a.min(s_b));
        let pair_perm = (res.total_combat_perm_growth + res.total_eot_growth).max(0.0);
        // Pure superadditive permanent scaling: isolates true 2-card engine interactions
        // without being hijacked by high-solo-score bullies.
        let perm_synergy = (pair_perm - (p_a + p_b)).max(0.0);
        let pure_syn = synergy + (perm_synergy + 1.0).ln() * 14.0;
        let primary_tribe = pool_model.primary_tribe_name(&res.final_state.board);
        let archetype = infer_archetype(&res);
        let growth_bonus = (pair_perm + 1.0).ln() * 14.0;
        let combined = res.gauntlet_score + 0.65 * synergy.max(0.0) + growth_bonus;
        (
            ScoredBoard {
                key: key.clone(),
                score: combined,
                primary_tribe,
                archetype,
            },
            pure_syn,
        )
    });

    // Build per-card synergy adjacency lists ranked strictly by pure pairwise superadditive
    // synergy (no raw solo gauntlet_score contamination), so high-solo bullies never drown out
    // true engine partners in large catalogs.
    let mut synergy_adj: HashMap<CardId, Vec<(CardId, f64)>> = HashMap::new();
    for (sb, pure_syn) in &pair_scored {
        let (a, b) = (sb.key[0], sb.key[1]);
        synergy_adj.entry(a).or_default().push((b, *pure_syn));
        if a != b {
            synergy_adj.entry(b).or_default().push((a, *pure_syn));
        }
    }
    for neighbors in synergy_adj.values_mut() {
        neighbors.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        neighbors.truncate(24);
    }

    // Global high-value expansion pool (multipliers + top singletons).
    let mut global_additions: Vec<CardId> = pool_model
        .multiplier_indices
        .iter()
        .map(|&i| pool_model.minions[i].card_id)
        .collect();
    for &(_, cid, _) in singleton_ranked.iter().take(18) {
        if !global_additions.contains(&cid) {
            global_additions.push(cid);
        }
    }

    // -------------------------------------------------------------------------
    // Stage 1: Quality-Diversity (Jaccard-Niched) Beam Search (2 -> 6 & 7 units)
    // -------------------------------------------------------------------------
    let beam_w = cfg.beam_width.max(24);
    // Pure per-card Stage 0 seeding (zero hook inspection): every card in the pool gets its
    // empirically strongest pure-synergy Stage 0 pair into Stage 1.
    let mut beam = select_stage0_beam(pair_scored, core_indices, beam_w, pool_model);
    let mut stage1_boards_evaluated = 0usize;
    let mut six_unit_pool: Vec<ScoredBoard> = Vec::new();

    let max_depth = 7usize.min(n_core * 2);
    for depth in 3..=max_depth {
        let (depth_turns, depth_battles, neighbors_per_board, max_expansions) = match depth {
            3 => (
                cfg.rollout_turns.min(3),
                6u32,
                12usize,
                beam.len().max(beam_w) * 10,
            ),
            4 => (cfg.rollout_turns.min(3), 6u32, 12usize, beam_w * 11),
            5 => (cfg.rollout_turns.min(4), 8u32, 12usize, beam_w * 10),
            6 => (cfg.rollout_turns, 10u32, 12usize, beam_w * 10),
            _ => (cfg.rollout_turns, 10u32, 10usize, beam_w * 9), // 7th slot (fixed combat/spell)
        };

        // Round-robin expansion across ALL parents in `beam` by proposal rank `k` so lower-ranked
        // diverse/archetype-quota parents are never starved out by `max_expansions`.
        let parent_proposals: Vec<Vec<CardId>> = beam
            .iter()
            .map(|parent| {
                propose_next_cards(
                    &parent.key,
                    &synergy_adj,
                    &global_additions,
                    pool_model,
                    neighbors_per_board,
                )
            })
            .collect();

        let mut next_keys_set: HashSet<BoardKey> = HashSet::new();
        let mut next_keys: Vec<BoardKey> = Vec::new();
        let max_k = parent_proposals
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0);

        'expand: for k in 0..max_k {
            for (parent, cands) in beam.iter().zip(&parent_proposals) {
                let Some(&cid) = cands.get(k) else {
                    continue;
                };
                if !can_add_copy(&parent.key, cid, pool_model) {
                    continue;
                }
                let mut child = parent.key.clone();
                child.push(cid);
                child.sort_unstable();
                if next_keys_set.insert(child.clone()) {
                    next_keys.push(child);
                    if next_keys.len() >= max_expansions {
                        break 'expand;
                    }
                }
            }
        }

        if next_keys.is_empty() {
            break;
        }
        next_keys.sort();
        stage1_boards_evaluated += next_keys.len();

        if !cfg.quiet {
            eprintln!(
                "[build_finder] Stage 1 (size {depth}): evaluating {} candidates ({depth_turns} turns)...",
                next_keys.len()
            );
        }

        let evaluated: Vec<ScoredBoard> = parallel_map(&next_keys, threads, |_, key| {
            let spec: Vec<(CardId, bool)> = key.iter().map(|&c| (c, cfg.golden_core)).collect();
            let units = instantiate_core(&spec, pool_model);
            let seed =
                cfg.seed ^ ((depth as u64) << 40) ^ 0x0001_0000_0000_0000 ^ hash_board_key(key);
            let res = simulate_growth_turns(
                &units,
                pool_model,
                cfg.deity,
                depth_turns,
                cfg.max_apm_actions,
                ProbeMode::Fast,
                depth_battles,
                seed,
            );
            let primary_tribe = pool_model.primary_tribe_name(&res.final_state.board);
            let archetype = infer_archetype(&res);
            // At incomplete board sizes (3..=5) with short rollouts (2..4 turns), keep a modest
            // permanent scaling velocity tie-breaker so slow-starting quadratic engines survive
            // until their 6-7 unit 8-turn payoff.
            let perm_vel =
                ((res.total_combat_perm_growth + res.total_eot_growth).max(0.0) + 1.0).ln() * 8.0;
            let score = if depth <= 5 {
                res.gauntlet_score + perm_vel
            } else {
                res.gauntlet_score
            };
            ScoredBoard {
                key: key.clone(),
                score,
                primary_tribe,
                archetype,
            }
        });

        let step_jaccard = if depth >= 6 { 0.62 } else { 0.72 };
        beam = select_diverse_beam(evaluated, beam_w, step_jaccard, pool_model);

        if depth == 6 {
            six_unit_pool = beam.clone();
        }
    }

    // Pool both 6-unit (+1 cycle slot) and 7-unit (fixed combat / spell / magnetic) finalists
    // (or whatever max depth was reached for tiny custom pools).
    let mut combined_finalist_pool = six_unit_pool;
    combined_finalist_pool.extend(beam);

    // Strictly monotonic MAP-Elites `(primary_tribe, archetype)` archive + cross-stage eval cache
    // so wider search can NEVER evict a niche's champion or re-simulate an identical board.
    let mut map_elites = MapElitesArchive::new(2);
    map_elites.insert_all(&combined_finalist_pool);
    let mut eval_cache: HashMap<(BoardKey, u32), ScoredBoard> =
        HashMap::with_capacity(combined_finalist_pool.len() * 4);
    for sb in &combined_finalist_pool {
        eval_cache.insert((sb.key.clone(), cfg.rollout_turns), sb.clone());
    }

    // -------------------------------------------------------------------------
    // Stage 1B: Multi-Restart Full-Board Evolutionary Search (Jumps 3-4 Piece Cliffs)
    // -------------------------------------------------------------------------
    if cfg.evo_generations > 0 && max_depth >= 6 {
        let restarts = if cfg.beam_width >= 120 { 3usize } else { 1usize };
        let gens_per_restart = if restarts > 1 {
            cfg.evo_generations.min(16)
        } else {
            cfg.evo_generations
        };
        for r in 0..restarts {
            let (evo_elites, evo_evals) = run_evolutionary_search(
                &combined_finalist_pool,
                core_indices,
                &synergy_adj,
                pool_model,
                cfg,
                threads,
                r,
                gens_per_restart,
                &mut eval_cache,
            );
            stage1_boards_evaluated += evo_evals;
            map_elites.insert_all(&evo_elites);
            combined_finalist_pool.extend(evo_elites);
        }

        // Stage 1C: Deterministic Coordinate-Descent Polish on Top Diverse Elites + Every
        // MAP-Elites `(Tribe x Archetype)` Niche Champion.
        let niche_champions = map_elites.champions();
        let (polished, polish_evals) = polish_elites_coordinate_descent(
            &combined_finalist_pool,
            &niche_champions,
            core_indices,
            &synergy_adj,
            pool_model,
            cfg,
            threads,
            &mut eval_cache,
        );
        stage1_boards_evaluated += polish_evals;
        map_elites.insert_all(&polished);
        combined_finalist_pool.extend(polished);
    }

    // Ensure every MAP-Elites niche elite is present in the finalist candidate pool, and drop
    // any board that would require > 5 distinct lobby tribes (illegal in real 5-tribe BG).
    combined_finalist_pool.extend(map_elites.all_elites());
    if pool_model.lobby_tribes.len() > 5 {
        combined_finalist_pool
            .retain(|sb| pool_model.realistic_five_tribe_lobby(&sb.key).is_some());
    }
    let finalist_target = (cfg.top_k * 3).clamp(24, 68);
    let finalist_seeds = select_diverse_beam(combined_finalist_pool, finalist_target, 0.58, pool_model);
    let finalists_evaluated = finalist_seeds.len();

    // When searching across > 5 tribes (`--all-tribes`), pre-build a cached realistic 5-tribe
    // `PoolModel` for each finalist containing its required tribes + median-sized filler tribes,
    // so every finalist's stats, APM, `Exp/Roll`, positioning, and Golden upgrades reflect real
    // 5-tribe Battlegrounds shop odds instead of 10-tribe diluted odds.
    let use_five_tribe_eval = pool_model.lobby_tribes.len() > 5;
    let mut five_tribe_pools: HashMap<Vec<String>, PoolModel> = HashMap::new();
    let finalist_lobbies: Vec<(Vec<String>, Vec<String>)> = finalist_seeds
        .iter()
        .map(|sb| {
            let (req, lobby) = pool_model
                .realistic_five_tribe_lobby(&sb.key)
                .unwrap_or_else(|| (Vec::new(), pool_model.lobby_tribes.clone()));
            let req_names: Vec<String> = req.iter().map(|t| t.as_str().to_string()).collect();
            let lobby_names: Vec<String> = lobby.iter().map(|t| t.as_str().to_string()).collect();
            if use_five_tribe_eval && !five_tribe_pools.contains_key(&lobby_names) {
                if let Ok(pm) = PoolModel::from_spec(
                    &crate::build_finder::CardSetSpec::Tribes(lobby),
                    cfg.include_tier7,
                    cfg.include_timewarp,
                ) {
                    five_tribe_pools.insert(lobby_names.clone(), pm);
                }
            }
            (req_names, lobby_names)
        })
        .collect();

    if !cfg.quiet {
        if use_five_tribe_eval {
            eprintln!(
                "[build_finder] Stage 2: full-probe 5-tribe re-rollout, positioning & Golden pass on {finalists_evaluated} finalists ({} 5-tribe lobbies)...",
                five_tribe_pools.len()
            );
        } else {
            eprintln!(
                "[build_finder] Stage 2: full-probe re-rollout, positioning & Golden pass on {finalists_evaluated} finalists..."
            );
        }
    }

    // -------------------------------------------------------------------------
    // Stage 2: Full-Mode Re-Rollout, Swap Positioning & Scarcity-Weighted Golden Pass
    // -------------------------------------------------------------------------
    let finalist_gauntlet = curve_gauntlet(cfg.rollout_turns, 6);

    struct Finalist {
        key: BoardKey,
        primary_tribe: String,
        required_tribes: Vec<String>,
        eval_lobby_tribes: Vec<String>,
        archetype: BuildArchetype,
        ramp_in_hold: Option<String>,
        ramp_in_lock_turn: u32,
        rollout: RolloutResult,
        golden_upgrades: Vec<GoldenUpgrade>,
    }

    let finalists: Vec<Finalist> = parallel_map(&finalist_seeds, threads, |idx, sb| {
        let (ref req_names, ref lobby_names) = finalist_lobbies[idx];
        let eval_pool: &PoolModel = if use_five_tribe_eval {
            five_tribe_pools.get(lobby_names).unwrap_or(pool_model)
        } else {
            pool_model
        };
        let spec: Vec<(CardId, bool)> = sb.key.iter().map(|&c| (c, cfg.golden_core)).collect();
        let units = instantiate_core(&spec, eval_pool);
        let base_seed = cfg.seed ^ 0x0002_0000_0000_0000 ^ hash_board_key(&sb.key);

        let mut rollout = simulate_growth_turns(
            &units,
            eval_pool,
            cfg.deity,
            cfg.rollout_turns,
            cfg.max_apm_actions,
            ProbeMode::Full,
            24,
            base_seed,
        );

        // Optimize left-to-right combat ordering against a 4-opponent gauntlet calibrated right to
        // this board's own empirical combat scale (so strong late-game boards fight real ~50/50
        // battles during swap hill-climbing instead of saturating at 520/520), preserving EoT order.
        let pos_scale = rollout
            .effective_combat_scale
            .round()
            .max(base_curve_scale(cfg.rollout_turns, 6) as f64) as i32;
        let pos_gauntlet = curve_gauntlet_at_scale(pos_scale, 6);
        let _ = optimize_positioning(
            &mut rollout.final_state,
            eval_pool,
            &pos_gauntlet,
            24,
            base_seed ^ 0x7777_8888,
        );
        let (opt_wr, opt_dmg) = evaluate_against_gauntlet(
            &rollout.final_state,
            &finalist_gauntlet,
            24,
            base_seed ^ 0x7777_9999,
        );
        rollout.curve_win_rate = opt_wr;
        rollout.curve_mean_damage = opt_dmg;
        rollout.effective_combat_scale = measure_combat_power_rating(
            &rollout.final_state,
            base_curve_scale(cfg.rollout_turns, 6),
            opt_wr,
            rollout.core_len,
            12,
            base_seed ^ 0x7777_C0BA,
        );

        let primary_tribe = eval_pool.primary_tribe_name(&rollout.final_state.board);
        let archetype = infer_archetype(&rollout);
        Finalist {
            key: sb.key.clone(),
            primary_tribe,
            required_tribes: req_names.clone(),
            eval_lobby_tribes: lobby_names.clone(),
            archetype,
            ramp_in_hold: None,
            ramp_in_lock_turn: 0,
            rollout,
            golden_upgrades: Vec::new(),
        }
    });

    // -------------------------------------------------------------------------
    // Stage 3: All-Pairs Round-Robin `simulate_batch` Tournament
    // -------------------------------------------------------------------------
    let f_len = finalists.len();
    if !cfg.quiet {
        let pairs = f_len * f_len.saturating_sub(1) / 2;
        eprintln!(
            "[build_finder] Stage 3: round-robin tournament ({f_len} finalists, {pairs} matchups x {} battles)...",
            cfg.tournament_battles
        );
    }

    let mut matchups: Vec<(usize, usize)> = Vec::with_capacity(f_len * f_len / 2);
    for i in 0..f_len {
        for j in (i + 1)..f_len {
            matchups.push((i, j));
        }
    }

    let match_results: Vec<(usize, usize, f64, f64, f64, f64)> =
        parallel_map(&matchups, threads, |_, &(i, j)| {
            let st_a = &finalists[i].rollout.final_state;
            let st_b = &finalists[j].rollout.final_state;
            let board_a = combat_board_with_flex_filler(st_a);
            let board_b = combat_board_with_flex_filler(st_b);
            let gs = GameState {
                hero_tier_a: st_a.tavern_tier,
                hero_tier_b: st_b.tavern_tier,
                auras_a: st_a.auras.clone(),
                auras_b: st_b.auras.clone(),
                hand_a: st_a.hand.clone(),
                hand_b: st_b.hand.clone(),
            };
            let seed = cfg.seed
                ^ 0x0003_0000_0000_0000
                ^ hash_board_key(&finalists[i].key).rotate_left(7)
                ^ hash_board_key(&finalists[j].key);
            let dist = simulate_batch(&board_a, &board_b, &gs, seed, cfg.tournament_battles.max(1));
            (
                i,
                j,
                dist.a_win_rate,
                dist.b_win_rate,
                dist.draw_rate,
                dist.damage.mean,
            )
        });

    let mut win_sum = vec![0.0f64; f_len];
    let mut draw_sum = vec![0.0f64; f_len];
    let mut dmg_sum = vec![0.0f64; f_len];
    let mut opp_cnt = vec![0usize; f_len];

    for (i, j, a_wr, b_wr, dr, dmg) in match_results {
        win_sum[i] += a_wr;
        draw_sum[i] += dr;
        dmg_sum[i] += dmg;
        opp_cnt[i] += 1;

        win_sum[j] += b_wr;
        draw_sum[j] += dr;
        dmg_sum[j] -= dmg;
        opp_cnt[j] += 1;
    }

    let mut ranked_indices: Vec<usize> = (0..f_len).collect();
    ranked_indices.sort_by(|&a, &b| {
        let eq_a = if opp_cnt[a] > 0 {
            (win_sum[a] + 0.5 * draw_sum[a]) / (opp_cnt[a] as f64)
        } else {
            finalists[a].rollout.curve_win_rate
        };
        let eq_b = if opp_cnt[b] > 0 {
            (win_sum[b] + 0.5 * draw_sum[b]) / (opp_cnt[b] as f64)
        } else {
            finalists[b].rollout.curve_win_rate
        };
        let dmg_a = if opp_cnt[a] > 0 {
            dmg_sum[a] / (opp_cnt[a] as f64)
        } else {
            finalists[a].rollout.curve_mean_damage
        };
        let dmg_b = if opp_cnt[b] > 0 {
            dmg_sum[b] / (opp_cnt[b] as f64)
        } else {
            finalists[b].rollout.curve_mean_damage
        };
        eq_b.total_cmp(&eq_a)
            .then_with(|| dmg_b.total_cmp(&dmg_a))
            .then_with(|| {
                finalists[b]
                    .rollout
                    .curve_win_rate
                    .total_cmp(&finalists[a].rollout.curve_win_rate)
            })
            .then_with(|| finalists[a].key.cmp(&finalists[b].key))
    });

    // Final Top-K diversity selection enforcing BOTH multiset Jaccard <= `cfg.max_jaccard` AND
    // per-card appearance cap `cfg.max_card_appearances` (relaxing smoothly only on tiny pools).
    let mut chosen_indices: Vec<usize> = Vec::with_capacity(cfg.top_k);
    let mut card_appearances: HashMap<CardId, usize> = HashMap::new();
    let max_app = cfg.max_card_appearances.max(1);
    let passes = [
        (cfg.max_jaccard, max_app),
        (cfg.max_jaccard, max_app.saturating_mul(2)),
        ((cfg.max_jaccard + 0.17).min(0.75), usize::MAX),
        (0.90, usize::MAX),
    ];
    for (threshold, app_cap) in passes {
        for &idx in &ranked_indices {
            if chosen_indices.len() >= cfg.top_k {
                break;
            }
            if chosen_indices.contains(&idx) {
                continue;
            }
            let distinct = chosen_indices
                .iter()
                .all(|&prev| multiset_jaccard(&finalists[idx].key, &finalists[prev].key) <= threshold);
            if !distinct {
                continue;
            }
            let mut uniq_cids: Vec<CardId> = finalists[idx].key.clone();
            uniq_cids.dedup();
            let within_card_cap = uniq_cids
                .iter()
                .all(|cid| card_appearances.get(cid).copied().unwrap_or(0) < app_cap);
            if !within_card_cap {
                continue;
            }
            for cid in uniq_cids {
                *card_appearances.entry(cid).or_insert(0) += 1;
            }
            chosen_indices.push(idx);
        }
        if chosen_indices.len() >= cfg.top_k {
            break;
        }
    }

    // Keep chosen Top-K ordered by initial tournament rank before post-selection upgrades.
    let rank_pos: HashMap<usize, usize> = ranked_indices
        .iter()
        .enumerate()
        .map(|(pos, &idx)| (idx, pos))
        .collect();
    chosen_indices.sort_by_key(|idx| rank_pos.get(idx).copied().unwrap_or(usize::MAX));

    // -------------------------------------------------------------------------
    // Stage 3B: Post-Selection 7->6 Hold Upgrade Pass & Golden Analysis on Chosen Top-K
    // -------------------------------------------------------------------------
    if !cfg.quiet {
        eprintln!(
            "[build_finder] Stage 3B: post-selection 7->6 hold upgrade pass on {} chosen builds...",
            chosen_indices.len()
        );
    }
    let upgraded_chosen: Vec<Finalist> = parallel_map(&chosen_indices, threads, |_, &idx| {
        let base = &finalists[idx];
        let eval_pool: &PoolModel = if use_five_tribe_eval {
            five_tribe_pools
                .get(&base.eval_lobby_tribes)
                .unwrap_or(pool_model)
        } else {
            pool_model
        };
        let core_spec: Vec<(CardId, bool)> =
            base.key.iter().map(|&c| (c, cfg.golden_core)).collect();
        let units = instantiate_core(&core_spec, eval_pool);
        let base_seed = cfg.seed ^ 0x0002_0000_0000_0000 ^ hash_board_key(&base.key);

        let mut rollout = base.rollout.clone();
        let mut ramp_in_hold: Option<String> = None;
        let mut ramp_in_lock_turn: u32 = 0;

        let board_unit_count = units
            .iter()
            .filter(|u| !is_hand_resident_card(u.card_id))
            .count();
        if board_unit_count == 7 && cfg.rollout_turns >= 4 {
            let mut hold_indices: Vec<usize> = Vec::new();
            let mut seen_hold_cids: HashSet<CardId> = HashSet::new();
            for (u_idx, u) in units.iter().enumerate() {
                let copies = units.iter().filter(|x| x.card_id == u.card_id).count();
                if copies >= 2 && seen_hold_cids.insert(u.card_id) {
                    hold_indices.push(u_idx);
                    if hold_indices.len() >= 3 {
                        break;
                    }
                }
            }
            if hold_indices.len() < 3 {
                let mut singletons: Vec<(usize, u32, i32)> = units
                    .iter()
                    .enumerate()
                    .filter(|(_, u)| !seen_hold_cids.contains(&u.card_id))
                    .map(|(i, u)| (i, u.tavern_tier, u.attack + u.health))
                    .collect();
                singletons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
                for (u_idx, _, _) in singletons {
                    if seen_hold_cids.insert(units[u_idx].card_id) {
                        hold_indices.push(u_idx);
                        if hold_indices.len() >= 3 {
                            break;
                        }
                    }
                }
            }

            let lock_turns: &[u32] = if cfg.rollout_turns >= 6 {
                &[3, 5]
            } else {
                &[3]
            };

            for hold_idx in hold_indices {
                let held = &units[hold_idx];
                let core6: Vec<Unit> = units
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| i != hold_idx)
                    .map(|(_, u)| u.clone())
                    .collect();
                for &lock_turn in lock_turns {
                    let mut cand = simulate_growth_turns_with_hold(
                        &core6,
                        Some((held, lock_turn)),
                        eval_pool,
                        cfg.deity,
                        cfg.rollout_turns,
                        cfg.max_apm_actions,
                        ProbeMode::Full,
                        24,
                        base_seed,
                    );
                    let cand_pos_scale = cand
                        .effective_combat_scale
                        .round()
                        .max(base_curve_scale(cfg.rollout_turns, 6) as f64) as i32;
                    let cand_pos_gauntlet = curve_gauntlet_at_scale(cand_pos_scale, 6);
                    let _ = optimize_positioning(
                        &mut cand.final_state,
                        eval_pool,
                        &cand_pos_gauntlet,
                        24,
                        base_seed ^ 0x7777_8888,
                    );
                    let (c_wr, c_dmg) = evaluate_against_gauntlet(
                        &cand.final_state,
                        &finalist_gauntlet,
                        24,
                        base_seed ^ 0x7777_9999,
                    );
                    cand.curve_win_rate = c_wr;
                    cand.curve_mean_damage = c_dmg;
                    cand.effective_combat_scale = measure_combat_power_rating(
                        &cand.final_state,
                        base_curve_scale(cfg.rollout_turns, 6),
                        c_wr,
                        cand.core_len,
                        12,
                        base_seed ^ 0x7777_C0BA,
                    );

                    let board_cand = combat_board_with_flex_filler(&cand.final_state);
                    let board_best = combat_board_with_flex_filler(&rollout.final_state);
                    let gs = GameState {
                        hero_tier_a: cand.final_state.tavern_tier,
                        hero_tier_b: rollout.final_state.tavern_tier,
                        auras_a: cand.final_state.auras.clone(),
                        auras_b: rollout.final_state.auras.clone(),
                        hand_a: cand.final_state.hand.clone(),
                        hand_b: rollout.final_state.hand.clone(),
                    };
                    let dist = simulate_batch(
                        &board_cand,
                        &board_best,
                        &gs,
                        base_seed ^ 0x401D_7777 ^ (hold_idx as u64) ^ ((lock_turn as u64) << 8),
                        64,
                    );
                    let cand_wr = dist.a_win_rate + 0.5 * dist.draw_rate;
                    if cand_wr >= 0.54 {
                        rollout = cand;
                        let base_name = held
                            .name
                            .strip_prefix("Golden ")
                            .unwrap_or(held.name.as_str());
                        ramp_in_hold = Some(base_name.to_string());
                        ramp_in_lock_turn = lock_turn;
                    }
                }
            }
        }

        let golden_upgrades = if cfg.max_golden > 0 && !cfg.golden_core {
            evaluate_golden_upgrades(
                &rollout.final_state,
                &base.key,
                eval_pool,
                cfg,
                base_seed ^ 0x9999_AAAA,
            )
        } else {
            Vec::new()
        };

        let archetype = infer_archetype(&rollout);
        Finalist {
            key: base.key.clone(),
            primary_tribe: base.primary_tribe.clone(),
            required_tribes: base.required_tribes.clone(),
            eval_lobby_tribes: base.eval_lobby_tribes.clone(),
            archetype,
            ramp_in_hold,
            ramp_in_lock_turn,
            rollout,
            golden_upgrades,
        }
    });

    // Re-score the upgraded Top-K in a fast all-pairs round-robin so reported rankings & WRs
    // reflect the final post-hold warbands accurately.
    let c_len = upgraded_chosen.len();
    let mut top_matchups: Vec<(usize, usize)> = Vec::with_capacity(c_len * c_len / 2);
    for i in 0..c_len {
        for j in (i + 1)..c_len {
            top_matchups.push((i, j));
        }
    }
    let top_results: Vec<(usize, usize, f64, f64, f64, f64)> =
        parallel_map(&top_matchups, threads, |_, &(i, j)| {
            let st_a = &upgraded_chosen[i].rollout.final_state;
            let st_b = &upgraded_chosen[j].rollout.final_state;
            let board_a = combat_board_with_flex_filler(st_a);
            let board_b = combat_board_with_flex_filler(st_b);
            let gs = GameState {
                hero_tier_a: st_a.tavern_tier,
                hero_tier_b: st_b.tavern_tier,
                auras_a: st_a.auras.clone(),
                auras_b: st_b.auras.clone(),
                hand_a: st_a.hand.clone(),
                hand_b: st_b.hand.clone(),
            };
            let seed = cfg.seed
                ^ 0x0003_B000_0000_0000
                ^ hash_board_key(&upgraded_chosen[i].key).rotate_left(7)
                ^ hash_board_key(&upgraded_chosen[j].key);
            let dist = simulate_batch(&board_a, &board_b, &gs, seed, cfg.tournament_battles.max(1));
            (
                i,
                j,
                dist.a_win_rate,
                dist.b_win_rate,
                dist.draw_rate,
                dist.damage.mean,
            )
        });
    let mut top_win = vec![0.0f64; c_len];
    let mut top_draw = vec![0.0f64; c_len];
    let mut top_dmg = vec![0.0f64; c_len];
    let mut top_opp = vec![0usize; c_len];
    for (i, j, a_wr, b_wr, dr, dmg) in top_results {
        top_win[i] += a_wr;
        top_draw[i] += dr;
        top_dmg[i] += dmg;
        top_opp[i] += 1;

        top_win[j] += b_wr;
        top_draw[j] += dr;
        top_dmg[j] -= dmg;
        top_opp[j] += 1;
    }
    let mut final_order: Vec<usize> = (0..c_len).collect();
    final_order.sort_by(|&a, &b| {
        let eq_a = if top_opp[a] > 0 {
            (top_win[a] + 0.5 * top_draw[a]) / (top_opp[a] as f64)
        } else {
            upgraded_chosen[a].rollout.curve_win_rate
        };
        let eq_b = if top_opp[b] > 0 {
            (top_win[b] + 0.5 * top_draw[b]) / (top_opp[b] as f64)
        } else {
            upgraded_chosen[b].rollout.curve_win_rate
        };
        let dmg_a = if top_opp[a] > 0 {
            top_dmg[a] / (top_opp[a] as f64)
        } else {
            upgraded_chosen[a].rollout.curve_mean_damage
        };
        let dmg_b = if top_opp[b] > 0 {
            top_dmg[b] / (top_opp[b] as f64)
        } else {
            upgraded_chosen[b].rollout.curve_mean_damage
        };
        eq_b.total_cmp(&eq_a)
            .then_with(|| dmg_b.total_cmp(&dmg_a))
            .then_with(|| {
                upgraded_chosen[b]
                    .rollout
                    .curve_win_rate
                    .total_cmp(&upgraded_chosen[a].rollout.curve_win_rate)
            })
            .then_with(|| upgraded_chosen[a].key.cmp(&upgraded_chosen[b].key))
    });

    let builds: Vec<DiscoveredBuild> = final_order
        .into_iter()
        .enumerate()
        .map(|(rank_idx, idx)| {
            let f = &upgraded_chosen[idx];
            let denom = top_opp[idx].max(1) as f64;
            let tourney_wr = if top_opp[idx] > 0 {
                top_win[idx] / denom
            } else {
                f.rollout.curve_win_rate
            };
            let tourney_dr = if top_opp[idx] > 0 {
                top_draw[idx] / denom
            } else {
                0.0
            };
            let tourney_dmg = if top_opp[idx] > 0 {
                top_dmg[idx] / denom
            } else {
                f.rollout.curve_mean_damage
            };

            let units: Vec<BuildUnitSummary> = f
                .rollout
                .final_state
                .board
                .iter()
                .map(|u| summarize_unit(u, f.key.contains(&u.card_id)))
                .collect();
            let hand_units: Vec<BuildUnitSummary> = f
                .rollout
                .final_state
                .hand
                .iter()
                .filter(|u| {
                    (!u.is_spell && is_hand_resident_card(u.card_id))
                        || (u.is_spell && cards::spells::is_tavern_spell(u.card_id))
                })
                .map(|u| {
                    let mut s = summarize_unit(u, f.key.contains(&u.card_id));
                    if u.is_spell {
                        s.tribe = "Tavern Spell".to_string();
                        s.keywords.push("Held in Hand".to_string());
                    } else {
                        let copies = cards::hooks(u.card_id)
                            .combat_copies_from_hand
                            .map_or(0, |cf| cf(u));
                        if copies > 0 {
                            s.keywords.push(format!("In Hand (x{copies} SoC)"));
                        } else {
                            s.keywords.push("In Hand".to_string());
                        }
                    }
                    s
                })
                .collect();
            let total_final_stats: i64 = units
                .iter()
                .map(|u| (u.final_attack.max(0) + u.final_health.max(0)) as i64)
                .sum();
            let flex_slots = 7usize.saturating_sub(f.rollout.core_len);
            let label = build_human_label(&f.primary_tribe, f.archetype, &units);

            DiscoveredBuild {
                rank: rank_idx + 1,
                label,
                primary_tribe: f.primary_tribe.clone(),
                required_tribes: f.required_tribes.clone(),
                eval_lobby_tribes: f.eval_lobby_tribes.clone(),
                archetype: f.archetype,
                flex_slots,
                ramp_in_hold: f.ramp_in_hold.clone(),
                ramp_in_lock_turn: f.ramp_in_lock_turn,
                units,
                hand_units,
                tournament_win_rate: tourney_wr,
                tournament_draw_rate: tourney_dr,
                tournament_mean_damage: tourney_dmg,
                curve_win_rate: f.rollout.curve_win_rate,
                effective_combat_scale: f.rollout.effective_combat_scale,
                total_final_stats,
                expected_cycles_per_turn: f.rollout.final_cycle_plan.expected_plays_per_turn,
                top_cycle_cards: f.rollout.final_cycle_plan.to_cycle_stats(6),
                turn_trajectory: f.rollout.trajectory.clone(),
                golden_upgrades: f.golden_upgrades.clone(),
            }
        })
        .collect();

    Ok(FinderReport {
        pool_description: pool_model.description.clone(),
        active_tribes: pool_model
            .lobby_tribes
            .iter()
            .map(|t| t.as_str().to_string())
            .collect(),
        minion_pool_size: pool_model.minions.len(),
        core_candidate_count: n_core,
        spell_pool_size: pool_model.spells.len(),
        max_tier: pool_model.max_card_tier,
        rollout_turns: cfg.rollout_turns,
        include_tier7: pool_model.include_tier7,
        include_timewarp: pool_model.include_timewarp,
        golden_core: cfg.golden_core,
        max_apm_actions: cfg.max_apm_actions,
        max_jaccard: cfg.max_jaccard,
        seed: cfg.seed,
        elapsed_ms: 0,
        stage0_pairs_evaluated,
        stage1_boards_evaluated,
        finalists_evaluated,
        builds,
    })
}

/// Evaluate upgrading each distinct non-intrinsic-golden unit on `base_state` to Golden by
/// fighting the Golden rollout directly head-to-head against `base_state` (mirror winrate lift
/// over 50%), weighted by tier pool-copy scarcity.
fn evaluate_golden_upgrades(
    base_state: &seaglass::TavernState,
    core_key: &[CardId],
    pool_model: &PoolModel,
    cfg: &FinderConfig,
    seed: u64,
) -> Vec<GoldenUpgrade> {
    let mut seen_cids: HashSet<CardId> = HashSet::new();
    let mut upgrades = Vec::new();
    let base_board = combat_board_with_flex_filler(base_state);

    for (slot_idx, &cid) in core_key.iter().enumerate() {
        let Some(tmpl) = pool_model.template(cid) else {
            continue;
        };
        if tmpl.intrinsic_golden || !seen_cids.insert(cid) {
            continue;
        }
        let mut spec: Vec<(CardId, bool)> = core_key.iter().map(|&c| (c, false)).collect();
        spec[slot_idx].1 = true;
        let units = instantiate_core(&spec, pool_model);
        let trial = simulate_growth_turns(
            &units,
            pool_model,
            cfg.deity,
            cfg.rollout_turns,
            cfg.max_apm_actions,
            ProbeMode::Fast,
            12,
            seed ^ (slot_idx as u64).wrapping_mul(0x9E37_79B9),
        );

        let gold_board = combat_board_with_flex_filler(&trial.final_state);
        let gs = GameState {
            hero_tier_a: trial.final_state.tavern_tier,
            hero_tier_b: base_state.tavern_tier,
            auras_a: trial.final_state.auras.clone(),
            auras_b: base_state.auras.clone(),
            hand_a: trial.final_state.hand.clone(),
            hand_b: base_state.hand.clone(),
        };
        let dist = simulate_batch(
            &gold_board,
            &base_board,
            &gs,
            seed ^ 0x4444 ^ (slot_idx as u64),
            48,
        );
        // Mirror winrate lift over 50% (`-0.5..=+0.5`): never saturates on high-stat builds!
        let mirror_wr_lift = (dist.a_win_rate + 0.5 * dist.draw_rate) - 0.5;
        let scarcity = PoolModel::golden_scarcity_factor(tmpl.tavern_tier);

        upgrades.push(GoldenUpgrade {
            slot_index: slot_idx,
            card_id: cid,
            name: tmpl.name.clone(),
            tavern_tier: tmpl.tavern_tier,
            base_pool_copies: base_copies_for_tier(tmpl.tavern_tier.clamp(1, 7)),
            raw_winrate_lift: mirror_wr_lift,
            scarcity_weighted_lift: mirror_wr_lift * scarcity,
        });
    }

    upgrades.sort_by(|a, b| {
        b.scarcity_weighted_lift
            .total_cmp(&a.scarcity_weighted_lift)
            .then_with(|| a.card_id.cmp(&b.card_id))
    });
    upgrades.truncate(cfg.max_golden);
    upgrades
}

/// Return passive/aura multipliers from `pool_model.multiplier_indices` whose engine hook directly
/// amplifies a mechanic already present on `board_key` (100% pure engine-hook reflection).
fn hook_matched_multipliers(board_key: &[CardId], pool_model: &PoolModel) -> Vec<CardId> {
    let mut has_dr = false;
    let mut has_eot = false;
    let mut has_bc = false;
    let mut has_spell = false;
    let mut has_choose = false;
    let mut has_gem = false;
    let mut has_combat = false;
    let mut has_tavern_cycle = false;

    for &cid in board_key {
        let h = cards::hooks(cid);
        if h.deathrattle.is_some()
            || h.excess_summon.is_some()
            || h.friendly_death.is_some()
            || h.friendly_summon.is_some()
            || h.flags.contains(CardFlags::AVENGE)
        {
            has_dr = true;
        }
        if h.end_of_turn.is_some() {
            has_eot = true;
        }
        if h.battlecry.is_some() || h.after_friendly_battlecry.is_some() {
            has_bc = true;
        }
        if h.spell_cast.is_some()
            || h.after_spell_cast.is_some()
            || h.after_targeted_spell.is_some()
            || h.combat_spell_cast.is_some()
        {
            has_spell = true;
        }
        if h.choose_one.is_some() || h.after_friendly_choose_one.is_some() {
            has_choose = true;
        }
        if h.blood_gems_played.is_some() {
            has_gem = true;
        }
        if pool_model.role(cid).is_some_and(|r| r.has_combat_scaler) {
            has_combat = true;
        }
        if pool_model.role(cid).is_some_and(|r| r.has_tavern_scaler) {
            has_tavern_cycle = true;
        }
    }

    let mut matched = Vec::new();
    for &idx in &pool_model.multiplier_indices {
        let tmpl = &pool_model.minions[idx];
        let cid = tmpl.card_id;
        let h = cards::hooks(cid);
        let unit = tmpl.instantiate();
        let mut ok = false;
        if let Some(pf) = h.passive {
            if has_dr && pf(&unit, Passive::ExtraDeathrattles) > 0 {
                ok = true;
            }
            if has_eot && pf(&unit, Passive::EndOfTurnTriggers) > 0 {
                ok = true;
            }
            // On open flex-slot boards (`len < 6`), Battlecry multipliers also act as general
            // Tavern economy amplifiers for non-Battlecry cycling comps.
            if (has_bc || (has_tavern_cycle && board_key.len() < 6))
                && pf(&unit, Passive::BattlecryTriggers) > 0
            {
                ok = true;
            }
            if has_spell
                && (pf(&unit, Passive::TargetedSpellCasts) > 0
                    || pf(&unit, Passive::BountyCasts) > 0)
            {
                ok = true;
            }
            if has_choose && pf(&unit, Passive::CombinesChooseOne) > 0 {
                ok = true;
            }
            if has_gem && pf(&unit, Passive::ExtraHandBloodGemCasts) > 0 {
                ok = true;
            }
        }
        if has_spell && h.spell_aura != (0, 0) {
            ok = true;
        }
        if has_combat
            && (h.post_combat_neighbor_mult.is_some() || h.post_combat_board_mult.is_some())
        {
            ok = true;
        }
        if (has_dr || has_combat)
            && (h.after_friendly_rally.is_some() || h.start_of_combat_action.is_some())
        {
            ok = true;
        }
        if ok && !matched.contains(&cid) {
            matched.push(cid);
        }
    }
    // Cross-tribe `BoardOther` Activates (e.g. `Efficient Engineer`, `Temple Keeper`) act as
    // universal trigger/keyword amplifiers for EoT, Battlecry, and Combat boards.
    if has_eot || has_bc || has_combat {
        for &idx in &pool_model.core_candidate_indices {
            let tmpl = &pool_model.minions[idx];
            let h = &tmpl.hooks;
            if h.activate.is_some()
                && h.activate_target == cards::ActivateTargetKind::BoardOther
                && !matched.contains(&tmpl.card_id)
            {
                matched.push(tmpl.card_id);
            }
        }
    }
    // On mid/late-sized boards (`len >= 4`) when Timewarp or Tier 7 is active, also include
    // Timewarped / Tier 7 Start-of-Combat force multipliers (`Timewarped Immortal`,
    // `Timewarped Bubblebot`, `Timewarped Chameleon`, `Sandy`, `Stitched Salvager`, etc.) so
    // Stage 1 and Stage 1C polish directly test them on every high-stat scaling board.
    if board_key.len() >= 4 && (pool_model.include_timewarp || pool_model.include_tier7) {
        for &idx in &pool_model.core_candidate_indices {
            let tmpl = &pool_model.minions[idx];
            let is_tw_or_t7 = pool_model.is_timewarp[idx] || tmpl.tavern_tier >= 7;
            if !is_tw_or_t7 {
                continue;
            }
            let h = &tmpl.hooks;
            if (h.start_of_combat.is_some() || h.start_of_combat_action.is_some())
                && !matched.contains(&tmpl.card_id)
            {
                matched.push(tmpl.card_id);
            }
        }
    }
    // Hand-resident cards (`combat_copies_from_hand`, `after_friendly_play_in_hand`, e.g.
    // `Flighty Scout`, `Bream Counter`) directly pair with EoT hand buffers (`Futurefin`) and
    // Start-of-Combat hand readers (`Choral Mrrrglr`, `Timewarped Mrrrglr`, `Timewarped Bassgill`).
    let has_soc_or_dr = board_key.iter().any(|&cid| {
        let h = cards::hooks(cid);
        h.start_of_combat.is_some()
            || h.start_of_combat_action.is_some()
            || h.deathrattle.is_some()
    });
    if has_eot || has_soc_or_dr {
        for &idx in &pool_model.core_candidate_indices {
            let cid = pool_model.minions[idx].card_id;
            if is_hand_resident_card(cid) && !matched.contains(&cid) {
                matched.push(cid);
            }
        }
    }
    matched
}

/// Propose the highest-value next cards to expand `board_key` using hook-matched multipliers,
/// the Stage 0 pure-synergy graph, and structural doubling of existing engine pieces.
fn propose_next_cards(
    board_key: &[CardId],
    synergy_adj: &HashMap<CardId, Vec<(CardId, f64)>>,
    global_additions: &[CardId],
    pool_model: &PoolModel,
    limit: usize,
) -> Vec<CardId> {
    // 1. Hook-matched passive/aura multipliers (e.g. Deathrattle -> ExtraDeathrattles,
    //    EndOfTurn -> EndOfTurnTriggers, Battlecry -> BattlecryTriggers).
    let mult_cands: Vec<CardId> = hook_matched_multipliers(board_key, pool_model)
        .into_iter()
        .filter(|&cid| can_add_copy(board_key, cid, pool_model))
        .collect();

    // 2. Collect non-maxed cards already on the board (pure structural doubling move: discovers
    //    `2x A + 2x B + 2x C` engines even when `(A, A)` has zero solo synergy at Stage 0).
    let mut dup_cands: Vec<CardId> = Vec::new();
    let mut seen_dup: HashSet<CardId> = HashSet::new();
    for &cid in board_key {
        if seen_dup.insert(cid) && can_add_copy(board_key, cid, pool_model) {
            dup_cands.push(cid);
        }
    }

    // 3. Collect same-tribe hooked peers + neutral non-HandCard `Activate` utilities so 3-4 piece
    //    cliffs whose pairwise Stage 0 synergy was zero (e.g. a keyword giver + Battlecry scaler)
    //    are still deterministically explored during Stage 1 expansion.
    let mut dom_tribe = Tribe::None;
    let mut dom_cnt = 0usize;
    for &cid in board_key {
        let Some(t) = pool_model.template(cid).map(|m| m.tribe) else {
            continue;
        };
        if t == Tribe::None || t == Tribe::All {
            continue;
        }
        let c = board_key
            .iter()
            .filter(|&&other| {
                pool_model
                    .template(other)
                    .is_some_and(|m| m.tribe != Tribe::All && m.tribe.matches(t))
            })
            .count();
        if c > dom_cnt || (c == dom_cnt && dom_tribe == Tribe::None) {
            dom_cnt = c;
            dom_tribe = t;
        }
    }
    let mut peer_cands: Vec<CardId> = Vec::new();
    for &idx in &pool_model.core_candidate_indices {
        let tmpl = &pool_model.minions[idx];
        let h = &tmpl.hooks;
        let is_same_tribe_hooked = dom_tribe != Tribe::None
            && tmpl.tribe != Tribe::All
            && tmpl.tribe.matches(dom_tribe)
            && tmpl.tavern_tier >= 4
            && (h.end_of_turn.is_some()
                || h.battlecry.is_some()
                || h.activate.is_some()
                || pool_model.roles[idx].has_tavern_scaler
                || pool_model.roles[idx].has_combat_scaler);
        let is_board_activate = h.activate.is_some()
            && (h.activate_target == cards::ActivateTargetKind::BoardOther
                || (tmpl.tribe == Tribe::None
                    && h.activate_target != cards::ActivateTargetKind::HandCard));
        if (is_same_tribe_hooked || is_board_activate)
            && can_add_copy(board_key, tmpl.card_id, pool_model)
        {
            peer_cands.push(tmpl.card_id);
        }
    }
    if !peer_cands.is_empty() {
        let rot = (hash_board_key(board_key) as usize) % peer_cands.len();
        peer_cands.rotate_left(rot);
    }

    // 4. Score new additions strictly by cumulative pure pairwise synergy with current board units,
    //    with global multipliers / top singletons as fallback.
    let mut scores: HashMap<CardId, f64> = HashMap::new();
    for &cid in board_key {
        if let Some(adj) = synergy_adj.get(&cid) {
            for &(nb, w) in adj {
                *scores.entry(nb).or_insert(0.0) += w.max(0.0);
            }
        }
    }
    for &g in global_additions {
        scores.entry(g).or_insert(0.5);
    }

    let mut ranked: Vec<(CardId, f64)> = scores.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    // 5. Interleave hook-matched multipliers, top pure-synergy partners, board-piece doublings,
    //    and same-tribe/neutral utility peers so round-robin expansion deterministically discovers
    //    3-4 piece synergy cliffs and doubled engine cores (`2x A + 2x B + 2x C`).
    let mut out: Vec<CardId> = Vec::with_capacity(limit);
    let mut added: HashSet<CardId> = HashSet::new();
    for cid in mult_cands.iter().copied().take(5) {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    let syn_first = (limit / 3).max(4);
    for &(cid, _) in ranked.iter().take(syn_first) {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    for cid in dup_cands.iter().copied().take(3) {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    for cid in peer_cands.iter().copied().take(3) {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    for cid in dup_cands {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    for cid in mult_cands {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    for (cid, _) in ranked {
        if out.len() >= limit {
            break;
        }
        if added.insert(cid) {
            out.push(cid);
        }
    }
    out
}

/// Check copy limits when adding `cid` to a non-golden core board (max 2 copies of a minion;
/// max 1 copy of a non-stacking multiplier like `Brann` or `Drakkari`).
fn can_add_copy(board_key: &[CardId], cid: CardId, pool_model: &PoolModel) -> bool {
    let existing = board_key.iter().filter(|&&c| c == cid).count();
    // Cap total hand-resident core cards (`Flighty Scout`, `Bream Counter`) at 2 per warband so
    // search never builds an empty-board hand-only deck.
    if is_hand_resident_card(cid) {
        let hand_res = board_key
            .iter()
            .filter(|&&c| is_hand_resident_card(c))
            .count();
        if hand_res >= 2 {
            return false;
        }
    }
    // Enforce realistic Timewarp rules: at most 1 copy per distinct Timewarped minion, and total
    // Minor/Major Chronum within the 2 Minor + 2 Major budget (or 3 Major if <= 1 Minor spent).
    if let Some(&(is_major, cost)) = pool_model.timewarp_info.get(&cid) {
        if existing >= 1 {
            return false;
        }
        let mut minor_cost = 0u32;
        let mut major_cost = 0u32;
        for &c in board_key {
            if let Some(&(m, cc)) = pool_model.timewarp_info.get(&c) {
                if m {
                    major_cost = major_cost.saturating_add(cc);
                } else {
                    minor_cost = minor_cost.saturating_add(cc);
                }
            }
        }
        if is_major {
            major_cost = major_cost.saturating_add(cost);
        } else {
            minor_cost = minor_cost.saturating_add(cost);
        }
        return minor_cost <= 2 && (major_cost <= 2 || (major_cost <= 3 && minor_cost <= 1));
    }
    if existing == 0 {
        return true;
    }
    if existing >= 2 {
        return false;
    }
    let Some(role) = pool_model.role(cid) else {
        return false;
    };
    !role.is_non_stacking_multiplier
}

/// Pure per-card Stage 0 beam selector (zero hook inspection):
/// Guarantees EVERY card in `core_indices` enters Stage 1 with its top `k` empirically strongest
/// pure-synergy Stage 0 pairs (never hijacked by unrelated high-solo bullies), plus the highest
/// pure-synergy pairs globally so multi-partner hub cards can seed multiple distinct archetypes.
fn select_stage0_beam(
    candidates: Vec<(ScoredBoard, f64)>,
    core_indices: &[usize],
    width: usize,
    pool_model: &PoolModel,
) -> Vec<ScoredBoard> {
    let pairs_per_card = if width >= 120 {
        3usize
    } else if width >= 60 {
        2usize
    } else {
        1usize
    };

    // Rank all candidate pairs by pure superadditive synergy descending (breaking ties by combined
    // score, then deterministically by key).
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| {
        let (ca, sa) = &candidates[a];
        let (cb, sb) = &candidates[b];
        sb.total_cmp(sa)
            .then_with(|| cb.score.total_cmp(&ca.score))
            .then_with(|| ca.key.cmp(&cb.key))
    });

    // Pass 1: give EVERY card in `core_indices` its top `pairs_per_card` pure-synergy pairs.
    let mut per_card_count: HashMap<CardId, usize> = HashMap::with_capacity(core_indices.len());
    let mut chosen_set: HashSet<usize> = HashSet::with_capacity(core_indices.len() * pairs_per_card);
    let mut seeded: Vec<ScoredBoard> =
        Vec::with_capacity(width.max(core_indices.len() * pairs_per_card));

    for &idx in &order {
        let (cand, _) = &candidates[idx];
        let needs_card = cand
            .key
            .iter()
            .any(|cid| per_card_count.get(cid).copied().unwrap_or(0) < pairs_per_card);
        if needs_card && chosen_set.insert(idx) {
            seeded.push(cand.clone());
            let mut seen_in_key: HashSet<CardId> = HashSet::with_capacity(2);
            for &cid in &cand.key {
                if seen_in_key.insert(cid) {
                    *per_card_count.entry(cid).or_insert(0) += 1;
                }
            }
        }
    }

    // Pass 2: add the top `width / 2` highest pure-synergy pairs globally (strictly positive
    // superadditive synergy) so high-branching hub cards aren't capped at `pairs_per_card`.
    let extra_syn_quota = if width >= 60 { width / 2 } else { 0 };
    let mut added_syn = 0usize;
    for &idx in &order {
        if added_syn >= extra_syn_quota {
            break;
        }
        let (cand, pure_syn) = &candidates[idx];
        if *pure_syn <= 0.0 {
            break;
        }
        if chosen_set.insert(idx) {
            seeded.push(cand.clone());
            added_syn += 1;
        }
    }

    if seeded.len() < width {
        let remaining = width - seeded.len();
        let rest_pool: Vec<ScoredBoard> = candidates
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !chosen_set.contains(i))
            .map(|(_, (c, _))| c)
            .collect();
        let mut rest = select_diverse_beam(rest_pool, remaining, 0.67, pool_model);
        seeded.append(&mut rest);
    }

    seeded.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    seeded
}

/// Strictly monotonic Quality-Diversity archive indexed by `(primary_tribe, archetype)`.
/// Each cell keeps up to `per_cell` Jaccard-distinct boards so discovering stronger builds in one
/// tribe/archetype can NEVER evict another niche's champion.
struct MapElitesArchive {
    cells: BTreeMap<(String, u8), Vec<ScoredBoard>>,
    per_cell: usize,
}

impl MapElitesArchive {
    fn new(per_cell: usize) -> Self {
        Self {
            cells: BTreeMap::new(),
            per_cell: per_cell.max(1),
        }
    }

    fn insert_all(&mut self, boards: &[ScoredBoard]) {
        for sb in boards {
            let cell_key = (sb.primary_tribe.clone(), sb.archetype as u8);
            let cell = self.cells.entry(cell_key).or_default();
            if let Some(existing) = cell.iter_mut().find(|x| x.key == sb.key) {
                if sb.score > existing.score {
                    *existing = sb.clone();
                }
            } else {
                cell.push(sb.clone());
            }
            cell.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
            if cell.len() > self.per_cell {
                let mut kept: Vec<ScoredBoard> = Vec::with_capacity(self.per_cell);
                for cand in cell.iter() {
                    if kept.len() >= self.per_cell {
                        break;
                    }
                    if kept
                        .iter()
                        .all(|prev| multiset_jaccard(&cand.key, &prev.key) <= 0.65)
                    {
                        kept.push(cand.clone());
                    }
                }
                if kept.len() < self.per_cell {
                    for cand in cell.iter() {
                        if kept.len() >= self.per_cell {
                            break;
                        }
                        if !kept.iter().any(|prev| prev.key == cand.key) {
                            kept.push(cand.clone());
                        }
                    }
                }
                *cell = kept;
            }
        }
    }

    /// Return the #1 champion from every populated `(primary_tribe, archetype)` cell.
    fn champions(&self) -> Vec<ScoredBoard> {
        let mut out: Vec<ScoredBoard> = self
            .cells
            .values()
            .filter_map(|v| v.first().cloned())
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
        out
    }

    /// Return all archived elites across all cells.
    fn all_elites(&self) -> Vec<ScoredBoard> {
        let mut out: Vec<ScoredBoard> = self
            .cells
            .values()
            .flat_map(|v| v.iter().cloned())
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
        out
    }
}

/// Evaluate a batch of `BoardKey`s using `eval_cache` to skip already-evaluated `(key, turns)`
/// pairs, preserving exact input order and deterministic RNG seeding.
fn eval_board_batch_cached(
    keys: &[BoardKey],
    turns: u32,
    battles: u32,
    pool_model: &PoolModel,
    cfg: &FinderConfig,
    threads: usize,
    salt: u64,
    eval_cache: &mut HashMap<(BoardKey, u32), ScoredBoard>,
) -> (Vec<ScoredBoard>, usize) {
    let mut missing: Vec<BoardKey> = Vec::new();
    let mut missing_seen: HashSet<BoardKey> = HashSet::new();
    for k in keys {
        if !eval_cache.contains_key(&(k.clone(), turns)) && missing_seen.insert(k.clone()) {
            missing.push(k.clone());
        }
    }
    let new_evals = missing.len();
    if !missing.is_empty() {
        let freshly = eval_board_batch(&missing, turns, battles, pool_model, cfg, threads, salt);
        for sb in freshly {
            eval_cache.insert((sb.key.clone(), turns), sb);
        }
    }
    let out: Vec<ScoredBoard> = keys
        .iter()
        .map(|k| eval_cache[&(k.clone(), turns)].clone())
        .collect();
    (out, new_evals)
}

/// Stage 1B: Pure black-box Quality-Diversity evolutionary search over full 6- and 7-unit boards.
/// Uses 1-card mutations, 2-card simultaneous mutations, 2-board crossovers, and size 6<->7 toggles
/// to jump directly across 3-4 piece synergy cliffs that look weak at board sizes 2-4.
#[allow(clippy::too_many_arguments)]
fn run_evolutionary_search(
    beam_seeds: &[ScoredBoard],
    core_indices: &[usize],
    synergy_adj: &HashMap<CardId, Vec<(CardId, f64)>>,
    pool_model: &PoolModel,
    cfg: &FinderConfig,
    threads: usize,
    restart_idx: usize,
    gens: usize,
    eval_cache: &mut HashMap<(BoardKey, u32), ScoredBoard>,
) -> (Vec<ScoredBoard>, usize) {
    let all_cids: Vec<CardId> = core_indices
        .iter()
        .map(|&i| pool_model.minions[i].card_id)
        .collect();
    if all_cids.len() < 4 {
        return (Vec::new(), 0);
    }

    let restart_salt = (restart_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut rng = Rng::new(cfg.seed ^ 0xE701_5EA6_1A55_0001 ^ restart_salt);
    let evo_turns = cfg.rollout_turns.clamp(4, 6);
    let evo_battles = 8u32;
    let archive_size = if cfg.beam_width >= 120 {
        160usize
    } else {
        80usize
    };
    let offspring_per_gen = if cfg.beam_width >= 120 {
        160usize
    } else {
        96usize
    };

    let mut seen: HashSet<BoardKey> = HashSet::new();
    let mut beam_island: Vec<ScoredBoard> = Vec::new();
    for sb in beam_seeds {
        if sb.key.len() >= 6 && seen.insert(sb.key.clone()) {
            beam_island.push(sb.clone());
        }
    }

    // Island B: fresh exploratory 6- and 7-unit seeds anchored on EVERY card in `all_cids`
    // (Tiers 1..=7), grown via the clean Stage 0 synergy graph + board-piece doubling + tribe
    // peers so novel 3-4 piece engines emerge directly at full board size.
    let mut fresh_keys: Vec<BoardKey> = Vec::new();
    for (seed_i, &anchor) in all_cids.iter().enumerate() {
        let mut key: BoardKey = Vec::with_capacity(7);
        key.push(anchor);
        if let Some(adj) = synergy_adj.get(&anchor).filter(|v| !v.is_empty()) {
            let partner = adj[rng.below(adj.len().min(3))].0;
            if can_add_copy(&key, partner, pool_model) {
                key.push(partner);
            }
        }
        // If the seed pair has a matching passive/aura multiplier (e.g. Deathrattle -> ExtraDeathrattles,
        // EoT -> EndOfTurnTriggers, Battlecry -> BattlecryTriggers), include one half the time.
        let mults = hook_matched_multipliers(&key, pool_model);
        if !mults.is_empty() && rng.below(2) == 0 {
            let m = mults[rng.below(mults.len())];
            if can_add_copy(&key, m, pool_model) {
                key.push(m);
            }
        }
        let anchor_tribe = pool_model
            .template(anchor)
            .map(|t| t.tribe)
            .unwrap_or(Tribe::None);
        let tribe_peers: Vec<CardId> = all_cids
            .iter()
            .copied()
            .filter(|&c| {
                pool_model
                    .template(c)
                    .is_some_and(|t| anchor_tribe != Tribe::None && t.tribe.matches(anchor_tribe))
            })
            .collect();

        let target_len = if seed_i % 5 == 0 { 6 } else { 7 };
        for _ in 0..28 {
            if key.len() >= target_len {
                break;
            }
            let r = rng.below(100);
            let pick = if r < 42 {
                let base = key[rng.below(key.len())];
                if let Some(adj) = synergy_adj.get(&base).filter(|v| !v.is_empty()) {
                    adj[rng.below(adj.len().min(8))].0
                } else {
                    all_cids[rng.below(all_cids.len())]
                }
            } else if r < 66 {
                // Structural doubling of an existing piece on the seed board.
                key[rng.below(key.len())]
            } else if r < 90 && !tribe_peers.is_empty() {
                tribe_peers[rng.below(tribe_peers.len())]
            } else {
                all_cids[rng.below(all_cids.len())]
            };
            if can_add_copy(&key, pick, pool_model) {
                key.push(pick);
            }
        }
        if key.len() >= 6 {
            key.sort_unstable();
            if seen.insert(key.clone()) {
                fresh_keys.push(key);
            }
        }
    }

    let mut total_evals = 0usize;
    let mut fresh_island: Vec<ScoredBoard> = if !fresh_keys.is_empty() {
        fresh_keys.sort();
        let (ev, new_n) = eval_board_batch_cached(
            &fresh_keys,
            evo_turns,
            evo_battles,
            pool_model,
            cfg,
            threads,
            0x0005_0000_0000_0000 ^ restart_salt,
            eval_cache,
        );
        total_evals += new_n;
        ev
    } else {
        Vec::new()
    };

    let island_size = (archive_size / 2).max(40);
    beam_island = select_diverse_beam(beam_island, island_size, 0.58, pool_model);
    fresh_island = select_diverse_beam(fresh_island, island_size, 0.58, pool_model);

    if !cfg.quiet {
        eprintln!(
            "[build_finder] Stage 1B (restart {}, 2-island evolution): {gens} gens x ~{offspring_per_gen} full-board offspring ({evo_turns} turns)...",
            restart_idx + 1,
        );
    }

    let half_offspring = offspring_per_gen / 2;
    for gen in 0..gens {
        let mut beam_off: Vec<BoardKey> = Vec::with_capacity(half_offspring);
        let mut fresh_off: Vec<BoardKey> = Vec::with_capacity(half_offspring);

        for (island, out_keys) in [(&beam_island, &mut beam_off), (&fresh_island, &mut fresh_off)] {
            if island.is_empty() {
                continue;
            }
            for _ in 0..(half_offspring * 3) {
                if out_keys.len() >= half_offspring {
                    break;
                }
                let p_a = &island[tournament_pick(island.len(), &mut rng)].key;
                let op = rng.below(100);
                let mut child = if op < 35 {
                    mutate_k_cards(p_a, 1, &all_cids, synergy_adj, pool_model, &mut rng)
                } else if op < 65 {
                    mutate_k_cards(p_a, 2, &all_cids, synergy_adj, pool_model, &mut rng)
                } else if op < 90 && island.len() >= 2 {
                    let p_b = &island[rng.below(island.len())].key;
                    crossover_boards(p_a, p_b, pool_model, &mut rng)
                } else {
                    toggle_board_size(p_a, &all_cids, synergy_adj, pool_model, &mut rng)
                };
                if child.len() >= 6 && child.len() <= 7 {
                    child.sort_unstable();
                    if seen.insert(child.clone()) {
                        out_keys.push(child);
                    }
                }
            }
        }

        let beam_cnt = beam_off.len();
        let mut combined_keys = beam_off;
        combined_keys.extend(fresh_off);
        if combined_keys.is_empty() {
            break;
        }
        let salt = 0x0006_0000_0000_0000u64 ^ ((gen as u64) << 32) ^ restart_salt;
        let (mut evaluated, new_n) = eval_board_batch_cached(
            &combined_keys,
            evo_turns,
            evo_battles,
            pool_model,
            cfg,
            threads,
            salt,
            eval_cache,
        );
        total_evals += new_n;
        let fresh_eval = evaluated.split_off(beam_cnt);
        beam_island.extend(evaluated);
        fresh_island.extend(fresh_eval);
        beam_island = select_diverse_beam(beam_island, island_size, 0.58, pool_model);
        fresh_island = select_diverse_beam(fresh_island, island_size, 0.58, pool_model);
    }

    // Merge both islands and re-score top elites at full `cfg.rollout_turns` so they compete on
    // the exact same 8-turn scale as Stage 1 depth 6-7 boards.
    let mut merged = beam_island;
    merged.extend(fresh_island);
    merged = select_diverse_beam(merged, archive_size, 0.58, pool_model);

    if evo_turns < cfg.rollout_turns && !merged.is_empty() {
        let top_keys: Vec<BoardKey> = merged.iter().take(80).map(|sb| sb.key.clone()).collect();
        let (rescored, new_n) = eval_board_batch_cached(
            &top_keys,
            cfg.rollout_turns,
            10,
            pool_model,
            cfg,
            threads,
            0x0007_0000_0000_0000 ^ restart_salt,
            eval_cache,
        );
        total_evals += new_n;
        return (rescored, total_evals);
    }

    (merged, total_evals)
}

/// Stage 1C: Deterministic coordinate-descent polish over the top diverse elites + every
/// MAP-Elites `(Tribe x Archetype)` niche champion.
/// Explores atomic group swaps (`k*X -> k*Y` across same-tribe peers, hook-matched multipliers,
/// pure-synergy partners, and existing board pieces) plus single-copy splits at full rollout depth,
/// jumping cleanly across multi-copy synergy cliffs with zero card-specific hardcoding.
#[allow(clippy::too_many_arguments)]
fn polish_elites_coordinate_descent(
    pool: &[ScoredBoard],
    niche_champions: &[ScoredBoard],
    core_indices: &[usize],
    synergy_adj: &HashMap<CardId, Vec<(CardId, f64)>>,
    pool_model: &PoolModel,
    cfg: &FinderConfig,
    threads: usize,
    eval_cache: &mut HashMap<(BoardKey, u32), ScoredBoard>,
) -> (Vec<ScoredBoard>, usize) {
    let frontier_cap = 48usize.min(cfg.top_k.max(12) + 28);
    let mut frontier = select_diverse_beam(pool.to_vec(), frontier_cap, 0.55, pool_model);
    let mut frontier_keys: HashSet<BoardKey> = frontier.iter().map(|sb| sb.key.clone()).collect();
    // Guarantee every MAP-Elites `(Tribe x Archetype)` champion gets polished (up to +24 extra).
    let max_frontier = frontier_cap + if cfg.beam_width >= 120 { 24 } else { 8 };
    for champ in niche_champions {
        if frontier.len() >= max_frontier {
            break;
        }
        if frontier_keys.insert(champ.key.clone()) {
            frontier.push(champ.clone());
        }
    }
    if frontier.is_empty() {
        return (Vec::new(), 0);
    }

    // Group core candidates by tribe once (including `Tribe::None` neutrals) for deterministic lookup.
    let mut by_tribe: HashMap<Tribe, Vec<CardId>> = HashMap::new();
    for &idx in core_indices {
        let tmpl = &pool_model.minions[idx];
        by_tribe.entry(tmpl.tribe).or_default().push(tmpl.card_id);
    }
    for v in by_tribe.values_mut() {
        v.sort_unstable();
        v.dedup();
    }

    let mut seen: HashSet<BoardKey> = frontier.iter().map(|sb| sb.key.clone()).collect();
    let mut active: Vec<bool> = vec![true; frontier.len()];
    let mut all_discovered: Vec<ScoredBoard> = Vec::new();
    let mut total_evals = 0usize;
    let max_passes = cfg.evo_generations.min(3);

    if !cfg.quiet {
        eprintln!(
            "[build_finder] Stage 1C (coordinate-descent polish): up to {max_passes} passes on {} diverse elites ({} turns)...",
            frontier.len(),
            cfg.rollout_turns
        );
    }

    for pass in 0..max_passes {
        let mut proposals: Vec<(usize, BoardKey)> = Vec::new();
        let mut pass_seen: HashSet<BoardKey> = HashSet::new();

        for (e_idx, elite) in frontier.iter().enumerate() {
            if !active[e_idx] {
                continue;
            }
            let mut uniq_x: Vec<CardId> = elite.key.clone();
            uniq_x.sort_unstable();
            uniq_x.dedup();

            for x in uniq_x {
                let count_x = elite.key.iter().filter(|&&c| c == x).count();
                let base_no_x: Vec<CardId> =
                    elite.key.iter().copied().filter(|&c| c != x).collect();
                let x_tribe = pool_model
                    .template(x)
                    .map(|t| t.tribe)
                    .unwrap_or(Tribe::None);

                // 1. Atomic group swap replacements (`count_x * X -> count_x * Y`).
                let mut group_repls: Vec<CardId> = Vec::new();
                if let Some(peers) = by_tribe.get(&x_tribe) {
                    group_repls.extend_from_slice(peers);
                }
                if x_tribe != Tribe::None {
                    if let Some(alls) = by_tribe.get(&Tribe::All) {
                        group_repls.extend_from_slice(alls);
                    }
                }
                if count_x == 1 {
                    if let Some(neutrals) = by_tribe.get(&Tribe::None) {
                        group_repls.extend_from_slice(neutrals);
                    }
                }
                let mults = hook_matched_multipliers(&base_no_x, pool_model);
                group_repls.extend_from_slice(&mults);
                for &b_cid in &base_no_x {
                    group_repls.push(b_cid);
                    if let Some(adj) = synergy_adj.get(&b_cid) {
                        for &(nb, _) in adj.iter().take(4) {
                            group_repls.push(nb);
                        }
                    }
                }
                group_repls.sort_unstable();
                group_repls.dedup();

                for y in group_repls {
                    if y == x {
                        continue;
                    }
                    let mut cand = base_no_x.clone();
                    let mut ok = true;
                    for _ in 0..count_x {
                        if can_add_copy(&cand, y, pool_model) {
                            cand.push(y);
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if ok && cand.len() == elite.key.len() {
                        cand.sort_unstable();
                        if !seen.contains(&cand) && pass_seen.insert(cand.clone()) {
                            proposals.push((e_idx, cand));
                        }
                    }
                }

                // 2. Single-copy split (`2*X -> 1*X + 1*Y`) for multipliers, board doubles & top
                //    synergy partners so redundant pairs can open a slot for an engine multiplier.
                if count_x >= 2 {
                    let mut base_minus_one = elite.key.clone();
                    if let Some(pos) = base_minus_one.iter().position(|&c| c == x) {
                        base_minus_one.remove(pos);
                    }
                    let mut split_repls: Vec<CardId> = mults;
                    for &b_cid in &base_no_x {
                        split_repls.push(b_cid);
                        if let Some(adj) = synergy_adj.get(&b_cid) {
                            for &(nb, _) in adj.iter().take(3) {
                                split_repls.push(nb);
                            }
                        }
                    }
                    split_repls.sort_unstable();
                    split_repls.dedup();

                    for y in split_repls {
                        if y == x || !can_add_copy(&base_minus_one, y, pool_model) {
                            continue;
                        }
                        let mut cand = base_minus_one.clone();
                        cand.push(y);
                        cand.sort_unstable();
                        if !seen.contains(&cand) && pass_seen.insert(cand.clone()) {
                            proposals.push((e_idx, cand));
                        }
                    }
                }
            }
        }

        if proposals.is_empty() {
            break;
        }
        proposals.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let batch_keys: Vec<BoardKey> = proposals.iter().map(|(_, k)| k.clone()).collect();
        for k in &batch_keys {
            seen.insert(k.clone());
        }
        let salt = 0x0008_0000_0000_0000u64 ^ ((pass as u64) << 32);
        let (evaluated, new_n) = eval_board_batch_cached(
            &batch_keys,
            cfg.rollout_turns,
            8,
            pool_model,
            cfg,
            threads,
            salt,
            eval_cache,
        );
        total_evals += new_n;

        let mut next_active = vec![false; frontier.len()];
        let mut any_improved = false;
        for ((e_idx, _), sb) in proposals.into_iter().zip(evaluated) {
            if sb.score > frontier[e_idx].score + 1e-6 {
                frontier[e_idx] = sb.clone();
                next_active[e_idx] = true;
                any_improved = true;
            }
            all_discovered.push(sb);
        }
        active = next_active;
        if !any_improved {
            break;
        }
    }

    // Cross-tribe exhaustive sweep on top diverse elites: tries EVERY minion in `core_indices`
    // (zero tribe or hook filter) as replacement for each slot, catching cross-tribe trigger
    // amplifiers (e.g. Rally/Start-of-Combat/EoT cross-tribe enablers) that same-tribe polish
    // cannot see.
    let cross_cap = if cfg.beam_width >= 120 {
        10usize
    } else {
        6usize
    };
    let cross_frontier = select_diverse_beam(frontier.clone(), cross_cap, 0.55, pool_model);
    let all_core_cids: Vec<CardId> = {
        let mut v: Vec<CardId> = core_indices
            .iter()
            .map(|&i| pool_model.minions[i].card_id)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let mut cross_props: Vec<(usize, BoardKey)> = Vec::new();
    let mut cross_pass_seen: HashSet<BoardKey> = HashSet::new();
    for (c_idx, elite) in cross_frontier.iter().enumerate() {
        let mut uniq_x: Vec<CardId> = elite.key.clone();
        uniq_x.sort_unstable();
        uniq_x.dedup();
        for x in uniq_x {
            let count_x = elite.key.iter().filter(|&&c| c == x).count();
            let base_no_x: Vec<CardId> =
                elite.key.iter().copied().filter(|&c| c != x).collect();
            let mut base_minus_one = elite.key.clone();
            if let Some(pos) = base_minus_one.iter().position(|&c| c == x) {
                base_minus_one.remove(pos);
            }
            for &y in &all_core_cids {
                if y == x {
                    continue;
                }
                // Single-slot replacement (`1*X -> 1*Y`, handles both singletons and splitting pairs).
                if can_add_copy(&base_minus_one, y, pool_model) {
                    let mut cand = base_minus_one.clone();
                    cand.push(y);
                    cand.sort_unstable();
                    if !seen.contains(&cand) && cross_pass_seen.insert(cand.clone()) {
                        cross_props.push((c_idx, cand));
                    }
                }
                // Atomic pair replacement (`2*X -> 2*Y`) when replacing a doubled card.
                if count_x >= 2 {
                    let mut cand = base_no_x.clone();
                    let mut ok = true;
                    for _ in 0..count_x {
                        if can_add_copy(&cand, y, pool_model) {
                            cand.push(y);
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if ok && cand.len() == elite.key.len() {
                        cand.sort_unstable();
                        if !seen.contains(&cand) && cross_pass_seen.insert(cand.clone()) {
                            cross_props.push((c_idx, cand));
                        }
                    }
                }
            }
        }
    }

    if !cross_props.is_empty() {
        cross_props.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let cross_keys: Vec<BoardKey> = cross_props.iter().map(|(_, k)| k.clone()).collect();
        for k in &cross_keys {
            seen.insert(k.clone());
        }
        let cross_turns = cfg.rollout_turns.min(6);
        if !cfg.quiet {
            eprintln!(
                "[build_finder] Stage 1C (cross-tribe sweep): evaluating {} exhaustive swaps on {} elites ({cross_turns} turns)...",
                cross_keys.len(),
                cross_frontier.len()
            );
        }
        let (cross_eval, new_n) = eval_board_batch_cached(
            &cross_keys,
            cross_turns,
            6,
            pool_model,
            cfg,
            threads,
            0x0009_0000_0000_0000,
            eval_cache,
        );
        total_evals += new_n;

        // Keep the top 6 cross-tribe candidates per elite and re-score them at full `rollout_turns`.
        let mut by_elite: Vec<Vec<ScoredBoard>> = vec![Vec::new(); cross_frontier.len()];
        for ((c_idx, _), sb) in cross_props.into_iter().zip(cross_eval) {
            by_elite[c_idx].push(sb);
        }
        let mut promote_keys: Vec<BoardKey> = Vec::new();
        for group in &mut by_elite {
            group.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
            for sb in group.iter().take(6) {
                promote_keys.push(sb.key.clone());
            }
        }
        promote_keys.sort();
        promote_keys.dedup();
        if !promote_keys.is_empty() {
            let (promoted, new_n) = eval_board_batch_cached(
                &promote_keys,
                cfg.rollout_turns,
                8,
                pool_model,
                cfg,
                threads,
                0x000A_0000_0000_0000,
                eval_cache,
            );
            total_evals += new_n;
            // One follow-up structural pass (doubling newly discovered cross-tribe pieces or
            // swapping another slot to a multiplier/board double) on the top 6 promoted boards.
            let mut top_promoted = promoted.clone();
            top_promoted.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
            let mut followup_keys: Vec<BoardKey> = Vec::new();
            let mut follow_seen: HashSet<BoardKey> = HashSet::new();
            for sb in top_promoted.iter().take(8) {
                let mut uniq_x: Vec<CardId> = sb.key.clone();
                uniq_x.sort_unstable();
                uniq_x.dedup();
                for &x in &uniq_x {
                    let mut base_minus_one = sb.key.clone();
                    if let Some(pos) = base_minus_one.iter().position(|&c| c == x) {
                        base_minus_one.remove(pos);
                    }
                    let mut repls = hook_matched_multipliers(&base_minus_one, pool_model);
                    repls.extend_from_slice(&uniq_x);
                    repls.sort_unstable();
                    repls.dedup();
                    for y in repls {
                        if y == x || !can_add_copy(&base_minus_one, y, pool_model) {
                            continue;
                        }
                        let mut cand = base_minus_one.clone();
                        cand.push(y);
                        cand.sort_unstable();
                        if !seen.contains(&cand) && follow_seen.insert(cand.clone()) {
                            followup_keys.push(cand);
                        }
                    }
                }
            }
            all_discovered.extend(promoted);
            if !followup_keys.is_empty() {
                followup_keys.sort();
                let (follow_eval, new_n) = eval_board_batch_cached(
                    &followup_keys,
                    cfg.rollout_turns,
                    8,
                    pool_model,
                    cfg,
                    threads,
                    0x000B_0000_0000_0000,
                    eval_cache,
                );
                total_evals += new_n;
                all_discovered.extend(follow_eval);
            }
        }
    }

    // Keep polished frontier + top alternate neighbors discovered during coordinate descent.
    all_discovered.extend(frontier);
    let kept = select_diverse_beam(all_discovered, 64, 0.58, pool_model);
    (kept, total_evals)
}

fn eval_board_batch(
    keys: &[BoardKey],
    turns: u32,
    battles: u32,
    pool_model: &PoolModel,
    cfg: &FinderConfig,
    threads: usize,
    salt: u64,
) -> Vec<ScoredBoard> {
    parallel_map(keys, threads, |_, key| {
        let spec: Vec<(CardId, bool)> = key.iter().map(|&c| (c, cfg.golden_core)).collect();
        let units = instantiate_core(&spec, pool_model);
        let seed = cfg.seed ^ salt ^ hash_board_key(key);
        let res = simulate_growth_turns(
            &units,
            pool_model,
            cfg.deity,
            turns,
            cfg.max_apm_actions,
            ProbeMode::Fast,
            battles,
            seed,
        );
        let primary_tribe = pool_model.primary_tribe_name(&res.final_state.board);
        let archetype = infer_archetype(&res);
        ScoredBoard {
            key: key.clone(),
            score: res.gauntlet_score,
            primary_tribe,
            archetype,
        }
    })
}

fn tournament_pick(len: usize, rng: &mut Rng) -> usize {
    if len <= 1 {
        return 0;
    }
    let a = rng.below(len);
    let b = rng.below(len);
    a.min(b) // Archive is sorted descending by score, so smaller index = higher fitness.
}

fn mutate_k_cards(
    parent: &[CardId],
    k: usize,
    all_cids: &[CardId],
    synergy_adj: &HashMap<CardId, Vec<(CardId, f64)>>,
    pool_model: &PoolModel,
    rng: &mut Rng,
) -> BoardKey {
    let mut child = parent.to_vec();
    let target_len = child.len();
    let drops = k.min(child.len());
    for _ in 0..drops {
        let idx = rng.below(child.len());
        child.remove(idx);
    }

    // For 2-card mutation, optionally add a correlated pair (e.g. a card + its neighbor or 2 copies).
    let correlated_pair = k == 2 && rng.below(100) < 55;
    let mut first_added: Option<CardId> = None;

    for _ in 0..20 {
        if child.len() >= target_len {
            break;
        }
        let pick = if correlated_pair {
            if let Some(prev) = first_added {
                if rng.below(100) < 35 && can_add_copy(&child, prev, pool_model) {
                    prev
                } else if let Some(adj) = synergy_adj.get(&prev).filter(|v| !v.is_empty()) {
                    adj[rng.below(adj.len().min(12))].0
                } else {
                    all_cids[rng.below(all_cids.len())]
                }
            } else {
                let c = all_cids[rng.below(all_cids.len())];
                first_added = Some(c);
                c
            }
        } else if !child.is_empty() {
            let r = rng.below(100);
            if r < 30 {
                let anchor = child[rng.below(child.len())];
                if let Some(adj) = synergy_adj.get(&anchor).filter(|v| !v.is_empty()) {
                    adj[rng.below(adj.len().min(12))].0
                } else {
                    all_cids[rng.below(all_cids.len())]
                }
            } else if r < 42 {
                // Hook-matched passive/aura multiplier for mechanics already on the board.
                let mults = hook_matched_multipliers(&child, pool_model);
                if !mults.is_empty() {
                    mults[rng.below(mults.len())]
                } else {
                    all_cids[rng.below(all_cids.len())]
                }
            } else if r < 66 {
                // Structural doubling: reinforce an existing engine piece already on the board.
                child[rng.below(child.len())]
            } else if r < 84 {
                // Same-tribe peer of an existing unit on the board.
                let anchor = child[rng.below(child.len())];
                let anchor_tribe = pool_model
                    .template(anchor)
                    .map(|t| t.tribe)
                    .unwrap_or(Tribe::None);
                let mut picked = None;
                if anchor_tribe != Tribe::None {
                    for _ in 0..8 {
                        let cand = all_cids[rng.below(all_cids.len())];
                        if pool_model
                            .template(cand)
                            .is_some_and(|t| t.tribe.matches(anchor_tribe))
                        {
                            picked = Some(cand);
                            break;
                        }
                    }
                }
                picked.unwrap_or_else(|| all_cids[rng.below(all_cids.len())])
            } else {
                all_cids[rng.below(all_cids.len())]
            }
        } else {
            all_cids[rng.below(all_cids.len())]
        };

        if can_add_copy(&child, pick, pool_model) {
            child.push(pick);
        }
    }
    child
}

fn crossover_boards(
    parent_a: &[CardId],
    parent_b: &[CardId],
    pool_model: &PoolModel,
    rng: &mut Rng,
) -> BoardKey {
    let target_len = if rng.below(2) == 0 {
        parent_a.len()
    } else {
        parent_b.len()
    };
    let split_a = 2 + rng.below(target_len.saturating_sub(3).max(1));
    let mut child: BoardKey = Vec::with_capacity(target_len);

    // Sample `split_a` units from parent A, then fill from parent B.
    let mut pool_a = parent_a.to_vec();
    for _ in 0..split_a {
        if pool_a.is_empty() || child.len() >= target_len {
            break;
        }
        let i = rng.below(pool_a.len());
        let c = pool_a.remove(i);
        if can_add_copy(&child, c, pool_model) {
            child.push(c);
        }
    }
    let mut pool_b = parent_b.to_vec();
    while !pool_b.is_empty() && child.len() < target_len {
        let i = rng.below(pool_b.len());
        let c = pool_b.remove(i);
        if can_add_copy(&child, c, pool_model) {
            child.push(c);
        }
    }
    // Top up from remaining pool_a if duplicates clipped.
    while !pool_a.is_empty() && child.len() < target_len {
        let i = rng.below(pool_a.len());
        let c = pool_a.remove(i);
        if can_add_copy(&child, c, pool_model) {
            child.push(c);
        }
    }
    child
}

fn toggle_board_size(
    parent: &[CardId],
    all_cids: &[CardId],
    synergy_adj: &HashMap<CardId, Vec<(CardId, f64)>>,
    pool_model: &PoolModel,
    rng: &mut Rng,
) -> BoardKey {
    let mut child = parent.to_vec();
    if child.len() >= 7 {
        let i = rng.below(child.len());
        child.remove(i);
    } else {
        for _ in 0..12 {
            let pick = if rng.below(2) == 0 && !child.is_empty() {
                let anchor = child[rng.below(child.len())];
                if let Some(adj) = synergy_adj.get(&anchor).filter(|v| !v.is_empty()) {
                    adj[rng.below(adj.len().min(12))].0
                } else {
                    all_cids[rng.below(all_cids.len())]
                }
            } else {
                all_cids[rng.below(all_cids.len())]
            };
            if can_add_copy(&child, pick, pool_model) {
                child.push(pick);
                break;
            }
        }
    }
    child
}

/// Select up to `width` diverse boards with Jaccard niching, per-archetype quotas, per-tribe caps,
/// and a per-card frequency cap so no single dominant 2-card core crowds out distinct engines.
fn select_diverse_beam(
    mut candidates: Vec<ScoredBoard>,
    width: usize,
    max_jaccard: f64,
    _pool_model: &PoolModel,
) -> Vec<ScoredBoard> {
    if candidates.len() <= width {
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
        return candidates;
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));

    let per_tribe_cap = (width / 3).max(6);
    let per_card_cap = (width / 4).max(6);
    let archetype_quota = (width / 8).clamp(3, 8);

    let mut selected: Vec<ScoredBoard> = Vec::with_capacity(width);
    let mut tribe_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut card_counts: HashMap<CardId, usize> = HashMap::new();
    let mut archetype_counts: BTreeMap<u8, usize> = BTreeMap::new();
    let mut niche_counts: BTreeMap<(String, u8), usize> = BTreeMap::new();
    let mut used = vec![false; candidates.len()];

    let can_take_card_cap = |key: &[CardId], counts: &HashMap<CardId, usize>, cap: usize| -> bool {
        let mut uniq = key.to_vec();
        uniq.dedup();
        uniq.iter().all(|c| counts.get(c).copied().unwrap_or(0) < cap)
    };
    let record_cards = |key: &[CardId], counts: &mut HashMap<CardId, usize>| {
        let mut uniq = key.to_vec();
        uniq.dedup();
        for c in uniq {
            *counts.entry(c).or_insert(0) += 1;
        }
    };

    // Pass 1: Guarantee top `archetype_quota` builds per mechanical archetype (`ApmCycle`,
    // `EndOfTurn`, `CombatScaling`, `CombatDeathrattle`, `SpellScaling`, `Hybrid`).
    for (idx, cand) in candidates.iter().enumerate() {
        if selected.len() >= width {
            break;
        }
        let arch = cand.archetype as u8;
        if archetype_counts.get(&arch).copied().unwrap_or(0) >= archetype_quota {
            continue;
        }
        if !can_take_card_cap(&cand.key, &card_counts, per_card_cap) {
            continue;
        }
        let distinct = selected
            .iter()
            .all(|prev| multiset_jaccard(&cand.key, &prev.key) <= max_jaccard);
        if distinct {
            *archetype_counts.entry(arch).or_insert(0) += 1;
            *niche_counts
                .entry((cand.primary_tribe.clone(), arch))
                .or_insert(0) += 1;
            *tribe_counts.entry(cand.primary_tribe.clone()).or_insert(0) += 1;
            record_cards(&cand.key, &mut card_counts);
            used[idx] = true;
            selected.push(cand.clone());
        }
    }

    // Pass 1B: Guarantee every active `primary_tribe` present in `candidates` keeps a proportional
    // floor alive through Stage 1, Stage 1B evolution, Stage 1C polish, and Stage 2 so early-tempo
    // tribes cannot crowd out slower-ramping archetypes.
    let min_per_tribe = if width >= 44 {
        (width / 16).clamp(3, 12)
    } else if width >= 20 {
        2usize
    } else {
        1usize
    };
    for (idx, cand) in candidates.iter().enumerate() {
        if selected.len() >= width {
            break;
        }
        if used[idx] {
            continue;
        }
        if tribe_counts.get(&cand.primary_tribe).copied().unwrap_or(0) >= min_per_tribe {
            continue;
        }
        if !can_take_card_cap(&cand.key, &card_counts, per_card_cap) {
            continue;
        }
        let distinct = selected
            .iter()
            .all(|prev| multiset_jaccard(&cand.key, &prev.key) <= max_jaccard);
        if distinct {
            let arch = cand.archetype as u8;
            *niche_counts
                .entry((cand.primary_tribe.clone(), arch))
                .or_insert(0) += 1;
            *tribe_counts.entry(cand.primary_tribe.clone()).or_insert(0) += 1;
            record_cards(&cand.key, &mut card_counts);
            used[idx] = true;
            selected.push(cand.clone());
        }
    }

    // Pass 2: Seed up to 2 per distinct `(primary_tribe, archetype)` niche.
    for (idx, cand) in candidates.iter().enumerate() {
        if selected.len() >= width {
            break;
        }
        if used[idx] {
            continue;
        }
        let niche = (cand.primary_tribe.clone(), cand.archetype as u8);
        if niche_counts.get(&niche).copied().unwrap_or(0) >= 2 {
            continue;
        }
        if !can_take_card_cap(&cand.key, &card_counts, per_card_cap) {
            continue;
        }
        let distinct = selected
            .iter()
            .all(|prev| multiset_jaccard(&cand.key, &prev.key) <= max_jaccard);
        if distinct {
            *niche_counts.entry(niche).or_insert(0) += 1;
            *tribe_counts.entry(cand.primary_tribe.clone()).or_insert(0) += 1;
            record_cards(&cand.key, &mut card_counts);
            used[idx] = true;
            selected.push(cand.clone());
        }
    }

    // Pass 3: Fill remaining beam slots greedily by score respecting Jaccard + tribe + card caps.
    for (idx, cand) in candidates.iter().enumerate() {
        if selected.len() >= width {
            break;
        }
        if used[idx] {
            continue;
        }
        if tribe_counts.get(&cand.primary_tribe).copied().unwrap_or(0) >= per_tribe_cap {
            continue;
        }
        if !can_take_card_cap(&cand.key, &card_counts, per_card_cap) {
            continue;
        }
        let distinct = selected
            .iter()
            .all(|prev| multiset_jaccard(&cand.key, &prev.key) <= max_jaccard);
        if distinct {
            *tribe_counts.entry(cand.primary_tribe.clone()).or_insert(0) += 1;
            record_cards(&cand.key, &mut card_counts);
            used[idx] = true;
            selected.push(cand.clone());
        }
    }

    // Pass 4: If beam is still under-filled, relax tribe/card caps to fill up to `width`.
    for (idx, cand) in candidates.iter().enumerate() {
        if selected.len() >= width {
            break;
        }
        if used[idx] {
            continue;
        }
        let distinct = selected
            .iter()
            .all(|prev| multiset_jaccard(&cand.key, &prev.key) <= (max_jaccard + 0.15).min(0.85));
        if distinct {
            used[idx] = true;
            selected.push(cand.clone());
        }
    }

    selected.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    selected
}

fn summarize_unit(u: &Unit, is_core: bool) -> BuildUnitSummary {
    let h = cards::hooks(u.card_id);
    let mut keywords = Vec::new();
    if u.taunt {
        keywords.push("Taunt".to_string());
    }
    if u.divine_shield {
        keywords.push("Divine Shield".to_string());
    }
    if u.windfury {
        keywords.push("Windfury".to_string());
    }
    if u.reborn {
        keywords.push("Reborn".to_string());
    }
    if u.venomous {
        keywords.push("Venomous".to_string());
    }
    if u.resilient {
        keywords.push("Resilient".to_string());
    }
    if h.flags.contains(CardFlags::CLEAVE) {
        keywords.push("Cleave".to_string());
    }
    if h.flags.contains(CardFlags::POISONOUS) {
        keywords.push("Poisonous".to_string());
    }
    BuildUnitSummary {
        card_id: u.card_id,
        name: u.name.clone(),
        tavern_tier: u.tavern_tier,
        tribe: u.tribe.as_str().to_string(),
        is_golden: u.is_golden,
        is_core,
        final_attack: u.attack,
        final_health: u.health,
        keywords,
    }
}

fn build_human_label(tribe: &str, archetype: BuildArchetype, units: &[BuildUnitSummary]) -> String {
    let mut cap_tribe = tribe.to_string();
    if let Some(first) = cap_tribe.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    // Always anchor the build title on an actual core warband unit (never a random mid-rollout
    // triple reward) and strip any mid-rollout "Golden " prefix for clean naming.
    let anchor = units
        .iter()
        .filter(|u| u.is_core)
        .max_by_key(|u| (u.tavern_tier, u.final_attack + u.final_health))
        .or_else(|| {
            units
                .iter()
                .max_by_key(|u| (u.tavern_tier, u.final_attack + u.final_health))
        })
        .map(|u| u.name.strip_prefix("Golden ").unwrap_or(u.name.as_str()))
        .unwrap_or("Warband");
    format!("{cap_tribe} {} ({anchor})", archetype.label())
}
