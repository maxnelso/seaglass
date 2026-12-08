//! Active card pool construction, exact closed-form shop probabilities, and hook-based role indexing.

use std::collections::{BTreeMap, HashMap};

use seaglass::cards::hooks::{CardFlags, Passive, SpellTarget};
use seaglass::cards::spells::{
    is_pool_tavern_spell, is_stat_giving_tavern_spell, spells_up_to_tier,
};
use seaglass::cards::{self, CardTemplate};
use seaglass::game::in_lobby;
use seaglass::model::{LOBBY_TRIBES, SINGLE_TRIBES};
use seaglass::timewarp;
use seaglass::{
    base_copies_for_tier, full_catalog, shop_capacity, CardId, CardPool, Rng, Tribe, Unit,
};

use crate::build_finder::CardSetSpec;

/// Static mechanical role profile of a minion template inferred purely from `seaglass::cards::hooks`.
#[derive(Clone, Debug)]
pub struct CardRole {
    pub card_id: CardId,
    pub tavern_tier: u32,
    pub tribe: Tribe,
    pub is_multiplier: bool,
    pub is_non_stacking_multiplier: bool,
    pub has_tavern_scaler: bool,
    pub has_eot: bool,
    pub has_combat_scaler: bool,
    pub has_deathrattle_or_summon: bool,
    pub has_battlecry: bool,
    pub has_activate_hand_discard: bool,
    pub is_magnetic: bool,
    pub has_combat_keywords: bool,
    pub has_any_hook: bool,
}

/// Prepared card pool and closed-form shop probability tables for one build-finder run.
#[derive(Clone, Debug)]
pub struct PoolModel {
    pub description: String,
    pub lobby_tribes: Vec<Tribe>,
    /// All active minion templates in the shared `CardPool` (used for pool draws & cycle probing).
    pub minions: Vec<CardTemplate>,
    /// Map from `CardId` -> index in `self.minions`.
    pub minion_idx: HashMap<CardId, usize>,
    /// Indices into `self.minions` eligible as core board pieces (dominated vanilla filler pruned).
    pub core_candidate_indices: Vec<usize>,
    /// Indices into `self.minions` that act as global force multipliers (`Brann`, `Titus`, `Drakkari`, etc.).
    pub multiplier_indices: Vec<usize>,
    /// Static mechanical roles parallel to `self.minions`.
    pub roles: Vec<CardRole>,
    /// Pool Tavern spells available up to `self.max_tier`.
    pub spells: Vec<Unit>,
    /// Pre-built `CardPool` sharing one `Arc<[CardTemplate]>` so `make_card_pool` avoids cloning
    /// hundreds of `CardTemplate` strings on every rollout.
    base_card_pool: CardPool,
    /// Pre-instantiated minion `Unit`s parallel to `self.minions` (avoids per-probe `String` allocs).
    pub minion_units: Vec<Unit>,
    /// Indices into `self.minions` for Magnetic minions (`tavern_tier <= shop_tier`).
    pub magnetic_indices: Vec<usize>,
    /// Pre-bucketed `(rep_idx, member_indices)` for `Fast`-mode minion cycle probing.
    pub fast_minion_groups: Vec<(usize, Vec<usize>)>,
    /// Pre-bucketed `(spell_idx, summed_prob_mass)` for `Fast`-mode spell cycle probing.
    pub fast_spell_entries: Vec<(usize, f64)>,
    /// Highest tier present in `self.minions` (clamped to `1..=6` for shop capacity / Tavern tier).
    pub shop_tier: u32,
    /// Highest tier eligible in Bob's shop/spell pool (`7` when `--tier7` is enabled, else `shop_tier`).
    pub max_pool_tier: u32,
    pub max_card_tier: u32,
    pub include_tier7: bool,
    pub include_timewarp: bool,
    /// Parallel to `self.minions`: `true` for Timewarped minions (eligible as core warband cards
    /// under Chronum budget, but NEVER rolled in Bob's Tavern shop).
    pub is_timewarp: Vec<bool>,
    /// Timewarp metadata `(is_major, chronum_cost)` for O(1) legality checks.
    pub timewarp_info: HashMap<CardId, (bool, u32)>,
    /// Total initial copies in the pool across all non-Timewarp minions with `tavern_tier <= max_pool_tier`.
    pub total_initial_copies: u32,
}

fn timewarp_eligible_for_lobby(cid: CardId, lobby: Option<&[Tribe]>) -> bool {
    let Some(data) = timewarp::data(cid) else {
        return false;
    };
    if data.is_spell || data.duos_only || data.assoc_tribes == [Tribe::Naga] {
        return false;
    }
    match lobby {
        None => true,
        Some(chosen) => {
            data.assoc_tribes.is_empty()
                || data.assoc_tribes.iter().any(|t| chosen.contains(t))
        }
    }
}

impl PoolModel {
    pub fn from_spec(
        spec: &CardSetSpec,
        include_tier7_flag: bool,
        include_timewarp_flag: bool,
    ) -> Result<Self, String> {
        let mut include_tier7 = include_tier7_flag;
        let include_timewarp = include_timewarp_flag;
        let all_solo = full_catalog();
        let all_timewarp = timewarp::minion_templates();

        let (mut description, lobby_tribes, mut minions): (String, Vec<Tribe>, Vec<CardTemplate>) =
            match spec {
                CardSetSpec::Tribes(tribes) => {
                    if tribes.is_empty() {
                        return Err("at least one tribe must be specified".to_string());
                    }
                    let mut chosen: Vec<Tribe> = Vec::new();
                    for &t in tribes {
                        if !chosen.contains(&t) {
                            chosen.push(t);
                        }
                    }
                    let mut filtered: Vec<CardTemplate> = all_solo
                        .into_iter()
                        .filter(|t| {
                            (include_tier7 || t.tavern_tier <= 6) && in_lobby(t.tribe, &chosen)
                        })
                        .collect();
                    if include_timewarp {
                        filtered.extend(
                            all_timewarp
                                .iter()
                                .filter(|t| timewarp_eligible_for_lobby(t.card_id, Some(&chosen)))
                                .cloned(),
                        );
                    }
                    let names: Vec<&str> = chosen.iter().map(|t| t.as_str()).collect();
                    (format!("Tribe lobby ({})", names.join(", ")), chosen, filtered)
                }
                CardSetSpec::RandomFiveTribes { seed } => {
                    let mut rng = Rng::new(*seed ^ 0x5EA6_1A55_B01D_F1AD);
                    let mut bag: Vec<Tribe> = LOBBY_TRIBES.to_vec();
                    let mut chosen = Vec::with_capacity(5);
                    for _ in 0..5.min(bag.len()) {
                        let pick = rng.below(bag.len());
                        chosen.push(bag.remove(pick));
                    }
                    let mut filtered: Vec<CardTemplate> = all_solo
                        .into_iter()
                        .filter(|t| {
                            (include_tier7 || t.tavern_tier <= 6) && in_lobby(t.tribe, &chosen)
                        })
                        .collect();
                    if include_timewarp {
                        filtered.extend(
                            all_timewarp
                                .iter()
                                .filter(|t| timewarp_eligible_for_lobby(t.card_id, Some(&chosen)))
                                .cloned(),
                        );
                    }
                    let names: Vec<&str> = chosen.iter().map(|t| t.as_str()).collect();
                    (
                        format!("Random 5-tribe lobby [seed={seed}] ({})", names.join(", ")),
                        chosen,
                        filtered,
                    )
                }
                CardSetSpec::CustomCards(queries) => {
                    if queries.is_empty() {
                        return Err("custom card list is empty".to_string());
                    }
                    let mut matched = Vec::new();
                    let mut seen_ids = Vec::new();
                    for q in queries {
                        let trimmed = q.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let found = if let Ok(id) = trimmed.parse::<CardId>() {
                            all_solo
                                .iter()
                                .find(|t| t.card_id == id)
                                .or_else(|| all_timewarp.iter().find(|t| t.card_id == id))
                        } else {
                            let low = trimmed.to_ascii_lowercase();
                            all_solo
                                .iter()
                                .find(|t| t.name.to_ascii_lowercase() == low)
                                .or_else(|| {
                                    all_timewarp
                                        .iter()
                                        .find(|t| t.name.to_ascii_lowercase() == low)
                                })
                                .or_else(|| {
                                    all_solo
                                        .iter()
                                        .find(|t| t.name.to_ascii_lowercase().contains(&low))
                                })
                                .or_else(|| {
                                    all_timewarp
                                        .iter()
                                        .find(|t| t.name.to_ascii_lowercase().contains(&low))
                                })
                        };
                        match found {
                            Some(tmpl) => {
                                if !seen_ids.contains(&tmpl.card_id) {
                                    seen_ids.push(tmpl.card_id);
                                    matched.push(tmpl.clone());
                                }
                            }
                            None => {
                                return Err(format!(
                                    "unknown card in custom set: '{trimmed}'"
                                ));
                            }
                        }
                    }
                    if matched.is_empty() {
                        return Err("no cards matched custom card list".to_string());
                    }
                    let mut present_tribes = Vec::new();
                    for t in &matched {
                        for &s in &LOBBY_TRIBES {
                            if t.tribe.has_single(s) && !present_tribes.contains(&s) {
                                present_tribes.push(s);
                            }
                        }
                    }
                    (
                        format!("Custom card set ({} minions)", matched.len()),
                        present_tribes,
                        matched,
                    )
                }
                CardSetSpec::FullCatalog {
                    include_tier7: spec_t7,
                } => {
                    include_tier7 = include_tier7 || *spec_t7;
                    let mut filtered: Vec<CardTemplate> = all_solo
                        .into_iter()
                        .filter(|t| include_tier7 || t.tavern_tier <= 6)
                        .collect();
                    if include_timewarp {
                        filtered.extend(
                            all_timewarp
                                .iter()
                                .filter(|t| timewarp_eligible_for_lobby(t.card_id, None))
                                .cloned(),
                        );
                    }
                    let desc = if include_tier7 {
                        "Full active Solo catalog (Tiers 1-7)".to_string()
                    } else {
                        "Full active Solo catalog (Tiers 1-6)".to_string()
                    };
                    (desc, LOBBY_TRIBES.to_vec(), filtered)
                }
            };

        if minions.is_empty() {
            return Err("resulting minion pool is empty".to_string());
        }

        // Deduplicate by `card_id` preserving insertion order.
        let mut dedup_ids: Vec<CardId> = Vec::with_capacity(minions.len());
        minions.retain(|t| {
            if dedup_ids.contains(&t.card_id) {
                false
            } else {
                dedup_ids.push(t.card_id);
                true
            }
        });

        let mut is_timewarp = Vec::with_capacity(minions.len());
        let mut timewarp_info: HashMap<CardId, (bool, u32)> = HashMap::new();
        let mut tw_count = 0usize;
        for tmpl in &minions {
            if let Some(tw) = timewarp::data(tmpl.card_id) {
                is_timewarp.push(true);
                timewarp_info.insert(tmpl.card_id, (tw.major, tw.chronum_cost));
                tw_count += 1;
            } else {
                is_timewarp.push(false);
            }
        }
        if include_tier7 && !description.contains("1-7") {
            description.push_str(" + Tier 7");
        }
        if tw_count > 0 {
            description.push_str(&format!(" + {tw_count} Timewarped"));
        }

        let max_card_tier = minions
            .iter()
            .map(|t| t.tavern_tier)
            .max()
            .unwrap_or(6)
            .clamp(1, 7);
        let shop_tier = max_card_tier.clamp(1, 6);
        let max_pool_tier = if include_tier7 || max_card_tier >= 7 {
            7
        } else {
            shop_tier
        };

        let mut minion_idx = HashMap::with_capacity(minions.len());
        let mut roles = Vec::with_capacity(minions.len());
        for (idx, tmpl) in minions.iter().enumerate() {
            minion_idx.insert(tmpl.card_id, idx);
            roles.push(classify_template(tmpl));
        }

        let spells: Vec<Unit> = spells_up_to_tier(max_pool_tier)
            .into_iter()
            .filter(|s| is_pool_tavern_spell(s.card_id))
            .collect();

        let total_initial_copies: u32 = minions
            .iter()
            .enumerate()
            .filter(|&(i, t)| !is_timewarp[i] && t.tavern_tier <= max_pool_tier)
            .map(|(_, t)| base_copies_for_tier(t.tavern_tier))
            .sum();

        let core_candidate_indices = select_core_candidates(&minions, &roles);
        let multiplier_indices: Vec<usize> = roles
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_multiplier)
            .map(|(i, _)| i)
            .collect();

        // Bob's Tavern shop `CardPool` contains ONLY non-Timewarp pool minions (Timewarped minions
        // can never be rolled from Bob's shop).
        let shop_minions: Vec<CardTemplate> = minions
            .iter()
            .enumerate()
            .filter(|&(i, _)| !is_timewarp[i])
            .map(|(_, t)| t.clone())
            .collect();
        let base_card_pool = CardPool::new(if shop_minions.is_empty() {
            minions.clone()
        } else {
            shop_minions
        });
        let minion_units: Vec<Unit> = minions
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut u = t.instantiate();
                if is_timewarp[i] {
                    u.not_from_pool = true;
                }
                u
            })
            .collect();
        let magnetic_indices: Vec<usize> = minions
            .iter()
            .enumerate()
            .filter(|&(i, t)| !is_timewarp[i] && t.magnetic && t.tavern_tier <= max_pool_tier)
            .map(|(i, _)| i)
            .collect();

        // Precompute `Fast`-mode minion probe buckets once (shop-eligible non-Timewarp minions only).
        let shop_eligible_count = is_timewarp.iter().filter(|&&tw| !tw).count();
        let fast_minion_groups: Vec<(usize, Vec<usize>)> = if shop_eligible_count <= 55 {
            (0..minions.len())
                .filter(|&i| !is_timewarp[i] && minions[i].tavern_tier <= max_pool_tier)
                .map(|i| (i, vec![i]))
                .collect()
        } else {
            let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
            let mut buckets: HashMap<(Tribe, bool, bool, bool), (usize, Vec<usize>, i32)> =
                HashMap::new();
            for (i, tmpl) in minions.iter().enumerate() {
                if is_timewarp[i] || tmpl.tavern_tier > max_pool_tier {
                    continue;
                }
                let h = &tmpl.hooks;
                let special = h.battlecry.is_some()
                    || h.choose_one.is_some()
                    || h.sell.is_some()
                    || h.obtained.is_some()
                    || h.spellcraft.is_some()
                    || h.activate.is_some()
                    || h.combat_copies_from_hand.is_some()
                    || h.after_friendly_play_in_hand.is_some()
                    || tmpl.magnetic
                    || h.flags.contains(CardFlags::COSTS_TWO);
                if special {
                    groups.push((i, vec![i]));
                    continue;
                }
                let key = (
                    tmpl.tribe,
                    h.battlecry.is_some() || h.choose_one.is_some(),
                    h.sell.is_some(),
                    tmpl.magnetic,
                );
                let priority = (tmpl.tavern_tier as i32) * 10 + tmpl.attack + tmpl.health;
                buckets
                    .entry(key)
                    .and_modify(|(rep_idx, members, best_prio)| {
                        members.push(i);
                        if priority > *best_prio {
                            *rep_idx = i;
                            *best_prio = priority;
                        }
                    })
                    .or_insert_with(|| (i, vec![i], priority));
            }
            for (_, (rep_idx, members, _)) in buckets {
                groups.push((rep_idx, members));
            }
            groups.sort_by_key(|(rep_idx, _)| *rep_idx);
            groups
        };

        let spell_prob = if spells.is_empty() {
            0.0
        } else {
            1.0 / (spells.len() as f64)
        };
        let fast_spell_entries: Vec<(usize, f64)> = if spells.len() <= 45 {
            (0..spells.len()).map(|i| (i, spell_prob)).collect()
        } else {
            let mut out: Vec<(usize, f64)> = Vec::new();
            let mut buckets: HashMap<u32, (usize, f64)> = HashMap::new();
            for (i, s) in spells.iter().enumerate() {
                let is_board_targeted = matches!(
                    cards::hooks(s.card_id).spell_target,
                    SpellTarget::Minion
                        | SpellTarget::Friendly
                        | SpellTarget::FriendlyTribe(_)
                        | SpellTarget::FriendlyTyped
                );
                if s.spell_cost <= 2 || is_stat_giving_tavern_spell(s.card_id) || is_board_targeted
                {
                    out.push((i, spell_prob));
                } else {
                    buckets
                        .entry(s.spell_cost)
                        .and_modify(|(_, sum_p)| *sum_p += spell_prob)
                        .or_insert((i, spell_prob));
                }
            }
            for (_, pair) in buckets {
                out.push(pair);
            }
            out.sort_by_key(|&(i, _)| spells[i].card_id);
            out
        };

        Ok(Self {
            description,
            lobby_tribes,
            minions,
            minion_idx,
            core_candidate_indices,
            multiplier_indices,
            roles,
            spells,
            base_card_pool,
            minion_units,
            magnetic_indices,
            fast_minion_groups,
            fast_spell_entries,
            shop_tier,
            max_pool_tier,
            max_card_tier,
            include_tier7,
            include_timewarp: include_timewarp || tw_count > 0,
            is_timewarp,
            timewarp_info,
            total_initial_copies,
        })
    }

    /// True when `card_id` is a Timewarped minion (outside Bob's shop pool).
    #[inline]
    pub fn is_timewarp_card(&self, card_id: CardId) -> bool {
        self.timewarp_info.contains_key(&card_id)
    }

    /// Construct a fresh `CardPool` matching this pool model with board copies already deducted.
    pub fn make_card_pool(&self, board: &[Unit]) -> CardPool {
        let mut pool = self.base_card_pool.clone();
        for u in board {
            if !self.is_timewarp_card(u.card_id) {
                pool.take_unit(u);
            }
        }
        pool
    }

    /// Total remaining minion copies in the shop pool (with `board` copies deducted).
    pub fn total_remaining_copies(&self, board: &[Unit]) -> u32 {
        let total_held: u32 = board
            .iter()
            .filter(|u| {
                !self.is_timewarp_card(u.card_id)
                    && self
                        .template(u.card_id)
                        .is_some_and(|t| t.tavern_tier <= self.max_pool_tier)
            })
            .map(Unit::pool_copies)
            .sum();
        self.total_initial_copies.saturating_sub(total_held).max(1)
    }

    /// Fast O(1) expected appearances per roll for `self.minions[idx]` given precomputed `total_rem`.
    #[inline]
    pub fn expected_minion_per_roll_idx(&self, idx: usize, board: &[Unit], total_rem: u32) -> f64 {
        if self.is_timewarp[idx] {
            return 0.0;
        }
        let tmpl = &self.minions[idx];
        if tmpl.tavern_tier > self.max_pool_tier {
            return 0.0;
        }
        let cid = tmpl.card_id;
        let held_target: u32 = board
            .iter()
            .filter(|u| u.card_id == cid)
            .map(Unit::pool_copies)
            .sum();
        let rem_target = base_copies_for_tier(tmpl.tavern_tier).saturating_sub(held_target);
        if rem_target == 0 {
            return 0.0;
        }
        let slots = shop_capacity(self.shop_tier) as f64;
        slots * (rem_target as f64) / (total_rem as f64)
    }

    /// Minimal set of lobby tribes required for every minion in `board_key` to legally appear in a
    /// Battlegrounds lobby (single-tribe minions first, then dual-tribe minions picking an already
    /// required tribe when possible; neutral `Tribe::None` and `Tribe::All` require 0 tribes;
    /// Timewarped cards use their authoritative `assoc_tribes`).
    pub fn required_tribes(&self, board_key: &[CardId]) -> Vec<Tribe> {
        let mut required: Vec<Tribe> = Vec::new();
        let mut dual_candidates: Vec<Vec<Tribe>> = Vec::new();

        for &cid in board_key {
            if let Some(tw) = timewarp::data(cid) {
                let matching: Vec<Tribe> = tw
                    .assoc_tribes
                    .iter()
                    .copied()
                    .filter(|t| self.lobby_tribes.contains(t))
                    .collect();
                if matching.len() == 1 {
                    if !required.contains(&matching[0]) {
                        required.push(matching[0]);
                    }
                } else if matching.len() > 1 {
                    dual_candidates.push(matching);
                }
                continue;
            }
            let Some(tmpl) = self.template(cid) else {
                continue;
            };
            if tmpl.tribe == Tribe::None || tmpl.tribe == Tribe::All {
                continue;
            }
            let matching: Vec<Tribe> = self
                .lobby_tribes
                .iter()
                .copied()
                .filter(|&lt| tmpl.tribe.has_single(lt))
                .collect();
            if matching.len() == 1 {
                if !required.contains(&matching[0]) {
                    required.push(matching[0]);
                }
            } else if matching.len() >= 2 {
                dual_candidates.push(matching);
            }
        }

        // Satisfy any dual-tribe minions not yet covered by picking the tribe that covers the most
        // remaining uncovered dual-tribe minions (breaking ties deterministically by lobby order).
        for matching in &dual_candidates {
            if matching.iter().any(|t| required.contains(t)) {
                continue;
            }
            let best = matching
                .iter()
                .copied()
                .max_by_key(|&t| {
                    let cov = dual_candidates
                        .iter()
                        .filter(|m| !m.iter().any(|r| required.contains(r)) && m.contains(&t))
                        .count();
                    let lobby_rank = self
                        .lobby_tribes
                        .iter()
                        .position(|&lt| lt == t)
                        .unwrap_or(usize::MAX);
                    (cov, std::cmp::Reverse(lobby_rank))
                });
            if let Some(t) = best {
                if !required.contains(&t) {
                    required.push(t);
                }
            }
        }

        required.sort_by_key(|t| {
            self.lobby_tribes
                .iter()
                .position(|lt| lt == t)
                .unwrap_or(usize::MAX)
        });
        required
    }

    /// Build a deterministic realistic 5-tribe Battlegrounds lobby containing all `required_tribes`
    /// of `board_key`, filling any remaining slots from the median-sized remaining tribes in
    /// `self.lobby_tribes` so shop density matches a typical real 5-tribe lobby (~135 minions).
    /// Returns `None` if `board_key` requires more than 5 distinct lobby tribes (illegal in BG).
    pub fn realistic_five_tribe_lobby(&self, board_key: &[CardId]) -> Option<(Vec<Tribe>, Vec<Tribe>)> {
        let required = self.required_tribes(board_key);
        if self.lobby_tribes.len() <= 5 {
            return Some((required, self.lobby_tribes.clone()));
        }
        if required.len() > 5 {
            return None;
        }

        let mut remaining: Vec<(usize, Tribe)> = self
            .lobby_tribes
            .iter()
            .copied()
            .filter(|t| !required.contains(t))
            .map(|t| {
                let cnt = self
                    .minions
                    .iter()
                    .enumerate()
                    .filter(|&(i, m)| {
                        !self.is_timewarp[i]
                            && m.tavern_tier <= self.max_pool_tier
                            && m.tribe.has_single(t)
                    })
                    .count();
                (cnt, t)
            })
            .collect();
        remaining.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.as_str().cmp(b.1.as_str())));

        let mut lobby = required.clone();
        let need = 5usize.saturating_sub(lobby.len());
        if need > 0 && !remaining.is_empty() {
            // Pick outward from the median tribe size so filler tribes represent an average lobby.
            let mid = remaining.len() / 2;
            let mut pick_order: Vec<usize> = Vec::with_capacity(remaining.len());
            pick_order.push(mid);
            for offset in 1..=remaining.len() {
                if let Some(l) = mid.checked_sub(offset) {
                    pick_order.push(l);
                }
                if mid + offset < remaining.len() {
                    pick_order.push(mid + offset);
                }
            }
            for idx in pick_order.into_iter().take(need) {
                lobby.push(remaining[idx].1);
            }
        }

        lobby.sort_by_key(|t| {
            self.lobby_tribes
                .iter()
                .position(|lt| lt == t)
                .unwrap_or(usize::MAX)
        });
        Some((required, lobby))
    }

    /// Lookup a template by `CardId`.
    pub fn template(&self, card_id: CardId) -> Option<&CardTemplate> {
        self.minion_idx.get(&card_id).map(|&i| &self.minions[i])
    }

    /// Lookup a `CardRole` by `CardId`.
    pub fn role(&self, card_id: CardId) -> Option<&CardRole> {
        self.minion_idx.get(&card_id).map(|&i| &self.roles[i])
    }

    /// Exact expected appearances of minion `card_id` on a single Tier-`shop_tier` shop roll,
    /// accounting for copies already held on `board`.
    pub fn expected_minion_per_roll(&self, card_id: CardId, board: &[Unit]) -> f64 {
        let Some(&idx) = self.minion_idx.get(&card_id) else {
            return 0.0;
        };
        let total_rem = self.total_remaining_copies(board);
        self.expected_minion_per_roll_idx(idx, board, total_rem)
    }
    /// Exact expected appearances of any single pool Tavern spell on a shop roll (`1 / |spells|`).
    pub fn expected_spell_per_roll(&self) -> f64 {
        if self.spells.is_empty() {
            0.0
        } else {
            1.0 / (self.spells.len() as f64)
        }
    }

    /// Scarcity discount factor in `(0, 1]` for hitting a Golden copy of a `tier` minion.
    pub fn golden_scarcity_factor(tier: u32) -> f64 {
        let copies = base_copies_for_tier(tier.clamp(1, 7)) as f64;
        (copies / 15.0).powf(0.35)
    }

    /// Parse a comma-separated list of lobby tribe names.
    pub fn parse_tribes(raw: &str) -> Result<Vec<Tribe>, String> {
        let mut out = Vec::new();
        for tok in raw.split(',') {
            let s = tok.trim().to_ascii_lowercase();
            if s.is_empty() {
                continue;
            }
            let tribe = match s.as_str() {
                "aberration" | "aberrations" => Tribe::Aberration,
                "beast" | "beasts" => Tribe::Beast,
                "demon" | "demons" => Tribe::Demon,
                "dragon" | "dragons" => Tribe::Dragon,
                "elemental" | "elementals" => Tribe::Elemental,
                "mech" | "mechs" => Tribe::Mech,
                "murloc" | "murlocs" => Tribe::Murloc,
                "pirate" | "pirates" => Tribe::Pirate,
                "quilboar" | "quilboars" => Tribe::Quilboar,
                "undead" => Tribe::Undead,
                _ => return Err(format!("unknown lobby tribe: '{tok}'")),
            };
            if !out.contains(&tribe) {
                out.push(tribe);
            }
        }
        if out.is_empty() {
            return Err("no tribes parsed from --tribes".to_string());
        }
        Ok(out)
    }

    /// Primary single tribe of a board (or `"menagerie"` for genuine multi-tribe warbands).
    pub fn primary_tribe_name(&self, board: &[Unit]) -> String {
        let mut non_all_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut distinct_non_all_unit_tribes: Vec<Tribe> = Vec::new();
        let mut tribal_units = 0usize;

        for u in board {
            if u.tribe == Tribe::None {
                continue;
            }
            tribal_units += 1;
            if u.tribe == Tribe::All {
                continue;
            }
            if !distinct_non_all_unit_tribes.contains(&u.tribe) {
                distinct_non_all_unit_tribes.push(u.tribe);
            }
            for &single in &SINGLE_TRIBES {
                if u.tribe.has_single(single) {
                    *non_all_counts.entry(single.as_str()).or_insert(0) += 1;
                }
            }
        }

        let menagerie_types = seaglass::types::menagerie_type_count(board);
        let best = non_all_counts.iter().max_by_key(|(_, &c)| c);
        let max_non_all = best.map(|(_, &c)| c).unwrap_or(0);

        // True Menagerie: covers >= 3 distinct types under the engine's Menagerie rule AND either
        // spans >= 3 distinct non-All minion tribes or has no dominant (>= 3) single tribe.
        if menagerie_types >= 3
            && (distinct_non_all_unit_tribes.len() >= 3 || (max_non_all <= 2 && tribal_units >= 3))
        {
            return "menagerie".to_string();
        }

        if let Some((&best_tribe, &best_cnt)) = best {
            if best_cnt >= 2 {
                return best_tribe.to_string();
            }
        }
        "menagerie".to_string()
    }
}

/// Inspect a `CardTemplate`'s engine hooks to classify its mechanical role with zero card hardcoding.
fn classify_template(tmpl: &CardTemplate) -> CardRole {
    let h = &tmpl.hooks;
    let unit = tmpl.instantiate();

    let mut is_multiplier = false;
    let mut is_non_stacking_multiplier = false;
    if let Some(passive_fn) = h.passive {
        let passives = [
            Passive::BattlecryTriggers,
            Passive::EndOfTurnTriggers,
            Passive::BountyCasts,
            Passive::TargetedSpellCasts,
            Passive::ExtraDeathrattles,
            Passive::ExtraHandBloodGemCasts,
            Passive::CombinesChooseOne,
        ];
        for p in passives {
            if passive_fn(&unit, p) > 0 {
                is_multiplier = true;
                if p.is_multiplier() {
                    is_non_stacking_multiplier = true;
                }
            }
        }
    }
    if h.spell_aura != (0, 0)
        || h.post_combat_neighbor_mult.is_some()
        || h.post_combat_board_mult.is_some()
        || h.after_friendly_rally.is_some()
        || h.start_of_combat_action.is_some()
    {
        is_multiplier = true;
    }

    let has_tavern_scaler = h.after_friendly_play.is_some()
        || h.after_friendly_battlecry.is_some()
        || h.after_friendly_choose_one.is_some()
        || h.after_friendly_magnetize.is_some()
        || h.after_friendly_sell.is_some()
        || h.spell_cast.is_some()
        || h.after_spell_cast.is_some()
        || h.after_targeted_spell.is_some()
        || h.gold_spent.is_some()
        || h.minion_bought.is_some()
        || h.after_buy.is_some()
        || h.discover.is_some()
        || h.after_friendly_discard.is_some()
        || h.card_gained.is_some()
        || h.card_added_to_hand.is_some()
        || h.hero_damage.is_some()
        || h.after_hero_damage.is_some()
        || h.after_player_refresh.is_some()
        || h.after_consume.is_some()
        || h.bonus_keyword_gained.is_some()
        || h.friendly_attack_gained_buff.is_some()
        || h.turn_start.is_some()
        || h.activate.is_some()
        || h.spellcraft.is_some()
        || h.board_buy_discount.is_some();

    let has_eot = h.end_of_turn.is_some();

    let has_combat_scaler = h.excess_summon.is_some()
        || h.post_combat.is_some()
        || h.post_combat_keep_mult.is_some()
        || h.post_combat_neighbor_mult.is_some()
        || h.post_combat_board_mult.is_some()
        || h.after_combat_survived.is_some()
        || h.friendly_death.is_some()
        || h.friendly_summon.is_some()
        || h.friendly_summon_auras.is_some()
        || h.summoned_self.is_some()
        || h.after_friendly_reborn.is_some()
        || h.friendly_divine_shield_lost.is_some()
        || h.after_friendly_divine_shield_lost.is_some()
        || h.after_friendly_divine_shield_prevented.is_some()
        || h.friendly_attack.is_some()
        || h.after_friendly_rally.is_some()
        || h.after_friendly_damage_dealt.is_some()
        || h.friendly_enemy_killed.is_some()
        || h.combat_spell_cast.is_some()
        || h.combat_bonus_keyword_gained.is_some()
        || h.combat_card_added_to_hand.is_some()
        || h.start_of_combat.is_some()
        || h.start_of_combat_action.is_some()
        || h.rally.is_some()
        || h.rally_board_ctx.is_some()
        || h.attack_kill.is_some()
        || h.damage_dealt.is_some()
        || h.damage_taken.is_some()
        || h.damage_taken_ctx.is_some()
        || h.after_attack_damage.is_some()
        || h.aura_bonus.is_some()
        || h.flags.contains(CardFlags::AVENGE);

    let has_deathrattle_or_summon = h.deathrattle.is_some() || tmpl.reborn || h.died.is_some();
    let has_battlecry = h.battlecry.is_some() || h.choose_one.is_some();
    let has_activate_hand_discard =
        h.activate.is_some() && h.activate_target == cards::ActivateTargetKind::HandCard;

    let has_combat_keywords = tmpl.divine_shield
        || tmpl.venomous
        || tmpl.reborn
        || tmpl.windfury
        || h.flags.contains(CardFlags::CLEAVE)
        || h.flags.contains(CardFlags::EXCESS_DAMAGE_TO_NEIGHBORS)
        || h.flags.contains(CardFlags::POISONOUS);

    let has_any_hook = is_multiplier
        || has_tavern_scaler
        || has_eot
        || has_combat_scaler
        || has_deathrattle_or_summon
        || has_battlecry
        || h.sell.is_some()
        || h.obtained.is_some()
        || h.play_or_magnetize.is_some()
        || h.after_friendly_play_in_hand.is_some()
        || h.combat_copies_from_hand.is_some()
        || h.discarded.is_some()
        || h.blood_gems_played.is_some()
        || h.flags.contains(CardFlags::REWINDS_HERO_DAMAGE)
        || h.flags.contains(CardFlags::HEALTH_REFRESHES);

    CardRole {
        card_id: tmpl.card_id,
        tavern_tier: tmpl.tavern_tier,
        tribe: tmpl.tribe,
        is_multiplier,
        is_non_stacking_multiplier,
        has_tavern_scaler,
        has_eot,
        has_combat_scaler,
        has_deathrattle_or_summon,
        has_battlecry,
        has_activate_hand_discard,
        is_magnetic: tmpl.magnetic,
        has_combat_keywords,
        has_any_hook,
    }
}

/// Select core board candidates: keeps every minion with mechanical hooks/keywords and prunes only
/// strictly dominated vanilla stat sticks (keeping the top-stat vanilla representative per tribe).
fn select_core_candidates(minions: &[CardTemplate], roles: &[CardRole]) -> Vec<usize> {
    let mut keep = Vec::new();
    let mut best_vanilla_by_tribe: HashMap<Tribe, (usize, i32)> = HashMap::new();

    for (idx, (tmpl, role)) in minions.iter().zip(roles).enumerate() {
        // Pure one-shot sell/battlecry cards with zero ongoing board presence (no tavern observer,
        // no EoT, no combat hook, no deathrattle, no multiplier, no combat keyword) still belong
        // in the cycle pool, and we keep them in core candidates when the pool is small (<= 60)
        // or if they have Battlecry/Activate/Deathrattle/etc. (since e.g. Young Murk-Eye triggers
        // adjacent Battlecries on board!).
        if role.has_any_hook || role.has_combat_keywords {
            keep.push(idx);
        } else {
            let stats = tmpl.attack + tmpl.health;
            best_vanilla_by_tribe
                .entry(tmpl.tribe)
                .and_modify(|e| {
                    if stats > e.1 {
                        *e = (idx, stats);
                    }
                })
                .or_insert((idx, stats));
        }
    }

    for (_, (idx, _)) in best_vanilla_by_tribe {
        keep.push(idx);
    }
    keep.sort_unstable();
    keep.dedup();
    keep
}
