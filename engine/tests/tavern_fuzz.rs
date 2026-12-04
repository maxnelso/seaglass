//! Invariant fuzzer over full random Solo games (`docs/tavern.md`, `docs/combat.md`).
//!
//! 2 to 8 players share one `CardPool` (the `full` catalog, sometimes a smaller one) and play
//! random Tavern turns through the public API: `start_turn`, then actions picked from
//! `valid_actions()` (biased toward buying, playing, selling and spells) until `EndTurn` or an
//! action cap. Then they fight in pairs (`TavernState::resolve_combat_pair`; the odd player out
//! fights the last eliminated player's ghost with `resolve_combat_against`), and players at 0
//! Health or less are eliminated, until one is left or the turn cap. Some games give the players
//! extra maximum Gold or random cards first (Tier 7 minions, token spells), so that every card
//! gets played, and half of them give every player a random implemented hero (`docs/heroes.md`),
//! whose Hero Power the policy uses like any action. Every turn the players get a real lobby
//! (`seaglass::lobby::Lobby`, `docs/tavern.md` §3.1: the coming pairings, decided before the turns
//! start, and the last combats' warbands, opponents, deaths and featured outcome), and the cards
//! their Hero Powers make for the others (King Mukla's Bananas) are delivered after each start of
//! turn and each player's turn ([`check_lobby`]: views indexing their opponents, no gift left
//! over).
//!
//! After every action, start of turn and combat it checks:
//! - [`check_legality`]: `valid_actions()` lists each legal action once, `is_legal` agrees with it
//!   on every candidate action (each index up to one past its zone, and a huge one; a Duos `Pass`
//!   too, which Solo never allows), a pending Discover allows only `ChooseDiscover`, and `step()`
//!   accepts every listed action (all of them, on copies of the game, at
//!   `SEAGLASS_FUZZ_LOOKAHEAD` of the decision points);
//! - [`check_tavern`]: at most 7 minions on the board and 10 cards in hand, a Tier in 1..=6,
//!   minions in the Tavern with at least 1 Health and no negative Attack, no spell on the board,
//!   no empty or orphaned Discover, `max_gold`, `upgrade_cost` and Armor as specified, no three
//!   non-Golden copies left untripled, each unit matching its card (Tier, type, name, base
//!   stats), no leftover marker id or transient state, no Duos card or team counter in a Solo
//!   game and no minion of no pool offered by a Duos one's Discovers ([`check_game_cards`]);
//! - [`check_synced`]: re-syncing the auras changes nothing; [`check_round_trip`]: the state
//!   survives a serde round trip; [`check_pool_leaks`]: the pool holds at most the base copies
//!   and no copy leaves it for nowhere;
//! - per action: a rolled shop holds `shop_minion_slots` minions and one spell, prices are paid in
//!   Gold (less what the Hero Power gives back), a Health cost never kills, Upgrade goes up one
//!   Tier, a bought or Discovered card reaches the hand, a `Triple Reward` card cast offers
//!   minions of its Tier, a Golden played from hand gives one of the next Tier (an intrinsic one
//!   none), a Tavern spell counts as cast, the hero is never healed;
//! - per combat: [`check_battle`] (at most 7 survivors, all alive, outcome and `hero_damage` as
//!   specified, events framed by `BattleStart` / `BattleEnd`), [`check_battle_units`] (every unit
//!   accounted for by the events), the hero loses exactly the damage, and the Tavern keeps its
//!   minions, shop, Gold and Tier ([`check_combat_keeps_tavern`]).
//!
//! A panic is caught per game, so one run collects several failures, and every game is replayed
//! from its seed to check that it is deterministic. Failures are grouped by signature; the
//! earliest one of each group is kept as its repro (with `SEAGLASS_FUZZ_OUT`, written as a
//! snapshot of the state just before the failing call, which `SEAGLASS_FUZZ_REPRO` replays).
//! Games go on past the failures of known bugs ([`KNOWN_BUGS`], each kept as a `known_bug`
//! scenario until it is fixed), and `cargo test` fails only on new ones.
//! [`random_battles_keep_the_invariants`] checks the same combat invariants over random boards.
//! The `duos` module (`tavern_fuzz/duos.rs`) does all this over random Duos games too, per
//! player, with the team's own checks (`SEAGLASS_FUZZ_DUOS_*`, see its documentation).
//!
//! - `SEAGLASS_FUZZ_GAMES`: the number of games (default 12).
//! - `SEAGLASS_FUZZ_BATTLES`: the number of random battles (default 300).
//! - `SEAGLASS_FUZZ_SEED`: the first game's (or battle's) seed (default 1); game `i` uses
//!   `seed + i`.
//! - `SEAGLASS_FUZZ_THREADS`: worker threads (default: up to 4).
//! - `SEAGLASS_FUZZ_TURNS`: the turn cap, varied per game in `turns/2..=turns*3/2` (default 25).
//! - `SEAGLASS_FUZZ_LOOKAHEAD`: per mille of decision points at which every listed action is
//!   also stepped on a copy of the game (default 100; use the run's value to trace its games).
//! - `SEAGLASS_FUZZ_GAME=<seed>`: play that one game, printing its trace (and checking the pool
//!   after every action, to find the one that leaks).
//! - `SEAGLASS_FUZZ_OUT=<dir>`: write each failure group's repro snapshot there.
//! - `SEAGLASS_FUZZ_REPRO=<file>`: replay a repro snapshot's failing call, printing the result
//!   (a combat's events too).
//! - `SEAGLASS_FUZZ_STRICT=1`: fail on the known bugs too.
//! - `SEAGLASS_FUZZ_STOP_AT_KNOWN=1`: end a game at a known bug instead of going on.
//! - `SEAGLASS_FUZZ_CATALOG=<name>`: play every game on that catalog (`duos`: the Duos catalog, in
//!   Solo Taverns of a Duos game), instead of `full` or a smaller one.
//!
//! A big run, in release with the debug assertions and overflow checks on:
//!
//! ```sh
//! CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true \
//! SEAGLASS_FUZZ_GAMES=50000 SEAGLASS_FUZZ_BATTLES=3000000 SEAGLASS_FUZZ_THREADS=18 \
//! SEAGLASS_FUZZ_DUOS_GAMES=20000 SEAGLASS_FUZZ_DUOS_BATTLES=1000000 \
//! SEAGLASS_FUZZ_LOOKAHEAD=300 SEAGLASS_FUZZ_OUT=target/fuzz \
//!   cargo test --release -p seaglass --test tavern_fuzz random_ -- --nocapture --test-threads 1
//! ```

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use seaglass::cards::{self, CardFlags};
use seaglass::dark_gifts;
use seaglass::darkmoon;
use seaglass::heroes;
use seaglass::lobby::Lobby;
use seaglass::model::{HeroId, TeammateGift};
use seaglass::trinkets::{self, OfferClass};
use seaglass::{
    base_copies_for_tier, catalog_for, BattleOutcome, BattleResult, CardPool, CardTemplate,
    DeityKind, Event, PlayerAuras, Rng, Side, TavernAction, TavernState, Unit, UnitId,
    MAX_SHOP_SIZE,
};
use serde::{Deserialize, Serialize};

/// The Duos games: the same checks, per player, plus the team's.
#[path = "tavern_fuzz/duos.rs"]
mod duos;

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

/// Worker threads by default: a few, so that `cargo test` stays fast.
fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

fn env_or<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Run-wide settings, from the environment.
#[derive(Clone, Debug)]
struct Settings {
    games: u64,
    first_seed: u64,
    threads: usize,
    turns: u32,
    lookahead: u64,
    out: Option<String>,
    strict: bool,
    /// Go on past the failures of known bugs (`SEAGLASS_FUZZ_STOP_AT_KNOWN=1` stops there).
    continue_known: bool,
    /// The catalog of every game (`SEAGLASS_FUZZ_CATALOG`), instead of a random one.
    catalog: Option<&'static str>,
}

impl Settings {
    fn from_env() -> Self {
        Self {
            games: env_or("SEAGLASS_FUZZ_GAMES", 12),
            first_seed: env_or("SEAGLASS_FUZZ_SEED", 1),
            threads: env_or("SEAGLASS_FUZZ_THREADS", default_threads()).max(1),
            turns: env_or("SEAGLASS_FUZZ_TURNS", 25),
            lookahead: env_or("SEAGLASS_FUZZ_LOOKAHEAD", 100),
            out: std::env::var("SEAGLASS_FUZZ_OUT").ok(),
            strict: std::env::var("SEAGLASS_FUZZ_STRICT").is_ok_and(|v| v == "1"),
            continue_known: !std::env::var("SEAGLASS_FUZZ_STOP_AT_KNOWN").is_ok_and(|v| v == "1"),
            catalog: std::env::var("SEAGLASS_FUZZ_CATALOG")
                .ok()
                .map(|c| &*Box::leak(c.into_boxed_str())),
        }
    }
}

/// The catalogs a game can use besides `full`.
const SMALL_CATALOGS: [&str; 6] = [
    "tier1", "tier1_2", "tier1_3", "tier1_4", "tier1_5", "tier1_6",
];

/// One game's setup, drawn from its seed.
#[derive(Clone, Debug)]
struct Config {
    players: usize,
    catalog: &'static str,
    shop_spells: bool,
    max_turns: u32,
    /// Actions a player takes at most in one Tavern turn before ending it.
    action_cap: usize,
    /// The policy's weight for each [`Kind`] of action.
    weights: [u32; KINDS],
    armor: Vec<i32>,
    deities: Vec<DeityKind>,
    /// Extra maximum Gold every player starts with (as from `Strike Oil`s), so that some games
    /// reach high Tiers and full boards early.
    rich: u32,
    /// Cards given to players before the game (`add_to_hand`, as if Discovered), so that rare
    /// cards (Tier 7 minions, token spells) get played too: `(player, card)`.
    gifts: Vec<(usize, Unit)>,
    /// Each player's hero (`docs/heroes.md`), or none.
    heroes: Vec<Option<HeroId>>,
    /// The players are offered trinkets on turns 6 and 9 (`docs/trinkets.md` §3).
    trinkets: bool,
    /// The players have the Dark Discovery button (`docs/dark_gifts.md` §3).
    dark_gifts: bool,
}

impl Config {
    fn random(seed: u64, turns: u32) -> Self {
        let mut rng = Rng::new(seed ^ 0xC0F1_6000_5EED_0001);
        let players = 2 + rng.below(7);
        let catalog = if rng.below(5) == 0 {
            SMALL_CATALOGS[rng.below(SMALL_CATALOGS.len())]
        } else {
            "full"
        };
        let shop_spells = rng.below(10) != 0;
        let action_cap = 30 + rng.below(50);
        let mut weights = BASE_WEIGHTS;
        // A kind with a base weight of 0 (Pass) is never taken and draws nothing, so that adding
        // it left every seed's game as it was.
        for w in weights.iter_mut().take(PRE_HERO_KINDS).filter(|w| **w > 0) {
            // Between half and twice the base weight, so games lean different ways.
            *w = (*w * (2 + rng.below(7) as u32) / 4).max(1);
        }
        let armor = (0..players).map(|_| rng.below(11) as i32).collect();
        let deities = (0..players)
            .map(|_| [DeityKind::CThun, DeityKind::YShaarj, DeityKind::None][rng.below(3)])
            .collect();
        let rich = if rng.below(4) == 0 {
            3 + rng.below(13) as u32
        } else {
            0
        };
        let mut gifts = Vec::new();
        if rng.below(2) == 0 {
            let minions = cards::all_templates();
            let spells = cards::spells::all_spells();
            for player in 0..players {
                for _ in 0..1 + rng.below(3) {
                    let card = if rng.below(5) < 3 {
                        let mut unit = minions[rng.below(minions.len())].instantiate();
                        if rng.below(5) == 0 {
                            unit.make_golden();
                        }
                        unit
                    } else {
                        spells[rng.below(spells.len())].clone()
                    };
                    gifts.push((player, card));
                }
            }
        }
        // The Dark Discovery button, from an RNG of its own: in half the games. (Drawn before the
        // heroes, which offer the Dark Gift heroes only with it.)
        let dark_gifts = Rng::new(seed ^ 0xDA2C_61F7_0000_0001).below(2) == 0;
        // Heroes come from an RNG of their own, so that adding them left every seed's other
        // choices as they were: in half the games, every player gets a random implemented hero.
        let mut hero_rng = Rng::new(seed ^ 0x4E20_E5ED_0000_0001);
        let heroes = if hero_rng.below(2) == 0 {
            let duos = catalog.starts_with("duos");
            heroes::draw_offers(players, 1, duos, dark_gifts, &mut hero_rng)
                .into_iter()
                .map(|offer| offer.first().copied())
                .collect()
        } else {
            vec![None; players]
        };
        // Trinkets too, from an RNG of their own: offered in half the games.
        let trinkets = Rng::new(seed ^ 0x7121_4E75_0000_0001).below(2) == 0;
        Self {
            players,
            catalog,
            shop_spells,
            max_turns: turns / 2 + rng.below(turns as usize + 1) as u32,
            action_cap,
            weights,
            armor,
            deities,
            rich,
            gifts,
            heroes,
            trinkets,
            dark_gifts,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The random policy
// ---------------------------------------------------------------------------------------------

/// What an action does, for the policy's weights.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    BuyMinion,
    BuySpell,
    PlayMinion,
    PlaySpell,
    PlayOnShop,
    Sell,
    Reposition,
    Activate,
    Refresh,
    Upgrade,
    Freeze,
    EndTurn,
    Discover,
    /// A Duos Pass, which a Solo game never allows.
    Pass,
    /// Using the Hero Power (`docs/heroes.md` §5).
    HeroPower,
    /// Choosing a hero (`docs/heroes.md` §6).
    ChooseHero,
    /// Picking a trinket (`docs/trinkets.md` §4).
    ChooseTrinket,
    /// Using the Dark Discovery button (`docs/dark_gifts.md` §3).
    DarkDiscovery,
    /// Buying a card in the Timewarped Tavern (`docs/timewarp.md` §3).
    BuyTimewarp,
    /// Leaving the Timewarped Tavern early (`docs/timewarp.md` §3).
    ExitTimewarp,
}

const KINDS: usize = 20;

/// The kinds there were before heroes: only their weights vary per game, so that adding heroes
/// left every seed's configuration as it was.
const PRE_HERO_KINDS: usize = 14;

/// Base weights, indexed by `Kind as usize`: mostly buying and playing, so games develop.
const BASE_WEIGHTS: [u32; KINDS] = [
    30, 15, 40, 30, 12, 8, 2, 15, 6, 8, 2, 3, 1, 0, 12, 1, 1, 6, 8, 1,
];

fn kind_of(s: &TavernState, action: &TavernAction) -> Kind {
    match *action {
        TavernAction::Buy { shop_index } => {
            if s.shop.get(shop_index).is_some_and(|u| u.is_spell) {
                Kind::BuySpell
            } else {
                Kind::BuyMinion
            }
        }
        TavernAction::Play { hand_index, .. } => {
            if s.hand.get(hand_index).is_some_and(|u| u.is_spell) {
                Kind::PlaySpell
            } else {
                Kind::PlayMinion
            }
        }
        TavernAction::PlayOnShop { .. } => Kind::PlayOnShop,
        TavernAction::Sell { .. } => Kind::Sell,
        TavernAction::Reposition { .. } => Kind::Reposition,
        TavernAction::Activate { .. } => Kind::Activate,
        TavernAction::Refresh => Kind::Refresh,
        TavernAction::UpgradeTavern => Kind::Upgrade,
        TavernAction::ToggleFreeze => Kind::Freeze,
        TavernAction::EndTurn => Kind::EndTurn,
        TavernAction::ChooseDiscover { .. } => Kind::Discover,
        TavernAction::Pass { .. } => Kind::Pass,
        TavernAction::HeroPower { .. } | TavernAction::HeroPower2 { .. } => Kind::HeroPower,
        TavernAction::ChooseHero { .. } => Kind::ChooseHero,
        TavernAction::ChooseTrinket { .. } => Kind::ChooseTrinket,
        TavernAction::DarkDiscovery => Kind::DarkDiscovery,
        TavernAction::BuyTimewarp { .. } => Kind::BuyTimewarp,
        TavernAction::ExitTimewarp => Kind::ExitTimewarp,
    }
}

/// Pick one of the `valid` actions: a kind by weight, then an action of that kind uniformly.
fn choose(
    s: &TavernState,
    valid: &[TavernAction],
    weights: &[u32; KINDS],
    steps: usize,
    rng: &mut Rng,
) -> TavernAction {
    let mut by_kind: Vec<(Kind, Vec<TavernAction>)> = Vec::new();
    for a in valid {
        let kind = kind_of(s, a);
        match by_kind.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, list)) => list.push(*a),
            None => by_kind.push((kind, vec![*a])),
        }
    }
    let full_board = s.board.len() >= 7 && s.hand.iter().any(|u| !u.is_spell);
    let weight = |kind: Kind| -> u32 {
        let w = weights[kind as usize];
        match kind {
            Kind::Sell if full_board => w * 4,
            Kind::EndTurn => w + steps as u32 / 4,
            _ => w,
        }
    };
    let total: u32 = by_kind.iter().map(|(k, _)| weight(*k)).sum();
    let mut pick = rng.below(total as usize) as u32;
    for (kind, list) in &by_kind {
        let w = weight(*kind);
        if pick < w {
            return list[rng.below(list.len())];
        }
        pick -= w;
    }
    unreachable!("the pick lands in a kind")
}

// ---------------------------------------------------------------------------------------------
// Failures
// ---------------------------------------------------------------------------------------------

/// How a failure breaks the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum FailureKind {
    Crash,
    IllegalActionAccepted,
    LegalActionRejected,
    BrokenInvariant,
    Nondeterminism,
}

/// A broken invariant: its kind, a message without the varying details (the group it belongs
/// to) and the details.
#[derive(Clone, Debug)]
struct Violation {
    kind: FailureKind,
    what: String,
    detail: String,
}

fn violation(kind: FailureKind, what: impl Into<String>, detail: impl Into<String>) -> Violation {
    Violation {
        kind,
        what: what.into(),
        detail: detail.into(),
    }
}

fn broken(what: impl Into<String>, detail: impl Into<String>) -> Violation {
    violation(FailureKind::BrokenInvariant, what, detail)
}

/// The phase of the game an engine call belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Phase {
    StartTurn,
    /// A decision point: the checks of the state and of its actions, then the chosen action.
    Action,
    /// A listed action stepped on a copy of the game (see `SEAGLASS_FUZZ_LOOKAHEAD`).
    Lookahead,
    /// An action that `is_legal` accepts but `valid_actions` doesn't list, stepped on a copy.
    Unlisted,
    Combat,
    Ghost,
}

/// What the current engine call is, for failures (panics included).
#[derive(Clone, Debug)]
struct Call {
    index: u64,
    turn: u32,
    phase: Phase,
    /// A Duos game's team (`duos.rs`): `player` is then the player in it, and `opponent` the
    /// opposing team.
    team: Option<usize>,
    player: usize,
    opponent: Option<usize>,
    action: Option<TavernAction>,
}

impl Call {
    /// The call before a game's first one.
    fn first() -> Self {
        Call {
            index: 0,
            turn: 0,
            phase: Phase::StartTurn,
            team: None,
            player: 0,
            opponent: None,
            action: None,
        }
    }
}

/// One failure of one game.
#[derive(Clone, Debug)]
struct Failure {
    seed: u64,
    kind: FailureKind,
    /// The failure's group: its message with the numbers left out.
    signature: String,
    detail: String,
    call: Call,
    /// The cards involved: the acting card and the target, if any.
    cards: String,
}

/// `text` with every run of digits replaced by `#`.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_digits = false;
    for c in text.chars() {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push('#');
            }
            in_digits = true;
        } else {
            out.push(c);
            in_digits = false;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Panic capture
// ---------------------------------------------------------------------------------------------

thread_local! {
    /// Set while a game runs on this thread: its panics are recorded, not printed.
    static CAPTURING: RefCell<bool> = const { RefCell::new(false) };
    static LAST_PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let default = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if CAPTURING.with(|c| *c.borrow()) {
                let location = info
                    .location()
                    .map(|l| format!("{}:{}", l.file(), l.line()))
                    .unwrap_or_default();
                let payload = info.payload();
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "<non-string panic>".to_string());
                let mut text = format!("{location}: {message}");
                if std::env::var("SEAGLASS_FUZZ_BACKTRACE").is_ok() {
                    let _ = write!(text, "\n{}", std::backtrace::Backtrace::force_capture());
                }
                LAST_PANIC.with(|p| *p.borrow_mut() = Some(text));
            } else {
                default(info);
            }
        }));
    });
}

// ---------------------------------------------------------------------------------------------
// Invariants
// ---------------------------------------------------------------------------------------------

fn unit_desc(u: &Unit) -> String {
    let golden = if u.is_golden { "golden " } else { "" };
    if u.is_spell {
        format!("spell {}", u.name)
    } else {
        format!("{golden}{} {}/{}", u.name, u.attack, u.health)
    }
}

fn units_desc(units: &[Unit]) -> String {
    let names: Vec<String> = units.iter().map(unit_desc).collect();
    format!("[{}]", names.join(", "))
}

/// The checks of one Tavern state, between engine calls (`docs/tavern.md` §2, §3, §5, §6).
fn check_tavern(s: &TavernState) -> Result<(), Violation> {
    check_tavern_with(s, true)
}

fn check_tavern_after_combat(s: &TavernState) -> Result<(), Violation> {
    check_tavern_with(s, false)
}

fn check_tavern_with(s: &TavernState, check_triples: bool) -> Result<(), Violation> {
    if !(1..=6).contains(&s.tavern_tier) {
        return Err(broken(
            "Tavern Tier out of 1..=6",
            format!("tier {}", s.tavern_tier),
        ));
    }
    if s.board.len() > 7 {
        return Err(broken(
            format!("board has {} minions", s.board.len()),
            units_desc(&s.board),
        ));
    }
    if s.hand.len() > 10 {
        return Err(broken(
            format!("hand has {} cards", s.hand.len()),
            units_desc(&s.hand),
        ));
    }
    // Bob's Tavern holds at most 7 cards, the tokens effects add to it included (`Demon Fodder`,
    // `Fishbait`; `docs/tavern.md` §3.2). A rolled shop holds `shop_minion_slots` minions
    // (`check_refilled_shop`).
    if s.shop.len() > MAX_SHOP_SIZE {
        return Err(broken(
            format!("shop has {} cards", s.shop.len()),
            units_desc(&s.shop),
        ));
    }
    if let Some(u) = s.board.iter().find(|u| u.is_spell) {
        return Err(broken(
            format!("a spell is on the board: {}", u.name),
            units_desc(&s.board),
        ));
    }
    for (zone, units) in [("board", &s.board), ("hand", &s.hand), ("shop", &s.shop)] {
        for u in units.iter().filter(|u| !u.is_spell) {
            if u.health < 1 {
                return Err(broken(
                    format!("a minion in the {zone} has {} Health: {}", u.health, u.name),
                    units_desc(units),
                ));
            }
            if u.attack < 0 {
                return Err(broken(
                    format!("a minion in the {zone} has {} Attack: {}", u.attack, u.name),
                    units_desc(units),
                ));
            }
        }
    }
    match &s.discover_pending {
        Some(opts) if opts.is_empty() => {
            return Err(broken("an empty Discover is pending", ""));
        }
        None if !s.discover_queue.is_empty() => {
            return Err(broken(
                "a Discover is queued but none is pending",
                format!("{} queued", s.discover_queue.len()),
            ));
        }
        _ => {}
    }
    if s.turn >= 1 {
        let expected = (2 + s.turn).min(10) + s.auras.base_max_gold_bonus;
        if s.max_gold != expected {
            return Err(broken(
                format!(
                    "max_gold is {} on turn {} (expected {expected})",
                    s.max_gold, s.turn
                ),
                format!("base_max_gold_bonus {}", s.auras.base_max_gold_bonus),
            ));
        }
    }
    if s.tavern_tier == 6 && s.upgrade_cost != 0 {
        return Err(broken(
            format!("upgrade_cost is {} at Tier 6", s.upgrade_cost),
            "",
        ));
    }
    if s.tavern_tier < 6 && s.upgrade_cost > s.base_upgrade_price() {
        return Err(broken(
            format!(
                "upgrade_cost is {} at Tier {} (base {})",
                s.upgrade_cost,
                s.tavern_tier,
                s.base_upgrade_price()
            ),
            "",
        ));
    }
    if s.armor < 0 {
        return Err(broken(format!("armor is {}", s.armor), ""));
    }
    if s.gold > 1000 {
        return Err(broken(format!("gold is {}", s.gold), "an underflow?"));
    }
    check_units(s)?;
    check_transients(s)?;
    check_game_cards(s)?;
    // Three non-Golden copies across board and hand form a Triple, unless its Golden has no room
    // in the hand: the copies are taken from the board first (`docs/tavern.md` §5).
    let mut copies: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for (u, in_hand) in s
        .board
        .iter()
        .map(|u| (u, false))
        .chain(s.hand.iter().map(|u| (u, true)))
    {
        let eligible = !u.is_spell
            && !u.is_golden
            && !u.intrinsic_golden
            && u.card_id != 0
            && !cards::hooks(u.card_id).has(CardFlags::NO_TRIPLE);
        if eligible {
            let (on_board, held) = copies.entry(u.card_id).or_default();
            *if in_hand { held } else { on_board } += 1;
        }
    }
    // (A Hero Power can change the copies a Triple takes: Mister Clocksworth's 2.)
    // Post-combat triples resolve on `start_turn`, so between combat and `start_turn`
    // combat-generated cards may sit in hand untripled.
    let untripled = if check_triples {
        copies.iter().find(|(&cid, &(on_board, held))| {
            // (A trinket can change it for some minions: Designer Eyepatch's Pirates.)
            let n = s.triple_copies_for(cid);
            let from_hand = held.min(n - on_board.min(n));
            on_board + held >= n && s.hand.len() - from_hand < 10
        })
    } else {
        None
    };
    if let Some((&cid, &(on_board, held))) = untripled {
        let n = on_board + held;
        let name = s
            .board
            .iter()
            .chain(&s.hand)
            .find(|u| u.card_id == cid)
            .map(|u| u.name.clone())
            .unwrap_or_default();
        return Err(broken(
            "enough non-Golden copies of a minion did not form a Triple",
            format!(
                "{n} copies of {name}: board {} hand {}",
                units_desc(&s.board),
                units_desc(&s.hand)
            ),
        ));
    }
    check_trinkets(s)?;
    check_dark_gifts(s)?;
    check_darkmoon(s)
}

/// Darkmoon Prizes (`docs/darkmoon_prizes.md` §2.2, §3, §7.3): a prize spell costs 0 and is never
/// in the Tavern; a Discover whose options are all prizes offers different prizes of one Tier.
fn check_darkmoon(s: &TavernState) -> Result<(), Violation> {
    let prompts = s.discover_pending.iter().chain(&s.discover_queue);
    let cards = s.board.iter().chain(&s.hand).chain(&s.waiting_for_hand);
    for unit in cards.chain(prompts.clone().flatten()) {
        if darkmoon::data(unit.card_id).is_some_and(|p| !p.minion)
            && (!unit.is_spell || unit.spell_cost != 0)
        {
            return Err(broken(
                "a prize spell isn't a 0-Gold spell",
                format!(
                    "{} (spell {}, cost {})",
                    unit.name, unit.is_spell, unit.spell_cost
                ),
            ));
        }
    }
    if let Some(prize) = s.shop.iter().find(|u| darkmoon::is_prize(u.card_id)) {
        return Err(broken("a prize is in the Tavern", prize.name.clone()));
    }
    for options in prompts {
        let tiers: BTreeSet<u32> = options
            .iter()
            .filter_map(|u| darkmoon::data(u.card_id).map(|p| p.tier))
            .collect();
        if tiers.is_empty() || options.iter().any(|u| !darkmoon::is_prize(u.card_id)) {
            continue;
        }
        let ids: BTreeSet<u32> = options.iter().map(|u| u.card_id).collect();
        if tiers.len() != 1 || ids.len() != options.len() || options.len() > darkmoon::OFFER_COUNT {
            return Err(broken(
                "a prize Discover isn't different prizes of one Tier",
                format!("{:?}", options.iter().map(|u| &u.name).collect::<Vec<_>>()),
            ));
        }
    }
    Ok(())
}

/// The Dark Gifts (`docs/dark_gifts.md` §2.2, §3): the button's uses within the rules (none
/// without the button), and every gift on a card an implemented one.
fn check_dark_gifts(s: &TavernState) -> Result<(), Violation> {
    let uses_ok = if s.dark_gifts_enabled {
        s.dark_discoveries_used <= dark_gifts::USES_PER_GAME
            && (s.dark_discoveries_used > 0 || !s.dark_discovery_used_this_turn)
    } else {
        s.dark_discoveries_used == 0 && !s.dark_discovery_used_this_turn
    };
    if !uses_ok {
        return Err(broken(
            "the Dark Discovery button's uses break its rules",
            format!(
                "enabled {}, used {} (this turn: {})",
                s.dark_gifts_enabled, s.dark_discoveries_used, s.dark_discovery_used_this_turn
            ),
        ));
    }
    let prompts = s.discover_pending.iter().chain(&s.discover_queue).flatten();
    let cards = s.board.iter().chain(&s.hand).chain(&s.shop).chain(prompts);
    for unit in cards.chain(&s.waiting_for_hand) {
        if let Some(g) = unit
            .dark_gifts
            .iter()
            .find(|g| !dark_gifts::is_implemented(g.card_id))
        {
            return Err(broken(
                "a card has a Dark Gift the engine doesn't implement",
                format!("{} has gift {}", unit.name, g.card_id),
            ));
        }
    }
    Ok(())
}

/// The options the Dark Discovery button just offered (`docs/dark_gifts.md` §4): at most 3,
/// different minions with one gift each, different gifts, of the turn's Tiers, passing the
/// minion filters, each gift one the minion could be offered on that turn.
fn check_dark_offer(s: &TavernState, opts: &[Unit], pool: &CardPool) -> Result<(), Violation> {
    let tiers = dark_gifts::button_tiers(s.turn);
    let mut ctx = dark_gifts::offer_ctx(s, pool, s.turn);
    ctx.lowest_tier = opts.iter().map(|u| u.tavern_tier).min().unwrap_or(0);
    let bad = opts.iter().enumerate().find_map(|(i, u)| {
        let t = cards::template(u.card_id)?;
        let gift = u
            .dark_gifts
            .first()
            .and_then(|g| dark_gifts::data(g.card_id));
        let ok = u.dark_gifts.len() == 1
            && tiers.contains(&u.tavern_tier)
            && dark_gifts::minion_allowed(s.turn, t)
            && opts[..i].iter().all(|o| o.card_id != u.card_id)
            && gift.is_some_and(|g| {
                opts[..i].iter().all(|o| o.dark_gifts[0].card_id != g.id)
                    && dark_gifts::offerable(&ctx, g, t, dark_gifts::GiftPool::Turn)
            });
        (!ok).then(|| format!("{} with gifts {:?}", u.name, u.dark_gifts))
    });
    let bad = bad.or_else(|| {
        opts.iter()
            .find(|u| cards::template(u.card_id).is_none())
            .map(|u| format!("{} is no catalog minion", u.name))
    });
    if opts.len() > dark_gifts::OFFER_COUNT || bad.is_some() {
        return Err(broken(
            "a Dark Discovery offer breaks its rules",
            format!(
                "turn {}: {} ({})",
                s.turn,
                units_desc(opts),
                bad.unwrap_or_default()
            ),
        ));
    }
    Ok(())
}

/// The player's trinkets and their offer (`docs/trinkets.md` §2.2, §3): owned trinkets are
/// implemented (two copies only of a copied one, §2.3); an offer is only for a player with offers
/// enabled, and holds at most 4 different offerable trinkets they don't own, at their cost or 2
/// less; an option that replaces a trinket (§3.5) may be free, and may be that trinket (kept).
fn check_trinkets(s: &TavernState) -> Result<(), Violation> {
    let owned: Vec<u32> = s.auras.trinkets.iter().map(|t| t.card_id).collect();
    for &id in &owned {
        if owned.iter().filter(|&&o| o == id).count() > 2 || !trinkets::is_implemented(id) {
            return Err(broken(
                "the player owns a trinket three times, or one that isn't implemented",
                format!("{owned:?}"),
            ));
        }
    }
    let options = &s.trinket_options;
    if options.is_empty() {
        return Ok(());
    }
    let offerable: Vec<u32> = trinkets::offerable(s.auras.duos_game)
        .map(|t| t.id)
        .collect();
    let bad = options.iter().enumerate().find(|(i, o)| {
        let cost = trinkets::data(o.card_id).map_or(0, |t| t.cost);
        let kept = o.replaces == Some(o.card_id);
        options[..*i].iter().any(|p| p.card_id == o.card_id)
            || (owned.contains(&o.card_id) && !kept)
            || o.replaces.is_some_and(|r| !owned.contains(&r))
            || !(offerable.contains(&o.card_id) || kept)
            || !(o.cost == cost
                || o.cost == cost.saturating_sub(trinkets::OFF_TYPE_DISCOUNT)
                || (o.cost == 0 && o.replaces.is_some()))
    });
    if !s.trinkets_enabled || options.len() > trinkets::OFFER_COUNT || bad.is_some() {
        return Err(broken(
            "a trinket offer breaks its rules",
            format!(
                "enabled {}, options {options:?}, owned {owned:?}",
                s.trinkets_enabled
            ),
        ));
    }
    Ok(())
}

/// A trinket offer just drawn at the start of turn 6 or 9 follows the offer rules
/// (`docs/trinkets.md` §3.2, §3.3) for the player's board and hand: its options are candidates at
/// their price, with a Neutral one and a cheap one if there are such candidates, at most one Off
/// one, and as many options as the candidates allow, up to 4. No other turn start offers any,
/// but for a trinket's own offer (its options replace it, `docs/trinkets.md` §3.5) or an offer a
/// trinket moved (`trinket_offer_kind`), whose kind is its options'.
fn check_trinket_offer(s: &TavernState) -> Result<(), Violation> {
    if s.trinket_options.iter().any(|o| o.replaces.is_some()) {
        return Ok(());
    }
    let moved = s
        .auras
        .trinkets
        .iter()
        .any(|t| cards::hooks(t.card_id).trinket_offer_kind.is_some());
    if moved && s.trinket_options.is_empty() {
        return Ok(());
    }
    let kind = s
        .trinket_options
        .first()
        .and_then(|o| trinkets::data(o.card_id))
        .map(|t| t.greater);
    let greater = match (s.turn, kind) {
        (_, Some(greater)) if moved => greater,
        (trinkets::LESSER_TURN, _) => false,
        (trinkets::GREATER_TURN, _) => true,
        _ if s.trinket_options.is_empty() => return Ok(()),
        _ => return Err(broken("trinkets are offered on another turn", "")),
    };
    if !s.trinkets_enabled {
        return Ok(());
    }
    let candidates = trinkets::candidates(s, greater);
    let options = &s.trinket_options;
    let class = |id: u32| candidates.iter().find(|c| c.0 == id).map(|c| c.1);
    let has = |f: &dyn Fn(&(u32, OfferClass, u32)) -> bool| candidates.iter().any(f);
    let off = candidates.iter().filter(|c| c.1 == OfferClass::Off).count();
    let expected_len = trinkets::OFFER_COUNT.min(candidates.len() - off + off.min(1));
    let problem = if let Some(o) = options
        .iter()
        .find(|o| !candidates.iter().any(|c| c.0 == o.card_id && c.2 == o.cost))
    {
        Some(format!("{o:?} is not a candidate at that price"))
    } else if has(&|c| c.1 == OfferClass::Neutral)
        && !options
            .iter()
            .any(|o| class(o.card_id) == Some(OfferClass::Neutral))
    {
        Some("no option without a type".to_string())
    } else if has(&|c| c.1 == OfferClass::Main)
        && !options
            .iter()
            .any(|o| class(o.card_id) == Some(OfferClass::Main))
    {
        Some("no option of the most common type".to_string())
    } else if has(&|c| c.2 <= trinkets::CHEAP_COST)
        && !options.iter().any(|o| o.cost <= trinkets::CHEAP_COST)
    {
        Some("no option of 2 Gold or less".to_string())
    } else if options
        .iter()
        .filter(|o| class(o.card_id) == Some(OfferClass::Off))
        .count()
        > 1
    {
        Some("more than one option of another type".to_string())
    } else if options.len() != expected_len {
        Some(format!(
            "{} options, {expected_len} expected",
            options.len()
        ))
    } else {
        None
    };
    match problem {
        Some(p) => Err(broken(
            format!("a trinket offer breaks its rules: {}", normalize(&p)),
            format!("{p}: options {options:?}, candidates {candidates:?}"),
        )),
        None => Ok(()),
    }
}

/// The ids at and above this mark a minion while an effect resolves (the targets of a spell, a
/// Battlecry or a Tavern attack, the distinct ids of a Tavern Rally): none is left once it has.
const MARKER_IDS: UnitId = 1 << 30;

/// The checks of each unit in the Tavern: no leftover marker id, the identity of its card
/// (Tier, type, name and base stats, doubled for a Golden), and its maximum stats.
fn check_units(s: &TavernState) -> Result<(), Violation> {
    let prompts = s.discover_pending.iter().chain(&s.discover_queue).flatten();
    let zones = s
        .board
        .iter()
        .map(|u| ("board", u))
        .chain(s.hand.iter().map(|u| ("hand", u)))
        .chain(s.shop.iter().map(|u| ("shop", u)))
        .chain(prompts.map(|u| ("Discover", u)));
    for (zone, u) in zones {
        if u.id >= MARKER_IDS {
            return Err(broken(
                format!("a marker id is left on a card in the {zone}"),
                format!("{} has id {}", unit_desc(u), u.id),
            ));
        }
        if u.is_spell {
            continue;
        }
        if let Some(t) = cards::template(u.card_id) {
            // (A card that is always Golden has its Golden stats printed.)
            let mult = if u.is_golden && !t.intrinsic_golden {
                2
            } else {
                1
            };
            let golden_name = format!("Golden {}", t.name);
            let problem = if u.tavern_tier != t.tavern_tier {
                Some(format!("Tier {} (card: {})", u.tavern_tier, t.tavern_tier))
            } else if u.tribe != t.tribe
                // (A Dark Gift can give it every type: `Amalgamation`.)
                && !(u.tribe == seaglass::Tribe::All && !u.dark_gifts.is_empty())
                // (A trinket that changes its text can give it types: `Bronzebeard Portrait`.)
                && !seaglass::trinkets::modifies(&s.auras, u.card_id)
            {
                Some(format!("type {:?} (card: {:?})", u.tribe, t.tribe))
            } else if u.name != t.name && u.name != golden_name {
                Some(format!("name {:?}", u.name))
            } else if (u.base_attack, u.base_health) != (t.attack * mult, t.health * mult) {
                Some(format!(
                    "base stats {}/{} (card: {}/{}, golden {})",
                    u.base_attack, u.base_health, t.attack, t.health, u.is_golden
                ))
            } else {
                None
            };
            if let Some(problem) = problem {
                return Err(broken(
                    format!("a minion in the {zone} doesn't match its card: {}", t.name),
                    problem,
                ));
            }
        }
        if zone != "shop" && (u.max_attack < u.attack || u.max_health < u.health) {
            return Err(broken(
                format!(
                    "a minion in the {zone} is above its maximum stats: {}",
                    u.name
                ),
                format!(
                    "{}/{} with maximum {}/{}",
                    u.attack, u.health, u.max_attack, u.max_health
                ),
            ));
        }
    }
    for opts in s.discover_pending.iter().chain(&s.discover_queue) {
        for (i, u) in opts.iter().enumerate() {
            if !from_a_warband(s, u) && opts[..i].iter().any(|o| o.card_id == u.card_id) {
                return Err(broken(
                    format!("a Discover offers the same card twice: {}", u.name),
                    units_desc(opts),
                ));
            }
        }
    }
    Ok(())
}

/// Whether the Discover option `u` was taken from another player's warband (the lobby's last
/// warbands: `Scabbs Cutterbutter`, `Mr. Bigglesworth`, `Murloc Holmes`), which may hold two copies
/// of a card, or a minion of no pool (`docs/tavern.md` §3.1). Only a Hero Power's options
/// (`to_hero_power`) come from there.
fn from_a_warband(s: &TavernState, u: &Unit) -> bool {
    u.to_hero_power
        && s.lobby
            .opponents
            .iter()
            .any(|o| o.last_warband.iter().any(|w| w.card_id == u.card_id))
}

/// The card ids of the Duos cards: the Duos-exclusive minions (those of the Duos pool and the
/// Naga-only ones, in no pool) and the Duos spells (`docs/duos_tavern.md` §8).
fn duos_card_ids() -> &'static BTreeSet<u32> {
    static IDS: std::sync::OnceLock<BTreeSet<u32>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        cards::duos_exclusive_catalog()
            .iter()
            .chain(&cards::duos_out_of_pool_catalog())
            .map(|t| t.card_id)
            .chain(cards::spells::all_duos_spells().iter().map(|u| u.card_id))
            .collect()
    })
}

/// Minions registered in no pool (`Expert Aviator` removed from Solo pool, and the Duos Naga-only
/// ones, `docs/duos_tavern.md` §8).
fn out_of_pool_ids() -> &'static BTreeSet<u32> {
    static IDS: std::sync::OnceLock<BTreeSet<u32>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        cards::solo_out_of_pool_catalog()
            .iter()
            .chain(&cards::duos_out_of_pool_catalog())
            .map(|t| t.card_id)
            .collect()
    })
}

/// A trinket prevented fatal combat damage (`trinket_prevent_fatal`: `Safety Patch`'s Ice Block,
/// `docs/trinkets.md` §6): the loss would have been fatal, nothing was lost, and the state of a
/// trinket with that hook changed (what allowed it was used up).
fn prevented_fatal(
    before: &seaglass::PlayerAuras,
    after: &seaglass::PlayerAuras,
    hp_before: i32,
    hp_after: i32,
    loss: i32,
) -> bool {
    hp_before - loss <= 0
        && hp_after == hp_before
        && before
            .trinkets
            .iter()
            .zip(&after.trinkets)
            .any(|(b, a)| cards::hooks(b.card_id).trinket_prevent_fatal.is_some() && b != a)
}

/// The cards come from the game's catalog (`docs/duos_tavern.md` §8): no Duos card in a Solo game
/// (its pool, its random cards and its shop spells are Solo ones), and no minion of no pool (the
/// Naga-only ones) offered by a Duos game's Discovers, unless the player's Hero Power kept it from
/// their warband (`Sylvanas Windrunner` offers the minions that died last combat) or takes it from
/// another player's warband ([`from_a_warband`]). (Nor by its
/// shop, `duos::check_shop_offers`, where a player's own minion can go: `Jandice Barov` swaps one
/// there.)
fn check_game_cards(s: &TavernState) -> Result<(), Violation> {
    let prompts = s.discover_pending.iter().chain(&s.discover_queue).flatten();
    if !s.auras.duos_game {
        // The team counters stay 0 in Solo (`docs/duos_tavern.md` §7.1).
        if s.auras.team_passes_this_turn != 0
            || s.auras.team_passes_this_game != 0
            || !s.auras.teammate_counters.is_empty()
        {
            return Err(broken(
                "a Solo player has team counters",
                format!(
                    "passes {}/{}, teammate_counters {:?}",
                    s.auras.team_passes_this_turn,
                    s.auras.team_passes_this_game,
                    s.auras.teammate_counters
                ),
            ));
        }
        let zones = s
            .board
            .iter()
            .map(|u| ("board", u))
            .chain(s.hand.iter().map(|u| ("hand", u)))
            .chain(s.shop.iter().map(|u| ("shop", u)))
            .chain(prompts.map(|u| ("Discover", u)));
        for (zone, u) in zones {
            if duos_card_ids().contains(&u.card_id) {
                return Err(broken(
                    format!("a Duos card in a Solo game's {zone}: {}", u.name),
                    unit_desc(u),
                ));
            }
        }
    } else {
        let kept = |id: u32| {
            s.hero().is_some_and(|h| {
                h.power
                    .stored
                    .iter()
                    .chain(h.second_power.iter().flat_map(|sp| &sp.stored))
                    .any(|u| u.card_id == id)
            })
        };
        for u in prompts {
            if out_of_pool_ids().contains(&u.card_id) && !from_a_warband(s, u) && !kept(u.card_id) {
                return Err(broken(
                    format!("a minion of no pool is offered in the Discover: {}", u.name),
                    unit_desc(u),
                ));
            }
        }
    }
    Ok(())
}

/// The state an action uses while it resolves is reset once it has: no play slot, no Triple
/// deferred, no cast being repeated, no Choose One being combined, and no Choose One target or
/// repeat without a prompt.
fn check_transients(s: &TavernState) -> Result<(), Violation> {
    let problem = if s.play_slot.is_some() {
        Some(format!("play_slot {:?}", s.play_slot))
    } else if s.triples_deferred {
        Some("triples_deferred".to_string())
    } else if s.repeating_cast {
        Some("repeating_cast".to_string())
    } else if s.combine_choose_one || s.defer_combined_choose_one {
        Some("combine_choose_one".to_string())
    } else if !s.pending_combined_choices.is_empty() {
        Some(format!(
            "{} pending_combined_choices",
            s.pending_combined_choices.len()
        ))
    } else if s.discover_pending.is_none() && s.pending_choice_target.is_some() {
        Some(format!(
            "pending_choice_target {:?}",
            s.pending_choice_target
        ))
    } else if s.discover_pending.is_none() && s.pending_choice_repeats != 0 {
        Some(format!(
            "pending_choice_repeats {}",
            s.pending_choice_repeats
        ))
    } else {
        None
    };
    match problem {
        Some(p) => Err(broken(
            format!("an action left its transient state set: {}", normalize(&p)),
            p,
        )),
        None => Ok(()),
    }
}

/// Re-syncing the "wherever this is" auras (`sync_all_auras`) changes nothing: the Tavern keeps
/// them in sync (`docs/tavern.md` §7.6).
fn check_synced(s: &TavernState) -> Result<(), Violation> {
    let mut synced = s.clone();
    synced.sync_all_auras();
    for (zone, before, after) in [
        ("board", &s.board, &synced.board),
        ("hand", &s.hand, &synced.hand),
        ("shop", &s.shop, &synced.shop),
    ] {
        if let Some((b, a)) = before.iter().zip(after).find(|(b, a)| b != a) {
            return Err(broken(
                format!(
                    "a minion in the {zone} changes when the auras are re-synced: {}",
                    b.name
                ),
                field_changes(b, a),
            ));
        }
    }
    let mut auras = synced.auras.clone();
    auras.hero_health = s.auras.hero_health;
    if auras != s.auras {
        return Err(broken(
            "the player auras change when re-synced",
            field_changes(&s.auras, &auras),
        ));
    }
    Ok(())
}

/// The fields of `before` that differ in `after`, as `field: before -> after`.
fn field_changes<T: Serialize>(before: &T, after: &T) -> String {
    let (Ok(serde_yaml::Value::Mapping(b)), Ok(serde_yaml::Value::Mapping(a))) =
        (serde_yaml::to_value(before), serde_yaml::to_value(after))
    else {
        return String::new();
    };
    let mut out = Vec::new();
    for (key, old) in &b {
        let new = a.get(key);
        if new != Some(old) {
            let show = |v: Option<&serde_yaml::Value>| {
                v.map(|v| yaml(v).trim().replace('\n', " "))
                    .unwrap_or_default()
            };
            out.push(format!(
                "{}: {} -> {}",
                show(Some(key)),
                show(Some(old)),
                show(new)
            ));
        }
    }
    out.join(", ")
}

/// Every unit of a battle is accounted for by its events (`docs/combat.md` §6): each one is on a
/// starting board (ids `0..len_a` for A, then B's) or summoned with a fresh id (`UnitSummoned`,
/// `DeityAwakened`), dies at most once (`Death`), attacks, is attacked and takes damage only
/// while alive, and the survivors are exactly the units of their side that didn't die.
fn check_battle_units(res: &BattleResult, len_a: usize, len_b: usize) -> Result<(), Violation> {
    let mut side_of: BTreeMap<UnitId, Side> = BTreeMap::new();
    for id in 0..len_a + len_b {
        side_of.insert(id as UnitId, if id < len_a { Side::A } else { Side::B });
    }
    let mut dead: BTreeSet<UnitId> = BTreeSet::new();
    let alive = |side_of: &BTreeMap<UnitId, Side>, dead: &BTreeSet<UnitId>, id: UnitId| {
        side_of.get(&id).copied().filter(|_| !dead.contains(&id))
    };
    for (i, ev) in res.events.iter().enumerate() {
        let problem = match ev {
            Event::UnitSummoned { side, unit, .. } | Event::DeityAwakened { side, unit, .. } => {
                side_of
                    .insert(*unit, *side)
                    .map(|_| format!("unit {unit} is summoned with an id already used"))
            }
            Event::Death { unit } => match alive(&side_of, &dead, *unit) {
                Some(_) => {
                    dead.insert(*unit);
                    None
                }
                None => Some(format!(
                    "unit {unit} dies, but it is unknown or already dead"
                )),
            },
            Event::AttackDeclared {
                side,
                attacker,
                target,
            } => {
                if alive(&side_of, &dead, *attacker) != Some(*side) {
                    Some(format!(
                        "unit {attacker} attacks for side {side:?}, but it isn't alive there"
                    ))
                } else if alive(&side_of, &dead, *target) != Some(side.other()) {
                    Some(format!(
                        "unit {target} is attacked, but it isn't an enemy alive"
                    ))
                } else {
                    None
                }
            }
            Event::DamageDealt { unit, .. } | Event::DivineShieldPopped { unit } => {
                alive(&side_of, &dead, *unit)
                    .is_none()
                    .then(|| format!("unit {unit} is hit, but it is unknown or dead"))
            }
            _ => None,
        };
        if let Some(problem) = problem {
            return Err(broken(
                format!("the battle's events don't add up: {}", normalize(&problem)),
                format!("event {i}: {problem}"),
            ));
        }
    }
    for (side, survivors, dead_units) in [
        (Side::A, &res.survivors_a, &res.dead_units_a),
        (Side::B, &res.survivors_b, &res.dead_units_b),
    ] {
        let expected: BTreeSet<UnitId> = side_of
            .iter()
            .filter(|(id, s)| **s == side && !dead.contains(id))
            .map(|(id, _)| *id)
            .collect();
        let got: BTreeSet<UnitId> = survivors.iter().map(|u| u.id).collect();
        if got != expected || got.len() != survivors.len() {
            return Err(broken(
                format!("the survivors of side {side:?} aren't the units that didn't die"),
                format!("survivors {got:?}, expected {expected:?}"),
            ));
        }
        // The dead units are the units of the side that died, once each.
        let died: BTreeSet<UnitId> = side_of
            .iter()
            .filter(|(id, s)| **s == side && dead.contains(id))
            .map(|(id, _)| *id)
            .collect();
        let listed: Vec<UnitId> = dead_units.iter().map(|u| u.id).collect();
        let listed_set: BTreeSet<UnitId> = listed.iter().copied().collect();
        if listed_set != died || listed.len() != died.len() {
            return Err(broken(
                format!("the dead units of side {side:?} aren't the units that died"),
                format!("dead_units {listed:?}, died {died:?}"),
            ));
        }
    }
    Ok(())
}

/// Every action a state could be asked to take, legal or not: each index up to one past its
/// zone's end, and a huge one.
fn candidate_actions(s: &TavernState) -> Vec<TavernAction> {
    let (b, h, sh) = (s.board.len(), s.hand.len(), s.shop.len());
    let opts = s.discover_pending.as_ref().map_or(0, |o| o.len());
    let far = usize::MAX;
    let mut out = Vec::new();
    for i in (0..=sh + 1).chain([far]) {
        out.push(TavernAction::Buy { shop_index: i });
    }
    for hand_index in (0..=h).chain([far]) {
        for board_pos in (0..=b + 1).chain([far]) {
            out.push(TavernAction::Play {
                hand_index,
                board_pos,
            });
        }
        for shop_index in (0..=sh).chain([far]) {
            out.push(TavernAction::PlayOnShop {
                hand_index,
                shop_index,
            });
        }
    }
    for board_pos in (0..=b).chain([far]) {
        out.push(TavernAction::Sell { board_pos });
        out.push(TavernAction::Activate {
            board_pos,
            target_pos: None,
        });
        for t in (0..=b.max(h).max(sh) + 1).chain([far]) {
            out.push(TavernAction::Activate {
                board_pos,
                target_pos: Some(t),
            });
        }
    }
    for from_pos in (0..=b).chain([far]) {
        for to_pos in (0..=b).chain([far]) {
            out.push(TavernAction::Reposition { from_pos, to_pos });
        }
    }
    for option_index in (0..=opts + 1).chain([far]) {
        out.push(TavernAction::ChooseDiscover { option_index });
    }
    for hand_index in (0..=h).chain([far]) {
        out.push(TavernAction::Pass { hand_index });
    }
    out.push(TavernAction::HeroPower { target: None });
    out.push(TavernAction::HeroPower2 { target: None });
    for t in (0..=b.max(h).max(sh + 7) + 1).chain([far]) {
        out.push(TavernAction::HeroPower { target: Some(t) });
        out.push(TavernAction::HeroPower2 { target: Some(t) });
    }
    for option_index in (0..=s.hero_options.len() + 1).chain([far]) {
        out.push(TavernAction::ChooseHero { option_index });
    }
    for option_index in (0..=s.trinket_options.len() + 1).chain([far]) {
        out.push(TavernAction::ChooseTrinket { option_index });
    }
    for option_index in (0..=s.timewarp_options.len() + 1).chain([far]) {
        out.push(TavernAction::BuyTimewarp { option_index });
    }
    out.extend([
        TavernAction::ExitTimewarp,
        TavernAction::DarkDiscovery,
        TavernAction::Refresh,
        TavernAction::UpgradeTavern,
        TavernAction::ToggleFreeze,
        TavernAction::EndTurn,
    ]);
    out
}

/// `valid_actions()` lists each legal action once, `is_legal` agrees with it on every
/// candidate action, and a pending Discover allows only `ChooseDiscover` (`docs/tavern.md` §6).
/// Returns the actions `is_legal` accepts but `valid_actions` doesn't list.
fn check_legality(s: &TavernState, valid: &[TavernAction]) -> Result<Vec<TavernAction>, Violation> {
    if valid.is_empty() {
        return Err(broken("no action is valid", ""));
    }
    for (i, a) in valid.iter().enumerate() {
        if valid[..i].contains(a) {
            return Err(broken(format!("valid_actions lists {a:?} twice"), ""));
        }
        if !s.is_legal(a) {
            return Err(violation(
                FailureKind::LegalActionRejected,
                format!(
                    "valid_actions lists {:?} but is_legal rejects it",
                    kind_of(s, a)
                ),
                format!("{a:?}"),
            ));
        }
    }
    if s.hero_options.is_empty() && !s.timewarp_options.is_empty() {
        let mut expected: Vec<TavernAction> = (0..s.timewarp_options.len())
            .filter(|&i| seaglass::timewarp::can_buy(s, i))
            .map(|option_index| TavernAction::BuyTimewarp { option_index })
            .collect();
        expected.push(TavernAction::ExitTimewarp);
        if valid != expected.as_slice() {
            return Err(broken(
                "a pending Timewarp visit allows other actions",
                format!("{valid:?}"),
            ));
        }
    } else if s.hero_options.is_empty() && !s.trinket_options.is_empty() {
        // Only the pick (`docs/trinkets.md` §4).
        let expected: Vec<TavernAction> = (0..s.trinket_options.len())
            .filter(|&i| trinkets::option_price(s, i).is_some())
            .map(|option_index| TavernAction::ChooseTrinket { option_index })
            .collect();
        if valid != expected.as_slice() {
            return Err(broken(
                "a pending trinket offer allows other actions",
                format!("{valid:?}"),
            ));
        }
    } else if let Some(opts) = &s.discover_pending {
        let expected: Vec<TavernAction> = (0..opts.len())
            .map(|option_index| TavernAction::ChooseDiscover { option_index })
            .collect();
        if valid != expected.as_slice() {
            return Err(broken(
                "a pending Discover allows other actions",
                format!("{valid:?}"),
            ));
        }
    }
    let mut unlisted = Vec::new();
    for a in candidate_actions(s) {
        if s.is_legal(&a) && !valid.contains(&a) {
            unlisted.push(a);
        }
    }
    Ok(unlisted)
}

/// The checks of one battle's result (`docs/combat.md` §3, §5.6, §6).
fn check_battle(res: &BattleResult, tier_a: u32, tier_b: u32) -> Result<(), Violation> {
    for (side, survivors) in [("A", &res.survivors_a), ("B", &res.survivors_b)] {
        if survivors.len() > 7 {
            return Err(broken(
                format!("side {side} has {} survivors", survivors.len()),
                units_desc(survivors),
            ));
        }
        if let Some(u) = survivors.iter().find(|u| u.health <= 0) {
            return Err(broken(
                format!("a dead minion survived: {}", u.name),
                units_desc(survivors),
            ));
        }
    }
    let (a, b) = (&res.survivors_a, &res.survivors_b);
    let can_attack = |units: &[Unit]| units.iter().any(|u| u.attack > 0);
    let consistent = match res.outcome {
        BattleOutcome::AWin => !a.is_empty() && b.is_empty(),
        BattleOutcome::BWin => a.is_empty() && !b.is_empty(),
        BattleOutcome::Draw => (a.is_empty() && b.is_empty()) || (!can_attack(a) && !can_attack(b)),
    };
    if !consistent {
        return Err(broken(
            format!("outcome {:?} with these survivors", res.outcome),
            format!("A {} B {}", units_desc(a), units_desc(b)),
        ));
    }
    let tiers = |units: &[Unit]| units.iter().map(|u| u.tavern_tier).sum::<u32>();
    let expected = match res.outcome {
        BattleOutcome::AWin => tier_a + tiers(a),
        BattleOutcome::BWin => tier_b + tiers(b),
        BattleOutcome::Draw => 0,
    };
    if res.hero_damage != expected || (res.hero_damage == 0) != (res.outcome == BattleOutcome::Draw)
    {
        return Err(broken(
            format!(
                "hero damage {} for {:?} (expected {expected})",
                res.hero_damage, res.outcome
            ),
            format!("A {} B {}", units_desc(a), units_desc(b)),
        ));
    }
    if !matches!(res.events.first(), Some(Event::BattleStart { .. })) {
        return Err(broken("the events don't start with BattleStart", ""));
    }
    match res.events.last() {
        Some(Event::BattleEnd {
            outcome,
            hero_damage,
        }) if *outcome == res.outcome && *hero_damage == res.hero_damage => Ok(()),
        other => Err(broken(
            "the events don't end with the BattleEnd of the result",
            format!("{other:?}"),
        )),
    }
}

/// The copies left in the pool of the catalog's minions of Tier `max_tier` or less.
fn pool_copies(pool: &CardPool, catalog: &[CardTemplate], max_tier: u32) -> u32 {
    catalog
        .iter()
        .filter(|t| t.tavern_tier <= max_tier)
        .map(|t| pool.remaining_copies(t.card_id))
        .sum()
}

/// The copies left in the pool of the catalog's minions of exactly Tier `tier`.
fn exact_tier_copies(pool: &CardPool, catalog: &[CardTemplate], tier: u32) -> u32 {
    catalog
        .iter()
        .filter(|t| t.tavern_tier == tier)
        .map(|t| pool.remaining_copies(t.card_id))
        .sum()
}

/// The pool never holds more than a card's base copies, and no copy leaves it for nowhere
/// (`docs/tavern.md` §2): each copy a card is missing from
/// the pool is a minion somewhere in the game (a board, a hand, a shop or a Discover; a Golden
/// formed by a Triple holds 3). Effects also make copies without taking them from the pool, so
/// only missing copies are checked, not extra ones.
fn check_pool_leaks(
    players: &[TavernState],
    pool: &CardPool,
    catalog: &[CardTemplate],
) -> Result<(), Violation> {
    check_pool_leaks_with(players, &[], pool, catalog)
}

/// [`check_pool_leaks`], with the `queued` cards held outside the players' Taverns too (a Duos
/// team's incoming queues).
fn check_pool_leaks_with(
    players: &[TavernState],
    queued: &[Unit],
    pool: &CardPool,
    catalog: &[CardTemplate],
) -> Result<(), Violation> {
    let mut held: BTreeMap<u32, u32> = BTreeMap::new();
    let mut hold = |u: &Unit| {
        if !u.is_spell {
            *held.entry(u.card_id).or_default() += u.pool_copies();
        }
    };
    queued.iter().for_each(&mut hold);
    for s in players {
        let prompts = s.discover_pending.iter().chain(&s.discover_queue).flatten();
        // A Duos card's gift waiting for the teammate (there is none in a Solo game).
        let gifts = s.auras.to_teammate.iter().filter_map(|g| match g {
            TeammateGift::Card(u) | TeammateGift::Pass(u) => Some(u),
            TeammateGift::Effect { .. } => None,
        });
        // The cards the Hero Power keeps (Tavish's loaded minion, Faelin's picks).
        let kept = s.hero().into_iter().flat_map(|h| {
            h.power
                .stored
                .iter()
                .chain(h.second_power.iter().flat_map(|sp| &sp.stored))
        });
        s.board
            .iter()
            .chain(&s.hand)
            .chain(&s.shop)
            // A trinket's card waiting for room in the hand (Rendle Sticker's stolen minion).
            .chain(&s.waiting_for_hand)
            .chain(prompts)
            .chain(gifts)
            .chain(kept)
            .for_each(&mut hold);
    }
    for t in catalog {
        let remaining = pool.remaining_copies(t.card_id);
        let base = base_copies_for_tier(t.tavern_tier);
        if remaining > base {
            return Err(broken(
                format!(
                    "the pool has {remaining} copies of {} (base {base})",
                    t.name
                ),
                "",
            ));
        }
        if cards::hooks(t.card_id).has(CardFlags::TRIPLE_WILDCARD_ELEMENTAL) {
            continue; // it triples into another card's Golden
        }
        let out = base - remaining;
        let have = held.get(&t.card_id).copied().unwrap_or(0);
        if have < out {
            return Err(broken(
                "copies of a minion left the pool for nowhere",
                format!(
                    "{}: {out} copies out of the pool, {have} in the game",
                    t.name
                ),
            ));
        }
    }
    Ok(())
}

/// Whether the player's Hero Power acts at the start of the turn once the shop is rolled
/// (`hero_turn_start`): the shop may no longer be as rolled (Yogg-Saron's random Tavern spell
/// can take a minion from it). A board minion's Dark Gift with a start of turn effect does too
/// (`Time Turning` repeats a `Flaming Enforcer`'s end of turn, which eats a Tavern minion), and so
/// does `Yogg-Tastic Pastry`'s spin of the Wheel of Yogg-Saron (a Tavern minion made Golden,
/// consumed, or the target of a Tavern spell).
fn hero_acts_after_the_roll(s: &TavernState) -> bool {
    if trinkets::owns(&s.auras, trinkets::yogg_tastic_pastry::ID) {
        return true;
    }
    let gift_acts = s
        .board
        .iter()
        .flat_map(|u| &u.dark_gifts)
        .any(|g| cards::hooks(g.card_id).gift_turn_start.is_some());
    gift_acts
        || s.hero().is_some_and(|h| {
            cards::hooks(h.power.card_id).hero_turn_start.is_some()
                || h.second_power
                    .as_ref()
                    .is_some_and(|sp| cards::hooks(sp.card_id).hero_turn_start.is_some())
        })
}

/// A shop just rolled (unfrozen `start_turn`, `Refresh`) holds `shop_minion_slots` minions from the
/// pool (fewer only if the pool has run out of them) and, with shop spells, one spell
/// (`docs/tavern.md` §4, §6).
fn check_refilled_shop(
    s: &TavernState,
    pool: &CardPool,
    catalog: &[CardTemplate],
    what: &str,
) -> Result<(), Violation> {
    // A trinket that acts after a Refresh may add to it (`Innkeeper's Stein`).
    if s.auras
        .trinkets
        .iter()
        .any(|t| cards::hooks(t.card_id).trinket_after_refresh.is_some())
    {
        return Ok(());
    }
    // A trinket that changes the Tiers the shop offers (`Guiding Candle`, `Bob-blehead`) draws
    // from other Tiers than the player's; one that makes a Refresh (`Warband Whistle`) copies
    // minions instead.
    let own_tiers = !s.auras.trinkets.iter().any(|t| {
        let hooks = cards::hooks(t.card_id);
        hooks.trinket_shop_tiers.is_some() || hooks.trinket_refresh.is_some()
    });
    let cap = s.shop_minion_slots();
    let minions = s
        .shop
        .iter()
        .filter(|u| !u.is_spell && cards::template(u.card_id).is_some())
        .count();
    if own_tiers && minions < cap && pool_copies(pool, catalog, s.tavern_tier) > 0 {
        return Err(broken(
            format!("the shop rolled by {what} has {minions} pool minions (capacity {cap})"),
            units_desc(&s.shop),
        ));
    }
    // (Tokens an effect adds, such as a `Demon Fodder`, have a Tier of their own.)
    let rolled = |u: &&Unit| u.is_spell || cards::template(u.card_id).is_some();
    if let Some(u) = s
        .shop
        .iter()
        .filter(rolled)
        .find(|u| own_tiers && u.tavern_tier > s.tavern_tier)
    {
        return Err(broken(
            format!("the shop rolled by {what} offers a card above its Tier"),
            format!(
                "{} (Tier {}) at Tier {}",
                unit_desc(u),
                u.tavern_tier,
                s.tavern_tier
            ),
        ));
    }
    let spells = s.shop.iter().filter(|u| u.is_spell).count();
    let expected = usize::from(s.include_shop_spells);
    if spells != expected {
        return Err(broken(
            format!("the shop rolled by {what} has {spells} spells (expected {expected})"),
            units_desc(&s.shop),
        ));
    }
    Ok(())
}

fn is_wildcard(u: &Unit) -> bool {
    cards::hooks(u.card_id).has(CardFlags::TRIPLE_WILDCARD_ELEMENTAL)
}

/// A combat changes none of the Tavern's minions but by what they keep from it
/// (`docs/combat.md` §1, Combat-to-Tavern Persistence): the board keeps its minions in order,
/// the shop its cards, the hand its cards (new ones come after them, and a Triple can form), and
/// the Gold, maximum Gold, Tier and turn don't change.
fn check_combat_keeps_tavern(before: &TavernState, after: &TavernState) -> Result<(), Violation> {
    let ids = |units: &[Unit]| units.iter().map(|u| u.card_id).collect::<Vec<_>>();
    // A card the combat put in the hand can complete a Triple with copies on the board
    // (`docs/tavern.md` §5): those copies leave the board for the Golden in the hand.
    let golden = |s: &TavernState| s.hand.iter().filter(|u| u.is_golden).count();
    let tripled: Vec<u32> = if golden(after) > golden(before) {
        after
            .hand
            .iter()
            .filter(|u| u.is_golden)
            .map(|u| u.card_id)
            .collect()
    } else {
        Vec::new()
    };
    let board_kept = |b: &[Unit], a: &[Unit]| {
        let mut rest = a.iter().peekable();
        b.iter().all(|u| {
            if rest.peek().is_some_and(|x| x.card_id == u.card_id) {
                rest.next();
                true
            } else {
                tripled.contains(&u.card_id) || (!tripled.is_empty() && is_wildcard(u))
            }
        }) && rest.next().is_none()
    };
    let problem = if !board_kept(&before.board, &after.board) {
        Some((
            "the board's minions changed",
            format!(
                "{} -> {}",
                units_desc(&before.board),
                units_desc(&after.board)
            ),
        ))
    } else if ids(&before.shop) != ids(&after.shop) {
        Some((
            "the shop's cards changed",
            format!(
                "{} -> {}",
                units_desc(&before.shop),
                units_desc(&after.shop)
            ),
        ))
    } else if (
        before.gold,
        before.max_gold,
        before.tavern_tier,
        before.turn,
    ) != (after.gold, after.max_gold, after.tavern_tier, after.turn)
    {
        Some((
            "the Gold, Tier or turn changed",
            format!(
                "gold {}/{} tier {} turn {} -> gold {}/{} tier {} turn {}",
                before.gold,
                before.max_gold,
                before.tavern_tier,
                before.turn,
                after.gold,
                after.max_gold,
                after.tavern_tier,
                after.turn
            ),
        ))
    } else {
        let tripled = !tripled.is_empty();
        let lockbox = |u: &Unit| u.unplayable || u.lockbox_turns_left > 0;
        let kept = before.hand.len() <= after.hand.len()
            && before
                .hand
                .iter()
                .zip(&after.hand)
                .all(|(b, a)| b.card_id == a.card_id || lockbox(b));
        (!tripled && !kept).then(|| {
            (
                "the hand lost cards",
                format!(
                    "{} -> {}",
                    units_desc(&before.hand),
                    units_desc(&after.hand)
                ),
            )
        })
    };
    match problem {
        Some((what, detail)) => Err(broken(
            format!("a combat changed the Tavern: {what}"),
            detail,
        )),
        None => Ok(()),
    }
}

/// A Tavern state survives a serde round trip unchanged (snapshots, the Python bindings and the
/// scenario DSL rely on its serde form holding the whole state).
fn check_round_trip(s: &TavernState) -> Result<(), Violation> {
    let text = yaml(s);
    match serde_yaml::from_str::<TavernState>(&text) {
        Ok(back) if format!("{back:?}") == format!("{s:?}") => Ok(()),
        Ok(back) => Err(broken(
            "a Tavern state changes in a serde round trip",
            field_changes(s, &back),
        )),
        Err(e) => Err(broken(
            "a Tavern state doesn't deserialize from its serde form",
            e.to_string(),
        )),
    }
}

/// The upgrade cost after a turn start (`docs/tavern.md` §4): 1 less than `before`, plus the
/// Upgrade extra a Hero Power the turn start gave (Millhouse's, copied by The Nameless One), less
/// the one a Hero Power it took away gave (Millhouse's, once Master Nguyen takes his Hero Power
/// back: `docs/heroes.md` §11.3), and less the 3 of `Bartend-o-Tron's Oilcan`
/// (`docs/trinkets.md` §11.2).
fn upgrade_after_turn_start(before: u32, before_auras: &PlayerAuras, s: &TavernState) -> u32 {
    let (was, now) = (
        heroes::tavern_rules(before_auras).upgrade_extra,
        heroes::tavern_rules(&s.auras).upgrade_extra,
    );
    // A Hero Power that makes Upgrading dearer, gained at the turn start, adds its extra as it
    // arrives (`Millhouse Manastorm` copied by `The Nameless One` at the team's first turn start
    // after the heroes are chosen: its `hero_chosen`); one lost then takes it back.
    let (gained, lost) = (now.saturating_sub(was), was.saturating_sub(now));
    let oilcan = if trinkets::owns(&s.auras, trinkets::bartend_o_trons_oilcan::ID) {
        trinkets::bartend_o_trons_oilcan::DISCOUNT
    } else {
        0
    };
    (before + gained)
        .saturating_sub(lost)
        .saturating_sub(1)
        .saturating_sub(oilcan)
}

/// The player's lobby is consistent (`docs/tavern.md` §3.1): its indices point into its
/// opponents, and no lobby gift is left undelivered.
fn check_lobby(s: &TavernState) -> Result<(), Violation> {
    let lobby = &s.lobby;
    let n = lobby.opponents.len();
    let in_range = |i: Option<usize>| i.is_none_or(|i| i < n);
    let pair_ok = lobby
        .featured_pair
        .is_none_or(|(a, b)| a < n && b < n && a != b);
    if !(in_range(lobby.next_opponent) && in_range(lobby.last_opponent) && pair_ok) {
        return Err(broken(
            "a lobby index is out of range",
            format!(
                "{n} opponents, next {:?}, last {:?}, featured {:?}",
                lobby.next_opponent, lobby.last_opponent, lobby.featured_pair
            ),
        ));
    }
    if !s.lobby_gifts.is_empty() {
        return Err(broken(
            "a lobby gift was not delivered",
            units_desc(&s.lobby_gifts),
        ));
    }
    Ok(())
}

/// Nothing heals the hero: its Health never goes up (`Soul Rewinder` prevents damage instead), but
/// for the 30 Health Patchwerk's Hero Power gives another hero as they get it (`docs/heroes.md`
/// §11.2: Sir Finley's or Genn's Discover).
fn check_health_kept(before: i32, s: &TavernState) -> Result<(), Violation> {
    let patched = s.hero().is_some_and(|h| {
        h.hero_id != heroes::patchwerk::ID
            && std::iter::once(&h.power)
                .chain(&h.second_power)
                .any(|p| p.card_id == heroes::patchwerk::POWER)
    });
    if s.health > before && !(patched && s.health == before + 30) {
        return Err(broken(
            "the hero's Health went up",
            format!("{before} -> {}", s.health),
        ));
    }
    Ok(())
}

/// A hero's Health and Armor together.
fn hit_points(s: &TavernState) -> i32 {
    s.health + s.armor
}

/// What a Tavern action must do, from the state just before it (`docs/tavern.md` §6): its price
/// in Gold, the card it puts in the hand, the Discover of a `Triple Reward` card cast, and so
/// on. [`Expect::check`] checks the state after it.
struct Expect {
    action: TavernAction,
    kind: Kind,
    before_hp: i32,
    /// The action costs Health (a Health Refresh, a Health-cost spell).
    health_cost: bool,
    tier: u32,
    prompts: usize,
    tavern_spells_cast: u32,
    /// The card the action puts in the hand (a bought minion, a Discovered card).
    to_hand: Option<u32>,
    /// A `Triple Reward` card cast must offer a Discover (of `reward_tier`, its locked-in Tier, if
    /// the pool has copies of it: `reward_tier_left`).
    triple_reward: bool,
    reward_tier: u32,
    reward_tier_left: bool,
    /// A Golden minion played from the hand: one that gives a `Triple Reward` card (`true`), or an
    /// intrinsically Golden one, which gives none (`false`).
    golden_play: Option<bool>,
    /// The `Triple Reward` cards in the hand before the action, by locked-in Tier.
    reward_cards: Vec<i32>,
    /// The player's Hero Power acts after a minion is played (`hero_after_play`): it may give
    /// `Triple Reward` cards too (Cho and Gall).
    hero_after_play: bool,
    /// A trinket of the player sees the teammate after each action: it may give `Triple Reward`
    /// cards for any Golden played, an intrinsic one too (`Cho'gall Sticker`).
    trinket_rewards: bool,
    /// The `Triple Prize`s in the hand before the action, for a player whose trinket replaces
    /// the `Triple Reward` cards they get (`Corrupted Tome`, `docs/darkmoon_prizes.md` §7.3):
    /// `None` for any other player.
    triple_prizes: Option<usize>,
    casts_tavern_spell: bool,
    gold: u32,
    /// What the action costs in Gold, when nothing else changes the Gold.
    cost: Option<u32>,
    /// The Gold the player's Hero Power gives back for it ([`hero_gold_back`]).
    gold_back: u32,
}

/// The `Triple Prize`s (`Corrupted Tome`'s) in `hand`.
fn triple_prizes(hand: &[Unit]) -> usize {
    hand.iter()
        .filter(|u| u.card_id == trinkets::corrupted_tome::SPELL)
        .count()
}

/// The locked-in Tiers (`counter`, 0 for none) of the `Triple Reward` cards in `hand`, sorted.
fn reward_cards(hand: &[Unit]) -> Vec<i32> {
    let mut tiers: Vec<i32> = hand
        .iter()
        .filter(|u| u.card_id == cards::tokens::SPELL_TRIPLE_REWARD)
        .map(|u| u.counter)
        .collect();
    tiers.sort_unstable();
    tiers
}

/// The Gold the player's Hero Power gives back for `action`, which costs `cost` Gold: what its
/// `hero_gold_spent`, `hero_after_buy` and `hero_after_upgrade` hooks give (`Cap'n Hoggarr`'s
/// 1 Gold after buying a Pirate, `Forest Warden Omu`'s 2 Gold after an upgrade), run on a copy
/// of the state with no Gold.
fn hero_gold_back(s: &TavernState, action: TavernAction, cost: u32, pool: &CardPool) -> u32 {
    let has_hook = |f: fn(&cards::CardHooks) -> bool| {
        s.hero().is_some_and(|h| {
            f(cards::hooks(h.power.card_id))
                || h.second_power
                    .as_ref()
                    .is_some_and(|sp| f(cards::hooks(sp.card_id)))
        })
    };
    let bought = match action {
        TavernAction::Buy { shop_index } if has_hook(|p| p.hero_after_buy.is_some()) => {
            s.shop.get(shop_index)
        }
        _ => None,
    };
    let upgrade =
        action == TavernAction::UpgradeTavern && has_hook(|p| p.hero_after_upgrade.is_some());
    let spent = cost > 0 && has_hook(|p| p.hero_gold_spent.is_some());
    if bought.is_none() && !upgrade && !spent {
        return 0;
    }
    let (mut probe, mut pool, mut rng) = (s.clone(), pool.clone(), Rng::new(0));
    probe.gold = 0;
    if spent {
        heroes::on_gold_spent(&mut probe, cost);
    }
    if let Some(bought) = bought {
        heroes::after_buy(&mut probe, bought, &mut pool, &mut rng);
    }
    if upgrade {
        heroes::after_upgrade(&mut probe, &mut pool, &mut rng);
    }
    probe.gold
}

/// The Gold the player's trinkets give back for `action`: a trinket picked (`ChooseTrinket`; its
/// `trinket_bought` text: "Gain 4 Gold"), or their `trinket_after_buy` and `trinket_after_upgrade`
/// hooks (`Trickster's Sleeve`, `Stuffed Coin Purse`), run on a copy of the state with no Gold.
/// A pick is run as it will be, with the game's RNG (`rng`), since a trinket's text can be
/// random (`Yogg-Tastic Pastry`'s spin can cast Tavern spells that give Gold): the Gold it ends
/// with, less what it had after its price.
fn trinket_gold_back(s: &TavernState, action: TavernAction, pool: &CardPool, rng: &Rng) -> u32 {
    if let TavernAction::ChooseTrinket { option_index } = action {
        let Some(price) = trinkets::option_price(s, option_index) else {
            return 0;
        };
        let (mut probe, mut pool, mut rng) = (s.clone(), pool.clone(), rng.clone());
        trinkets::choose(&mut probe, option_index, &mut pool, &mut rng);
        return (probe.gold + price).saturating_sub(s.gold);
    }
    let (mut probe, mut pool, mut rng) = (s.clone(), pool.clone(), Rng::new(0));
    probe.gold = 0;
    match action {
        TavernAction::Buy { shop_index } if !s.auras.trinkets.is_empty() => {
            let Some(bought) = s.shop.get(shop_index) else {
                return 0;
            };
            trinkets::after_buy(&mut probe, bought, &mut pool, &mut rng);
        }
        TavernAction::UpgradeTavern if !s.auras.trinkets.is_empty() => {
            probe.tavern_tier += 1;
            trinkets::after_upgrade(&mut probe, &mut pool, &mut rng);
        }
        _ => return 0,
    }
    probe.gold
}

impl Expect {
    /// What `action` should do from `s`; `rng` is the game's RNG, which the action will use.
    fn new(
        s: &TavernState,
        action: TavernAction,
        pool: &CardPool,
        catalog: &[CardTemplate],
        rng: &Rng,
    ) -> Self {
        let health_cost = match action {
            TavernAction::Refresh => s.auras.free_refreshes == 0 && s.has_health_refresh(),
            TavernAction::Buy { shop_index } => s
                .shop
                .get(shop_index)
                .is_some_and(|u| s.buy_price(u).health),
            _ => false,
        };
        let reward_tier = (s.tavern_tier + 1).min(6);
        let room = s.hand.len() < 10;
        let free_refresh = action == TavernAction::Refresh
            && (s.auras.free_refreshes > 0 || s.has_health_refresh());
        let cost = match action {
            TavernAction::Buy { shop_index } => s.shop.get(shop_index).map(|u| {
                let price = s.buy_price(u);
                if price.health {
                    0
                } else {
                    price.cost
                }
            }),
            TavernAction::Refresh => Some(if free_refresh { 0 } else { s.refresh_cost() }),
            TavernAction::UpgradeTavern => Some(s.upgrade_price()),
            // (A trinket that gives Gold as it is picked gives it back: `gold_back`; but not one
            // that becomes a random trinket, whose own Gold the probe can't know.)
            TavernAction::ChooseTrinket { option_index } => {
                let random = s.trinket_options.get(option_index).is_some_and(|o| {
                    [
                        trinkets::orb_of_the_unknown::ID,
                        trinkets::orb_of_the_unknown_greater::ID,
                    ]
                    .contains(&o.card_id)
                });
                trinkets::option_price(s, option_index).filter(|_| !random)
            }
            TavernAction::DarkDiscovery => Some(dark_gifts::PRICE),
            // (Not an Activate: its effect can give Gold, a Kelp Keeper triggering a Battlecry
            // that casts a Tavern Coin.)
            _ => None,
        };
        let mut expect = Expect {
            action,
            kind: kind_of(s, &action),
            before_hp: hit_points(s),
            health_cost,
            tier: s.tavern_tier,
            prompts: s.discover_pending.iter().chain(&s.discover_queue).count(),
            tavern_spells_cast: s.auras.tavern_spells_cast,
            to_hand: None,
            triple_reward: false,
            reward_tier,
            reward_tier_left: false,
            golden_play: None,
            reward_cards: reward_cards(&s.hand),
            hero_after_play: s.hero().is_some_and(|h| {
                cards::hooks(h.power.card_id).hero_after_play.is_some()
                    || h.second_power
                        .as_ref()
                        .is_some_and(|sp| cards::hooks(sp.card_id).hero_after_play.is_some())
            }),
            trinket_rewards: s
                .auras
                .trinkets
                .iter()
                .any(|t| cards::hooks(t.card_id).trinket_teammate.is_some()),
            triple_prizes: s
                .auras
                .trinkets
                .iter()
                .any(|t| cards::hooks(t.card_id).trinket_replace_gained.is_some())
                .then(|| triple_prizes(&s.hand)),
            casts_tavern_spell: false,
            gold: s.gold,
            cost,
            gold_back: cost.map_or(0, |cost| hero_gold_back(s, action, cost, pool))
                + trinket_gold_back(s, action, pool, rng),
        };
        match action {
            TavernAction::Buy { shop_index } => {
                // (A wildcard `Elemental of Surprise` triples into another card's Golden.)
                expect.to_hand = s
                    .shop
                    .get(shop_index)
                    .filter(|u| !u.is_spell && !is_wildcard(u))
                    .map(|u| u.card_id);
            }
            TavernAction::ChooseDiscover { option_index } => {
                // (An option the Hero Power keeps goes to its `stored` cards: Thorim's champion;
                // an option with a `discover_callback` resolves via the callback instead of hand.)
                expect.to_hand = s
                    .discover_pending
                    .as_ref()
                    .and_then(|o| o.get(option_index))
                    .filter(|u| !u.is_spell && !is_wildcard(u) && !cards::is_option_card(u.card_id))
                    .filter(|u| !u.to_hero_power && u.discover_callback.is_none())
                    .map(|u| u.card_id)
                    .filter(|_| room)
                    // (`Token of the Old Gods`' Discover transforms a minion into the card.)
                    .filter(|_| !trinkets::owns(&s.auras, trinkets::token_of_the_old_gods::ID));
            }
            TavernAction::Play { hand_index, .. } | TavernAction::PlayOnShop { hand_index, .. } => {
                if let Some(card) = s.hand.get(hand_index) {
                    let reward_card = card.card_id == cards::tokens::SPELL_TRIPLE_REWARD;
                    // (`docs/tavern.md` §5.2: a card without a locked-in Tier uses the current.)
                    if reward_card && card.counter > 0 {
                        expect.reward_tier = card.counter as u32;
                    }
                    let reward_tier = expect.reward_tier;
                    expect.triple_reward =
                        reward_card && pool_copies(pool, catalog, reward_tier) >= 3;
                    expect.reward_tier_left =
                        expect.triple_reward && exact_tier_copies(pool, catalog, reward_tier) > 0;
                    // (A Hero Power can make it a Tavern Coin instead: Mister Clocksworth.)
                    let reward = heroes::tavern_rules(&s.auras).golden_gives_triple_reward;
                    expect.golden_play = (!card.is_spell && card.is_golden)
                        .then_some(!card.intrinsic_golden && reward);
                    expect.casts_tavern_spell =
                        card.is_spell && cards::spells::is_tavern_spell(card.card_id);
                }
            }
            _ => {}
        }
        expect
    }

    /// The checks of `s`, the state just after the action, in order: a Health cost never kills,
    /// Upgrade goes up one Tier, a bought or Discovered card reaches the hand, a `Triple Reward`
    /// card cast offers minions of its Tier, a Golden played from hand gives one of the next Tier
    /// (an intrinsic one none), prices are paid in Gold (less what the
    /// Hero Power gives back), a Sell gives 1 Gold, a Tavern spell counts as cast, and a Refresh
    /// rolls a full shop.
    fn check(
        &self,
        s: &TavernState,
        pool: &CardPool,
        catalog: &[CardTemplate],
    ) -> Vec<Result<(), Violation>> {
        let (action, kind, tier, gold) = (self.action, self.kind, self.tier, self.gold);
        let mut checks = Vec::new();
        if self.health_cost && self.before_hp > 0 && hit_points(s) <= 0 {
            checks.push(Err(violation(
                FailureKind::IllegalActionAccepted,
                format!("a Health cost ({:?}) killed the hero", kind),
                format!("{} -> {} Health + Armor", self.before_hp, hit_points(s)),
            )));
        }
        if action == TavernAction::UpgradeTavern
            && (s.tavern_tier != tier + 1 || s.upgrade_cost != s.base_upgrade_price())
        {
            checks.push(Err(broken(
                "UpgradeTavern did not go up one Tier at its base upgrade cost",
                format!("tier {tier} -> {}, cost {}", s.tavern_tier, s.upgrade_cost),
            )));
        }
        if let Some(cid) = self.to_hand {
            if !s.hand.iter().any(|u| u.card_id == cid) {
                checks.push(Err(broken(
                    format!("the {:?} card did not reach the hand", kind),
                    format!("card id {cid}, hand {}", units_desc(&s.hand)),
                )));
            }
        }
        if self.triple_reward {
            let last = s.discover_queue.last().or(s.discover_pending.as_ref());
            if s.discover_pending.iter().chain(&s.discover_queue).count() <= self.prompts {
                checks.push(Err(broken(
                    "a Triple Reward card cast offered no Discover",
                    format!("board {}", units_desc(&s.board)),
                )));
            } else if let Some(opts) = last.filter(|_| self.reward_tier_left) {
                if opts.iter().any(|u| u.tavern_tier != self.reward_tier) {
                    checks.push(Err(broken(
                        "a Triple Reward offers minions of another Tier",
                        format!("Tier {} expected: {}", self.reward_tier, units_desc(opts)),
                    )));
                }
            }
        }
        if let Some(gives) = self.golden_play {
            // A Golden played from the hand gives one `Triple Reward` card, its Tier locked in
            // then: `min(6, Tier + 1)` (none if the hand is full); an intrinsic Golden none
            // (`docs/tavern.md` §5.2). The Hero Power's `hero_after_play` may give more.
            let after = reward_cards(&s.hand);
            let tier = (s.tavern_tier + 1).min(6) as i32;
            let of_tier = |cards: &[i32]| cards.iter().filter(|&&c| c == tier).count();
            let new = after.len() as i64 - self.reward_cards.len() as i64;
            let new_of_tier = of_tier(&after) as i64 - of_tier(&self.reward_cards) as i64;
            let full = s.hand.len() >= 10;
            let (ok, what) = if let Some(before) = self.triple_prizes.filter(|_| gives) {
                // `Corrupted Tome`: a `Triple Prize` instead (`docs/darkmoon_prizes.md` §7.3).
                (
                    new == 0 && (triple_prizes(&s.hand) > before || full),
                    "a Golden played from hand didn't give a Corrupted Tome player a Triple Prize",
                )
            } else if !gives {
                (
                    new == 0 || self.trinket_rewards,
                    "an intrinsic Golden played from hand gave a Triple Reward card",
                )
            } else if self.hero_after_play || self.trinket_rewards {
                (
                    new_of_tier >= 1 || (new == 0 && full),
                    "a Golden played from hand gave no Triple Reward card of the next Tier",
                )
            } else {
                (
                    (new == 1 && new_of_tier == 1) || (new == 0 && full),
                    "a Golden played from hand didn't give one Triple Reward card of the next Tier",
                )
            };
            if !ok {
                checks.push(Err(broken(
                    what,
                    format!(
                        "Tier {tier} expected; Triple Reward cards {:?} -> {after:?}, hand {}",
                        self.reward_cards,
                        units_desc(&s.hand)
                    ),
                )));
            }
        }
        if let Some(cost) = self.cost {
            let back = self.gold_back;
            if s.gold + cost != gold + back {
                let back = match back {
                    0 => String::new(),
                    _ => format!(" less {back} back from the Hero Power"),
                };
                checks.push(Err(broken(
                    format!("a {:?} did not cost its price in Gold", kind),
                    format!("{gold} -> {} Gold for a cost of {cost}{back}", s.gold),
                )));
            }
        }
        if matches!(action, TavernAction::Sell { .. }) && s.gold < gold + 1 {
            checks.push(Err(broken(
                "a Sell did not give 1 Gold",
                format!("{gold} -> {} Gold", s.gold),
            )));
        }
        if self.casts_tavern_spell && s.auras.tavern_spells_cast <= self.tavern_spells_cast {
            checks.push(Err(broken(
                "a Tavern spell played from hand was not counted as cast",
                format!("tavern_spells_cast {}", s.auras.tavern_spells_cast),
            )));
        }
        if action == TavernAction::Refresh {
            if s.is_frozen {
                checks.push(Err(broken("the shop is still frozen after a Refresh", "")));
            }
            checks.push(check_refilled_shop(s, pool, catalog, "Refresh"));
        }
        if action == TavernAction::DarkDiscovery {
            // Its offer is the last prompt (a Gold-spent effect may have offered one first).
            let last = s.discover_queue.last().or(s.discover_pending.as_ref());
            if !s.dark_discovery_used_this_turn {
                checks.push(Err(broken("a Dark Discovery wasn't counted", "")));
            }
            if let Some(opts) = last.filter(|_| {
                s.discover_pending.iter().chain(&s.discover_queue).count() > self.prompts
            }) {
                checks.push(check_dark_offer(s, opts, pool));
            }
        }
        checks
    }
}

// ---------------------------------------------------------------------------------------------
// Snapshots and digests
// ---------------------------------------------------------------------------------------------

fn yaml<T: Serialize>(value: &T) -> String {
    serde_yaml::to_string(value).unwrap_or_else(|e| format!("<not serializable: {e}>"))
}

fn rng_state(rng: &Rng) -> u64 {
    // `Rng::new(state)` restarts a generator from its state.
    let text = format!("{rng:?}");
    text.chars()
        .filter(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .expect("Rng's Debug shows its state")
}

/// The copies of each card the pool is missing (base copies less the remaining ones).
fn pool_taken(pool: &CardPool, catalog: &[CardTemplate]) -> BTreeMap<String, u32> {
    catalog
        .iter()
        .filter_map(|t| {
            let taken = base_copies_for_tier(t.tavern_tier)
                .saturating_sub(pool.remaining_copies(t.card_id));
            (taken > 0).then(|| (t.name.clone(), taken))
        })
        .collect()
}

fn digest(players: &[TavernState], pool: &CardPool, rng: &Rng, catalog: &[CardTemplate]) -> u64 {
    let mut h = DefaultHasher::new();
    for p in players {
        format!("{p:?}").hash(&mut h);
    }
    for t in catalog {
        pool.remaining_copies(t.card_id).hash(&mut h);
    }
    rng_state(rng).hash(&mut h);
    h.finish()
}

/// A serializable `TavernAction`, for snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Act {
    Buy(usize),
    Play(usize, usize),
    PlayOnShop(usize, usize),
    Sell(usize),
    Reposition(usize, usize),
    Activate(usize, Option<usize>),
    Refresh,
    UpgradeTavern,
    ToggleFreeze,
    ChooseDiscover(usize),
    EndTurn,
    Pass(usize),
    HeroPower(Option<usize>),
    HeroPower2(Option<usize>),
    ChooseHero(usize),
    ChooseTrinket(usize),
    DarkDiscovery,
    BuyTimewarp(usize),
    ExitTimewarp,
}

impl From<TavernAction> for Act {
    fn from(a: TavernAction) -> Self {
        match a {
            TavernAction::Buy { shop_index } => Act::Buy(shop_index),
            TavernAction::Play {
                hand_index,
                board_pos,
            } => Act::Play(hand_index, board_pos),
            TavernAction::PlayOnShop {
                hand_index,
                shop_index,
            } => Act::PlayOnShop(hand_index, shop_index),
            TavernAction::Sell { board_pos } => Act::Sell(board_pos),
            TavernAction::Reposition { from_pos, to_pos } => Act::Reposition(from_pos, to_pos),
            TavernAction::Activate {
                board_pos,
                target_pos,
            } => Act::Activate(board_pos, target_pos),
            TavernAction::Refresh => Act::Refresh,
            TavernAction::UpgradeTavern => Act::UpgradeTavern,
            TavernAction::ToggleFreeze => Act::ToggleFreeze,
            TavernAction::ChooseDiscover { option_index } => Act::ChooseDiscover(option_index),
            TavernAction::EndTurn => Act::EndTurn,
            TavernAction::Pass { hand_index } => Act::Pass(hand_index),
            TavernAction::HeroPower { target } => Act::HeroPower(target),
            TavernAction::HeroPower2 { target } => Act::HeroPower2(target),
            TavernAction::ChooseHero { option_index } => Act::ChooseHero(option_index),
            TavernAction::ChooseTrinket { option_index } => Act::ChooseTrinket(option_index),
            TavernAction::DarkDiscovery => Act::DarkDiscovery,
            TavernAction::BuyTimewarp { option_index } => Act::BuyTimewarp(option_index),
            TavernAction::ExitTimewarp => Act::ExitTimewarp,
        }
    }
}

impl From<Act> for TavernAction {
    fn from(a: Act) -> Self {
        match a {
            Act::Buy(shop_index) => TavernAction::Buy { shop_index },
            Act::Play(hand_index, board_pos) => TavernAction::Play {
                hand_index,
                board_pos,
            },
            Act::PlayOnShop(hand_index, shop_index) => TavernAction::PlayOnShop {
                hand_index,
                shop_index,
            },
            Act::Sell(board_pos) => TavernAction::Sell { board_pos },
            Act::Reposition(from_pos, to_pos) => TavernAction::Reposition { from_pos, to_pos },
            Act::Activate(board_pos, target_pos) => TavernAction::Activate {
                board_pos,
                target_pos,
            },
            Act::Refresh => TavernAction::Refresh,
            Act::UpgradeTavern => TavernAction::UpgradeTavern,
            Act::ToggleFreeze => TavernAction::ToggleFreeze,
            Act::ChooseDiscover(option_index) => TavernAction::ChooseDiscover { option_index },
            Act::EndTurn => TavernAction::EndTurn,
            Act::Pass(hand_index) => TavernAction::Pass { hand_index },
            Act::HeroPower(target) => TavernAction::HeroPower { target },
            Act::HeroPower2(target) => TavernAction::HeroPower2 { target },
            Act::ChooseHero(option_index) => TavernAction::ChooseHero { option_index },
            Act::ChooseTrinket(option_index) => TavernAction::ChooseTrinket { option_index },
            Act::DarkDiscovery => TavernAction::DarkDiscovery,
            Act::BuyTimewarp(option_index) => TavernAction::BuyTimewarp { option_index },
            Act::ExitTimewarp => TavernAction::ExitTimewarp,
        }
    }
}

/// Everything needed to replay one failing engine call: the game's state just before it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Snapshot {
    seed: u64,
    call: u64,
    turn: u32,
    phase: Phase,
    kind: FailureKind,
    signature: String,
    detail: String,
    cards: String,
    catalog: String,
    /// The engine RNG's state (`Rng::new(rng_state)`).
    rng_state: u64,
    /// The copies of each card the pool is missing.
    pool_taken: BTreeMap<String, u32>,
    action: Option<Act>,
    /// The combat seed, for a combat.
    combat_seed: Option<u64>,
    player: usize,
    state: TavernState,
    /// The opponent of a combat (or the ghost's state).
    opponent: Option<TavernState>,
}

// ---------------------------------------------------------------------------------------------
// One game
// ---------------------------------------------------------------------------------------------

/// Why a game stopped early.
enum Halt {
    Failed(Violation),
    /// It reached the call to snapshot (`Game::stop_at`).
    Snapshot,
}

impl From<Violation> for Halt {
    fn from(v: Violation) -> Self {
        Halt::Failed(v)
    }
}

type Flow = Result<(), Halt>;

/// The inputs of the engine call a game stopped at (`Game::stop_at`).
struct Taken {
    call: Call,
    players: Vec<TavernState>,
    pool: CardPool,
    rng: Rng,
    ghost: Option<TavernState>,
    combat_seed: Option<u64>,
}

struct Game {
    seed: u64,
    cfg: Config,
    catalog: Vec<CardTemplate>,
    pool: CardPool,
    rng: Rng,
    /// The fuzzer's own choices (never the engine's).
    policy: Rng,
    players: Vec<TavernState>,
    alive: Vec<bool>,
    /// The last eliminated player, whose ghost the odd player out fights, and who they are.
    ghost: Option<TavernState>,
    ghost_player: Option<usize>,
    /// What the players know about each other (`docs/tavern.md` §3.1).
    lobby: Lobby,
    /// The coming turn's pairings (the odd player out alone), decided before the turns start.
    pairing: Vec<Vec<usize>>,
    call: Call,
    /// Stop just before this engine call, keeping its inputs in `taken`.
    stop_at: Option<u64>,
    taken: Option<Taken>,
    /// The ghost the current combat is against.
    ghost_now: Option<TavernState>,
    digests: Vec<u64>,
    lookahead: u64,
    trace: bool,
    /// The cards involved in the current call.
    cards: String,
    /// How many times each card was played from hand (coverage).
    played: BTreeMap<u32, u32>,
    /// Go on past the failures of known bugs ([`KNOWN_BUGS`]), keeping them in `known`.
    continue_known: bool,
    known: Vec<Failure>,
}

impl Game {
    fn new(seed: u64, settings: &Settings) -> Self {
        let mut cfg = Config::random(seed, settings.turns);
        if let Some(catalog) = settings.catalog {
            cfg.catalog = catalog;
        }
        let catalog = catalog_for(cfg.catalog).expect("known catalog");
        let pool = CardPool::new(catalog.clone());
        // The Duos catalog's games are Solo games of a Duos match (`docs/duos_tavern.md` §8).
        let duos_game = cfg.catalog.starts_with("duos");
        let mut players: Vec<TavernState> = (0..cfg.players)
            .map(|i| {
                let mut p = TavernState::new().with_shop_spells(cfg.shop_spells);
                p.auras.duos_game = duos_game;
                p.armor = cfg.armor[i];
                p.auras.deity.kind = cfg.deities[i];
                p.auras.base_max_gold_bonus = cfg.rich;
                p.trinkets_enabled = cfg.trinkets;
                p.dark_gifts_enabled = cfg.dark_gifts;
                if let Some(hero) = cfg.heroes[i] {
                    p.set_hero(hero).expect("an implemented hero");
                }
                p
            })
            .collect();
        for (player, card) in &cfg.gifts {
            players[*player].add_to_hand(card.clone());
        }
        Self {
            seed,
            alive: vec![true; cfg.players],
            cfg,
            catalog,
            pool,
            rng: Rng::new(seed),
            policy: Rng::new(seed ^ 0x9071_C700_0000_0001),
            lobby: Lobby::new(players.len(), false),
            players,
            ghost: None,
            ghost_player: None,
            pairing: Vec::new(),
            call: Call::first(),
            stop_at: None,
            taken: None,
            ghost_now: None,
            digests: Vec::new(),
            lookahead: settings.lookahead,
            trace: false,
            cards: String::new(),
            played: BTreeMap::new(),
            continue_known: settings.continue_known,
            known: Vec::new(),
        }
    }

    /// The failure of `v` at the current call.
    fn failure(&self, v: Violation) -> Failure {
        Failure {
            seed: self.seed,
            kind: v.kind,
            signature: format!("{:?}: {}", v.kind, normalize(&v.what)),
            detail: format!("{}: {}", v.what, v.detail),
            call: self.call.clone(),
            cards: self.cards.clone(),
        }
    }

    /// Stop at the first failed check, unless it is a known bug and the game goes on past
    /// those (`continue_known`): then keep it in `known` (once per game) and go on.
    fn tolerate(&mut self, checks: impl IntoIterator<Item = Result<(), Violation>>) -> Flow {
        for check in checks {
            if let Err(v) = check {
                let failure = self.failure(v.clone());
                if !(self.continue_known && known_bug(&failure).is_some()) {
                    return Err(Halt::Failed(v));
                }
                if !self.known.iter().any(|f| f.signature == failure.signature) {
                    self.known.push(failure);
                }
            }
        }
        Ok(())
    }

    /// Start the next engine call; stop here if it is the one to snapshot.
    fn begin(
        &mut self,
        phase: Phase,
        player: usize,
        opponent: Option<usize>,
        combat_seed: Option<u64>,
    ) -> Flow {
        self.call.index += 1;
        self.call.phase = phase;
        self.call.player = player;
        self.call.opponent = opponent;
        self.call.action = None;
        self.cards.clear();
        if self.stop_at == Some(self.call.index) {
            self.taken = Some(Taken {
                call: self.call.clone(),
                players: self.players.clone(),
                pool: self.pool.clone(),
                rng: self.rng.clone(),
                ghost: self.ghost_now.clone().filter(|_| phase == Phase::Ghost),
                combat_seed,
            });
            return Err(Halt::Snapshot);
        }
        Ok(())
    }

    fn record_digest(&mut self) {
        let d = digest(&self.players, &self.pool, &self.rng, &self.catalog);
        self.digests.push(d);
    }

    fn play(&mut self) -> Flow {
        for turn in 1..=self.cfg.max_turns {
            self.call.turn = turn;
            self.pair_up()?;
            for p in 0..self.players.len() {
                if !self.alive[p] {
                    continue;
                }
                self.begin(Phase::StartTurn, p, None, None)?;
                let (was_frozen, old_cost, old_health) = (
                    self.players[p].is_frozen,
                    self.players[p].upgrade_cost,
                    self.players[p].health,
                );
                let old_auras = self.players[p].auras.clone();
                self.players[p].start_turn(&mut self.pool, &mut self.rng);
                if self.trace {
                    let s = &self.players[p];
                    println!(
                        "  t{turn} p{p}: {} hp {} armor, tier {}, {} gold\n    board {}\n    hand {}\n    shop {}",
                        s.health,
                        s.armor,
                        s.tavern_tier,
                        s.gold,
                        units_desc(&s.board),
                        units_desc(&s.hand),
                        units_desc(&s.shop)
                    );
                }
                let s = &self.players[p];
                if s.is_frozen {
                    return Err(broken("the shop is still frozen after start_turn", "").into());
                }
                let expected = upgrade_after_turn_start(old_cost, &old_auras, s);
                if s.turn > 1 && s.tavern_tier < 6 && s.upgrade_cost != expected {
                    return Err(broken(
                        "the upgrade cost did not go down by 1 at the start of the turn",
                        format!("{old_cost} -> {}", s.upgrade_cost),
                    )
                    .into());
                }
                let refilled = if was_frozen || hero_acts_after_the_roll(s) {
                    Ok(())
                } else {
                    check_refilled_shop(s, &self.pool, &self.catalog, "start_turn")
                };
                let checks = [
                    refilled,
                    check_health_kept(old_health, s),
                    check_synced(s),
                    check_tavern(s),
                    check_trinket_offer(s),
                    check_pool_leaks(&self.players, &self.pool, &self.catalog),
                ];
                self.tolerate(checks)?;
                self.deliver_lobby_gifts()?;
            }
            for p in 0..self.players.len() {
                if self.alive[p] {
                    self.tavern_turn(p)?;
                    // A Hero Power got during the turn may have made gifts (Master Nguyen's Mukla).
                    self.deliver_lobby_gifts()?;
                    let checks = [
                        check_pool_leaks(&self.players, &self.pool, &self.catalog),
                        check_round_trip(&self.players[p]),
                    ];
                    self.tolerate(checks)?;
                }
            }
            self.combats()?;
            self.record_digest();
            if self.alive.iter().filter(|&&a| a).count() <= 1 {
                break;
            }
        }
        Ok(())
    }

    /// One player's Tavern turn: random actions until `EndTurn` or the action cap.
    fn tavern_turn(&mut self, p: usize) -> Flow {
        let mut steps = 0;
        let mut discovers_in_a_row = 0;
        loop {
            self.begin(Phase::Action, p, None, None)?;
            let s = &self.players[p];
            let valid = s.valid_actions();
            let unlisted = check_legality(s, &valid)?;
            if let Some(&a) = unlisted.first() {
                // Step it first: a crash says more than the disagreement.
                self.step_on_copy(p, a, Phase::Unlisted)?;
                let s = &self.players[p];
                self.call.action = Some(a);
                self.cards = Self::involved(s, &a);
                return Err(broken(
                    format!(
                        "is_legal accepts a {:?} that valid_actions doesn't list",
                        kind_of(s, &a)
                    ),
                    format!("{a:?}"),
                )
                .into());
            }
            if self.policy.below(1000) < self.lookahead as usize {
                for &a in &valid {
                    self.step_on_copy(p, a, Phase::Lookahead)?;
                }
            }
            let s = &self.players[p];
            let action = if s.discover_pending.is_some() {
                discovers_in_a_row += 1;
                if discovers_in_a_row > 50 {
                    return Err(broken("more than 50 Discovers in a row", "").into());
                }
                valid[self.policy.below(valid.len())]
            } else if steps >= self.cfg.action_cap {
                TavernAction::EndTurn
            } else {
                discovers_in_a_row = 0;
                choose(s, &valid, &self.cfg.weights, steps, &mut self.policy)
            };
            steps += 1;
            let ended = self.step(p, action, Phase::Action)?;
            if ended {
                return Ok(());
            }
        }
    }

    /// Describe the cards `action` involves in `s`.
    fn involved(s: &TavernState, action: &TavernAction) -> String {
        let card = |units: &[Unit], i: usize| units.get(i).map(unit_desc).unwrap_or_default();
        match *action {
            TavernAction::Buy { shop_index } => card(&s.shop, shop_index),
            TavernAction::Play {
                hand_index,
                board_pos,
            } => format!(
                "{} -> board[{board_pos}] {}",
                card(&s.hand, hand_index),
                card(&s.board, board_pos)
            ),
            TavernAction::PlayOnShop {
                hand_index,
                shop_index,
            } => format!(
                "{} -> shop[{shop_index}] {}",
                card(&s.hand, hand_index),
                card(&s.shop, shop_index)
            ),
            TavernAction::Sell { board_pos } => card(&s.board, board_pos),
            TavernAction::Activate {
                board_pos,
                target_pos,
            } => format!("{} -> {target_pos:?}", card(&s.board, board_pos)),
            TavernAction::ChooseDiscover { option_index } => s
                .discover_pending
                .as_ref()
                .map(|o| card(o, option_index))
                .unwrap_or_default(),
            TavernAction::Pass { hand_index } => card(&s.hand, hand_index),
            TavernAction::HeroPower { target } | TavernAction::HeroPower2 { target } => {
                let Some(hero) = s.hero() else {
                    return String::new();
                };
                let is_second = matches!(action, TavernAction::HeroPower2 { .. });
                let cid = if is_second {
                    hero.second_power.as_ref().map_or(0, |p| p.card_id)
                } else {
                    hero.power.card_id
                };
                let target_desc = match cards::hooks(cid).activate_target {
                    cards::ActivateTargetKind::ShopCard => target.map(|t| card(&s.shop, t)),
                    cards::ActivateTargetKind::HandCard => target.map(|t| card(&s.hand, t)),
                    cards::ActivateTargetKind::BoardOrShopMinion => target.map(|t| {
                        if t < 7 {
                            card(&s.board, t)
                        } else {
                            card(&s.shop, t - 7)
                        }
                    }),
                    _ => target.map(|t| card(&s.board, t)),
                };
                let name = heroes::data(hero.hero_id).map_or("", |h| h.name);
                format!("{name} -> {}", target_desc.unwrap_or_default())
            }
            _ => String::new(),
        }
    }

    /// Step `action` for player `p`, with the checks of the result.
    fn step(&mut self, p: usize, action: TavernAction, phase: Phase) -> Result<bool, Halt> {
        self.call.phase = phase;
        self.call.action = Some(action);
        self.cards = Self::involved(&self.players[p], &action);
        if self.trace {
            println!("    t{} p{p} {action:?} {}", self.call.turn, self.cards);
        }
        let s = &mut self.players[p];
        let expect = Expect::new(s, action, &self.pool, &self.catalog, &self.rng);
        let old_health = s.health;
        if let TavernAction::Play { hand_index, .. } | TavernAction::PlayOnShop { hand_index, .. } =
            action
        {
            if let Some(card) = s.hand.get(hand_index) {
                *self.played.entry(card.card_id).or_default() += 1;
            }
        }
        let ended = match s.step(action, &mut self.pool, &mut self.rng) {
            Ok(ended) => ended,
            Err(e) => {
                return Err(violation(
                    FailureKind::LegalActionRejected,
                    format!("step rejects a listed {:?}", expect.kind),
                    e,
                )
                .into())
            }
        };
        if ended != (action == TavernAction::EndTurn) {
            return Err(broken(format!("step returned {ended} for {action:?}"), "").into());
        }
        let s = &self.players[p];
        let mut checks = expect.check(s, &self.pool, &self.catalog);
        let leaks = if self.trace {
            check_pool_leaks(&self.players, &self.pool, &self.catalog)
        } else {
            Ok(())
        };
        checks.extend([
            check_health_kept(old_health, s),
            check_synced(s),
            check_tavern(s),
            leaks,
        ]);
        self.tolerate(checks)?;
        Ok(ended)
    }

    /// Step `action` for player `p` on a copy of the game, with the checks of the result.
    fn step_on_copy(&mut self, p: usize, action: TavernAction, phase: Phase) -> Flow {
        let (player, pool, rng) = (self.players[p].clone(), self.pool.clone(), self.rng.clone());
        let trace = std::mem::replace(&mut self.trace, false);
        let result = self.step(p, action, phase);
        self.trace = trace;
        self.players[p] = player;
        self.pool = pool;
        self.rng = rng;
        // (A failure keeps its action, for its snapshot.)
        if result.is_ok() {
            self.call.action = None;
        }
        result.map(|_| ())
    }

    /// Pair the players still in the game for the coming combats, and give every player their
    /// view of the lobby (`docs/tavern.md` §3.1).
    fn pair_up(&mut self) -> Flow {
        let mut order: Vec<usize> = (0..self.players.len()).filter(|&p| self.alive[p]).collect();
        for i in (1..order.len()).rev() {
            let j = self.policy.below(i + 1);
            order.swap(i, j);
        }
        self.pairing = order.chunks(2).map(<[usize]>::to_vec).collect();
        let pairs: Vec<(usize, usize)> = self
            .pairing
            .iter()
            .filter_map(|pair| match **pair {
                [a, b] => Some((a, b)),
                _ => None,
            })
            .collect();
        self.lobby.set_next_pairs(&pairs);
        let mut refs: Vec<&mut TavernState> = self.players.iter_mut().collect();
        self.lobby.apply(&mut refs);
        let checks: Vec<_> = self.players.iter().map(check_lobby).collect();
        self.tolerate(checks)
    }

    /// Deliver the cards the players' Hero Powers made for the others (`docs/tavern.md` §3.1).
    fn deliver_lobby_gifts(&mut self) -> Flow {
        let mut refs: Vec<&mut TavernState> = self.players.iter_mut().collect();
        self.lobby.deliver_gifts(&mut refs);
        let checks: Vec<_> = self.players.iter().map(check_lobby).collect();
        self.tolerate(checks)
    }

    /// Resolve the coming combats (`pair_up`'s pairings) and record them in the lobby.
    fn combats(&mut self) -> Flow {
        let pairing = std::mem::take(&mut self.pairing);
        for pair in &pairing {
            if let [a, b] = **pair {
                self.combat_pair(a, b)?;
            } else {
                self.combat_ghost(pair[0])?;
            }
            let leaks = check_pool_leaks(&self.players, &self.pool, &self.catalog);
            self.tolerate([leaks])?;
        }
        for p in 0..self.players.len() {
            if self.alive[p] && self.players[p].health <= 0 {
                self.alive[p] = false;
                self.ghost = Some(self.players[p].clone());
                self.ghost_player = Some(p);
            }
        }
        self.lobby.record_deaths(&self.alive);
        Ok(())
    }

    fn combat_pair(&mut self, a: usize, b: usize) -> Flow {
        let seed = self.rng.next_u64();
        self.begin(Phase::Combat, a, Some(b), Some(seed))?;
        let (tier_a, tier_b) = (self.players[a].tavern_tier, self.players[b].tavern_tier);
        let (hp_a, hp_b) = (hit_points(&self.players[a]), hit_points(&self.players[b]));
        let (health_a, health_b) = (self.players[a].health, self.players[b].health);
        let len_a = self.players[a].board.len().min(7);
        let len_b = self.players[b].board.len().min(7);
        let (before_a, before_b) = (self.players[a].clone(), self.players[b].clone());
        let (mut pa, mut pb) = (self.players[a].clone(), self.players[b].clone());
        let res = TavernState::resolve_combat_pair(&mut pa, &mut pb, seed);
        self.players[a] = pa;
        self.players[b] = pb;
        self.lobby.record_combat(a, Some(b), &before_a.board);
        self.lobby.record_combat(b, Some(a), &before_b.board);
        self.lobby.record_outcome(a, b, res.outcome);
        if self.trace {
            println!(
                "  combat p{a} v p{b}: {:?}, {} damage",
                res.outcome, res.hero_damage
            );
        }
        check_battle(&res, tier_a, tier_b)?;
        check_battle_units(&res, len_a, len_b)?;
        let (loss_a, loss_b) = match res.outcome {
            BattleOutcome::AWin => (0, res.hero_damage as i32),
            BattleOutcome::BWin => (res.hero_damage as i32, 0),
            BattleOutcome::Draw => (0, 0),
        };
        let checks = [
            check_combat_keeps_tavern(&before_a, &self.players[a]),
            check_combat_keeps_tavern(&before_b, &self.players[b]),
        ];
        self.tolerate(checks)?;
        for (p, before, loss, health) in [(a, hp_a, loss_a, health_a), (b, hp_b, loss_b, health_b)]
        {
            let checks = [
                check_health_kept(health, &self.players[p]),
                check_synced(&self.players[p]),
            ];
            self.tolerate(checks)?;
            let after = hit_points(&self.players[p]);
            let prior = if p == a { &before_a } else { &before_b };
            let prevented =
                prevented_fatal(&prior.auras, &self.players[p].auras, before, after, loss);
            if after != before - loss && !prevented {
                return Err(broken(
                    "the hero lost other than the combat's damage",
                    format!(
                        "player {p}: {before} -> {after} Health + Armor, expected -{loss} ({:?})",
                        res.outcome
                    ),
                )
                .into());
            }
            let checks = [check_tavern_after_combat(&self.players[p])];
            self.tolerate(checks)?;
        }
        Ok(())
    }

    /// The odd player out fights the last eliminated player's ghost (or, before anyone is
    /// eliminated, a copy of a random other player's warband).
    fn combat_ghost(&mut self, p: usize) -> Flow {
        let others: Vec<usize> = (0..self.players.len())
            .filter(|&q| q != p && self.alive[q])
            .collect();
        let (opponent, source) = match &self.ghost {
            Some(g) => (g.clone(), self.ghost_player),
            None if !others.is_empty() => {
                let q = others[self.policy.below(others.len())];
                (self.players[q].clone(), Some(q))
            }
            None => return Ok(()),
        };
        self.ghost_now = Some(opponent.clone());
        let seed = self.rng.next_u64();
        self.begin(Phase::Ghost, p, None, Some(seed))?;
        let tier = self.players[p].tavern_tier;
        let hp = hit_points(&self.players[p]);
        let health = self.players[p].health;
        let (len_a, len_b) = (
            self.players[p].board.len().min(7),
            opponent.board.len().min(7),
        );
        let before = self.players[p].clone();
        self.lobby.record_combat(p, source, &before.board);
        let res = self.players[p].resolve_combat_against(
            &opponent.board,
            opponent.tavern_tier,
            &opponent.auras,
            &opponent.hand,
            seed,
        );
        if self.trace {
            println!(
                "  combat p{p} v ghost: {:?}, {} damage",
                res.outcome, res.hero_damage
            );
        }
        check_battle(&res, tier, opponent.tavern_tier)?;
        check_battle_units(&res, len_a, len_b)?;
        let checks = [
            check_combat_keeps_tavern(&before, &self.players[p]),
            check_health_kept(health, &self.players[p]),
            check_synced(&self.players[p]),
        ];
        self.tolerate(checks)?;
        let loss = if res.outcome == BattleOutcome::BWin {
            res.hero_damage as i32
        } else {
            0
        };
        let after = hit_points(&self.players[p]);
        let prevented = prevented_fatal(&before.auras, &self.players[p].auras, hp, after, loss);
        if after != hp - loss && !prevented {
            return Err(broken(
                "the hero lost other than the combat's damage",
                format!(
                    "player {p}: {hp} -> {after} Health + Armor, expected -{loss} ({:?})",
                    res.outcome
                ),
            )
            .into());
        }
        let checks = [check_tavern_after_combat(&self.players[p])];
        self.tolerate(checks)?;
        Ok(())
    }
}

/// The outcome of one run of a game: its digests, and its failure if it failed.
struct Run {
    digests: Vec<u64>,
    failure: Option<Failure>,
    /// The failures of known bugs the game went on past.
    known: Vec<Failure>,
    played: BTreeMap<u32, u32>,
}

/// Play the game of `seed` once, catching its panics.
fn run_game(seed: u64, settings: &Settings, trace: bool) -> Run {
    install_panic_hook();
    let mut game = Game::new(seed, settings);
    game.trace = trace;
    if trace {
        println!("game {seed}: {:?}", game.cfg);
    }
    CAPTURING.with(|c| *c.borrow_mut() = true);
    let result = panic::catch_unwind(AssertUnwindSafe(|| game.play()));
    CAPTURING.with(|c| *c.borrow_mut() = false);
    let failure = match result {
        Ok(Ok(())) | Ok(Err(Halt::Snapshot)) => None,
        Ok(Err(Halt::Failed(v))) => Some(Failure {
            seed,
            kind: v.kind,
            signature: format!("{:?}: {}", v.kind, normalize(&v.what)),
            detail: format!("{}: {}", v.what, v.detail),
            call: game.call.clone(),
            cards: game.cards.clone(),
        }),
        Err(_) => {
            let message = LAST_PANIC
                .with(|p| p.borrow_mut().take())
                .unwrap_or_else(|| "<panic>".to_string());
            let first_line = message.lines().next().unwrap_or_default().to_string();
            Some(Failure {
                seed,
                kind: FailureKind::Crash,
                signature: format!("Crash: {}", normalize(&first_line)),
                detail: message,
                call: game.call.clone(),
                cards: game.cards.clone(),
            })
        }
    };
    Run {
        digests: game.digests,
        failure,
        known: game.known,
        played: game.played,
    }
}

/// Play the game of `seed` twice: the failure of the first run, or a nondeterminism if the
/// replay differs.
fn fuzz_game(seed: u64, settings: &Settings) -> (Vec<Failure>, BTreeMap<u32, u32>) {
    let first = run_game(seed, settings, false);
    let played = first.played.clone();
    let mut failures = first.known.clone();
    failures.extend(check_replay(seed, settings, first));
    (failures, played)
}

/// The failure of the first run of a game, or a nondeterminism if its replay differs.
fn check_replay(seed: u64, settings: &Settings, first: Run) -> Option<Failure> {
    compare_replay(seed, first, run_game(seed, settings, false))
}

/// The failure of the `first` run of a game, or a nondeterminism if its `replay` differs.
fn compare_replay(seed: u64, first: Run, replay: Run) -> Option<Failure> {
    let same =
        |f: &Failure, g: &Failure| f.signature == g.signature && f.call.index == g.call.index;
    let same_failure = match (&first.failure, &replay.failure) {
        (None, None) => true,
        (Some(f), Some(g)) => same(f, g),
        _ => false,
    } && first.known.len() == replay.known.len()
        && first
            .known
            .iter()
            .zip(&replay.known)
            .all(|(f, g)| same(f, g));
    if first.digests != replay.digests || !same_failure {
        let at = first
            .digests
            .iter()
            .zip(&replay.digests)
            .position(|(x, y)| x != y);
        let call = first
            .failure
            .as_ref()
            .map(|f| f.call.clone())
            .unwrap_or_else(Call::first);
        return Some(Failure {
            seed,
            kind: FailureKind::Nondeterminism,
            signature: "Nondeterminism: the replay of a game differs".to_string(),
            detail: format!(
                "digests differ at {at:?} of {}/{}; failures {:?} / {:?}",
                first.digests.len(),
                replay.digests.len(),
                first.failure.as_ref().map(|f| &f.signature),
                replay.failure.as_ref().map(|f| &f.signature)
            ),
            call,
            cards: String::new(),
        });
    }
    first.failure
}

/// Replay the game of `failure` up to its failing call and snapshot the state just before it.
fn snapshot(failure: &Failure, settings: &Settings) -> Option<Snapshot> {
    let mut game = Game::new(failure.seed, settings);
    game.stop_at = Some(failure.call.index);
    CAPTURING.with(|c| *c.borrow_mut() = true);
    let _ = panic::catch_unwind(AssertUnwindSafe(|| game.play()));
    CAPTURING.with(|c| *c.borrow_mut() = false);
    let Taken {
        call,
        players,
        pool,
        rng,
        ghost,
        combat_seed,
    } = game.taken.take()?;
    let opponent = call.opponent.map(|o| players[o].clone()).or(ghost);
    Some(Snapshot {
        seed: failure.seed,
        call: call.index,
        turn: call.turn,
        phase: failure.call.phase,
        kind: failure.kind,
        signature: failure.signature.clone(),
        detail: failure.detail.clone(),
        cards: failure.cards.clone(),
        catalog: game.cfg.catalog.to_string(),
        rng_state: rng_state(&rng),
        pool_taken: pool_taken(&pool, &game.catalog),
        action: failure.call.action.map(Act::from),
        combat_seed,
        player: call.player,
        state: players[call.player].clone(),
        opponent,
    })
}

/// Rebuild a snapshot's pool.
fn snapshot_pool(snap: &Snapshot) -> (CardPool, Vec<CardTemplate>) {
    let catalog = catalog_for(&snap.catalog).expect("known catalog");
    let mut pool = CardPool::new(catalog.clone());
    for t in &catalog {
        for _ in 0..snap.pool_taken.get(&t.name).copied().unwrap_or(0) {
            pool.take_copy(t.card_id);
        }
    }
    (pool, catalog)
}

// ---------------------------------------------------------------------------------------------
// Known bugs
// ---------------------------------------------------------------------------------------------

/// Failures already reported (by a substring of their signature), tolerated unless
/// `SEAGLASS_FUZZ_STRICT=1`, so that `cargo test` stays green until they are fixed.
const KNOWN_BUGS: &[(&str, &str)] = &[];

fn known_bug(failure: &Failure) -> Option<&'static str> {
    KNOWN_BUGS
        .iter()
        .find(|(pattern, _)| failure.signature.contains(pattern))
        .map(|(_, why)| *why)
}

// ---------------------------------------------------------------------------------------------
// The run
// ---------------------------------------------------------------------------------------------

/// The failures of a run, grouped by signature: the count and the earliest failure of each.
#[derive(Default)]
struct Groups {
    groups: BTreeMap<String, (usize, Failure)>,
    games: u64,
    /// How many times each card was played from hand, over all games.
    played: BTreeMap<u32, u32>,
}

impl Groups {
    fn add(&mut self, failure: Failure) {
        match self.groups.get_mut(&failure.signature) {
            Some((count, first)) => {
                *count += 1;
                let earlier = (failure.call.index, failure.seed) < (first.call.index, first.seed);
                if earlier {
                    *first = failure;
                }
            }
            None => {
                self.groups.insert(failure.signature.clone(), (1, failure));
            }
        }
    }
}

fn run_all(settings: &Settings) -> Groups {
    run_games(settings, fuzz_game)
}

/// Play `settings.games` games with `fuzz` (a game's failures and the cards it played), on
/// `settings.threads` threads.
fn run_games(
    settings: &Settings,
    fuzz: impl Fn(u64, &Settings) -> (Vec<Failure>, BTreeMap<u32, u32>) + Sync,
) -> Groups {
    let groups = Mutex::new(Groups::default());
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let running: Mutex<Vec<Option<(u64, Instant)>>> = Mutex::new(vec![None; settings.threads]);
    let started = Instant::now();
    std::thread::scope(|scope| {
        for worker in 0..settings.threads {
            let (groups, next, done, running, fuzz) = (&groups, &next, &done, &running, &fuzz);
            scope.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed) as u64;
                if i >= settings.games {
                    break;
                }
                let seed = settings.first_seed + i;
                running.lock().unwrap()[worker] = Some((seed, Instant::now()));
                let (failures, played) = fuzz(seed, settings);
                running.lock().unwrap()[worker] = None;
                let mut g = groups.lock().unwrap();
                g.games += 1;
                for (card, n) in played {
                    *g.played.entry(card).or_default() += n;
                }
                for f in failures {
                    g.add(f);
                }
                drop(g);
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if settings.games >= 1000 && n % 1000 == 0 {
                    let g = groups.lock().unwrap();
                    let failures: usize = g.groups.values().map(|(c, _)| c).sum();
                    eprintln!(
                        "[fuzz] {n}/{} games, {failures} failures in {} groups, {:.0?}",
                        settings.games,
                        g.groups.len(),
                        started.elapsed()
                    );
                }
            });
        }
        if settings.threads > 1 {
            // A watchdog for hangs: report games that run for a long time.
            let (done, running) = (&done, &running);
            scope.spawn(move || {
                let mut reported = Vec::new();
                while done.load(Ordering::Relaxed) < settings.games as usize {
                    std::thread::sleep(Duration::from_millis(200));
                    for (seed, since) in running.lock().unwrap().iter().flatten() {
                        if since.elapsed() > Duration::from_secs(60) && !reported.contains(seed) {
                            eprintln!("[fuzz] game {seed} has run for {:.0?}", since.elapsed());
                            reported.push(*seed);
                        }
                    }
                }
            });
        }
    });
    groups.into_inner().unwrap()
}

fn describe_call(call: &Call) -> String {
    let (who, opponent) = match call.team {
        Some(team) => (
            format!("team {team} player {}", call.player),
            call.opponent.map(|o| format!(" v team {o}")),
        ),
        None => (
            format!("player {}", call.player),
            call.opponent.map(|o| format!(" v player {o}")),
        ),
    };
    let opponent = opponent.unwrap_or_default();
    let action = call.action.map(|a| format!(" {a:?}")).unwrap_or_default();
    format!(
        "turn {} {:?} {who}{opponent}{action} (call {})",
        call.turn, call.phase, call.index
    )
}

fn report(groups: &Groups, settings: &Settings) -> String {
    let coverage: Vec<(u32, String)> = catalog_for("full")
        .expect("full catalog")
        .iter()
        .map(|t| (t.card_id, t.name.clone()))
        .chain(
            cards::spells::all_spells()
                .iter()
                .chain(&darkmoon::prize_spells())
                .map(|u| (u.card_id, u.name.clone())),
        )
        .collect();
    report_with(groups, settings, &coverage, known_bug)
}

/// The report of a run: its failure groups (each one's count and earliest failure, with
/// `known`'s reason if it is a known bug), and the `coverage` cards never played from hand.
fn report_with(
    groups: &Groups,
    settings: &Settings,
    coverage: &[(u32, String)],
    known: fn(&Failure) -> Option<&'static str>,
) -> String {
    let mut out = String::new();
    let failures: usize = groups.groups.values().map(|(c, _)| c).sum();
    let _ = writeln!(
        out,
        "{} games from seed {} (turns {}, lookahead {}): {failures} failures in {} groups",
        groups.games,
        settings.first_seed,
        settings.turns,
        settings.lookahead,
        groups.groups.len()
    );
    if groups.games >= 1000 {
        // Coverage: the catalog minions and Tavern spells never played from hand.
        let never: Vec<&str> = coverage
            .iter()
            .filter(|(id, _)| !groups.played.contains_key(id))
            .map(|(_, name)| name.as_str())
            .collect();
        let _ = writeln!(
            out,
            "{} cards played; never played: {}",
            groups.played.len(),
            never.join(", ")
        );
    }
    let mut sorted: Vec<&(usize, Failure)> = groups.groups.values().collect();
    sorted.sort_by_key(|(count, f)| (f.kind, std::cmp::Reverse(*count)));
    for (count, f) in sorted {
        let known = known(f)
            .map(|w| format!(" [known: {w}]"))
            .unwrap_or_default();
        let _ = writeln!(out, "\n{count} x {}{known}", f.signature);
        let _ = writeln!(out, "  first: seed {} {}", f.seed, describe_call(&f.call));
        if !f.cards.is_empty() {
            let _ = writeln!(out, "  cards: {}", f.cards);
        }
        let detail: String = f.detail.chars().take(1500).collect();
        let _ = writeln!(out, "  {detail}");
    }
    out
}

/// Write each group's repro snapshot to `dir`.
fn write_snapshots(groups: &Groups, settings: &Settings, dir: &str) {
    std::fs::create_dir_all(dir).expect("create the output directory");
    for (i, (_, f)) in groups.groups.values().enumerate() {
        if let Some(snap) = snapshot(f, settings) {
            let mut h = DefaultHasher::new();
            f.signature.hash(&mut h);
            let path = format!("{dir}/{:02}-{:016x}-seed{}.yaml", i, h.finish(), f.seed);
            std::fs::write(&path, yaml(&snap)).expect("write a snapshot");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Random battles
// ---------------------------------------------------------------------------------------------

/// A random battle's inputs: two boards of catalog minions and tokens (some Golden, buffed, with
/// extra keywords), hands, player auras (Undead bonus, Deity, the Start of Combat effects of
/// spells) and hero tiers.
#[derive(Clone, Debug, Serialize)]
struct BattleCase {
    seed: u64,
    board_a: Vec<Unit>,
    board_b: Vec<Unit>,
    hand_a: Vec<Unit>,
    hand_b: Vec<Unit>,
    auras_a: PlayerAuras,
    auras_b: PlayerAuras,
    tier_a: u32,
    tier_b: u32,
}

fn random_minion(rng: &mut Rng, minions: &[CardTemplate], tokens: &[Unit]) -> Unit {
    let mut unit = if rng.below(6) == 0 {
        tokens[rng.below(tokens.len())].clone()
    } else {
        minions[rng.below(minions.len())].instantiate()
    };
    if rng.below(5) == 0 {
        unit.make_golden();
    }
    if rng.below(3) == 0 {
        unit.add_stats(rng.below(8) as i32, rng.below(8) as i32);
    }
    let keywords = [
        seaglass::Keyword::Taunt,
        seaglass::Keyword::DivineShield,
        seaglass::Keyword::Windfury,
        seaglass::Keyword::Reborn,
        seaglass::Keyword::Venomous,
        seaglass::Keyword::Stealth,
    ];
    for kw in keywords {
        if rng.below(12) == 0 {
            unit.apply_keyword(kw, false);
        }
    }
    unit
}

fn random_auras(rng: &mut Rng, combat_spells: &[u32]) -> PlayerAuras {
    let mut auras = PlayerAuras::default();
    if rng.below(4) == 0 {
        auras.undead_bonus_attack = rng.below(6) as i32;
    }
    if rng.below(4) == 0 {
        auras.blood_gem_bonus_atk = rng.below(3) as i32;
        auras.blood_gem_bonus_hp = rng.below(3) as i32;
    }
    auras.deity.kind = [DeityKind::CThun, DeityKind::YShaarj, DeityKind::None][rng.below(3)];
    auras.deity.attack = 1 + rng.below(10) as i32;
    auras.deity.health = 1 + rng.below(10) as i32;
    if rng.below(3) == 0 && !combat_spells.is_empty() {
        let card = combat_spells[rng.below(combat_spells.len())];
        auras.add_effect(
            card,
            1 + rng.below(3) as u32,
            seaglass::model::EffectDuration::Game,
        );
    }
    auras
}

impl BattleCase {
    fn random(seed: u64) -> Self {
        let mut rng = Rng::new(seed ^ 0xBA77_1E00_0000_0001);
        let minions = cards::all_templates();
        let tokens = cards::tokens::all_token_minions();
        let spells = cards::spells::all_spells();
        let combat_spells: Vec<u32> = spells
            .iter()
            .map(|u| u.card_id)
            .filter(|&id| {
                let h = cards::hooks(id);
                h.player_start_of_combat.is_some()
                    || h.player_combat_space.is_some()
                    || h.player_combat_summon.is_some()
            })
            .collect();
        let board = |rng: &mut Rng| -> Vec<Unit> {
            (0..rng.below(8))
                .map(|_| random_minion(rng, minions, &tokens))
                .collect()
        };
        let board_a = board(&mut rng);
        let board_b = board(&mut rng);
        let hand = |rng: &mut Rng| -> Vec<Unit> {
            (0..rng.below(4))
                .map(|_| {
                    if rng.below(2) == 0 {
                        random_minion(rng, minions, &tokens)
                    } else {
                        spells[rng.below(spells.len())].clone()
                    }
                })
                .collect()
        };
        let hand_a = hand(&mut rng);
        let hand_b = hand(&mut rng);
        Self {
            board_a,
            board_b,
            hand_a,
            hand_b,
            auras_a: random_auras(&mut rng, &combat_spells),
            auras_b: random_auras(&mut rng, &combat_spells),
            tier_a: 1 + rng.below(6) as u32,
            tier_b: 1 + rng.below(6) as u32,
            seed: rng.next_u64(),
        }
    }

    fn state(&self) -> seaglass::GameState {
        seaglass::GameState {
            hero_tier_a: self.tier_a,
            hero_tier_b: self.tier_b,
            auras_a: self.auras_a.clone(),
            auras_b: self.auras_b.clone(),
            hand_a: self.hand_a.clone(),
            hand_b: self.hand_b.clone(),
        }
    }

    fn describe(&self) -> String {
        format!(
            "seed {}: A {} (hand {}, Tier {}) v B {} (hand {}, Tier {})",
            self.seed,
            units_desc(&self.board_a),
            units_desc(&self.hand_a),
            self.tier_a,
            units_desc(&self.board_b),
            units_desc(&self.hand_b),
            self.tier_b
        )
    }
}

/// Play the battle of `case` twice, with the checks of the result (its outcome).
fn fuzz_battle(case: &BattleCase) -> Result<BattleOutcome, Violation> {
    let state = case.state();
    let res = seaglass::resolve_battle(&case.board_a, &case.board_b, &state, case.seed);
    check_battle(&res, case.tier_a, case.tier_b)?;
    check_battle_units(&res, case.board_a.len(), case.board_b.len())?;
    for (side, hand) in [("A", &res.hand_a), ("B", &res.hand_b)] {
        if hand.len() > 10 {
            return Err(broken(
                format!(
                    "side {side}'s hand has {} cards after the battle",
                    hand.len()
                ),
                units_desc(hand),
            ));
        }
    }
    let again = seaglass::resolve_battle(&case.board_a, &case.board_b, &state, case.seed);
    if again != res {
        return Err(violation(
            FailureKind::Nondeterminism,
            "a battle resolves differently twice",
            "",
        ));
    }
    Ok(res.outcome)
}

/// `SEAGLASS_FUZZ_BATTLES` random battles (default 300, from `SEAGLASS_FUZZ_SEED`) keep the
/// combat invariants of the games ([`check_battle`], [`check_battle_units`]).
#[test]
fn random_battles_keep_the_invariants() {
    install_panic_hook();
    let battles: u64 = env_or("SEAGLASS_FUZZ_BATTLES", 300);
    let first_seed: u64 = env_or("SEAGLASS_FUZZ_SEED", 1);
    let threads: usize = env_or("SEAGLASS_FUZZ_THREADS", default_threads()).max(1);
    let strict = std::env::var("SEAGLASS_FUZZ_STRICT").is_ok_and(|v| v == "1");
    let next = AtomicUsize::new(0);
    let groups: Mutex<BTreeMap<String, (usize, String)>> = Mutex::new(BTreeMap::new());
    let outcomes: Mutex<[usize; 3]> = Mutex::new([0; 3]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed) as u64;
                if i >= battles {
                    break;
                }
                let case = BattleCase::random(first_seed + i);
                CAPTURING.with(|c| *c.borrow_mut() = true);
                let result = panic::catch_unwind(AssertUnwindSafe(|| fuzz_battle(&case)));
                CAPTURING.with(|c| *c.borrow_mut() = false);
                let failure = match result {
                    Ok(Ok(outcome)) => {
                        let i = match outcome {
                            BattleOutcome::AWin => 0,
                            BattleOutcome::BWin => 1,
                            BattleOutcome::Draw => 2,
                        };
                        outcomes.lock().unwrap()[i] += 1;
                        None
                    }
                    Ok(Err(v)) => Some((
                        format!("{:?}: {}", v.kind, normalize(&v.what)),
                        format!("{}: {}", v.what, v.detail),
                    )),
                    Err(_) => {
                        let message = LAST_PANIC
                            .with(|p| p.borrow_mut().take())
                            .unwrap_or_default();
                        let first = message.lines().next().unwrap_or_default().to_string();
                        Some((format!("Crash: {}", normalize(&first)), message))
                    }
                };
                if let Some((signature, detail)) = failure {
                    let mut g = groups.lock().unwrap();
                    let entry = g
                        .entry(signature)
                        .or_insert_with(|| (0, format!("{detail}\n  {}", case.describe())));
                    entry.0 += 1;
                }
            });
        }
    });
    let groups = groups.into_inner().unwrap();
    let [a, b, draws] = outcomes.into_inner().unwrap();
    let mut text = format!(
        "{battles} battles from seed {first_seed} ({a} A wins, {b} B wins, {draws} draws): {} groups\n",
        groups.len()
    );
    for (signature, (count, first)) in &groups {
        let detail: String = first.chars().take(3000).collect();
        let _ = writeln!(text, "\n{count} x {signature}\n  {detail}");
    }
    println!("{text}");
    let unknown: Vec<&String> = groups
        .keys()
        .filter(|sig| strict || !KNOWN_BUGS.iter().any(|(p, _)| sig.contains(p)))
        .collect();
    assert!(
        unknown.is_empty(),
        "new battle failures: {unknown:#?}\n{text}"
    );
}

#[test]
fn random_solo_games_keep_the_invariants() {
    if std::env::var("SEAGLASS_FUZZ_GAME").is_ok() || std::env::var("SEAGLASS_FUZZ_REPRO").is_ok() {
        return;
    }
    let settings = Settings::from_env();
    let groups = run_all(&settings);
    let text = report(&groups, &settings);
    println!("{text}");
    if let Some(dir) = &settings.out {
        write_snapshots(&groups, &settings, dir);
    }
    let unknown: Vec<&String> = groups
        .groups
        .iter()
        .filter(|(_, (_, f))| settings.strict || known_bug(f).is_none())
        .map(|(sig, _)| sig)
        .collect();
    assert!(unknown.is_empty(), "new failures: {unknown:#?}\n{text}");
}

/// `SEAGLASS_FUZZ_GAME=<seed>`: play one game, printing its trace and failure.
#[test]
fn trace_one_game() {
    let Some(seed) = std::env::var("SEAGLASS_FUZZ_GAME")
        .ok()
        .and_then(|v| v.parse().ok())
    else {
        return;
    };
    let settings = Settings::from_env();
    let run = run_game(seed, &settings, true);
    for f in &run.known {
        println!(
            "KNOWN: {}\n  {}\n  {}",
            f.signature,
            describe_call(&f.call),
            f.detail
        );
    }
    match run.failure {
        Some(f) => {
            println!(
                "FAILED: {}\n  {}\n  {}",
                f.signature,
                describe_call(&f.call),
                f.detail
            );
            if let Some(snap) = snapshot(&f, &settings) {
                println!("{}", yaml(&snap));
            }
        }
        None => println!("no failure"),
    }
}

/// A battle's outcome, its checks and its events, one per line.
fn describe_battle(res: &BattleResult) -> String {
    let mut out = format!(
        "{:?}, {} damage; survivors A {} B {}\n",
        res.outcome,
        res.hero_damage,
        units_desc(&res.survivors_a),
        units_desc(&res.survivors_b)
    );
    for (i, e) in res.events.iter().enumerate() {
        let _ = writeln!(out, "  {i:3} {e:?}");
    }
    out
}

/// `SEAGLASS_FUZZ_REPRO=<file>`: replay a snapshot's failing call and print the outcome.
#[test]
fn replay_a_snapshot() {
    let Ok(path) = std::env::var("SEAGLASS_FUZZ_REPRO") else {
        return;
    };
    let text = std::fs::read_to_string(&path).expect("read the snapshot");
    let snap: Snapshot = serde_yaml::from_str(&text).expect("parse the snapshot");
    let (mut pool, _) = snapshot_pool(&snap);
    let mut rng = Rng::new(snap.rng_state);
    let mut state = snap.state.clone();
    println!("{}: {}", snap.signature, snap.detail);
    install_panic_hook();
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| match (snap.phase, snap.action) {
        (Phase::StartTurn, _) => {
            state.start_turn(&mut pool, &mut rng);
            format!("{:?}", check_tavern(&state))
        }
        (Phase::Combat, _) => {
            let mut other = snap.opponent.clone().expect("a combat has an opponent");
            let res = TavernState::resolve_combat_pair(
                &mut state,
                &mut other,
                snap.combat_seed.expect("a combat seed"),
            );
            describe_battle(&res)
        }
        (Phase::Ghost, _) => {
            let other = snap.opponent.clone().expect("a ghost");
            let res = state.resolve_combat_against(
                &other.board,
                other.tavern_tier,
                &other.auras,
                &other.hand,
                snap.combat_seed.expect("a combat seed"),
            );
            describe_battle(&res)
        }
        (_, Some(act)) => {
            let action = TavernAction::from(act);
            let valid = state.valid_actions();
            let legality = check_legality(&state, &valid).map(|unlisted| unlisted.len());
            let result = state.step(action, &mut pool, &mut rng);
            format!(
                "legality {legality:?}; step {result:?}; after: {:?}",
                check_tavern(&state)
            )
        }
        (_, None) => {
            let valid = state.valid_actions();
            format!("{:?}", check_legality(&state, &valid).map(|u| u.len()))
        }
    }));
    match outcome {
        Ok(text) => println!("{text}"),
        Err(_) => println!("panicked"),
    }
    println!(
        "board {}\nhand {}\nshop {}",
        units_desc(&state.board),
        units_desc(&state.hand),
        units_desc(&state.shop)
    );
}

#[test]
fn the_policy_takes_every_kind_of_action() {
    // A check of the fuzzer itself: over a few games, its policy takes the main kinds of action.
    let mut seen = [false; KINDS];
    for seed in 0..4 {
        let mut pool = CardPool::new(catalog_for("full").expect("full catalog"));
        let (mut rng, mut policy) = (Rng::new(seed), Rng::new(!seed));
        let mut state = TavernState::new().with_shop_spells(true);
        for _ in 0..10 {
            state.start_turn(&mut pool, &mut rng);
            for steps in 0..60 {
                let valid = state.valid_actions();
                let a = choose(&state, &valid, &BASE_WEIGHTS, steps, &mut policy);
                seen[kind_of(&state, &a) as usize] = true;
                if state.step(a, &mut pool, &mut rng) == Ok(true) {
                    break;
                }
            }
            state.resolve_combat_against(&[], 1, &PlayerAuras::default(), &[], seed);
        }
    }
    for kind in [
        Kind::BuyMinion,
        Kind::BuySpell,
        Kind::PlayMinion,
        Kind::PlaySpell,
        Kind::Sell,
        Kind::Refresh,
        Kind::Upgrade,
        Kind::EndTurn,
    ] {
        assert!(seen[kind as usize], "the policy never took a {kind:?}");
    }
}
