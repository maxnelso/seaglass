//! Deterministic 1-pass `TavernState` cycle probing and closed-form turn-budget cycle solver.

use seaglass::cards::hooks::{CardFlags, SpellTarget};
use seaglass::cards::{self, spells, ActivateTargetKind};
use seaglass::model::BONUS_KEYWORDS;
use seaglass::{CardId, CardPool, Keyword, Rng, TavernAction, TavernState, Tribe, Unit};

use crate::build_finder::pool::PoolModel;
use crate::build_finder::CycleCardStat;

/// How thoroughly to probe the cycle pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeMode {
    /// Representative bucket probing (exact summed pool probabilities) — ~5x faster for search.
    Fast,
    /// Probe every minion and every pool Tavern spell individually — 100% exact for finalists.
    Full,
}

/// How a cycle card should be executed when applied during a rollout turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleExecutionKind {
    /// Buy -> Play at flex slot (or Magnetize) -> drain free tokens -> Sell flex slot.
    PlayAndSell,
    /// Buy -> Play onto a compatible board target to Magnetize permanently (keeps card on board).
    Magnetize,
    /// Buy -> Activate a friendly `HandCard` discard ability on it.
    HandDiscard { activator_pos: usize },
    /// Buy spell -> Play on board (or `PlayOnShop` on shop minion).
    CastSpell,
    /// Buy card and keep it in hand (hand-resident minion like `Flighty Scout` / `Bream Counter`,
    /// or held Tavern spell for an EoT hand-spell caster like `Bloodfin Scholar`).
    KeepInHand,
}

/// Pure engine-hook predicate: `true` if `card_id` is a hand-resident minion whose mechanics
/// trigger from hand (`combat_copies_from_hand`, `after_friendly_play_in_hand`).
#[inline]
pub fn is_hand_resident_card(card_id: CardId) -> bool {
    let h = cards::hooks(card_id);
    h.combat_copies_from_hand.is_some() || h.after_friendly_play_in_hand.is_some()
}

/// Total Start-of-Combat board slots claimed by `combat_copies_from_hand` cards currently in `hand`.
pub fn hand_combat_summon_slots(hand: &[Unit]) -> usize {
    hand.iter()
        .filter(|c| !c.is_spell)
        .map(|c| {
            cards::hooks(c.card_id)
                .combat_copies_from_hand
                .map_or(0, |f| f(c) as usize)
        })
        .sum()
}

/// One probed cycle candidate with its engine-measured cost, marginal gain, and execution mode.
#[derive(Clone, Debug)]
pub struct ProbedCycle {
    pub unit: Unit,
    pub is_spell: bool,
    pub exec_kind: CycleExecutionKind,
    pub expected_per_roll: f64,
    pub net_gold_cost: f64,
    pub marginal_value: f64,
}

/// Output of the closed-form optimal turn cycle budget solver.
#[derive(Clone, Debug, Default)]
pub struct CyclePlan {
    pub selected: Vec<(ProbedCycle, f64)>,
    pub expected_plays_per_turn: f64,
    pub expected_refreshes_per_turn: f64,
    pub expected_turn_growth: f64,
    pub spell_share: f64,
}

impl CyclePlan {
    pub fn to_cycle_stats(&self, limit: usize) -> Vec<CycleCardStat> {
        let mut sorted: Vec<&(ProbedCycle, f64)> = self.selected.iter().collect();
        sorted.sort_by(|a, b| {
            let impact_a = a.1 * a.0.marginal_value.max(0.0);
            let impact_b = b.1 * b.0.marginal_value.max(0.0);
            impact_b
                .total_cmp(&impact_a)
                .then_with(|| b.0.marginal_value.total_cmp(&a.0.marginal_value))
                .then_with(|| a.0.unit.card_id.cmp(&b.0.unit.card_id))
        });
        sorted
            .into_iter()
            .take(limit)
            .map(|(p, plays)| CycleCardStat {
                card_id: p.unit.card_id,
                name: p.unit.name.clone(),
                tavern_tier: p.unit.tavern_tier,
                is_spell: p.is_spell,
                expected_per_roll: p.expected_per_roll,
                net_gold_cost: p.net_gold_cost,
                marginal_value: p.marginal_value,
                expected_plays_per_turn: *plays,
            })
            .collect()
    }
}

/// Scalar value of the core warband + hand-scaling units + persistent scaling auras.
/// Used to measure exact marginal deltas from cycling a card or executing an end-of-turn / combat step.
pub fn board_and_aura_value(state: &TavernState, core_len: usize) -> f64 {
    let keep = core_len.min(state.board.len());
    let mut val = 0.0f64;

    for u in &state.board[..keep] {
        let atk = u.attack.max(0) as f64;
        let hp = u.health.max(0) as f64;
        val += atk + hp;
        if u.divine_shield {
            let mult = if u.temp_divine_shield { 0.10 } else { 1.0 };
            val += mult * (8.0 + 0.35 * atk);
        }
        if u.reborn {
            let mult = if u.temp_reborn { 0.10 } else { 1.0 };
            val += mult * (5.0 + 0.25 * atk);
        }
        if u.venomous {
            let mult = if u.temp_venomous { 0.10 } else { 1.0 };
            val += mult * (14.0 + 0.10 * hp);
        }
        if u.windfury {
            let mult = if u.temp_windfury { 0.10 } else { 1.0 };
            val += mult * (4.0 + 0.20 * atk);
        }
        if u.resilient {
            let mult = if u.temp_resilient { 0.10 } else { 1.0 };
            val += mult * (4.0 + 0.15 * hp);
        }
        if u.stealth {
            val += 3.0;
        }
        if u.taunt {
            let mult = if u.temp_taunt { 0.10 } else { 1.0 };
            val += mult * 1.5;
        }
        val += 10.0 * (u.end_of_turn_stats as f64);
        val += 6.0 * (u.sot_gold_bonus as f64);
        val += 2.0 * (u.magnetizations_count as f64);
        val += 6.0 * (u.extra_deathrattles.len() as f64);
    }

    // Credit hand-scaling / hand-summoning minions (any card with `after_friendly_play_in_hand` or
    // `combat_copies_from_hand` engine hooks, purely hook-driven and tribe-agnostic).
    let open_slots = 7usize.saturating_sub(keep);
    for c in &state.hand {
        if !c.is_spell {
            let h = cards::hooks(c.card_id);
            if let Some(copies_fn) = h.combat_copies_from_hand {
                let copies = (copies_fn(c) as usize).max(1);
                let effective = (copies.min(open_slots.max(1))) as f64;
                val += effective * ((c.attack.max(0) + c.health.max(0)) as f64);
            } else if h.after_friendly_play_in_hand.is_some() {
                val += 0.85 * ((c.attack.max(0) + c.health.max(0)) as f64);
            }
        }
    }

    // Credit persistent scaling auras in `PlayerAuras`.
    let a = &state.auras;
    val += 4.5 * ((a.tavern_elemental_atk + a.tavern_elemental_hp) as f64);
    val += 4.5 * ((a.tavern_all_atk + a.tavern_all_hp) as f64);
    val += 2.0 * ((a.tavern_t3_below_atk + a.tavern_t3_below_hp) as f64);
    val += 5.5 * ((a.undead_bonus_attack + a.undead_bonus_health) as f64);
    val += 6.0 * ((a.blood_gem_bonus_atk + a.blood_gem_bonus_hp) as f64);
    val += 5.5 * ((a.spell_bonus_atk + a.spell_bonus_hp) as f64);
    val += 5.5 * ((a.beast_bonus_atk + a.beast_bonus_hp) as f64);
    val += 10.0 * (a.base_max_gold_bonus as f64);
    for &(_, atk, hp) in &a.tavern_tribe_buffs {
        val += 4.0 * ((atk + hp) as f64);
    }
    for &(atk, hp) in &a.refresh_random_buffs {
        val += 3.0 * ((atk + hp) as f64);
    }
    val += 4.0 * (a.refresh_blood_gems as f64);
    val += 2.5 * (a.magnetizations as f64);
    val += 2.5 * (a.elementals_played as f64);
    val += 2.5 * (a.tavern_spells_cast as f64);
    val += 2.5 * (a.cards_discarded as f64);
    val += 2.0 * (a.battlecries_triggered as f64);
    val += 2.0 * (a.deathrattles_triggered as f64);
    val += 4.0 * (a.golden_minions_played as f64);
    for &(c0, c1) in a.card_counters.values() {
        val += 3.0 * ((c0.max(0) + c1.max(0)) as f64);
    }
    val += 1.5 * ((a.deity.attack.max(0) + a.deity.health.max(0)) as f64);

    val
}

/// Legal target slots for an `Activate` ability at `pos` on `state.board`.
fn legal_activate_targets(state: &TavernState, pos: usize) -> Vec<Option<usize>> {
    let h = cards::hooks(state.board[pos].card_id);
    match h.activate_target {
        ActivateTargetKind::None => vec![None],
        ActivateTargetKind::BoardOther => (0..state.board.len())
            .filter(|&i| i != pos)
            .map(Some)
            .collect(),
        ActivateTargetKind::BoardOtherUndead => (0..state.board.len())
            .filter(|&i| i != pos && state.board[i].tribe.matches(Tribe::Undead))
            .map(Some)
            .collect(),
        ActivateTargetKind::BoardOtherMurloc => (0..state.board.len())
            .filter(|&i| i != pos && state.board[i].tribe.matches(Tribe::Murloc))
            .map(Some)
            .collect(),
        ActivateTargetKind::BoardAny => (0..state.board.len()).map(Some).collect(),
        ActivateTargetKind::BoardBattlecry => (0..state.board.len())
            .filter(|&i| cards::hooks(state.board[i].card_id).battlecry.is_some())
            .map(Some)
            .collect(),
        ActivateTargetKind::BoardRally => (0..state.board.len())
            .filter(|&i| cards::hooks(state.board[i].card_id).rally.is_some())
            .map(Some)
            .collect(),
        ActivateTargetKind::ShopCard => state
            .shop
            .iter()
            .position(|u| !u.is_spell)
            .into_iter()
            .map(Some)
            .collect(),
        _ => Vec::new(),
    }
}

/// Count `(total_bonus_keywords, permanent_bonus_keywords)` across `state.board[..core_len]`.
fn count_core_bonus_keywords(state: &TavernState, core_len: usize) -> (usize, usize) {
    let keep = core_len.min(state.board.len());
    let mut total = 0usize;
    let mut perm = 0usize;
    for u in &state.board[..keep] {
        for &kw in &BONUS_KEYWORDS {
            if u.has_keyword(kw) {
                total += 1;
                let is_temp = match kw {
                    Keyword::DivineShield => u.temp_divine_shield,
                    Keyword::Windfury => u.temp_windfury,
                    Keyword::Reborn => u.temp_reborn,
                    Keyword::Taunt => u.temp_taunt,
                    Keyword::Venomous => u.temp_venomous,
                    Keyword::Resilient => u.temp_resilient,
                    _ => false,
                };
                if !is_temp {
                    perm += 1;
                }
            }
        }
    }
    (total, perm)
}

/// Measure deterministic 1-turn `EndTurn` board+aura gain on a tiny clone of `state`.
fn measure_eot_delta(state: &TavernState, core_len: usize, pool: &CardPool, seed: u64) -> f64 {
    let before = board_and_aura_value(state, core_len);
    let bonus_gold_before = state.bonus_gold_next_turn;
    let hand_before = state.hand.len();
    let mut trial = state.clone();
    let mut trial_pool = pool.clone();
    let mut trial_rng = Rng::new(seed);
    ensure_shop_minions(&mut trial, &mut trial_pool, &mut trial_rng, 4);
    if trial.is_legal(&TavernAction::EndTurn) {
        let _ = trial.step(TavernAction::EndTurn, &mut trial_pool, &mut trial_rng);
    }
    drain_discovers(&mut trial, &mut trial_pool, &mut trial_rng);
    let mut delta = board_and_aura_value(&trial, core_len) - before;
    let gold_bonus = (trial.bonus_gold_next_turn - bonus_gold_before).max(0) as f64;
    let extra_cards = trial.hand.len().saturating_sub(hand_before) as f64;
    delta += gold_bonus * 8.0 + extra_cards * 3.0;
    delta.max(0.0)
}

/// Pure 1-shot empirical probe: returns `true` if the core board's End-of-Turn hooks cast or gain
/// value from a Tavern spell sitting in `state.hand` (e.g. `Bloodfin Scholar`), with zero
/// hardcoded card IDs.
pub fn board_reads_hand_tavern_spell(
    state: &TavernState,
    core_len: usize,
    pool: &CardPool,
    pool_spells: &[Unit],
    seed: u64,
) -> bool {
    let keep = core_len.min(state.board.len());
    let has_eot = state.board[..keep]
        .iter()
        .any(|u| cards::hooks(u.card_id).end_of_turn.is_some());
    if !has_eot || pool_spells.is_empty() {
        return false;
    }
    let Some(probe_spell) = pool_spells
        .iter()
        .find(|s| cards::hooks(s.card_id).spell_target == SpellTarget::None)
        .or_else(|| pool_spells.first())
    else {
        return false;
    };

    let run = |with_spell: bool| -> (u32, f64) {
        let mut t = state.clone();
        t.hand.clear();
        if with_spell {
            t.hand.push(probe_spell.clone());
        }
        let mut tp = pool.clone();
        let mut tr = Rng::new(seed);
        ensure_shop_minions(&mut t, &mut tp, &mut tr, 4);
        let casts_before = t.auras.tavern_spells_cast;
        let v_before = board_and_aura_value(&t, keep);
        if t.is_legal(&TavernAction::EndTurn) {
            let _ = t.step(TavernAction::EndTurn, &mut tp, &mut tr);
        }
        drain_discovers(&mut t, &mut tp, &mut tr);
        (
            t.auras.tavern_spells_cast.saturating_sub(casts_before),
            board_and_aura_value(&t, keep) - v_before,
        )
    };
    let (casts_no, val_no) = run(false);
    let (casts_yes, val_yes) = run(true);
    casts_yes > casts_no || (val_yes - val_no) > 1.5
}

/// Ensure `state.shop` holds at least `desired` non-spell minions (leaving 1 slot free for buying
/// a cycle card) so shop-consuming spells (`Methodical Madness`, etc.) always see a real Tavern.
fn ensure_shop_minions(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng, desired: usize) {
    let have = state.shop.iter().filter(|u| !u.is_spell).count();
    for _ in have..desired {
        if state.shop.len() + 1 >= seaglass::MAX_SHOP_SIZE {
            break;
        }
        if let Some(mut filler) = pool.draw_from_pool(state.tavern_tier, rng) {
            state.apply_shop_auras(&mut filler);
            state.shop.push(filler);
        } else {
            break;
        }
    }
}

/// Evaluate a list of candidate `(board_pos, target_pos)` Activate plans purely from engine
/// physics: highest immediate Tavern + End-of-Turn value, breaking near-ties with a 2-round
/// `Activate -> Combat` lookahead (tracking exact unit identities across `heuristic_order_board`)
/// so multi-turn stacking / Rally / Keyword-EoT synergies concentrate onto the empirically best
/// target.
fn choose_best_activate_plan(
    state: &TavernState,
    core_len: usize,
    plans: &[Vec<(usize, Option<usize>)>],
    pool: &CardPool,
    probe_seed: u64,
    min_gain: f64,
) -> Option<Vec<(usize, Option<usize>)>> {
    let board_has_eot = state
        .board
        .iter()
        .take(core_len.min(state.board.len()))
        .any(|u| cards::hooks(u.card_id).end_of_turn.is_some());
    let check_eot = board_has_eot && (plans.len() > 1 || min_gain > 0.0);
    let eot_seed = probe_seed ^ 0xE07_5A1E_5555_AAAA;
    let before_imm = board_and_aura_value(state, core_len);
    let (kw_before, _) = if check_eot {
        count_core_bonus_keywords(state, core_len)
    } else {
        (0, 0)
    };
    let mut base_eot_cache: Option<f64> = None;
    let mut evaluated: Vec<(usize, f64, TavernState)> = Vec::new();

    for (plan_idx, plan) in plans.iter().enumerate() {
        let mut trial = state.clone();
        let mut trial_pool = pool.clone();
        let mut trial_rng = Rng::new(probe_seed);
        let mut acted = false;
        let mut targeted_eot = false;
        for &(board_pos, target_pos) in plan {
            if let Some(tp) = target_pos {
                if let Some(u) = state.board.get(tp) {
                    if cards::hooks(u.card_id).end_of_turn.is_some() {
                        targeted_eot = true;
                    }
                }
            }
            let act = TavernAction::Activate {
                board_pos,
                target_pos,
            };
            if !trial.is_legal(&act) {
                continue;
            }
            if trial.step(act, &mut trial_pool, &mut trial_rng).is_ok() {
                drain_discovers(&mut trial, &mut trial_pool, &mut trial_rng);
                acted = true;
            }
        }
        if acted && trial.board.len() >= core_len {
            let mut v = board_and_aura_value(&trial, core_len);
            if check_eot {
                let (kw_after, _) = count_core_bonus_keywords(&trial, core_len);
                let aura_changed = trial.auras.blood_gem_bonus_atk != state.auras.blood_gem_bonus_atk
                    || trial.auras.blood_gem_bonus_hp != state.auras.blood_gem_bonus_hp
                    || trial.auras.spell_bonus_atk != state.auras.spell_bonus_atk
                    || trial.auras.spell_bonus_hp != state.auras.spell_bonus_hp;
                if kw_after > kw_before || targeted_eot || aura_changed {
                    let base_eot = *base_eot_cache.get_or_insert_with(|| {
                        measure_eot_delta(state, core_len, pool, eot_seed)
                    });
                    let trial_eot = measure_eot_delta(&trial, core_len, &trial_pool, eot_seed);
                    v += (trial_eot - base_eot).max(0.0);
                }
            }
            if v >= before_imm + min_gain {
                evaluated.push((plan_idx, v, trial));
            }
        }
    }

    if evaluated.is_empty() {
        return None;
    }

    let max_v = evaluated
        .iter()
        .map(|(_, v, _)| *v)
        .fold(f64::NEG_INFINITY, f64::max);
    let top_tied: Vec<&(usize, f64, TavernState)> = evaluated
        .iter()
        .filter(|(_, v, _)| (*v - max_v).abs() <= 1.0)
        .collect();

    if top_tied.len() == 1 {
        return Some(plans[top_tied[0].0].clone());
    }

    // 2-round combat lookahead breaks Tavern-value ties purely from engine physics so stacking
    // Activates (e.g. Deathrattle grants + Rally triggers) see multi-turn compounding.
    let opp1 = crate::build_finder::rollout::sparring_warband(2, core_len.max(6));
    let opp2 = crate::build_finder::rollout::sparring_warband(3, core_len.max(6));
    let mut best_plan_idx = top_tied[0].0;
    let mut best_score = f64::NEG_INFINITY;

    for &(plan_idx, v, ref trial) in top_tied {
        let mut cbt = trial.clone();
        let mut cbt_pool = pool.clone();
        let mut cbt_rng = Rng::new(probe_seed ^ 0xA11A_C0DE);

        // Tag each unit with a stable identity before reordering so Round 2 re-applies the
        // exact same `(source_unit, target_unit)` Activate pairs.
        for (i, u) in cbt.board.iter_mut().enumerate() {
            u.id = (i as u32) + 1;
        }
        let id_plan: Vec<(u32, Option<u32>)> = plans[plan_idx]
            .iter()
            .filter_map(|&(bp, tp)| {
                let s_id = cbt.board.get(bp)?.id;
                let t_id = match tp {
                    Some(t) => Some(cbt.board.get(t)?.id),
                    None => None,
                };
                Some((s_id, t_id))
            })
            .collect();

        // Round 1 combat
        crate::build_finder::rollout::heuristic_order_board(&mut cbt.board);
        let max_len1 = 7usize.saturating_sub(hand_combat_summon_slots(&cbt.hand));
        let padded1 = cbt.board.len() < max_len1;
        if padded1 {
            crate::build_finder::rollout::pad_partial_board_for_combat(&mut cbt.board, &cbt.hand);
        }
        let res1 = cbt.resolve_combat_against(
            &opp1,
            cbt.tavern_tier,
            &seaglass::PlayerAuras::default(),
            &[],
            probe_seed ^ 0xA11A_C0DE,
        );
        if padded1 {
            cbt.board.retain(|u| u.card_id != 0);
        }
        let bonus1 = match res1.outcome {
            seaglass::BattleOutcome::AWin => 10.0,
            seaglass::BattleOutcome::Draw => 3.0,
            seaglass::BattleOutcome::BWin => 0.0,
        };

        // Round 2: re-apply the same Activate plan on the surviving grown board & run combat 2
        cbt.gold = cbt.gold.max(10);
        for u in &mut cbt.board {
            u.activated_this_turn = false;
        }
        for &(s_id, t_id) in &id_plan {
            let Some(bp) = cbt.board.iter().position(|u| u.id == s_id) else {
                continue;
            };
            let tp = match t_id {
                Some(tid) => {
                    let Some(idx) = cbt.board.iter().position(|u| u.id == tid) else {
                        continue;
                    };
                    Some(idx)
                }
                None => None,
            };
            let act = TavernAction::Activate {
                board_pos: bp,
                target_pos: tp,
            };
            if cbt.is_legal(&act) {
                let _ = cbt.step(act, &mut cbt_pool, &mut cbt_rng);
                drain_discovers(&mut cbt, &mut cbt_pool, &mut cbt_rng);
            }
        }
        crate::build_finder::rollout::heuristic_order_board(&mut cbt.board);
        let max_len2 = 7usize.saturating_sub(hand_combat_summon_slots(&cbt.hand));
        let padded2 = cbt.board.len() < max_len2;
        if padded2 {
            crate::build_finder::rollout::pad_partial_board_for_combat(&mut cbt.board, &cbt.hand);
        }
        let res2 = cbt.resolve_combat_against(
            &opp2,
            cbt.tavern_tier,
            &seaglass::PlayerAuras::default(),
            &[],
            probe_seed ^ 0xB22B_C0DE,
        );
        if padded2 {
            cbt.board.retain(|u| u.card_id != 0);
        }
        let bonus2 = match res2.outcome {
            seaglass::BattleOutcome::AWin => 10.0,
            seaglass::BattleOutcome::Draw => 3.0,
            seaglass::BattleOutcome::BWin => 0.0,
        };

        let score = v + board_and_aura_value(&cbt, core_len) + bonus1 + bonus2;
        if score > best_score {
            best_score = score;
            best_plan_idx = plan_idx;
        }
    }

    Some(plans[best_plan_idx].clone())
}

/// Fire any profitable non-`HandCard` `Activate` abilities on core board minions once per turn
/// (jointly evaluating shared-target vs split plans for duplicate Activates, and breaking
/// Tavern-value ties with a 2-round `Activate -> Combat` lookahead purely from engine physics).
pub fn fire_board_activates(
    state: &mut TavernState,
    core_len: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let limit = core_len.min(state.board.len());

    // 1. Jointly evaluate groups of >= 2 unactivated duplicate board-targeting Activates so
    //    duplicate activators can choose to concentrate onto one shared target vs split targets.
    let mut handled_cids: Vec<CardId> = Vec::new();
    for pos in 0..limit {
        let cur_limit = core_len.min(state.board.len());
        if pos >= cur_limit {
            break;
        }
        let cid = state.board[pos].card_id;
        if handled_cids.contains(&cid) || state.board[pos].activated_this_turn {
            continue;
        }
        let h = cards::hooks(cid);
        let is_board_target = matches!(
            h.activate_target,
            ActivateTargetKind::BoardOther
                | ActivateTargetKind::BoardOtherUndead
                | ActivateTargetKind::BoardOtherMurloc
                | ActivateTargetKind::BoardAny
                | ActivateTargetKind::BoardBattlecry
                | ActivateTargetKind::BoardRally
        );
        if h.activate.is_none() || !is_board_target {
            continue;
        }
        let group: Vec<usize> = (0..cur_limit)
            .filter(|&i| state.board[i].card_id == cid && !state.board[i].activated_this_turn)
            .collect();
        if group.len() < 2 {
            continue;
        }
        handled_cids.push(cid);

        let per_pos_targets: Vec<Vec<Option<usize>>> = group
            .iter()
            .map(|&p| legal_activate_targets(state, p))
            .collect();
        if per_pos_targets.iter().any(Vec::is_empty) {
            continue;
        }

        let mut plans: Vec<Vec<(usize, Option<usize>)>> = Vec::new();
        // Candidate plans A: every shared target `t` legal for ALL members of `group`.
        for t in 0..state.board.len() {
            let opt_t = Some(t);
            if per_pos_targets.iter().all(|v| v.contains(&opt_t)) {
                plans.push(group.iter().map(|&p| (p, opt_t)).collect());
            }
        }
        // Candidate plan B: cyclic split across group members (e.g. `group[0] -> group[1]`,
        // `group[1] -> group[0]`) when legal, so splitting is compared fairly against stacking.
        let split_plan: Vec<(usize, Option<usize>)> = group
            .iter()
            .enumerate()
            .filter_map(|(k, &p)| {
                let other = Some(group[(k + 1) % group.len()]);
                if per_pos_targets[k].contains(&other) {
                    Some((p, other))
                } else {
                    None
                }
            })
            .collect();
        if split_plan.len() == group.len() {
            plans.push(split_plan);
        }

        if plans.is_empty() {
            continue;
        }
        let probe_seed = rng.next_u64();
        if let Some(best_plan) =
            choose_best_activate_plan(state, core_len, &plans, pool, probe_seed, -1.0)
        {
            for (board_pos, target_pos) in best_plan {
                let act = TavernAction::Activate {
                    board_pos,
                    target_pos,
                };
                if state.is_legal(&act) {
                    let _ = state.step(act, pool, rng);
                    drain_discovers(state, pool, rng);
                }
            }
        }
    }

    // 2. Fire any remaining unactivated single Activates, ordering 0-cost setup Activates
    //    (e.g. `Temple Keeper` keyword grants) ahead of paid triggers (e.g. `Efficient Engineer`).
    let mut single_order: Vec<(u32, usize)> = (0..limit.min(state.board.len()))
        .filter_map(|pos| {
            let u = &state.board[pos];
            if u.activated_this_turn {
                return None;
            }
            let h = cards::hooks(u.card_id);
            if h.activate.is_none() || h.activate_target == ActivateTargetKind::HandCard {
                return None;
            }
            Some((h.activate_cost.unwrap_or(0), pos))
        })
        .collect();
    single_order.sort_unstable();
    for (_, pos) in single_order {
        if pos >= state.board.len() || state.board[pos].activated_this_turn {
            continue;
        }
        let cid = state.board[pos].card_id;
        let h = cards::hooks(cid);
        if h.activate.is_none() || h.activate_target == ActivateTargetKind::HandCard {
            continue;
        }
        let targets = legal_activate_targets(state, pos);
        if targets.is_empty() {
            continue;
        }
        let plans: Vec<Vec<(usize, Option<usize>)>> =
            targets.into_iter().map(|t| vec![(pos, t)]).collect();
        let probe_seed = rng.next_u64();
        if let Some(best_plan) =
            choose_best_activate_plan(state, core_len, &plans, pool, probe_seed, -1.0)
        {
            for (board_pos, target_pos) in best_plan {
                let act = TavernAction::Activate {
                    board_pos,
                    target_pos,
                };
                if state.is_legal(&act) {
                    let _ = state.step(act, pool, rng);
                    drain_discovers(state, pool, rng);
                }
            }
        }
    }
}

/// True when any core minion has a Tavern observer hook that may use a multi-play/spend threshold
/// counter (e.g. "After you spend 9 Gold", "After you play 3 Elementals").
fn board_has_threshold_observer(state: &TavernState, core_len: usize) -> bool {
    let keep = core_len.min(state.board.len());
    state.board[..keep].iter().any(|u| {
        let h = cards::hooks(u.card_id);
        h.gold_spent.is_some()
            || h.after_friendly_play.is_some()
            || h.after_buy.is_some()
            || h.spell_cast.is_some()
            || h.after_spell_cast.is_some()
            || h.after_friendly_battlecry.is_some()
            || h.after_friendly_sell.is_some()
            || h.after_friendly_discard.is_some()
            || h.activate.is_some()
    })
}

/// Probe candidate cycle cards (minions + Tavern spells) against `base_state` and solve the
/// optimal expected-growth cycle plan for a turn with `turn_gold` gold.
#[allow(clippy::too_many_arguments)]
pub fn plan_turn_cycles(
    base_state: &TavernState,
    core_len: usize,
    pool_model: &PoolModel,
    base_pool: &CardPool,
    turn_gold: f64,
    max_apm_actions: usize,
    mode: ProbeMode,
    keeps_hand_tavern_spell: bool,
    seed: u64,
) -> CyclePlan {
    let mut probed = Vec::new();
    let core_slice = &base_state.board[..core_len.min(base_state.board.len())];

    // Pre-check whether a 7-unit board has Magnetic targets or Hand-Discard activators.
    let board_full = core_slice.len() >= 7;
    let hand_discard_activators: Vec<usize> = core_slice
        .iter()
        .enumerate()
        .filter(|(_, u)| {
            let h = cards::hooks(u.card_id);
            h.activate.is_some() && h.activate_target == ActivateTargetKind::HandCard
        })
        .map(|(i, _)| i)
        .collect();
    let board_has_eot = core_slice
        .iter()
        .any(|u| cards::hooks(u.card_id).end_of_turn.is_some());

    // 1. Minion cycle candidates (using precomputed `PoolModel` tables & O(1) roll odds).
    let total_rem = pool_model.total_remaining_copies(core_slice);
    let mut probe_minion_idx = |idx: usize, tmpl_idx: usize, prob_mass: f64| {
        if prob_mass <= 0.0 {
            return;
        }
        let tmpl = &pool_model.minions[tmpl_idx];
        // Skip cycling a plain minion if the core board already holds >= 2 plain copies of it,
        // so flex cycling never accidentally triples and removes a core board unit.
        let plain_on_core = core_slice
            .iter()
            .filter(|u| !u.is_golden && u.card_id == tmpl.card_id)
            .count();
        if plain_on_core >= 2 {
            return;
        }
        let hand_res = is_hand_resident_card(tmpl.card_id);
        if board_full && hand_discard_activators.is_empty() {
            let can_mag = tmpl.magnetic && core_slice.iter().any(|u| u.tribe.matches(tmpl.tribe));
            if !can_mag && !(hand_res && board_has_eot) {
                return;
            }
        }
        let unit = &pool_model.minion_units[tmpl_idx];
        if let Some(p) = probe_single_minion(
            base_state,
            core_len,
            unit,
            prob_mass,
            &hand_discard_activators,
            keeps_hand_tavern_spell,
            base_pool,
            seed ^ (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        ) {
            if p.marginal_value > 0.05 || (p.net_gold_cost <= 0.0 && p.marginal_value >= -0.05) {
                probed.push(p);
            }
        }
    };

    if board_full && hand_discard_activators.is_empty() {
        // Fast exact path for 7-fixed boards: Magnetic minions plus hand-resident EoT targets.
        for (idx, &tmpl_idx) in pool_model.magnetic_indices.iter().enumerate() {
            let prob_mass = pool_model.expected_minion_per_roll_idx(tmpl_idx, core_slice, total_rem);
            probe_minion_idx(idx, tmpl_idx, prob_mass);
        }
        if board_has_eot {
            for (tmpl_idx, tmpl) in pool_model.minions.iter().enumerate() {
                if !pool_model.is_timewarp[tmpl_idx]
                    && tmpl.tavern_tier <= pool_model.max_pool_tier
                    && is_hand_resident_card(tmpl.card_id)
                {
                    let prob_mass =
                        pool_model.expected_minion_per_roll_idx(tmpl_idx, core_slice, total_rem);
                    probe_minion_idx(10_000 + tmpl_idx, tmpl_idx, prob_mass);
                }
            }
        }
    } else if mode == ProbeMode::Full || pool_model.minions.len() <= 55 {
        for tmpl_idx in 0..pool_model.minions.len() {
            let prob_mass = pool_model.expected_minion_per_roll_idx(tmpl_idx, core_slice, total_rem);
            probe_minion_idx(tmpl_idx, tmpl_idx, prob_mass);
        }
    } else {
        for (idx, (rep_idx, members)) in pool_model.fast_minion_groups.iter().enumerate() {
            let mut sum_p = 0.0f64;
            for &m_idx in members {
                sum_p += pool_model.expected_minion_per_roll_idx(m_idx, core_slice, total_rem);
            }
            probe_minion_idx(idx, *rep_idx, sum_p);
        }
    }

    // 2. Pool Tavern spell candidates (playable on both 5/6-unit and 7-unit boards!).
    let spell_prob = pool_model.expected_spell_per_roll();
    if spell_prob > 0.0 {
        if mode == ProbeMode::Full || keeps_hand_tavern_spell || pool_model.spells.len() <= 45 {
            for (idx, spell) in pool_model.spells.iter().enumerate() {
                if let Some(p) = probe_single_spell(
                    base_state,
                    core_len,
                    spell,
                    spell_prob,
                    keeps_hand_tavern_spell,
                    base_pool,
                    seed ^ 0xA5A5_5A5A_1234_5678
                        ^ (idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
                ) {
                    if p.marginal_value > 0.05
                        || (p.net_gold_cost <= 0.0 && p.marginal_value >= -0.05)
                    {
                        probed.push(p);
                    }
                }
            }
        } else {
            for (idx, &(spell_idx, prob_mass)) in pool_model.fast_spell_entries.iter().enumerate() {
                let spell = &pool_model.spells[spell_idx];
                if let Some(p) = probe_single_spell(
                    base_state,
                    core_len,
                    spell,
                    prob_mass,
                    false,
                    base_pool,
                    seed ^ 0xA5A5_5A5A_1234_5678
                        ^ (idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
                ) {
                    if p.marginal_value > 0.05
                        || (p.net_gold_cost <= 0.0 && p.marginal_value >= -0.05)
                    {
                        probed.push(p);
                    }
                }
            }
        }
    }

    solve_turn_cycle_plan(probed, turn_gold, max_apm_actions)
}

/// Deterministically probe cycling one minion on a cloned `TavernState`.
#[allow(clippy::too_many_arguments)]
fn probe_single_minion(
    base_state: &TavernState,
    core_len: usize,
    cand: &Unit,
    prob_mass: f64,
    hand_discard_activators: &[usize],
    keeps_hand_tavern_spell: bool,
    base_pool: &CardPool,
    seed: u64,
) -> Option<ProbedCycle> {
    let mut best: Option<ProbedCycle> = None;

    // Path 1: Magnetize onto a compatible board unit (works on both 6-unit and 7-unit boards!).
    if cand.magnetic {
        if let Some(p) = run_probe_sequence(
            base_state,
            core_len,
            cand,
            false,
            CycleExecutionKind::Magnetize,
            keeps_hand_tavern_spell,
            prob_mass,
            base_pool,
            seed,
        ) {
            best = Some(p);
        }
    }

    // Path 2: Play at open flex slot -> drain generated cards -> Sell flex slot (requires board < 7).
    if core_len < 7 {
        if let Some(p) = run_probe_sequence(
            base_state,
            core_len,
            cand,
            false,
            CycleExecutionKind::PlayAndSell,
            keeps_hand_tavern_spell,
            prob_mass,
            base_pool,
            seed ^ 0x1111_2222_3333_4444,
        ) {
            let better = match &best {
                None => true,
                Some(prev) => {
                    (p.marginal_value / p.net_gold_cost.max(0.25))
                        > (prev.marginal_value / prev.net_gold_cost.max(0.25))
                }
            };
            if better {
                best = Some(p);
            }
        }
    }

    // Path 3: Buy into hand and discard via a friendly `HandCard` Activate (e.g. Aberrations).
    if let Some(&act_pos) = hand_discard_activators.first() {
        if let Some(p) = run_probe_sequence(
            base_state,
            core_len,
            cand,
            false,
            CycleExecutionKind::HandDiscard {
                activator_pos: act_pos,
            },
            keeps_hand_tavern_spell,
            prob_mass,
            base_pool,
            seed ^ 0x5555_6666_7777_8888,
        ) {
            let better = match &best {
                None => true,
                Some(prev) => {
                    (p.marginal_value / p.net_gold_cost.max(0.25))
                        > (prev.marginal_value / prev.net_gold_cost.max(0.25))
                }
            };
            if better {
                best = Some(p);
            }
        }
    }

    // Path 4: Buy a hand-resident minion (`Flighty Scout`, `Bream Counter`) and keep it in hand
    // when doing so yields genuine End-of-Turn hand-buff synergy (e.g. `Futurefin`).
    if is_hand_resident_card(cand.card_id)
        && base_state.hand.len() < 9
        && base_state
            .hand
            .iter()
            .filter(|c| !c.is_spell && is_hand_resident_card(c.card_id))
            .count()
            < 2
    {
        if let Some(p) = run_probe_sequence(
            base_state,
            core_len,
            cand,
            false,
            CycleExecutionKind::KeepInHand,
            keeps_hand_tavern_spell,
            prob_mass,
            base_pool,
            seed ^ 0x7777_8888_9999_AAAA,
        ) {
            let better = match &best {
                None => true,
                Some(prev) => {
                    (p.marginal_value / p.net_gold_cost.max(0.25))
                        > (prev.marginal_value / prev.net_gold_cost.max(0.25))
                }
            };
            if better {
                best = Some(p);
            }
        }
    }

    best
}

/// Deterministically probe buying & casting (or holding, for EoT hand-spell casters like
/// `Bloodfin Scholar`) one Tavern spell on a cloned `TavernState`.
fn probe_single_spell(
    base_state: &TavernState,
    core_len: usize,
    spell: &Unit,
    prob_mass: f64,
    keeps_hand_tavern_spell: bool,
    base_pool: &CardPool,
    seed: u64,
) -> Option<ProbedCycle> {
    let mut best = run_probe_sequence(
        base_state,
        core_len,
        spell,
        true,
        CycleExecutionKind::CastSpell,
        keeps_hand_tavern_spell,
        prob_mass,
        base_pool,
        seed,
    );

    if keeps_hand_tavern_spell && base_state.hand.len() < 10 {
        let already_holding = base_state
            .hand
            .iter()
            .find(|c| c.is_spell && spells::is_tavern_spell(c.card_id))
            .is_some_and(|c| c.card_id == spell.card_id);
        if !already_holding {
            if let Some(p) = run_probe_sequence(
                base_state,
                core_len,
                spell,
                true,
                CycleExecutionKind::KeepInHand,
                true,
                prob_mass,
                base_pool,
                seed ^ 0x59E1_401D_CAFE_BEEF,
            ) {
                let better = match &best {
                    None => p.marginal_value > 1.5,
                    Some(prev) => {
                        p.marginal_value > 1.5
                            && (p.marginal_value / p.net_gold_cost.max(0.25))
                                > (prev.marginal_value / prev.net_gold_cost.max(0.25))
                    }
                };
                if better {
                    best = Some(p);
                }
            }
        }
    }

    best
}

#[allow(clippy::too_many_arguments)]
fn run_probe_sequence(
    base_state: &TavernState,
    core_len: usize,
    cand: &Unit,
    is_spell: bool,
    kind: CycleExecutionKind,
    keeps_hand_tavern_spell: bool,
    prob_mass: f64,
    base_pool: &CardPool,
    seed: u64,
) -> Option<ProbedCycle> {
    let mut state = base_state.clone();
    let mut pool = base_pool.clone();
    let mut rng = Rng::new(seed);

    // Mark non-HandCard activates as already spent before probing so a cycle card only gets credit
    // for an Activate if playing it actually refreshed that Activate (e.g. `Scaled Sovereign`).
    for u in state.board.iter_mut().take(core_len) {
        let h = cards::hooks(u.card_id);
        if h.activate.is_some() && h.activate_target != ActivateTargetKind::HandCard {
            u.activated_this_turn = true;
        }
    }

    let v_before = board_and_aura_value(&state, core_len);
    let (bonus_kw_before, perm_kw_before) = count_core_bonus_keywords(&state, core_len);
    let has_eot_scaler = state
        .board
        .iter()
        .take(core_len.min(state.board.len()))
        .any(|u| cards::hooks(u.card_id).end_of_turn.is_some());
    let combat_kw_before: usize = state
        .board
        .iter()
        .take(core_len)
        .map(|u| {
            u.extra_deathrattles.len()
                + usize::from(u.reborn)
                + usize::from(u.windfury)
                + usize::from(u.divine_shield)
                + usize::from(u.is_golden)
        })
        .sum();
    let has_combat_perm_scaler = state.board.iter().take(core_len).any(|u| {
        let h = cards::hooks(u.card_id);
        h.excess_summon.is_some()
            || h.friendly_death.is_some()
            || h.friendly_summon.is_some()
            || h.after_friendly_rally.is_some()
            || h.flags.contains(CardFlags::AVENGE)
    });
    let mut core_ids_before: Vec<CardId> = state
        .board
        .iter()
        .take(core_len)
        .map(|u| u.card_id)
        .collect();
    core_ids_before.sort_unstable();

    let scratch_gold = 60u32;
    state.gold = scratch_gold;
    let free_ref_before = state.auras.free_refreshes;
    let bonus_gold_before = state.bonus_gold_next_turn;
    let health_before = state.health;

    // Run 3 consecutive executions when the board has threshold/counter observers ("Spend 9 Gold",
    // "Play 3 Elementals", etc.) so multi-step triggers fire and amortize cleanly per cycle.
    let target_reps = if board_has_threshold_observer(&state, core_len)
        && !matches!(
            kind,
            CycleExecutionKind::HandDiscard { .. } | CycleExecutionKind::KeepInHand
        )
    {
        3usize
    } else {
        1usize
    };

    let mut reps_done = 0usize;
    for _ in 0..target_reps {
        // Ensure a realistic buffed shop exists for spells/battlecries/observers that read
        // or consume the Tavern (`Methodical Madness`, `Unbound Tempest`, `PlayOnShop`, etc.).
        let desired_shop = seaglass::shop_capacity(state.tavern_tier).min(5);
        ensure_shop_minions(&mut state, &mut pool, &mut rng, desired_shop);

        let ok = execute_cycle_action(
            &mut state,
            core_len,
            cand,
            kind,
            keeps_hand_tavern_spell,
            &mut pool,
            &mut rng,
        );
        if !ok || state.board.len() < core_len || state.health <= 0 {
            return None;
        }
        // Re-fire any core Activate refreshed by this play (e.g. `Scaled Sovereign`).
        fire_board_activates(&mut state, core_len, &mut pool, &mut rng);
        cleanup_flex_and_generated_hand(
            &mut state,
            core_len,
            0,
            keeps_hand_tavern_spell || (kind == CycleExecutionKind::KeepInHand && is_spell),
            base_state
                .hand
                .iter()
                .filter(|c| !c.is_spell && is_hand_resident_card(c.card_id))
                .count()
                + usize::from(kind == CycleExecutionKind::KeepInHand && !is_spell),
            &mut pool,
            &mut rng,
        );
        if state.board.len() < core_len || state.health <= 0 {
            return None;
        }
        // Reject cycle cards (e.g. `Robust Evolution`, `Channel the Devourer`) that transform or
        // destroy a core board minion's `card_id`.
        let mut core_ids_after: Vec<CardId> = state
            .board
            .iter()
            .take(core_len)
            .map(|u| u.card_id)
            .collect();
        core_ids_after.sort_unstable();
        if core_ids_after != core_ids_before {
            return None;
        }
        reps_done += 1;
    }

    if reps_done == 0 {
        return None;
    }

    let denom = reps_done as f64;
    let v_after = board_and_aura_value(&state, core_len);
    let mut marginal_value = if kind == CycleExecutionKind::KeepInHand {
        // For `KeepInHand`, value comes strictly from sustained End-of-Turn hand-buff / hand-spell
        // lift (never from the card's raw unbuffed base stats in hand).
        if has_eot_scaler {
            let eot_seed = seed ^ 0xE07_4A4D_59E1_0001;
            let eot_before = measure_eot_delta(base_state, core_len, base_pool, eot_seed);
            let eot_after = measure_eot_delta(&state, core_len, &pool, eot_seed);
            (eot_after - eot_before).max(0.0) * 3.0
        } else {
            0.0
        }
    } else {
        (v_after - v_before) / denom
    };

    // If this cycle card added any Bonus Keyword onto a board with End-of-Turn scalers (e.g.
    // `Earthsong Shaman`, `Wave Watcher`, etc.), empirically measure its 1-turn End-of-Turn
    // scaling lift and weight permanent keywords over multi-turn payoff (`3.0x`) vs temp (`1.0x`).
    if has_eot_scaler && kind != CycleExecutionKind::KeepInHand {
        let (bonus_kw_after, perm_kw_after) = count_core_bonus_keywords(&state, core_len);
        if bonus_kw_after > bonus_kw_before {
            let eot_seed = seed ^ 0xE07_5A1E_9876_5432;
            let eot_before = measure_eot_delta(base_state, core_len, base_pool, eot_seed);
            let eot_after = measure_eot_delta(&state, core_len, &pool, eot_seed);
            let eot_lift = (eot_after - eot_before).max(0.0) / denom;
            let mult = if perm_kw_after > perm_kw_before {
                3.0
            } else {
                1.0
            };
            marginal_value += eot_lift * mult;
        }
    }

    // If this cycle card permanently added `extra_deathrattles`, `Reborn`, `Windfury`, or
    // `Divine Shield` onto a board with permanent combat scalers (e.g. `excess_summon`, `Rally`,
    // `AVENGE`, death/summon observers), measure its empirical permanent combat scaling lift via
    // 1 engine sparring combat.
    if has_combat_perm_scaler && kind != CycleExecutionKind::KeepInHand {
        let combat_kw_after: usize = state
            .board
            .iter()
            .take(core_len)
            .map(|u| {
                u.extra_deathrattles.len()
                    + usize::from(u.reborn)
                    + usize::from(u.windfury)
                    + usize::from(u.divine_shield)
                    + usize::from(u.is_golden)
            })
            .sum();
        if combat_kw_after > combat_kw_before {
            let opp = crate::build_finder::rollout::sparring_warband(2, core_len.max(6));
            let cbt_seed = seed ^ 0xC0BA_7123_4567_89AB;
            let run_one = |src: &TavernState| -> f64 {
                let mut cbt = src.clone();
                crate::build_finder::rollout::heuristic_order_board(&mut cbt.board);
                let max_len = 7usize.saturating_sub(hand_combat_summon_slots(&cbt.hand));
                let padded = core_len < 6 && cbt.board.len() < max_len;
                if padded {
                    crate::build_finder::rollout::pad_partial_board_for_combat(
                        &mut cbt.board,
                        &cbt.hand,
                    );
                }
                let _ = cbt.resolve_combat_against(
                    &opp,
                    cbt.tavern_tier,
                    &seaglass::PlayerAuras::default(),
                    &[],
                    cbt_seed,
                );
                if padded {
                    cbt.board.retain(|u| u.card_id != 0);
                }
                board_and_aura_value(&cbt, core_len)
            };
            let perm_before = (run_one(base_state) - v_before).max(0.0);
            let perm_after = (run_one(&state) - v_after).max(0.0);
            let combat_lift = (perm_after - perm_before).max(0.0) / denom;
            marginal_value += combat_lift * 2.5;
        }
    }

    // Penalize unrewound hero self-damage so Demon health-cost cards without Soul Rewinder
    // don't appear free.
    let hp_lost = (health_before - state.health).max(0) as f64 / denom;
    if hp_lost > 0.0 {
        marginal_value -= 4.0 * hp_lost;
    }

    let gold_delta = ((state.gold as f64 - scratch_gold as f64)
        + (state.auras.free_refreshes as f64 - free_ref_before as f64)
        + 0.85 * (state.bonus_gold_next_turn as f64 - bonus_gold_before as f64))
        / denom;
    let net_gold_cost = -gold_delta;

    Some(ProbedCycle {
        unit: cand.clone(),
        is_spell,
        exec_kind: kind,
        expected_per_roll: prob_mass,
        net_gold_cost,
        marginal_value,
    })
}

/// Execute one concrete cycle card (`cand`) on `state` using real `TavernState::step` transitions.
/// Returns `true` if the card was successfully bought and executed.
pub fn execute_cycle_action(
    state: &mut TavernState,
    core_len: usize,
    cand: &Unit,
    kind: CycleExecutionKind,
    keeps_hand_tavern_spell: bool,
    pool: &mut CardPool,
    rng: &mut Rng,
) -> bool {
    let mut shop_card = cand.clone();
    if !shop_card.is_spell {
        state.apply_shop_auras(&mut shop_card);
    }

    // Ensure shop-consuming spells always have a real Tavern to eat from.
    if (kind == CycleExecutionKind::CastSpell
        || (kind == CycleExecutionKind::KeepInHand && cand.is_spell))
        && state.shop.iter().filter(|u| !u.is_spell).count() < 2
    {
        let desired_shop = seaglass::shop_capacity(state.tavern_tier).min(5);
        ensure_shop_minions(state, pool, rng, desired_shop);
    }

    // When upgrading a held Tavern spell for an EoT hand-spell caster (`Bloodfin Scholar`), cast
    // the previous left-most Tavern spell first so the newly bought spell becomes left-most.
    if kind == CycleExecutionKind::KeepInHand && cand.is_spell {
        if let Some(old_idx) = state
            .hand
            .iter()
            .position(|c| c.is_spell && spells::is_tavern_spell(c.card_id))
        {
            if state.hand[old_idx].card_id == cand.card_id {
                return false;
            }
            if !cast_hand_spell(state, old_idx, pool, rng) {
                return false;
            }
            drain_discovers(state, pool, rng);
        }
    }

    // Make room in shop if full.
    if state.shop.len() >= seaglass::MAX_SHOP_SIZE {
        let removed = state.shop.pop();
        if let Some(u) = removed {
            pool.return_unit(&u);
        }
    }
    let shop_index = state.shop.len();
    state.shop.push(shop_card);

    let hand_before = state.hand.len();
    let buy = TavernAction::Buy { shop_index };
    if !state.is_legal(&buy) || state.step(buy, pool, rng).is_err() {
        return false;
    }
    drain_discovers(state, pool, rng);

    if state.hand.len() <= hand_before {
        // Card was consumed on buy (or hand was full).
        return true;
    }
    let hand_index = state.hand.len() - 1;

    match kind {
        CycleExecutionKind::KeepInHand => {
            // Card was just bought into `state.hand` and intentionally stays there.
        }
        CycleExecutionKind::CastSpell => {
            if !cast_hand_spell(state, hand_index, pool, rng) {
                return false;
            }
        }
        CycleExecutionKind::Magnetize => {
            let target_pos = state
                .board
                .iter()
                .enumerate()
                .filter(|(_, u)| u.tribe.matches(cand.tribe))
                .max_by_key(|(_, u)| {
                    let bonus = if u.divine_shield { 20 } else { 0 };
                    u.attack + u.health + bonus
                })
                .map(|(i, _)| i);
            let Some(pos) = target_pos else {
                return false;
            };
            let act = TavernAction::Play {
                hand_index,
                board_pos: pos,
            };
            if !state.is_legal(&act) || state.step(act, pool, rng).is_err() {
                return false;
            }
        }
        CycleExecutionKind::HandDiscard { activator_pos } => {
            if activator_pos >= state.board.len() {
                return false;
            }
            let act = TavernAction::Activate {
                board_pos: activator_pos,
                target_pos: Some(hand_index),
            };
            if !state.is_legal(&act) || state.step(act, pool, rng).is_err() {
                return false;
            }
        }
        CycleExecutionKind::PlayAndSell => {
            if state.board.len() >= 7 {
                return false;
            }
            let play_pos = state.board.len();
            let act = TavernAction::Play {
                hand_index,
                board_pos: play_pos,
            };
            if !state.is_legal(&act) || state.step(act, pool, rng).is_err() {
                return false;
            }
            drain_discovers(state, pool, rng);
            // If the cycled flex minion has a non-HandCard `Activate` (e.g. `Temple Keeper`,
            // `Sewer Escapee`, `Dead Bellringer`, `Faceless Necromancer`, `Efficient Engineer`),
            // fire its best core-targeting Activate before selling it.
            if play_pos < state.board.len() && !state.board[play_pos].activated_this_turn {
                let h = cards::hooks(state.board[play_pos].card_id);
                if h.activate.is_some() && h.activate_target != ActivateTargetKind::HandCard {
                    let keep = core_len.min(state.board.len());
                    let targets: Vec<Option<usize>> = legal_activate_targets(state, play_pos)
                        .into_iter()
                        .filter(|t| match t {
                            Some(idx) => {
                                if h.activate_target == ActivateTargetKind::ShopCard {
                                    true
                                } else {
                                    *idx < keep
                                }
                            }
                            None => true,
                        })
                        .collect();
                    if !targets.is_empty() {
                        let plans: Vec<Vec<(usize, Option<usize>)>> =
                            targets.into_iter().map(|t| vec![(play_pos, t)]).collect();
                        let act_cost = h.activate_cost.unwrap_or(0);
                        let min_gain = if act_cost > 0 {
                            (act_cost as f64) * 2.0
                        } else {
                            0.05
                        };
                        let probe_seed = rng.next_u64();
                        if let Some(best_plan) = choose_best_activate_plan(
                            state, core_len, &plans, pool, probe_seed, min_gain,
                        ) {
                            for (bp, tp) in best_plan {
                                let a = TavernAction::Activate {
                                    board_pos: bp,
                                    target_pos: tp,
                                };
                                if state.is_legal(&a) {
                                    let _ = state.step(a, pool, rng);
                                    drain_discovers(state, pool, rng);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    drain_discovers(state, pool, rng);
    // Clean up any generated tokens/spells/flex minions while protecting `state.board[..core_len]`.
    let keep_spell =
        keeps_hand_tavern_spell || (kind == CycleExecutionKind::KeepInHand && cand.is_spell);
    let clean_floor = if kind == CycleExecutionKind::KeepInHand {
        state.hand.len()
    } else {
        hand_before
    };
    let keep_hand_minions = state.hand[..hand_before.min(state.hand.len())]
        .iter()
        .filter(|c| !c.is_spell && is_hand_resident_card(c.card_id))
        .count()
        + usize::from(kind == CycleExecutionKind::KeepInHand && !cand.is_spell);
    cleanup_flex_and_generated_hand(
        state,
        core_len,
        clean_floor,
        keep_spell,
        keep_hand_minions,
        pool,
        rng,
    );
    true
}

/// Cast `state.hand[hand_index]` using its engine-authoritative `SpellTarget` and `can_target`.
pub fn cast_hand_spell(
    state: &mut TavernState,
    hand_index: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) -> bool {
    if hand_index >= state.hand.len() {
        return false;
    }
    let card_id = state.hand[hand_index].card_id;
    let target_kind = cards::hooks(card_id).spell_target;

    match target_kind {
        SpellTarget::None => {
            let act = TavernAction::Play {
                hand_index,
                board_pos: 0,
            };
            state.is_legal(&act) && state.step(act, pool, rng).is_ok()
        }
        SpellTarget::TavernMinion => {
            let shop_pos = state
                .shop
                .iter()
                .enumerate()
                .filter(|(_, u)| !u.is_spell && spells::can_target_in_shop(card_id, u))
                .max_by_key(|(_, u)| u.attack + u.health)
                .map(|(i, _)| i);
            if let Some(shop_index) = shop_pos {
                let act = TavernAction::PlayOnShop {
                    hand_index,
                    shop_index,
                };
                state.is_legal(&act) && state.step(act, pool, rng).is_ok()
            } else {
                false
            }
        }
        SpellTarget::Minion => {
            // Prefer casting buff spells on friendly board minions; fallback to shop minion.
            let board_pos = best_board_spell_target(state, hand_index, card_id, pool, rng);
            if let Some(pos) = board_pos {
                let act = TavernAction::Play {
                    hand_index,
                    board_pos: pos,
                };
                if state.is_legal(&act) && state.step(act, pool, rng).is_ok() {
                    return true;
                }
            }
            let shop_pos = state
                .shop
                .iter()
                .enumerate()
                .filter(|(_, u)| !u.is_spell && spells::can_target_in_shop(card_id, u))
                .max_by_key(|(_, u)| u.attack + u.health)
                .map(|(i, _)| i);
            if let Some(shop_index) = shop_pos {
                let act = TavernAction::PlayOnShop {
                    hand_index,
                    shop_index,
                };
                state.is_legal(&act) && state.step(act, pool, rng).is_ok()
            } else {
                false
            }
        }
        SpellTarget::Friendly | SpellTarget::FriendlyTribe(_) | SpellTarget::FriendlyTyped => {
            let Some(pos) = best_board_spell_target(state, hand_index, card_id, pool, rng) else {
                return false;
            };
            let act = TavernAction::Play {
                hand_index,
                board_pos: pos,
            };
            state.is_legal(&act) && state.step(act, pool, rng).is_ok()
        }
    }
}

fn best_board_spell_target(
    state: &TavernState,
    hand_index: usize,
    spell_id: CardId,
    pool: &CardPool,
    rng: &Rng,
) -> Option<usize> {
    let has_hand_resident = state
        .hand
        .iter()
        .any(|c| !c.is_spell && is_hand_resident_card(c.card_id));
    let heuristic_prio = |u: &Unit| -> i32 {
        let mut prio = u.attack + u.health;
        if u.divine_shield {
            prio += 15;
        }
        let h = cards::hooks(u.card_id);
        if h.flags.contains(CardFlags::CLEAVE) {
            prio += 25;
        }
        if has_hand_resident && h.end_of_turn.is_some() {
            prio += 30;
        }
        prio
    };

    let legal: Vec<usize> = state
        .board
        .iter()
        .enumerate()
        .filter(|(_, u)| spells::can_target(spell_id, u))
        .map(|(i, _)| i)
        .collect();
    if legal.is_empty() {
        return None;
    }

    // Fast path for plain stat-only Blood Gems (`counter == 0`), plus plain stat Tavern spells on
    // partial search boards (`len <= 5`) without EoT scalers (so Taunt/keyword spells like
    // `Fortify` / `Defender's Rites` still empirically check EoT targets on EoT boards).
    let board_has_eot = state
        .board
        .iter()
        .any(|u| cards::hooks(u.card_id).end_of_turn.is_some());
    let hand_card = &state.hand[hand_index];
    let h_spell = cards::hooks(spell_id);
    if (h_spell.flags.contains(CardFlags::BLOOD_GEM) && hand_card.counter == 0)
        || (state.board.len() <= 5
            && !board_has_eot
            && h_spell.spell_target == SpellTarget::Minion
            && spells::is_stat_giving_tavern_spell(spell_id))
    {
        return legal.into_iter().max_by_key(|&i| heuristic_prio(&state.board[i]));
    }

    // Deduplicate targets by `(tribe, kw_mask, is_golden, extra_dr_len, card_id)` keeping the
    // highest-priority representative per distinct profile, then empirically pick the target that
    // maximizes post-cast `board_and_aura_value` (+ End-of-Turn gain when the board has EoT
    // scalers, automatically directing keyword spells like `Fortify`, `Methodical Madness`, and
    // `Hog Watcher` Blood Gems onto keyword-scaling EoT units like `Earthsong Shaman`).
    let mut reps: Vec<(usize, (Tribe, u8, bool, usize, CardId))> = Vec::with_capacity(legal.len());
    for &i in &legal {
        let u = &state.board[i];
        let kw_mask = u8::from(u.divine_shield)
            | (u8::from(u.reborn) << 1)
            | (u8::from(u.windfury) << 2)
            | (u8::from(u.taunt) << 3)
            | (u8::from(u.venomous) << 4)
            | (u8::from(u.resilient) << 5)
            | (u8::from(u.stealth) << 6);
        let sig = (u.tribe, kw_mask, u.is_golden, u.extra_deathrattles.len(), u.card_id);
        if let Some(slot) = reps.iter_mut().find(|(_, s)| *s == sig) {
            if heuristic_prio(u) > heuristic_prio(&state.board[slot.0]) {
                slot.0 = i;
            }
        } else {
            reps.push((i, sig));
        }
    }
    if reps.is_empty() {
        return None;
    }

    let before_val = board_and_aura_value(state, state.board.len());
    let (kw_before, _) = count_core_bonus_keywords(state, state.board.len());
    let mut base_eot_cache: Option<f64> = None;
    let mut before_cids: Vec<CardId> = state.board.iter().map(|u| u.card_id).collect();
    before_cids.sort_unstable();
    let mut best_pos = reps[0].0;
    let mut best_val = f64::NEG_INFINITY;
    let mut best_prio = i32::MIN;

    for &(pos, _) in &reps {
        let mut t_state = state.clone();
        let mut t_pool = pool.clone();
        let mut t_rng = rng.clone();
        let act = TavernAction::Play {
            hand_index,
            board_pos: pos,
        };
        if !t_state.is_legal(&act) || t_state.step(act, &mut t_pool, &mut t_rng).is_err() {
            continue;
        }
        let mut after_cids: Vec<CardId> = t_state.board.iter().map(|u| u.card_id).collect();
        after_cids.sort_unstable();
        let preserved = before_cids.iter().all(|cid| after_cids.contains(cid))
            && t_state.board.len() >= state.board.len();
        let mut val = board_and_aura_value(&t_state, t_state.board.len())
            + if preserved { 0.0 } else { -1e9 };
        if preserved && board_has_eot {
            let (kw_after, _) = count_core_bonus_keywords(&t_state, t_state.board.len());
            if kw_after > kw_before {
                let base_eot = *base_eot_cache.get_or_insert_with(|| {
                    measure_eot_delta(state, state.board.len(), pool, 0xE07_59E1_1234_5678)
                });
                let after_eot = measure_eot_delta(
                    &t_state,
                    t_state.board.len(),
                    &t_pool,
                    0xE07_59E1_1234_5678,
                );
                val += (after_eot - base_eot).max(0.0);
            }
        }
        let prio = heuristic_prio(&state.board[pos]);
        if val > best_val + 1e-6 || ((val - best_val).abs() <= 1e-6 && prio > best_prio) {
            best_val = val;
            best_prio = prio;
            best_pos = pos;
        }
    }
    // Never cast a harmful spell (e.g. `Perfect Vision` resetting a huge unit to 20/20, or
    // `Channel the Devourer`) onto a friendly minion; let `cast_hand_spell` fall back to shop.
    if best_val < before_val - 1.0 {
        return None;
    }
    Some(best_pos)
}

/// Resolve all pending Discover / Choose One prompts deterministically.
pub fn drain_discovers(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    for _ in 0..48 {
        let Some(ref opts) = state.discover_pending else {
            break;
        };
        if opts.is_empty() {
            break;
        }
        let pick = if opts.len() == 2 && opts.iter().all(|u| u.is_spell) {
            // Choose One: empirically evaluate both options on tiny clones and pick the higher
            // board/aura value, while never picking an option that destroys/transforms a core unit.
            let mut before_cids: Vec<CardId> = state.board.iter().map(|u| u.card_id).collect();
            before_cids.sort_unstable();
            let eval_opt = |opt_idx: usize| -> f64 {
                let mut t_state = state.clone();
                let mut t_pool = pool.clone();
                let mut t_rng = rng.clone();
                let act = TavernAction::ChooseDiscover {
                    option_index: opt_idx,
                };
                if t_state.is_legal(&act) {
                    let _ = t_state.step(act, &mut t_pool, &mut t_rng);
                }
                let mut after_cids: Vec<CardId> =
                    t_state.board.iter().map(|u| u.card_id).collect();
                after_cids.sort_unstable();
                let preserved = before_cids.iter().all(|cid| after_cids.contains(cid))
                    && t_state.board.len() >= state.board.len();
                let penalty = if preserved { 0.0 } else { -1e9 };
                board_and_aura_value(&t_state, t_state.board.len()) + penalty
            };
            let v0 = eval_opt(0);
            let v1 = eval_opt(1);
            if v1 > v0 + 1e-6 {
                1
            } else {
                0
            }
        } else {
            opts.iter()
                .enumerate()
                .max_by_key(|(_, u)| {
                    let mut score = (u.tavern_tier as i32) * 10 + u.attack + u.health;
                    if u.is_spell {
                        score += 12;
                    }
                    if state
                        .board
                        .iter()
                        .any(|b| b.tribe != Tribe::None && b.tribe.matches(u.tribe))
                    {
                        score += 15;
                    }
                    score
                })
                .map(|(i, _)| i)
                .unwrap_or(0)
        };
        let act = TavernAction::ChooseDiscover { option_index: pick };
        if state.is_legal(&act) {
            let _ = state.step(act, pool, rng);
        } else {
            break;
        }
    }
}

/// Sell any non-core flex/token minions (`board_pos >= core_len`) and play/cycle free generated
/// cards (e.g. Tavern Coins, Blood Gems, Water Droplets from `Sellemental`).
pub fn cleanup_flex_and_generated_hand(
    state: &mut TavernState,
    core_len: usize,
    hand_floor: usize,
    keep_leftmost_tavern_spell: bool,
    max_keep_hand_minions: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    for _ in 0..10 {
        drain_discovers(state, pool, rng);

        // 1. Sell any minion occupying flex slots (`>= core_len`).
        if state.board.len() > core_len {
            let pos = state.board.len() - 1;
            let sell = TavernAction::Sell { board_pos: pos };
            if state.is_legal(&sell) && state.step(sell, pool, rng).is_ok() {
                continue;
            }
        }

        // 2. Play/cast newly generated cards in hand above `hand_floor`.
        let protected_spell_idx = if keep_leftmost_tavern_spell {
            state
                .hand
                .iter()
                .position(|c| c.is_spell && spells::is_tavern_spell(c.card_id))
        } else {
            None
        };
        let mut protected_hand_minions: Vec<usize> = Vec::with_capacity(max_keep_hand_minions);
        if max_keep_hand_minions > 0 {
            for (i, c) in state.hand.iter().enumerate() {
                if !c.is_spell && is_hand_resident_card(c.card_id) {
                    protected_hand_minions.push(i);
                    if protected_hand_minions.len() >= max_keep_hand_minions {
                        break;
                    }
                }
            }
        }
        let mut acted = false;
        let floor = hand_floor.min(state.hand.len());
        for idx in (floor..state.hand.len()).rev() {
            if Some(idx) == protected_spell_idx || protected_hand_minions.contains(&idx) {
                continue;
            }
            let card = &state.hand[idx];
            if card.unplayable || card.is_locked() {
                continue;
            }
            if card.is_spell {
                if cast_hand_spell(state, idx, pool, rng) {
                    acted = true;
                    break;
                }
            } else if state.board.len() < 7 {
                // Skip playing if it would accidentally triple a core board unit.
                let cid = card.card_id;
                let plain_on_core = state.board[..core_len.min(state.board.len())]
                    .iter()
                    .filter(|u| !u.is_golden && u.card_id == cid)
                    .count();
                if plain_on_core >= 2 {
                    continue;
                }
                let pos = state.board.len();
                let play = TavernAction::Play {
                    hand_index: idx,
                    board_pos: pos,
                };
                if state.is_legal(&play) && state.step(play, pool, rng).is_ok() {
                    acted = true;
                    break;
                }
            }
        }
        if !acted {
            break;
        }
    }
    // Final flex-slot sweep in case the last generated minion sits on board.
    while state.board.len() > core_len {
        let pos = state.board.len() - 1;
        let sell = TavernAction::Sell { board_pos: pos };
        if !state.is_legal(&sell) || state.step(sell, pool, rng).is_err() {
            break;
        }
        drain_discovers(state, pool, rng);
    }
}

/// Closed-form optimal stopping / threshold solver over probed cycle cards given `turn_gold` and
/// an APM cap (`max_apm_actions`).
pub fn solve_turn_cycle_plan(
    mut probed: Vec<ProbedCycle>,
    turn_gold: f64,
    max_apm_actions: usize,
) -> CyclePlan {
    if probed.is_empty() || turn_gold <= 0.0 || max_apm_actions == 0 {
        return CyclePlan::default();
    }

    // Sort strictly gold-positive economy enablers first (so they always fund extra refreshes even
    // on huge late-game boards), then descending by marginal value per effective gold spent.
    probed.sort_by(|a, b| {
        let a_gold_pos = a.net_gold_cost < -0.01 && a.marginal_value >= -0.05;
        let b_gold_pos = b.net_gold_cost < -0.01 && b.marginal_value >= -0.05;
        b_gold_pos
            .cmp(&a_gold_pos)
            .then_with(|| {
                if a_gold_pos {
                    let sa = a.marginal_value - a.net_gold_cost * 25.0;
                    let sb = b.marginal_value - b.net_gold_cost * 25.0;
                    sb.total_cmp(&sa)
                } else {
                    let eff_a = a.marginal_value / a.net_gold_cost.max(0.25);
                    let eff_b = b.marginal_value / b.net_gold_cost.max(0.25);
                    eff_b.total_cmp(&eff_a)
                }
            })
            .then_with(|| a.unit.card_id.cmp(&b.unit.card_id))
    });

    let refresh_cost = 1.0f64;
    // Allow escape-velocity (infinite-gold) builds enough refreshes to reach `max_apm_actions`
    // even when their selective buy list hits < 1.0 times per shop.
    let max_refreshes = (max_apm_actions as f64 * 2.5).max(35.0);
    let apm_cap = max_apm_actions as f64;

    let mut best_k = 0usize;
    let mut best_growth = 0.0f64;
    let mut best_shops = 0.0f64;

    let mut hits_per_roll = 0.0f64;
    let mut cost_per_roll = 0.0f64;
    let mut gain_per_roll = 0.0f64;

    for (idx, item) in probed.iter().enumerate() {
        hits_per_roll += item.expected_per_roll;
        cost_per_roll += item.expected_per_roll * item.net_gold_cost;
        gain_per_roll += item.expected_per_roll * item.marginal_value;

        if hits_per_roll <= 1e-9 || gain_per_roll <= 0.0 {
            continue;
        }

        // 1 free initial shop + R paid refreshes:
        // Total gold spent = cost_per_roll + R * (refresh_cost + cost_per_roll) <= turn_gold.
        let per_refresh_total = refresh_cost + cost_per_roll;
        let refreshes = if per_refresh_total <= 0.05 {
            max_refreshes
        } else {
            ((turn_gold - cost_per_roll).max(0.0) / per_refresh_total).clamp(0.0, max_refreshes)
        };

        let mut shops_seen = 1.0 + refreshes;
        // If even the first free shop exceeds `turn_gold` on average, scale down to affordable fraction.
        if cost_per_roll > turn_gold && cost_per_roll > 1e-6 {
            shops_seen = (turn_gold / cost_per_roll).clamp(0.0, 1.0);
        }
        // Apply realistic APM action cap.
        let max_shops_by_apm = apm_cap / hits_per_roll;
        if shops_seen > max_shops_by_apm {
            shops_seen = max_shops_by_apm;
        }

        let total_growth = shops_seen * gain_per_roll;
        if total_growth > best_growth + 1e-9 {
            best_growth = total_growth;
            best_k = idx + 1;
            best_shops = shops_seen;
        }
    }

    if best_k == 0 {
        return CyclePlan::default();
    }

    let mut selected = Vec::with_capacity(best_k);
    let mut total_plays = 0.0f64;
    let mut spell_plays = 0.0f64;
    for item in probed.into_iter().take(best_k) {
        let plays = best_shops * item.expected_per_roll;
        total_plays += plays;
        if item.is_spell {
            spell_plays += plays;
        }
        selected.push((item, plays));
    }

    CyclePlan {
        selected,
        expected_plays_per_turn: total_plays,
        expected_refreshes_per_turn: (best_shops - 1.0).max(0.0),
        expected_turn_growth: best_growth,
        spell_share: if total_plays > 1e-6 {
            spell_plays / total_plays
        } else {
            0.0
        },
    }
}

/// Convert a continuous `CyclePlan` into a concrete deterministic sequence of cycle actions to
/// execute inside simulated Turn `turn_offset` (`1..=K`).
///
/// Uses **1D stratified midpoint quantile sampling** over the residual probability CDF (sorted by
/// `marginal_value` and phase-shifted across turns) so rare high-roll cards (`expected = 0.11/turn`)
/// are NOT selected every turn—preserving the exact analytical tier/spell probability distribution
/// with zero jackpot bias and zero RNG variance.
pub fn materialize_turn_schedule(
    plan: &CyclePlan,
    max_apm_actions: usize,
    turn_offset: u32,
) -> Vec<ProbedCycle> {
    if plan.selected.is_empty() || max_apm_actions == 0 {
        return Vec::new();
    }
    let total_target = plan
        .expected_plays_per_turn
        .round()
        .clamp(0.0, max_apm_actions as f64) as usize;
    if total_target == 0 {
        return Vec::new();
    }

    let mut schedule = Vec::with_capacity(total_target);
    let mut residuals: Vec<(usize, f64, f64)> = Vec::with_capacity(plan.selected.len());
    let mut residual_sum = 0.0f64;

    // 1. Assign guaranteed integer plays (`floor(expected)`).
    for (i, (p, expected)) in plan.selected.iter().enumerate() {
        let mut base = expected.floor().max(0.0) as usize;
        if p.exec_kind == CycleExecutionKind::KeepInHand {
            base = base.min(1);
        }
        for _ in 0..base {
            if schedule.len() < total_target {
                schedule.push(p.clone());
            }
        }
        let frac = (expected - (base as f64)).max(0.0);
        if frac > 1e-9 {
            residuals.push((i, frac, p.marginal_value));
            residual_sum += frac;
        }
    }

    // 2. Stratified midpoint quantile sampling across the value-sorted residual CDF.
    let remaining = total_target.saturating_sub(schedule.len());
    if remaining > 0 && residual_sum > 1e-9 {
        residuals.sort_by(|a, b| {
            b.2.total_cmp(&a.2)
                .then_with(|| a.0.cmp(&b.0))
        });

        // Low-discrepancy phase shift across turns (golden-ratio conjugate mod 1) so Turn +1..+K
        // sweep evenly across the residual distribution without repeating the same quantile.
        let phase = ((turn_offset.saturating_sub(1) as f64) * 0.618_033_988_75).fract();
        for k in 0..remaining {
            let u = ((k as f64 + 0.5 + phase) / (remaining as f64)).fract();
            let target_mass = u * residual_sum;
            let mut acc = 0.0f64;
            let mut picked_idx = residuals.last().unwrap().0;
            for &(orig_i, frac, _) in &residuals {
                acc += frac;
                if acc >= target_mass {
                    picked_idx = orig_i;
                    break;
                }
            }
            schedule.push(plan.selected[picked_idx].0.clone());
        }
    }

    // Execute gold-positive / gold-neutral economy plays first in the turn so their generated
    // gold funds subsequent paid refreshes and high-value buys.
    schedule.sort_by(|a, b| {
        let a_econ = a.net_gold_cost <= 0.0;
        let b_econ = b.net_gold_cost <= 0.0;
        b_econ
            .cmp(&a_econ)
            .then_with(|| {
                if a_econ {
                    a.net_gold_cost
                        .total_cmp(&b.net_gold_cost)
                        .then_with(|| b.marginal_value.total_cmp(&a.marginal_value))
                } else {
                    let eff_a = a.marginal_value / a.net_gold_cost.max(0.25);
                    let eff_b = b.marginal_value / b.net_gold_cost.max(0.25);
                    eff_b.total_cmp(&eff_a)
                }
            })
            .then_with(|| a.unit.card_id.cmp(&b.unit.card_id))
    });

    schedule
}
