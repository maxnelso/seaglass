//! Scenario files (`docs/scenarios.md` §2–§4): parsing and validation.
//!
//! ```yaml
//! card: Joyous                # or `topic: <text>` for files about engine mechanics
//! defaults: {seed: 101}       # merged into every scenario (mappings merge, values replace;
//!                             # a scenario's own `combat:` drops a default `tavern:`)
//! scenarios:
//!   - name: battlecry_buffs_the_deity
//!     tavern: {gold: 10}      # a Tavern: `TavernState::new()` patched by this mapping
//!     steps:
//!       - add_to_hand: Joyous
//!       - play: 0
//!     expect: {auras: {deity: {attack: 3, health: 2}}}
//! ```
//!
//! A scenario runs in one of five modes: a Tavern (the default, `tavern:`), a Duos team's Tavern
//! (`duos_tavern:`, whose steps name their player: `{player: 1, pass: 0}`), a standalone combat
//! (`combat:`, simulated before the steps), a standalone Duos combat (`duos:`, likewise) or a
//! batch of combats (`combat:` or `duos:`, and `batch:`, only `expect:`). A scenario that does
//! not compile still loads; it fails with [`Failure::Invalid`](super::Failure::Invalid) when run.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;
use serde_yaml::{Mapping, Value};

use crate::cards;
use crate::combat::{DuosTeam, Warband};
use crate::heroes;
use crate::model::{CardId, HeroId, PlayerAuras, Unit};
use crate::trinkets;

use super::matchup::Batch;
use super::patch;
use super::units::{self, card_index};
use super::view::show;

/// What a scenario file is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    /// `card: <name>`: one card (its canonical name).
    Card(String),
    /// `topic: <text>`: an engine mechanic.
    Topic(String),
    /// `hero: <name>`: one hero and its Hero Power (its canonical name; `docs/heroes.md`).
    Hero(String),
    /// `trinket: <name>`: one trinket (its display name; `docs/trinkets.md` §8.3).
    Trinket(String),
    /// `dark_gift: <name>`: one Dark Gift (its display name; `docs/dark_gifts.md` §8.3).
    DarkGift(String),
    /// `prize: <name>`: one Darkmoon Prize (its name; `docs/darkmoon_prizes.md` §8.3).
    Prize(String),
    /// `wheel: <name>`: one outcome of the Wheel of Yogg-Saron (its name;
    /// `docs/wheel_of_yogg.md` §6).
    Wheel(String),
}

/// A parsed scenario file.
#[derive(Debug)]
pub struct ScenarioFile {
    pub header: Header,
    pub scenarios: Vec<Scenario>,
}

/// One scenario.
#[derive(Debug)]
pub struct Scenario {
    pub name: String,
    pub description: Option<String>,
    /// Set if the scenario reproduces a known engine bug: it is expected to fail (with a
    /// mismatch, not because the scenario is invalid).
    pub known_bug: Option<String>,
    pub(super) body: Result<Body, String>,
}

#[derive(Debug)]
pub(super) struct Body {
    pub seeds: Vec<u64>,
    pub setup: Setup,
    pub steps: Vec<Step>,
}

#[derive(Debug)]
pub(super) enum Setup {
    /// A Tavern: `TavernState::new()` patched by `patch`, with a pool of the catalog `catalog`.
    Tavern { catalog: String, patch: Value },
    /// A Duos team's Tavern: `DuosTavern::new()` patched by `patch`, with a pool of the catalog
    /// `catalog`.
    DuosTavern { catalog: String, patch: Value },
    /// A standalone combat, simulated before the steps.
    Combat(CombatPlan),
    /// A batch of combats (`simulate_batch`).
    Batch(CombatPlan, Batch),
    /// A standalone Duos combat, simulated before the steps.
    Duos(DuosPlan),
    /// A batch of Duos combats (`simulate_duos_batch`).
    DuosBatch(DuosPlan, Batch),
}

#[derive(Debug)]
pub(super) struct Step {
    /// The step as written (compact), for messages.
    pub desc: String,
    /// The player a Duos Tavern step is for (`{player: 1, pass: 0}`).
    pub player: Option<usize>,
    pub kind: StepKind,
}

#[derive(Debug)]
pub(super) enum StepKind {
    StartTurn,
    SyncAllAuras,
    Action(Action),
    AddToHand(Vec<Unit>),
    Push(Zone, Vec<Unit>),
    Clear(Vec<Zone>),
    Set(Value),
    DealHeroDamage(i32),
    ApplyGlobalUnitAuras(Zone, Index),
    /// `CardPool::take_copy` for each card.
    TakeFromPool(Vec<CardId>),
    /// `Unit::play_blood_gems(count, auras)` on one card.
    PlayBloodGems(Zone, Index, u32),
    /// `TavernState::set_hero` (`docs/heroes.md` §2.3).
    SetHero(HeroId),
    /// `TavernState::offer_heroes` (`docs/heroes.md` §6).
    OfferHeroes(Vec<HeroId>),
    /// `TavernState::give_trinket` (`docs/trinkets.md` §4).
    GiveTrinket(CardId),
    /// An offer of these trinkets at their cost (`docs/trinkets.md` §8.3).
    OfferTrinkets(Vec<CardId>),
    /// An offer drawn as on turn 6 (`false`) or 9 (`true`) (`docs/trinkets.md` §3.3).
    DrawTrinketOffer(bool),
    /// A Discover of these minions, without the button (`docs/dark_gifts.md` §8.3).
    OfferDarkGifts(Vec<Unit>),
    /// A prize Discover of this Tier (`docs/darkmoon_prizes.md` §8.3).
    DiscoverPrize(u32),
    /// A spin of the Wheel of Yogg-Saron, or this outcome without the draw
    /// (`docs/wheel_of_yogg.md` §6).
    SpinWheel(Option<CardId>),
    Fight(Box<FightPlan>),
    /// A Duos team's combat against an opponent team (`DuosTavern::resolve_combat_against`).
    DuosFight(Box<DuosFightPlan>),
    Simulate(Box<CombatPlan>),
    Expect(Value),
    ExpectError(Action),
    ExpectLegal(Action, bool),
    If {
        condition: Value,
        then: Vec<Step>,
        otherwise: Vec<Step>,
    },
    Repeat {
        times: u32,
        steps: Vec<Step>,
    },
}

/// A Tavern zone holding cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Zone {
    Board,
    Hand,
    Shop,
}

impl Zone {
    fn parse(name: &str) -> Result<Zone, String> {
        match name {
            "board" => Ok(Zone::Board),
            "hand" => Ok(Zone::Hand),
            "shop" => Ok(Zone::Shop),
            other => Err(format!("unknown zone {other:?} (zones: board, hand, shop)")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Zone::Board => "board",
            Zone::Hand => "hand",
            Zone::Shop => "shop",
        }
    }
}

/// A card position: an index (negative: from the end) or a matcher (the first matching card).
#[derive(Debug)]
pub(super) enum Index {
    At(i64),
    Find(Value),
}

/// A Tavern action (`TavernState::step`).
#[derive(Debug)]
pub(super) enum Action {
    Buy(Index),
    Sell(Index),
    /// `pos` defaults to the end of the board.
    Play {
        hand: Index,
        pos: Option<usize>,
    },
    /// Cast the spell `hand` on the minion `shop` in the Tavern.
    PlayOnShop {
        hand: Index,
        shop: Index,
    },
    Reposition {
        from: Index,
        to: usize,
    },
    Activate {
        pos: Index,
        target: Option<usize>,
    },
    Refresh,
    UpgradeTavern,
    ToggleFreeze,
    ChooseDiscover(Index),
    EndTurn,
    /// Duos: Pass the hand card `hand` to the teammate.
    Pass(Index),
    /// Use the Hero Power, on the target `target` (in the zone of its target kind).
    HeroPower(Option<Index>),
    /// Use the second Hero Power, on the target `target` (in the zone of its target kind).
    HeroPower2(Option<Index>),
    /// Choose the hero offered at this index (or with this name).
    ChooseHero(Index),
    /// Pick the trinket offered at this index (or with this name).
    ChooseTrinket(Index),
    /// Use the Dark Discovery button (`docs/dark_gifts.md` §3).
    DarkDiscovery,
    /// Buy the Timewarped card offered at this index (or with this name).
    BuyTimewarp(Index),
    /// Leave the Timewarped Tavern early (`docs/timewarp.md` §3).
    ExitTimewarp,
}

/// Either given in the scenario, or `tavern` (copied from the Tavern when the step runs).
#[derive(Debug)]
pub(super) enum FromTavern<T> {
    Given(T),
    Tavern,
}

/// A standalone combat (`sim::simulate`).
#[derive(Debug)]
pub(super) struct CombatPlan {
    pub seed: Option<u64>,
    pub board_a: FromTavern<Vec<Unit>>,
    pub board_b: FromTavern<Vec<Unit>>,
    pub hand_a: FromTavern<Vec<Unit>>,
    pub hand_b: FromTavern<Vec<Unit>>,
    pub hero_tier_a: u32,
    pub hero_tier_b: u32,
    pub auras_a: FromTavern<PlayerAuras>,
    pub auras_b: FromTavern<PlayerAuras>,
}

/// The Tavern's combat against an opponent (`TavernState::resolve_combat_against`).
#[derive(Debug)]
pub(super) struct FightPlan {
    pub seed: Option<u64>,
    pub board: Vec<Unit>,
    pub tier: u32,
    pub auras: PlayerAuras,
    pub hand: Vec<Unit>,
}

/// A standalone Duos combat (`sim::simulate_duos`, `docs/duos.md`).
#[derive(Debug)]
pub(super) struct DuosPlan {
    pub seed: Option<u64>,
    pub team_a: DuosTeam,
    pub team_b: DuosTeam,
}

/// A Duos team's combat against an opponent team (`DuosTavern::resolve_combat_against`).
#[derive(Debug)]
pub(super) struct DuosFightPlan {
    pub seed: Option<u64>,
    /// The opponent team: its two warbands and the one that fights first.
    pub team: DuosTeam,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScenario {
    #[allow(dead_code)]
    name: String,
    #[serde(default)]
    #[allow(dead_code)]
    description: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    known_bug: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    seeds: Option<Value>,
    #[serde(default)]
    tavern: Option<Value>,
    #[serde(default)]
    duos_tavern: Option<Value>,
    #[serde(default)]
    combat: Option<Value>,
    #[serde(default)]
    duos: Option<Value>,
    #[serde(default)]
    batch: Option<Batch>,
    #[serde(default)]
    steps: Option<Vec<Value>>,
    #[serde(default)]
    expect: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCombat {
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    board_a: Value,
    #[serde(default)]
    board_b: Value,
    #[serde(default)]
    hand_a: Value,
    #[serde(default)]
    hand_b: Value,
    #[serde(default = "tier_one")]
    hero_tier_a: u32,
    #[serde(default = "tier_one")]
    hero_tier_b: u32,
    #[serde(default)]
    auras_a: Value,
    #[serde(default)]
    auras_b: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFight {
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    board: Value,
    #[serde(default = "tier_one")]
    tier: u32,
    #[serde(default)]
    auras: Value,
    #[serde(default)]
    hand: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDuos {
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    team_a: Value,
    #[serde(default)]
    team_b: Value,
    #[serde(default)]
    first_a: usize,
    #[serde(default)]
    first_b: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWarband {
    #[serde(default)]
    board: Value,
    #[serde(default)]
    hand: Value,
    #[serde(default)]
    auras: Value,
    #[serde(default = "tier_one")]
    hero_tier: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDuosFight {
    #[serde(default)]
    seed: Option<u64>,
    team: Value,
    #[serde(default)]
    first: usize,
}

fn tier_one() -> u32 {
    1
}

const STEP_NAMES: &str = "start_turn, buy, play, sell, reposition, activate, refresh, \
    upgrade_tavern, toggle_freeze, choose_discover, end_turn, pass, add_to_hand, push_board, \
    push_hand, push_shop, clear, set, deal_hero_damage, apply_global_unit_auras, \
    sync_all_auras, take_from_pool, play_blood_gems, fight, simulate, expect, expect_error, \
    expect_legal, expect_illegal, hero_power, hero_power_2, choose_hero, set_hero, offer_heroes, \
    give_trinket, offer_trinkets, choose_trinket, dark_discovery, offer_dark_gifts, discover_prize, \
    spin_wheel, if/then/else, repeat/steps";

/// The steps that are only a name (`end_turn`); tagged with a player they are written
/// `{player: 1, end_turn}`.
const NAME_STEPS: [&str; 11] = [
    "dark_discovery",
    "exit_timewarp",
    "spin_wheel",
    "start_turn",
    "sync_all_auras",
    "refresh",
    "upgrade_tavern",
    "toggle_freeze",
    "end_turn",
    "hero_power",
    "hero_power_2",
];

impl ScenarioFile {
    /// Load and validate the scenario file at `path`.
    pub fn load(path: &Path) -> Result<ScenarioFile, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::parse(&text)
    }

    /// Parse and validate a scenario file.
    pub fn parse(text: &str) -> Result<ScenarioFile, String> {
        let doc: Value = serde_yaml::from_str(text).map_err(|e| format!("invalid YAML: {e}"))?;
        let Value::Mapping(mut top) = doc else {
            return Err(
                "a scenario file is a mapping (`card:` or `topic:`, `defaults:`, `scenarios:`)"
                    .to_string(),
            );
        };
        for key in top.keys() {
            if !matches!(
                key.as_str(),
                Some(
                    "card"
                        | "topic"
                        | "hero"
                        | "trinket"
                        | "dark_gift"
                        | "prize"
                        | "wheel"
                        | "defaults"
                        | "scenarios"
                )
            ) {
                return Err(format!(
                    "unknown top-level key {} (keys: card, topic, hero, trinket, dark_gift, prize, wheel, defaults, \
                     scenarios)",
                    show(key)
                ));
            }
        }
        let header = match (
            top.get("card"),
            top.get("topic"),
            top.get("hero"),
            top.get("trinket"),
        ) {
            _ if top.contains_key("wheel") => {
                let others = ["card", "topic", "hero", "trinket", "dark_gift", "prize"];
                if others.iter().any(|k| top.contains_key(*k)) {
                    return Err(
                        "a scenario file needs exactly one of `card:`, `topic:`, `hero:`, \
                        `trinket:`, `dark_gift:`, `prize:` and `wheel:`"
                            .to_string(),
                    );
                }
                let name = top
                    .get("wheel")
                    .and_then(Value::as_str)
                    .ok_or("`wheel:` must be a Wheel of Yogg-Saron outcome")?;
                let o = crate::yogg::by_name(name)
                    .ok_or_else(|| format!("unknown Wheel of Yogg-Saron outcome {name:?}"))?;
                Header::Wheel(o.name.to_string())
            }
            _ if top.contains_key("prize") => {
                let others = ["card", "topic", "hero", "trinket", "dark_gift"];
                if others.iter().any(|k| top.contains_key(*k)) {
                    return Err(
                        "a scenario file needs exactly one of `card:`, `topic:`, `hero:`, \
                        `trinket:`, `dark_gift:` and `prize:`"
                            .to_string(),
                    );
                }
                let name = top
                    .get("prize")
                    .and_then(Value::as_str)
                    .ok_or("`prize:` must be a Darkmoon Prize name")?;
                let p = crate::darkmoon::by_name(name)
                    .ok_or_else(|| format!("unknown Darkmoon Prize {name:?}"))?;
                Header::Prize(p.name.to_string())
            }
            _ if top.contains_key("dark_gift") => {
                let others = ["card", "topic", "hero", "trinket"];
                if others.iter().any(|k| top.contains_key(*k)) {
                    return Err(
                        "a scenario file needs exactly one of `card:`, `topic:`, `hero:`, \
                        `trinket:` and `dark_gift:`"
                            .to_string(),
                    );
                }
                let name = top
                    .get("dark_gift")
                    .and_then(Value::as_str)
                    .ok_or("`dark_gift:` must be a Dark Gift name")?;
                let g = crate::dark_gifts::by_name(name)
                    .ok_or_else(|| format!("unknown Dark Gift {name:?}"))?;
                Header::DarkGift(crate::dark_gifts::display_name(g))
            }
            (None, None, None, Some(trinket)) => {
                let name = trinket
                    .as_str()
                    .ok_or("`trinket:` must be a trinket name")?;
                let id = trinket_id(name)?;
                Header::Trinket(trinkets::display_name(
                    trinkets::data(id).expect("a trinket"),
                ))
            }
            (Some(card), None, None, None) => {
                let name = card.as_str().ok_or("`card:` must be a card name")?;
                Header::Card(card_index().resolve(name)?.name.clone())
            }
            (None, Some(topic), None, None) => Header::Topic(
                topic
                    .as_str()
                    .ok_or("`topic:` must be a string")?
                    .to_string(),
            ),
            (None, None, Some(hero), None) => {
                let name = hero.as_str().ok_or("`hero:` must be a hero name")?;
                Header::Hero(
                    hero_id(name)
                        .map(|id| heroes::data(id).expect("a hero").name)?
                        .to_string(),
                )
            }
            _ => return Err(
                "a scenario file needs exactly one of `card:`, `topic:`, `hero:` and `trinket:`"
                    .to_string(),
            ),
        };
        let defaults = match top.remove("defaults") {
            None | Some(Value::Null) => Mapping::new(),
            Some(Value::Mapping(m)) => m,
            Some(other) => {
                return Err(format!(
                    "`defaults:` must be a mapping, got {}",
                    show(&other)
                ))
            }
        };
        let list = match top.remove("scenarios") {
            Some(Value::Sequence(list)) if !list.is_empty() => list,
            _ => return Err("`scenarios:` must be a non-empty list".to_string()),
        };
        let mut names = BTreeSet::new();
        let mut scenarios = Vec::new();
        for (i, raw) in list.into_iter().enumerate() {
            if !raw.is_mapping() {
                return Err(format!("scenario #{} is not a mapping", i + 1));
            }
            // A scenario's own mode wins: its `combat:` or `duos:` drops the default `tavern:`,
            // `duos_tavern:` and the other of the two, its `tavern:` or `duos_tavern:` drops the
            // default `combat:`, `duos:`, `batch:` and the other of the two.
            let mut base = defaults.clone();
            if raw.get("combat").is_some() {
                base.remove("tavern");
                base.remove("duos_tavern");
                base.remove("duos");
            }
            if raw.get("duos").is_some() {
                base.remove("tavern");
                base.remove("duos_tavern");
                base.remove("combat");
            }
            if raw.get("tavern").is_some() {
                base.remove("duos_tavern");
                base.remove("combat");
                base.remove("duos");
                base.remove("batch");
            }
            if raw.get("duos_tavern").is_some() {
                base.remove("tavern");
                base.remove("combat");
                base.remove("duos");
                base.remove("batch");
            }
            let mut merged = Value::Mapping(base);
            deep_merge(&mut merged, raw);
            let name = merged
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("scenario #{} has no `name:`", i + 1))?
                .to_string();
            let snake = name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if name.is_empty() || !snake {
                return Err(format!(
                    "scenario name {name:?} is not snake_case ([a-z0-9_]+)"
                ));
            }
            if !names.insert(name.clone()) {
                return Err(format!("two scenarios are named {name:?}"));
            }
            scenarios.push(Scenario::compile(name, merged));
        }
        Ok(ScenarioFile { header, scenarios })
    }
}

/// Merge `over` into `base`: mappings merge key by key, other values replace.
fn deep_merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Mapping(base), Value::Mapping(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(slot) => deep_merge(slot, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) => *base = over,
    }
}

impl Scenario {
    fn compile(name: String, value: Value) -> Scenario {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        Scenario {
            description: text("description"),
            known_bug: text("known_bug"),
            body: compile_body(value),
            name,
        }
    }
}

fn compile_body(value: Value) -> Result<Body, String> {
    let raw: RawScenario = serde_yaml::from_value(value).map_err(|e| e.to_string())?;
    let seeds = match (raw.seed, &raw.seeds) {
        (Some(_), Some(_)) => return Err("`seed` and `seeds` are exclusive".to_string()),
        (Some(seed), None) => vec![seed],
        (None, Some(seeds)) => parse_seeds(seeds)?,
        (None, None) => vec![0],
    };
    let has_steps = raw.steps.is_some();
    let mut steps = compile_steps(raw.steps.as_deref().unwrap_or_default(), "")?;
    if let Some(expect) = raw.expect {
        steps.push(Step {
            desc: "expect".to_string(),
            player: None,
            kind: StepKind::Expect(expect),
        });
    }
    let modes = [
        raw.tavern.is_some(),
        raw.duos_tavern.is_some(),
        raw.combat.is_some(),
        raw.duos.is_some(),
    ];
    if modes.into_iter().filter(|&mode| mode).count() > 1 {
        return Err("`tavern`, `duos_tavern`, `combat` and `duos` are exclusive".to_string());
    }
    if let Some(duos_tavern) = raw.duos_tavern {
        if raw.batch.is_some() {
            return Err("`batch` needs `combat` or `duos`".to_string());
        }
        team_steps(&mut steps)?;
        let (catalog, patch) = compile_duos_tavern(duos_tavern)?;
        return Ok(Body {
            seeds,
            setup: Setup::DuosTavern { catalog, patch },
            steps,
        });
    }
    solo_steps(&steps)?;
    let setup = match (raw.tavern, raw.combat, raw.duos, raw.batch) {
        (_, None, None, Some(_)) => return Err("`batch` needs `combat` or `duos`".to_string()),
        (_, Some(combat), _, Some(batch)) => {
            check_batch(has_steps, &batch)?;
            let plan = compile_combat(&combat)?;
            standalone(&plan)?;
            Setup::Batch(plan, batch)
        }
        (_, Some(combat), _, None) => {
            combat_only(&steps)?;
            let plan = compile_combat(&combat)?;
            standalone(&plan)?;
            Setup::Combat(plan)
        }
        (_, None, Some(duos), Some(batch)) => {
            check_batch(has_steps, &batch)?;
            Setup::DuosBatch(compile_duos(&duos)?, batch)
        }
        (_, None, Some(duos), None) => {
            duos_only(&steps)?;
            Setup::Duos(compile_duos(&duos)?)
        }
        (tavern, None, None, None) => {
            let mut patch = match tavern {
                None | Some(Value::Null) => Mapping::new(),
                Some(Value::Mapping(m)) => m,
                Some(other) => {
                    return Err(format!("`tavern:` must be a mapping, got {}", show(&other)))
                }
            };
            let catalog = match patch.remove("catalog") {
                None => "full".to_string(),
                Some(Value::String(name)) => name,
                Some(other) => {
                    return Err(format!(
                        "`tavern.catalog` must be a catalog name, got {}",
                        show(&other)
                    ))
                }
            };
            cards::catalog_for(&catalog).map_err(|e| format!("tavern.catalog: {e}"))?;
            Setup::Tavern {
                catalog,
                patch: Value::Mapping(patch),
            }
        }
    };
    Ok(Body {
        seeds,
        setup,
        steps,
    })
}

/// `seeds: 1..50`, `1..=50`, a list or a single seed.
fn parse_seeds(value: &Value) -> Result<Vec<u64>, String> {
    let bad = || {
        format!(
            "`seeds` must be a range (\"1..50\", \"1..=50\"), a list or a seed, got {}",
            show(value)
        )
    };
    let seeds: Vec<u64> = match value {
        Value::Number(n) => vec![n.as_u64().ok_or_else(bad)?],
        Value::Sequence(list) => list
            .iter()
            .map(|v| v.as_u64().ok_or_else(bad))
            .collect::<Result<_, _>>()?,
        Value::String(s) => {
            let (lo, hi, inclusive) = match s.split_once("..=") {
                Some((lo, hi)) => (lo, hi, true),
                None => {
                    let (lo, hi) = s.split_once("..").ok_or_else(bad)?;
                    (lo, hi, false)
                }
            };
            let lo: u64 = lo.trim().parse().map_err(|_| bad())?;
            let hi: u64 = hi.trim().parse().map_err(|_| bad())?;
            if inclusive {
                (lo..=hi).collect()
            } else {
                (lo..hi).collect()
            }
        }
        _ => return Err(bad()),
    };
    if seeds.is_empty() {
        return Err(format!("`seeds` {} is empty", show(value)));
    }
    if seeds.len() > 10_000 {
        return Err(format!("`seeds` {} has more than 10000 seeds", show(value)));
    }
    Ok(seeds)
}

/// A standalone combat cannot copy from the Tavern.
fn standalone(plan: &CombatPlan) -> Result<(), String> {
    let from_tavern = matches!(plan.board_a, FromTavern::Tavern)
        || matches!(plan.board_b, FromTavern::Tavern)
        || matches!(plan.hand_a, FromTavern::Tavern)
        || matches!(plan.hand_b, FromTavern::Tavern)
        || matches!(plan.auras_a, FromTavern::Tavern)
        || matches!(plan.auras_b, FromTavern::Tavern);
    if from_tavern {
        Err("a `combat:` scenario has no Tavern to copy from (`tavern`)".to_string())
    } else {
        Ok(())
    }
}

/// A `combat:` scenario only simulates and checks.
fn combat_only(steps: &[Step]) -> Result<(), String> {
    for step in steps {
        match &step.kind {
            StepKind::Simulate(plan) => {
                standalone(plan).map_err(|e| format!("step `{}`: {e}", step.desc))?
            }
            StepKind::Expect(_) => {}
            StepKind::If {
                then, otherwise, ..
            } => {
                combat_only(then)?;
                combat_only(otherwise)?;
            }
            StepKind::Repeat { steps, .. } => combat_only(steps)?,
            _ => {
                return Err(format!(
                    "step `{}`: a `combat:` scenario only has simulate, expect, if and repeat \
                     steps",
                    step.desc
                ))
            }
        }
    }
    Ok(())
}

/// A `duos:` scenario only checks.
fn duos_only(steps: &[Step]) -> Result<(), String> {
    for step in steps {
        match &step.kind {
            StepKind::Expect(_) => {}
            StepKind::If {
                then, otherwise, ..
            } => {
                duos_only(then)?;
                duos_only(otherwise)?;
            }
            StepKind::Repeat { steps, .. } => duos_only(steps)?,
            _ => {
                return Err(format!(
                    "step `{}`: a `duos:` scenario only has expect, if and repeat steps",
                    step.desc
                ))
            }
        }
    }
    Ok(())
}

/// A `batch` scenario has no steps and at least one battle.
fn check_batch(has_steps: bool, batch: &Batch) -> Result<(), String> {
    if has_steps {
        return Err("a `batch` scenario has no `steps`, only `expect`".to_string());
    }
    if batch.n == 0 {
        return Err("`batch.n` must be at least 1".to_string());
    }
    Ok(())
}

/// Outside a `duos_tavern:` scenario, steps name no player and fight no team.
fn solo_steps(steps: &[Step]) -> Result<(), String> {
    for step in steps {
        if step.player.is_some() {
            return Err(format!(
                "step `{}`: `player:` is only for the steps of a `duos_tavern:` scenario",
                step.desc
            ));
        }
        match &step.kind {
            StepKind::DuosFight(_) => {
                return Err(format!(
                    "step `{}`: `fight: {{team: ...}}` is a Duos team's fight (a `duos_tavern:` \
                     scenario)",
                    step.desc
                ))
            }
            StepKind::If {
                then, otherwise, ..
            } => {
                solo_steps(then)?;
                solo_steps(otherwise)?;
            }
            StepKind::Repeat { steps, .. } => solo_steps(steps)?,
            _ => {}
        }
    }
    Ok(())
}

/// In a `duos_tavern:` scenario, a player's steps name their player (`{player: 1, pass: 0}`)
/// and the team's steps (`start_turn`, `fight: {team: ...}`, `take_from_pool`, `expect`) don't;
/// `set` is the team's or, with a player, theirs. Team `set` patches take `players` as a list.
fn team_steps(steps: &mut [Step]) -> Result<(), String> {
    for step in steps {
        let desc = &step.desc;
        match (&mut step.kind, step.player) {
            (
                StepKind::If {
                    then, otherwise, ..
                },
                _,
            ) => {
                team_steps(then)?;
                team_steps(otherwise)?;
            }
            (StepKind::Repeat { steps, .. }, _) => team_steps(steps)?,
            (StepKind::Set(patch), None) => {
                *patch =
                    team_patch(patch.clone(), "set").map_err(|e| format!("step `{desc}`: {e}"))?
            }
            (StepKind::Set(patch), Some(_)) => {
                player_patch(patch, "set").map_err(|e| format!("step `{desc}`: {e}"))?
            }
            (StepKind::Fight(_) | StepKind::Simulate(_), _) => {
                return Err(format!(
                    "step `{desc}`: a Duos team fights an opponent team: \
                     `fight: {{team: [<warband>, <warband>], first, seed}}`"
                ))
            }
            (
                StepKind::StartTurn
                | StepKind::TakeFromPool(_)
                | StepKind::DuosFight(_)
                | StepKind::Expect(_),
                Some(_),
            ) => {
                return Err(format!(
                    "step `{desc}`: this is a team step: it takes no `player:`"
                ))
            }
            (
                StepKind::StartTurn
                | StepKind::TakeFromPool(_)
                | StepKind::DuosFight(_)
                | StepKind::Expect(_),
                None,
            ) => {}
            (_, None) => {
                return Err(format!(
                    "step `{desc}`: a player's step needs `player: 0` or `player: 1` \
                     (`{{player: 1, pass: 0}}`)"
                ))
            }
            (_, Some(_)) => {}
        }
    }
    Ok(())
}

/// The setup of a `duos_tavern:` scenario: its catalog (default `duos`) and its `DuosTavern`
/// patch.
fn compile_duos_tavern(value: Value) -> Result<(String, Value), String> {
    let mut patch = match value {
        Value::Null => Mapping::new(),
        Value::Mapping(m) => m,
        other => {
            return Err(format!(
                "`duos_tavern:` must be a mapping, got {}",
                show(&other)
            ))
        }
    };
    let catalog = match patch.remove("catalog") {
        None => "duos".to_string(),
        Some(Value::String(name)) => name,
        Some(other) => {
            return Err(format!(
                "`duos_tavern.catalog` must be a catalog name, got {}",
                show(&other)
            ))
        }
    };
    cards::catalog_for(&catalog).map_err(|e| format!("duos_tavern.catalog: {e}"))?;
    let patch = team_patch(Value::Mapping(patch), "duos_tavern")?;
    Ok((catalog, patch))
}

/// A `DuosTavern` patch: `players` may list the two players' patches (`[<player 0>, <player
/// 1>]`, `null` for no change); a player's patch can't set the team's Health or Armor.
fn team_patch(value: Value, path: &str) -> Result<Value, String> {
    let Value::Mapping(mut fields) = value else {
        return Ok(value);
    };
    if let Some(players) = fields.get_mut("players") {
        if let Value::Sequence(list) = players {
            if list.len() != 2 {
                return Err(format!(
                    "`{path}.players` lists the two players' patches (player 0, player 1), got \
                     {} item(s)",
                    list.len()
                ));
            }
            let mut by_index = Mapping::new();
            for (i, player) in list.iter().enumerate() {
                if !player.is_null() {
                    by_index.insert(Value::from(i as u64), player.clone());
                }
            }
            *players = Value::Mapping(by_index);
        }
        if let Value::Mapping(by_index) = players {
            for (i, player) in by_index.iter() {
                player_patch(player, &format!("{path}.players[{}]", show(i)))?;
            }
        }
    }
    Ok(Value::Mapping(fields))
}

/// A player's patch can't set `health` or `armor`: they are the team's
/// (`docs/duos_tavern.md` §3).
fn player_patch(value: &Value, path: &str) -> Result<(), String> {
    if let Some(fields) = value.as_mapping() {
        for key in ["health", "armor"] {
            if fields.contains_key(key) {
                return Err(format!(
                    "`{path}.{key}`: Health and Armor are the team's: set `{key}` on the team"
                ));
            }
        }
    }
    Ok(())
}

fn compile_steps(list: &[Value], prefix: &str) -> Result<Vec<Step>, String> {
    list.iter()
        .enumerate()
        .map(|(i, value)| {
            let desc = describe(value);
            let (player, value) =
                split_player(value).map_err(|e| format!("step {prefix}{} `{desc}`: {e}", i + 1))?;
            let kind = step_kind(&value, &format!("{prefix}{}.", i + 1))
                .map_err(|e| format!("step {prefix}{} `{desc}`: {e}", i + 1))?;
            Ok(Step { desc, player, kind })
        })
        .collect()
}

/// A step tagged with its player (`{player: 1, pass: 0}`): the player, and the step without the
/// tag.
fn split_player(value: &Value) -> Result<(Option<usize>, Value), String> {
    let Some(fields) = value.as_mapping().filter(|m| m.contains_key("player")) else {
        return Ok((None, value.clone()));
    };
    let player = fields
        .get("player")
        .and_then(Value::as_u64)
        .filter(|&p| p <= 1)
        .ok_or_else(|| format!("`player` is 0 or 1, got {}", show(&fields["player"])))?;
    let mut rest = fields.clone();
    rest.remove("player");
    if rest.contains_key("if") || rest.contains_key("repeat") {
        return Err("`player:` goes on a single step, not on `if` or `repeat`".to_string());
    }
    if rest.is_empty() {
        return Err("`player:` needs a step (`{player: 1, pass: 0}`)".to_string());
    }
    Ok((Some(player as usize), Value::Mapping(rest)))
}

/// A compact description of a step.
fn describe(value: &Value) -> String {
    match value
        .as_mapping()
        .and_then(|m| m.keys().next())
        .and_then(Value::as_str)
    {
        Some(key @ ("expect" | "if" | "repeat")) => key.to_string(),
        _ => {
            let mut text = show(value);
            if text.len() > 100 {
                let mut end = 100;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                text.push_str("...");
            }
            text
        }
    }
}

fn step_kind(value: &Value, prefix: &str) -> Result<StepKind, String> {
    let m = match value {
        Value::String(name) => {
            return match name.as_str() {
                "start_turn" => Ok(StepKind::StartTurn),
                "sync_all_auras" => Ok(StepKind::SyncAllAuras),
                "refresh" => Ok(StepKind::Action(Action::Refresh)),
                "upgrade_tavern" => Ok(StepKind::Action(Action::UpgradeTavern)),
                "toggle_freeze" => Ok(StepKind::Action(Action::ToggleFreeze)),
                "end_turn" => Ok(StepKind::Action(Action::EndTurn)),
                "hero_power" => Ok(StepKind::Action(Action::HeroPower(None))),
                "hero_power_2" => Ok(StepKind::Action(Action::HeroPower2(None))),
                "dark_discovery" => Ok(StepKind::Action(Action::DarkDiscovery)),
                "exit_timewarp" => Ok(StepKind::Action(Action::ExitTimewarp)),
                "spin_wheel" => Ok(StepKind::SpinWheel(None)),
                other => Err(unknown_step(other)),
            };
        }
        Value::Mapping(m) => m,
        other => {
            return Err(format!(
                "a step is a name or a mapping, got {}",
                show(other)
            ))
        }
    };
    // A name step written as a mapping (`{player: 1, end_turn}`).
    if let Some((Value::String(name), Value::Null)) = m.iter().next().filter(|_| m.len() == 1) {
        if NAME_STEPS.contains(&name.as_str()) {
            return step_kind(&Value::String(name.clone()), prefix);
        }
    }
    if m.contains_key("if") {
        only_keys(m, &["if", "then", "else"])?;
        let branch = |key: &str| match m.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Sequence(list)) => compile_steps(list, &format!("{prefix}{key}.")),
            Some(other) => Err(format!(
                "`{key}` must be a list of steps, got {}",
                show(other)
            )),
        };
        return Ok(StepKind::If {
            condition: m.get("if").cloned().unwrap_or_default(),
            then: branch("then")?,
            otherwise: branch("else")?,
        });
    }
    if m.contains_key("repeat") {
        only_keys(m, &["repeat", "steps"])?;
        let times = m
            .get("repeat")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("`repeat` must be a count")?;
        let steps = match m.get("steps") {
            Some(Value::Sequence(list)) => compile_steps(list, prefix)?,
            _ => return Err("`repeat` needs `steps: [...]`".to_string()),
        };
        return Ok(StepKind::Repeat { times, steps });
    }
    if m.len() != 1 {
        return Err(
            "a step is a single-key mapping (`buy: 0`), if/then/else or repeat/steps".to_string(),
        );
    }
    let (key, arg) = m.iter().next().expect("one key");
    let name = key
        .as_str()
        .ok_or_else(|| format!("unknown step {}", show(key)))?;
    Ok(match name {
        "buy" => StepKind::Action(Action::Buy(index(arg)?)),
        "sell" => StepKind::Action(Action::Sell(index(arg)?)),
        "pass" => StepKind::Action(Action::Pass(index(arg)?)),
        "choose_discover" => StepKind::Action(Action::ChooseDiscover(index(arg)?)),
        "hero_power" => StepKind::Action(Action::HeroPower(match arg {
            Value::Null => None,
            target => Some(index(target)?),
        })),
        "hero_power_2" => StepKind::Action(Action::HeroPower2(match arg {
            Value::Null => None,
            target => Some(index(target)?),
        })),
        "choose_hero" => StepKind::Action(Action::ChooseHero(index(arg)?)),
        "choose_trinket" => StepKind::Action(Action::ChooseTrinket(index(arg)?)),
        "buy_timewarp" => StepKind::Action(Action::BuyTimewarp(index(arg)?)),
        "offer_dark_gifts" => StepKind::OfferDarkGifts(units::build_list(arg)?),
        "discover_prize" => StepKind::DiscoverPrize(
            arg.as_u64()
                .and_then(|t| u32::try_from(t).ok())
                .filter(|t| (1..=crate::darkmoon::MAX_TIER).contains(t))
                .ok_or("`discover_prize` takes a prize Tier, 1 to 4")?,
        ),
        "spin_wheel" => {
            let name = arg
                .as_str()
                .ok_or("`spin_wheel` takes a Wheel of Yogg-Saron outcome, or nothing")?;
            let o = crate::yogg::by_name(name)
                .ok_or_else(|| format!("unknown Wheel of Yogg-Saron outcome {name:?}"))?;
            StepKind::SpinWheel(Some(o.id))
        }
        "give_trinket" => StepKind::GiveTrinket(trinket_id(
            arg.as_str().ok_or("`give_trinket` takes a trinket name")?,
        )?),
        "offer_trinkets" => match arg {
            Value::String(kind) if kind == "lesser" => StepKind::DrawTrinketOffer(false),
            Value::String(kind) if kind == "greater" => StepKind::DrawTrinketOffer(true),
            Value::Sequence(names) => StepKind::OfferTrinkets(
                names
                    .iter()
                    .map(|n| trinket_id(n.as_str().ok_or("`offer_trinkets` takes trinket names")?))
                    .collect::<Result<_, String>>()?,
            ),
            other => {
                return Err(format!(
                    "`offer_trinkets` takes a list of trinket names, `lesser` or `greater`, got {}",
                    show(other)
                ))
            }
        },
        "set_hero" => StepKind::SetHero(hero_id(
            arg.as_str().ok_or("`set_hero` takes a hero name")?,
        )?),
        "offer_heroes" => StepKind::OfferHeroes(match arg {
            Value::Sequence(names) => names
                .iter()
                .map(|n| hero_id(n.as_str().ok_or("`offer_heroes` takes hero names")?))
                .collect::<Result<_, String>>()?,
            other => {
                return Err(format!(
                    "`offer_heroes` takes a list of hero names, got {}",
                    show(other)
                ))
            }
        }),
        "play" => StepKind::Action(match arg.as_mapping() {
            Some(m) if m.contains_key("hand") && m.contains_key("shop") => {
                only_keys(m, &["hand", "shop"])?;
                Action::PlayOnShop {
                    hand: index(&m["hand"])?,
                    shop: index(&m["shop"])?,
                }
            }
            Some(m) if m.contains_key("hand") => {
                only_keys(m, &["hand", "pos"])?;
                Action::Play {
                    hand: index(&m["hand"])?,
                    pos: optional_usize(m, "pos")?,
                }
            }
            _ => Action::Play {
                hand: index(arg)?,
                pos: None,
            },
        }),
        "reposition" => {
            let m = arg.as_mapping().ok_or("`reposition` takes {from, to}")?;
            only_keys(m, &["from", "to"])?;
            StepKind::Action(Action::Reposition {
                from: index(m.get("from").ok_or("`reposition` needs `from`")?)?,
                to: optional_usize(m, "to")?.ok_or("`reposition` needs `to`")?,
            })
        }
        "activate" => StepKind::Action(match arg.as_mapping() {
            Some(m) if m.contains_key("pos") => {
                only_keys(m, &["pos", "target"])?;
                Action::Activate {
                    pos: index(&m["pos"])?,
                    target: optional_usize(m, "target")?,
                }
            }
            _ => Action::Activate {
                pos: index(arg)?,
                target: None,
            },
        }),
        "add_to_hand" => StepKind::AddToHand(units::build_list(arg)?),
        "push_board" => StepKind::Push(Zone::Board, units::build_list(arg)?),
        "push_hand" => StepKind::Push(Zone::Hand, units::build_list(arg)?),
        "push_shop" => StepKind::Push(Zone::Shop, units::build_list(arg)?),
        "clear" => StepKind::Clear(match arg {
            Value::String(zone) => vec![Zone::parse(zone)?],
            Value::Sequence(zones) => zones
                .iter()
                .map(|z| Zone::parse(z.as_str().unwrap_or_default()))
                .collect::<Result<_, _>>()?,
            other => {
                return Err(format!(
                    "`clear` takes a zone or a list of zones, got {}",
                    show(other)
                ))
            }
        }),
        "set" => {
            if !arg.is_mapping() {
                return Err(format!(
                    "`set` takes a mapping of fields, got {}",
                    show(arg)
                ));
            }
            StepKind::Set(arg.clone())
        }
        "deal_hero_damage" => StepKind::DealHeroDamage(
            arg.as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("`deal_hero_damage` takes an amount")?,
        ),
        "apply_global_unit_auras" => {
            let m = arg
                .as_mapping()
                .filter(|m| m.len() == 1)
                .ok_or("`apply_global_unit_auras` takes {<zone>: <index>}")?;
            let (zone, at) = m.iter().next().expect("one key");
            StepKind::ApplyGlobalUnitAuras(
                Zone::parse(zone.as_str().unwrap_or_default())?,
                index(at)?,
            )
        }
        "take_from_pool" => StepKind::TakeFromPool(card_ids(arg)?),
        "play_blood_gems" => {
            let usage = "`play_blood_gems` takes {<zone>: <index>, count: <n>}";
            let m = arg.as_mapping().filter(|m| m.len() == 2).ok_or(usage)?;
            let count = m
                .get("count")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or(usage)?;
            let (zone, at) = m
                .iter()
                .find(|(key, _)| key.as_str() != Some("count"))
                .ok_or(usage)?;
            StepKind::PlayBloodGems(
                Zone::parse(zone.as_str().unwrap_or_default())?,
                index(at)?,
                count,
            )
        }
        "fight" if arg.as_mapping().is_some_and(|m| m.contains_key("team")) => {
            StepKind::DuosFight(Box::new(compile_duos_fight(arg)?))
        }
        "fight" => StepKind::Fight(Box::new(compile_fight(arg)?)),
        "simulate" => StepKind::Simulate(Box::new(compile_combat(arg)?)),
        "expect" => StepKind::Expect(arg.clone()),
        "expect_error" => StepKind::ExpectError(action(arg, prefix)?),
        "expect_legal" => StepKind::ExpectLegal(action(arg, prefix)?, true),
        "expect_illegal" => StepKind::ExpectLegal(action(arg, prefix)?, false),
        other => return Err(unknown_step(other)),
    })
}

/// The hero named `name` (`docs/heroes.md` §2.1).
pub(super) fn hero_id(name: &str) -> Result<HeroId, String> {
    heroes::by_name(name).map(|h| h.id).ok_or_else(|| {
        let names = heroes::table().iter().map(|h| h.name);
        let close = super::units::closest(name, names);
        if close.is_empty() {
            format!("unknown hero {name:?}")
        } else {
            format!("unknown hero {name:?} (did you mean {}?)", close.join(", "))
        }
    })
}

/// The trinket named `name` (`docs/trinkets.md` §8.3).
pub(super) fn trinket_id(name: &str) -> Result<CardId, String> {
    trinkets::by_name(name).map(|t| t.id).ok_or_else(|| {
        let names = trinkets::table().iter().map(|t| t.name);
        let close = super::units::closest(name, names);
        if close.is_empty() {
            format!("unknown trinket {name:?}")
        } else {
            format!(
                "unknown trinket {name:?} (did you mean {}?)",
                close.join(", ")
            )
        }
    })
}

fn unknown_step(name: &str) -> String {
    format!("unknown step `{name}` (steps: {STEP_NAMES})")
}

/// A card name, or a list of them, as card ids.
fn card_ids(value: &Value) -> Result<Vec<CardId>, String> {
    let names: Vec<&Value> = match value {
        Value::Sequence(list) => list.iter().collect(),
        one => vec![one],
    };
    names
        .into_iter()
        .map(|name| match name.as_str() {
            Some(name) => Ok(card_index().resolve(name)?.card_id),
            None => Err(format!("expected a card name, got {}", show(name))),
        })
        .collect()
}

/// The Tavern action a step performs (`expect_error: buy: 0`).
fn action(value: &Value, prefix: &str) -> Result<Action, String> {
    match step_kind(value, prefix)? {
        StepKind::Action(action) => Ok(action),
        _ => Err(format!("{} is not a Tavern action", show(value))),
    }
}

fn index(value: &Value) -> Result<Index, String> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .map(Index::At)
            .ok_or_else(|| format!("bad index {n}")),
        Value::String(_) | Value::Mapping(_) => Ok(Index::Find(value.clone())),
        other => Err(format!(
            "expected an index or a matcher, got {}",
            show(other)
        )),
    }
}

fn optional_usize(m: &Mapping, key: &str) -> Result<Option<usize>, String> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a position, got {}", show(v))),
    }
}

fn only_keys(m: &Mapping, keys: &[&str]) -> Result<(), String> {
    for key in m.keys() {
        if !key.as_str().is_some_and(|k| keys.contains(&k)) {
            return Err(format!(
                "unknown key {} (keys: {})",
                show(key),
                keys.join(", ")
            ));
        }
    }
    Ok(())
}

fn units_or_tavern(value: &Value, field: &str) -> Result<FromTavern<Vec<Unit>>, String> {
    match value.as_str() {
        Some("tavern") => Ok(FromTavern::Tavern),
        _ => units::build_list(value)
            .map(FromTavern::Given)
            .map_err(|e| format!("{field}: {e}")),
    }
}

fn auras(value: &Value, field: &str) -> Result<PlayerAuras, String> {
    let mut auras = PlayerAuras::default();
    if !value.is_null() {
        patch::apply(&mut auras, value).map_err(|e| format!("{field}: {e}"))?;
    }
    Ok(auras)
}

fn auras_or_tavern(value: &Value, field: &str) -> Result<FromTavern<PlayerAuras>, String> {
    match value.as_str() {
        Some("tavern") => Ok(FromTavern::Tavern),
        _ => auras(value, field).map(FromTavern::Given),
    }
}

fn compile_combat(value: &Value) -> Result<CombatPlan, String> {
    let raw: RawCombat =
        serde_yaml::from_value(value.clone()).map_err(|e| format!("combat: {e}"))?;
    Ok(CombatPlan {
        seed: raw.seed,
        board_a: units_or_tavern(&raw.board_a, "board_a")?,
        board_b: units_or_tavern(&raw.board_b, "board_b")?,
        hand_a: units_or_tavern(&raw.hand_a, "hand_a")?,
        hand_b: units_or_tavern(&raw.hand_b, "hand_b")?,
        hero_tier_a: raw.hero_tier_a,
        hero_tier_b: raw.hero_tier_b,
        auras_a: auras_or_tavern(&raw.auras_a, "auras_a")?,
        auras_b: auras_or_tavern(&raw.auras_b, "auras_b")?,
    })
}

fn compile_fight(value: &Value) -> Result<FightPlan, String> {
    let raw: RawFight = serde_yaml::from_value(value.clone()).map_err(|e| format!("fight: {e}"))?;
    Ok(FightPlan {
        seed: raw.seed,
        board: units::build_list(&raw.board).map_err(|e| format!("board: {e}"))?,
        tier: raw.tier,
        auras: auras(&raw.auras, "auras")?,
        hand: units::build_list(&raw.hand).map_err(|e| format!("hand: {e}"))?,
    })
}

/// A Duos team's fight: `{team: [<player 0's warband>, <player 1's>], first, seed}`, the
/// opponent team's warbands as in a `duos:` combat.
fn compile_duos_fight(value: &Value) -> Result<DuosFightPlan, String> {
    let raw: RawDuosFight =
        serde_yaml::from_value(value.clone()).map_err(|e| format!("fight: {e}"))?;
    if raw.first > 1 {
        return Err(format!(
            "fight.first is the opponent's player whose warband fights first: 0 or 1, got {}",
            raw.first
        ));
    }
    let warbands = match &raw.team {
        Value::Sequence(list) if list.len() == 2 => [
            compile_warband(&list[0], "fight.team[0]")?,
            compile_warband(&list[1], "fight.team[1]")?,
        ],
        other => {
            return Err(format!(
                "fight.team must list the opponent team's two warbands (player 0, player 1), \
                 got {}",
                show(other)
            ))
        }
    };
    Ok(DuosFightPlan {
        seed: raw.seed,
        team: DuosTeam {
            warbands,
            first: raw.first,
        },
    })
}

fn compile_duos(value: &Value) -> Result<DuosPlan, String> {
    let raw: RawDuos = serde_yaml::from_value(value.clone()).map_err(|e| format!("duos: {e}"))?;
    Ok(DuosPlan {
        seed: raw.seed,
        team_a: compile_team(&raw.team_a, raw.first_a, "a")?,
        team_b: compile_team(&raw.team_b, raw.first_b, "b")?,
    })
}

/// A Duos team: its two players' warbands (`team_<x>: [<player 0>, <player 1>]`) and the one
/// that fights first (`first_<x>`).
fn compile_team(value: &Value, first: usize, x: &str) -> Result<DuosTeam, String> {
    if first > 1 {
        return Err(format!(
            "duos.first_{x} is the player whose warband fights first: 0 or 1, got {first}"
        ));
    }
    let Value::Sequence(list) = value else {
        return Err(format!(
            "duos.team_{x} must list the team's two warbands (player 0, player 1), got {}",
            show(value)
        ));
    };
    let [player_0, player_1] = list.as_slice() else {
        return Err(format!(
            "duos.team_{x} must list the team's two warbands (player 0, player 1), got {}",
            list.len()
        ));
    };
    Ok(DuosTeam {
        warbands: [
            compile_warband(player_0, &format!("team_{x}[0]"))?,
            compile_warband(player_1, &format!("team_{x}[1]"))?,
        ],
        first,
    })
}

/// A Duos warband: a mapping `{board, hand, auras, hero_tier}`, or just its board (a list of
/// unit specs).
fn compile_warband(value: &Value, field: &str) -> Result<Warband, String> {
    if value.is_sequence() {
        let board = units::build_list(value).map_err(|e| format!("{field}: {e}"))?;
        return Ok(Warband::new(board));
    }
    let raw: RawWarband = serde_yaml::from_value(value.clone()).map_err(|e| {
        format!("{field}: a warband is a mapping (board, hand, auras, hero_tier) or a board: {e}")
    })?;
    Ok(Warband {
        board: units::build_list(&raw.board).map_err(|e| format!("{field}.board: {e}"))?,
        hand: units::build_list(&raw.hand).map_err(|e| format!("{field}.hand: {e}"))?,
        auras: auras(&raw.auras, &format!("{field}.auras"))?,
        hero_tier: raw.hero_tier,
    })
}
