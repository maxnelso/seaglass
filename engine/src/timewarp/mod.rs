//! The **Timewarped Tavern** (`docs/timewarp.md`, Patch 37.2 / Season 15).
//!
//! - On Turn 6 (start of turn), enters the **Minor Timewarp** with 2 Chronum (+ saved/bonus).
//! - On Turn 9 (start of turn), enters the **Major Timewarp** with 2 Chronum (+ saved/bonus).
//! - While `timewarp_options` is non-empty, only `TavernAction::BuyTimewarp` and
//!   `TavernAction::ExitTimewarp` are legal (after `ChooseHero`, before `ChooseTrinket` and
//!   `ChooseDiscover`).
//! - Buying a Timewarped card spends its Chronum cost, runs its `Casts When Bought` effect or adds
//!   the card to hand (or `waiting_for_hand` if full, locked if `timewarp_lock_bought` is set for
//!   `Eternus`), and auto-exits when `chronum == 0` or no affordable option remains.

pub mod minions;
pub mod spells;
pub mod table;

use serde::{Deserialize, Serialize};

use crate::cards::{self, CardHooks, CardTemplate};
use crate::model::{CardId, Keyword, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

pub use table::{CARD_DEFS_BUILD, TIMEWARP_CARDS};

/// Number of cards offered per Timewarp visit.
pub const OFFER_SIZE: usize = 5;

/// Base Chronum granted on entering a Timewarp.
pub const BASE_CHRONUM: u32 = 2;

/// Static metadata for a Timewarped Tavern card, generated from HearthstoneJSON's `CardDefs.xml`
/// and `cards.json` (`tools/gen_timewarp.py`).
#[derive(Clone, Copy, Debug)]
pub struct TimewarpData {
    pub id: CardId,
    pub card_id: &'static str,
    pub name: &'static str,
    pub major: bool,
    pub is_spell: bool,
    pub casts_when_bought: bool,
    pub chronum_cost: u32,
    pub tier: u32,
    pub attack: i32,
    pub health: i32,
    pub tribe: Tribe,
    pub assoc_tribes: &'static [Tribe],
    pub duos_only: bool,
    pub taunt: bool,
    pub divine_shield: bool,
    pub windfury: bool,
    pub reborn: bool,
    pub venomous: bool,
    pub stealth: bool,
    pub magnetic: bool,
    pub resilient: bool,
    pub activate_cost: Option<u32>,
    pub text: &'static str,
    pub golden_text: &'static str,
}

impl TimewarpData {
    /// Instantiate a `Unit` (minion or spell) for this Timewarped card.
    pub fn instantiate(&self) -> Unit {
        if self.is_spell {
            let mut u = Unit::new(self.name, 0, 0)
                .with_card_id(self.id)
                .with_tavern_tier(self.tier);
            u.is_spell = true;
            u.spell_cost = 0;
            u.not_from_pool = true;
            return u;
        }
        if let Some(tpl) = cards::template(self.id) {
            let mut u = tpl.instantiate();
            u.not_from_pool = true;
            return u;
        }
        let mut u = Unit::new(self.name, self.attack, self.health)
            .with_card_id(self.id)
            .with_tribe(self.tribe)
            .with_tavern_tier(self.tier);
        if self.taunt {
            u.apply_keyword(Keyword::Taunt, true);
        }
        if self.divine_shield {
            u.apply_keyword(Keyword::DivineShield, true);
        }
        if self.windfury {
            u.apply_keyword(Keyword::Windfury, true);
        }
        if self.reborn {
            u.apply_keyword(Keyword::Reborn, true);
        }
        if self.venomous {
            u.apply_keyword(Keyword::Venomous, true);
        }
        if self.stealth {
            u.apply_keyword(Keyword::Stealth, true);
        }
        if self.magnetic {
            u.apply_keyword(Keyword::Magnetic, true);
        }
        if self.resilient {
            u.apply_keyword(Keyword::Resilient, true);
        }
        u.not_from_pool = true;
        u
    }

    /// Build a base `CardTemplate` for a Timewarped minion with all printed stats, tribe,
    /// keywords, and Activate cost already applied.
    pub fn base_template(&self) -> CardTemplate {
        let mut t = CardTemplate::new(self.id, self.name, self.attack, self.health, self.tier)
            .with_tribe(self.tribe);
        if self.taunt {
            t = t.with_keyword(Keyword::Taunt);
        }
        if self.divine_shield {
            t = t.with_keyword(Keyword::DivineShield);
        }
        if self.windfury {
            t = t.with_keyword(Keyword::Windfury);
        }
        if self.reborn {
            t = t.with_keyword(Keyword::Reborn);
        }
        if self.venomous {
            t = t.with_keyword(Keyword::Venomous);
        }
        if self.stealth {
            t = t.with_keyword(Keyword::Stealth);
        }
        if self.magnetic {
            t = t.with_keyword(Keyword::Magnetic);
        }
        if self.resilient {
            t = t.with_keyword(Keyword::Resilient);
        }
        if let Some(cost) = self.activate_cost {
            t = t.with_activate_cost(cost);
        }
        t
    }
}

/// One card offered inside the Timewarped Tavern.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimewarpOption {
    pub card_id: CardId,
    pub chronum_cost: u32,
    pub major: bool,
    pub unit: Unit,
}

/// Look up a Timewarped card's table metadata by `CardId` (its Hearthstone `dbfId`).
pub fn data(id: CardId) -> Option<&'static TimewarpData> {
    TIMEWARP_CARDS.iter().find(|c| c.id == id)
}

/// Look up a Timewarped card by Hearthstone `card_id` string (e.g. `"BG37_Giant_170"`).
pub fn by_card_id(card_id: &str) -> Option<&'static TimewarpData> {
    TIMEWARP_CARDS.iter().find(|c| c.card_id == card_id)
}

/// Look up a Timewarped card by display name (case-insensitive).
pub fn by_name(name: &str) -> Option<&'static TimewarpData> {
    TIMEWARP_CARDS
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))
}

/// `true` if `id` is a Timewarped card whose behavior is implemented in the engine.
pub fn is_implemented(id: CardId) -> bool {
    spells::is_implemented(id) || minions::is_implemented(id)
}

/// All implemented Timewarped minion templates (registered in `cards::registry`, outside Bob's
/// shop pool).
pub fn minion_templates() -> Vec<CardTemplate> {
    minions::templates()
}

/// All implemented Timewarped spell hooks (registered in `cards::registry`).
pub fn spell_behaviors() -> Vec<(CardId, CardHooks)> {
    spells::behaviors()
}

/// All implemented Timewarped spells as `Unit`s (for scenario card lookup by name).
pub fn all_spells() -> Vec<Unit> {
    TIMEWARP_CARDS
        .iter()
        .filter(|c| c.is_spell && spells::is_implemented(c.id))
        .map(|c| c.instantiate())
        .collect()
}

/// Whether `card` is eligible to be offered to `state` in the given Timewarp (`major`).
fn eligible(state: &TavernState, card: &TimewarpData, major: bool) -> bool {
    if card.major != major || !is_implemented(card.id) {
        return false;
    }
    if card.duos_only && !state.auras.duos_game {
        return false;
    }
    // Naga-only Timewarped cards are never offered in Season 15 lobbies.
    if card.assoc_tribes == [Tribe::Naga] {
        return false;
    }
    // Skip `Power of <Hero>` if the player already has that Hero Power or no hero.
    if let Some(power_id) = spells::power_of_target(card.id) {
        let Some(hero) = state.auras.hero.as_ref() else {
            return false;
        };
        if hero.power.card_id == power_id
            || hero
                .second_power
                .as_ref()
                .is_some_and(|p| p.card_id == power_id)
        {
            return false;
        }
    }
    // If lobby tribes are restricted, check associated tribes.
    if !card.assoc_tribes.is_empty() && !state.lobby.tribes.is_empty() {
        let matches_lobby = card
            .assoc_tribes
            .iter()
            .any(|t| state.lobby.tribes.contains(t));
        if !matches_lobby {
            return false;
        }
    }
    true
}

/// Player's most common minion type across board and hand (tie-broken by `rng`).
fn most_common_tribe(state: &TavernState, rng: &mut Rng) -> Option<Tribe> {
    let mut counts: Vec<(Tribe, usize)> = Vec::new();
    for u in state.board.iter().chain(&state.hand) {
        if u.is_spell || u.tribe == Tribe::None || u.tribe == Tribe::All {
            continue;
        }
        for t in crate::model::LOBBY_TRIBES {
            if u.tribe.matches(t) {
                if let Some(entry) = counts.iter_mut().find(|(tr, _)| *tr == t) {
                    entry.1 += 1;
                } else {
                    counts.push((t, 1));
                }
            }
        }
    }
    let max = counts.iter().map(|(_, c)| *c).max()?;
    let tied: Vec<Tribe> = counts
        .into_iter()
        .filter(|(_, c)| *c == max)
        .map(|(t, _)| t)
        .collect();
    if tied.len() == 1 {
        Some(tied[0])
    } else {
        Some(tied[rng.below(tied.len())])
    }
}

/// Draw up to `OFFER_SIZE` (5) distinct Timewarped options for `major` (`false` = Minor, `true` = Major).
pub fn draw_offer(state: &TavernState, major: bool, rng: &mut Rng) -> Vec<TimewarpOption> {
    let mut pool: Vec<&'static TimewarpData> = TIMEWARP_CARDS
        .iter()
        .filter(|c| eligible(state, c, major))
        .collect();
    if pool.is_empty() {
        return Vec::new();
    }

    let mut picked: Vec<&'static TimewarpData> = Vec::with_capacity(OFFER_SIZE);
    let take = |pool: &mut Vec<&'static TimewarpData>,
                picked: &mut Vec<&'static TimewarpData>,
                pred: &dyn Fn(&TimewarpData) -> bool,
                rng: &mut Rng| {
        let cands: Vec<usize> = pool
            .iter()
            .enumerate()
            .filter(|(_, c)| pred(c))
            .map(|(i, _)| i)
            .collect();
        if cands.is_empty() {
            return;
        }
        let idx = if cands.len() == 1 {
            cands[0]
        } else {
            cands[rng.below(cands.len())]
        };
        picked.push(pool.remove(idx));
    };

    // Guarantee at least one 1-Chronum card.
    take(&mut pool, &mut picked, &|c| c.chronum_cost == 1, rng);

    // Guarantee at least one card matching the player's most common minion type (if available).
    if let Some(main_tribe) = most_common_tribe(state, rng) {
        if !picked
            .iter()
            .any(|c| c.assoc_tribes.contains(&main_tribe) || c.tribe.matches(main_tribe))
        {
            take(
                &mut pool,
                &mut picked,
                &|c| c.assoc_tribes.contains(&main_tribe) || c.tribe.matches(main_tribe),
                rng,
            );
        }
    }

    while picked.len() < OFFER_SIZE && !pool.is_empty() {
        let idx = if pool.len() == 1 {
            0
        } else {
            rng.below(pool.len())
        };
        picked.push(pool.remove(idx));
    }

    picked
        .into_iter()
        .map(|d| {
            let mut unit = d.instantiate();
            if !unit.is_spell {
                state.apply_global_unit_auras(&mut unit);
            }
            TimewarpOption {
                card_id: d.id,
                chronum_cost: d.chronum_cost,
                major: d.major,
                unit,
            }
        })
        .collect()
}

/// Enter the Minor (`major = false`) or Major (`major = true`) Timewarp.
///
/// Grants `BASE_CHRONUM` (2) + any `auras.bonus_chronum` (from `Timewarped Investment`), preserving
/// any unspent `chronum` carried over from an earlier visit. If a Timewarp is already open, queues
/// the new offer in `timewarp_offer_queue`.
pub fn enter_timewarp(state: &mut TavernState, major: bool, lock_bought: bool, rng: &mut Rng) {
    let options = draw_offer(state, major, rng);
    if options.is_empty() {
        return;
    }
    if state.timewarp_options.is_empty() {
        grant_visit_chronum(state);
        state.timewarp_options = options;
        state.timewarp_lock_bought = lock_bought;
    } else {
        state.timewarp_offer_queue.push(options);
    }
}

/// Grant Chronum for starting a Timewarp visit (base 2 + any saved `bonus_chronum`).
fn grant_visit_chronum(state: &mut TavernState) {
    let bonus = std::mem::take(&mut state.auras.bonus_chronum);
    state.chronum += BASE_CHRONUM + bonus;
}

/// Turn-start Timewarp triggers (e.g. `Timewarped Big Winner!`), run during `start_turn`.
pub fn on_turn_start(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    spells::on_turn_start(state, pool, rng);
}

/// Scheduled turn-start Timewarp offers: Turn 6 Minor, Turn 9 Major (when `timewarp_enabled`).
pub fn offer_at_turn_start(state: &mut TavernState, rng: &mut Rng) {
    if !state.timewarp_enabled {
        return;
    }
    match state.turn {
        6 => enter_timewarp(state, false, false, rng),
        9 => enter_timewarp(state, true, false, rng),
        _ => {}
    }
}

/// Whether `BuyTimewarp { option_index }` is legal right now.
pub fn can_buy(state: &TavernState, option_index: usize) -> bool {
    let Some(opt) = state.timewarp_options.get(option_index) else {
        return false;
    };
    state.chronum >= opt.chronum_cost
}

/// Buy `timewarp_options[option_index]` with Chronum.
pub fn buy_option(
    state: &mut TavernState,
    option_index: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let opt = state.timewarp_options.remove(option_index);
    state.chronum = state.chronum.saturating_sub(opt.chronum_cost);
    let lock = state.timewarp_lock_bought;

    let casts_when_bought = data(opt.card_id).is_some_and(|d| d.casts_when_bought);
    if casts_when_bought {
        cards::spells::cast_spell_on(state, opt.unit, MinionSlot::Board(0), pool, rng);
    } else {
        let mut unit = opt.unit;
        unit.not_from_pool = true;
        if lock {
            unit.locked = true;
        }
        let cid = unit.card_id;
        let is_minion = !unit.is_spell;
        let obtained = unit.clone();
        state.add_to_hand_or_wait(unit);
        if is_minion && !lock {
            state.check_and_resolve_triple(cid);
        }
        cards::on_obtained(state, &obtained, pool, rng);
    }

    // Auto-exit when no Chronum remains or no remaining option is affordable.
    let any_affordable = state
        .timewarp_options
        .iter()
        .any(|o| state.chronum >= o.chronum_cost);
    if state.chronum == 0 || !any_affordable {
        exit_timewarp(state);
    }
}

/// Exit the current Timewarped Tavern visit, saving any remaining `chronum` for the next visit.
pub fn exit_timewarp(state: &mut TavernState) {
    state.timewarp_options.clear();
    state.timewarp_lock_bought = false;
    if !state.timewarp_offer_queue.is_empty() {
        grant_visit_chronum(state);
        state.timewarp_options = state.timewarp_offer_queue.remove(0);
    }
}

/// Draw `count` distinct implemented Timewarped cards matching `pred` for Discover prompts
/// (`Timewarped Beanstalk`, `Timewarped Revelation`, etc.).
pub fn draw_discover_matching(
    state: &TavernState,
    count: usize,
    pred: impl Fn(&TimewarpData) -> bool,
    rng: &mut Rng,
) -> Vec<Unit> {
    let mut cands: Vec<&'static TimewarpData> = TIMEWARP_CARDS
        .iter()
        .filter(|c| {
            is_implemented(c.id)
                && c.assoc_tribes != [Tribe::Naga]
                && (!c.duos_only || state.auras.duos_game)
                && pred(c)
        })
        .collect();
    let mut out = Vec::with_capacity(count);
    while out.len() < count && !cands.is_empty() {
        let idx = if cands.len() == 1 {
            0
        } else {
            rng.below(cands.len())
        };
        let mut u = cands.remove(idx).instantiate();
        if !u.is_spell {
            state.apply_global_unit_auras(&mut u);
        }
        out.push(u);
    }
    out
}
