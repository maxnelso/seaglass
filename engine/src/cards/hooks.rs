//! Card behaviour hooks: the only channel through which card text reaches the engine.
//!
//! Every card registers a [`CardHooks`] table, usually through the builder methods on its
//! [`CardTemplate`](super::CardTemplate) (`.on_battlecry(..)`, `.on_deathrattle(..)`, ...).
//! Tokens, spells, and Deities register theirs through `behaviors()` functions in their
//! modules. The Tavern and Combat engines never name a specific card: they look up the
//! hooks of the units involved in an event (see [`super::hooks`]) and invoke them.
//!
//! Hook families:
//! - **Own-text hooks** fire for the unit whose card text it is (`battlecry`, `deathrattle`,
//!   `rally`, `on_sell`, a spell's `cast`, ...).
//! - **Observer hooks** fire for every friendly unit carrying them, left to right in board
//!   order, and receive the observer's own board index (`end_of_turn`, `on_spell_cast`,
//!   `on_friendly_death`, ...).
//! - **Passives** are numeric contributions combined across the board ([`Passive`]).
//! - **Player-effect hooks** fire for each of the player's
//!   [`PlayerEffect`](crate::model::PlayerEffect)s of the card, in the order they were recorded
//!   (`player_turn_start`, `player_start_of_combat`, ...).
//! - **Duos hooks** fire when a card is Passed to the teammate (`passed`, `after_pass`,
//!   `after_team_pass`), when the teammate sells (`after_teammate_sell`), and when a card's gift
//!   reaches the teammate (`teammate_gift`, `teammate_combat_gift`; `docs/duos_tavern.md` §7).
//! - **Hero Power hooks** fire for the player whose hero has the Hero Power: a Hero Power is a
//!   card with hooks (`hero_power`, `hero_start_of_combat`, ...; `docs/heroes.md` §4).
//! - **Trinket hooks** fire for the player who owns the trinket: a trinket is a card with hooks
//!   (`trinket_bought`, `trinket_start_of_combat`, ...; `docs/trinkets.md` §6).
//! - **Dark Gift hooks** fire for the minion that has the gift: a gift is a card with hooks
//!   (`gift_given`, `gift_start_of_combat`, ...; `docs/dark_gifts.md` §6).

use crate::cards::{
    ActivateTargetKind, BoardCtx, CombatCastCtx, CombatSides, HeroCombatCtx, RallyCtx,
    TeammateWarband,
};
use crate::model::{
    CardId, CombatResult, DarkGift, HeroPowerState, HeroState, Keyword, PlayerAuras, PlayerEffect,
    Tribe, TrinketState, Unit, UnitId,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

/// Static yes/no properties of a card that the engine implements generically.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct CardFlags(u32);

impl CardFlags {
    pub const NONE: CardFlags = CardFlags(0);
    /// Attacks also damage the minions adjacent to the target.
    pub const CLEAVE: CardFlags = CardFlags(1 << 0);
    /// Excess attack damage spills onto a neighbour of the target (both if Golden).
    pub const EXCESS_DAMAGE_TO_NEIGHBORS: CardFlags = CardFlags(1 << 1);
    /// Can never be part of a triple.
    pub const NO_TRIPLE: CardFlags = CardFlags(1 << 2);
    /// Counts as a copy of any Elemental when checking for triples.
    pub const TRIPLE_WILDCARD_ELEMENTAL: CardFlags = CardFlags(1 << 3);
    /// Cannot be bought from the shop.
    pub const UNBUYABLE: CardFlags = CardFlags(1 << 4);
    /// While on board, hero damage taken in the Tavern is rewound (so Health costs are payable).
    pub const REWINDS_HERO_DAMAGE: CardFlags = CardFlags(1 << 5);
    /// A Choose-One option card (as opposed to a Discover-style option such as a Hero Power).
    pub const CHOOSE_ONE_OPTION: CardFlags = CardFlags(1 << 6);
    /// While this has `charges` left, each Refresh uses a charge and costs Health instead of Gold:
    /// 1 Health, or 0 if the Refresh is free (`free_refreshes`).
    pub const HEALTH_REFRESHES: CardFlags = CardFlags(1 << 7);
    /// While this has `charges` left, a Choose One has both effects combined, using a charge.
    pub const COMBINES_CHOOSE_ONE: CardFlags = CardFlags(1 << 8);
    /// A Bounty spell: cast [`Passive::BountyCasts`] times.
    pub const BOUNTY: CardFlags = CardFlags(1 << 9);
    /// Never offered by the shop or by random / Discover Tavern-spell pools.
    pub const NOT_IN_POOL: CardFlags = CardFlags(1 << 10);
    /// A spell card that is not a Tavern spell (casting it doesn't count as casting one).
    pub const NOT_TAVERN_SPELL: CardFlags = CardFlags(1 << 11);
    /// A Blood Gem: played from your hand, it is cast [`Passive::ExtraHandBloodGemCasts`] more
    /// times, each a cast of its own.
    pub const BLOOD_GEM: CardFlags = CardFlags(1 << 12);
    /// Duos: while this has `charges` left, a Pass is free, using a charge
    /// (`docs/duos_tavern.md` §5.2).
    pub const FREE_PASS: CardFlags = CardFlags(1 << 13);
    /// A temporary card: still in the hand when its player ends their turn, it is discarded,
    /// without discard effects (a Spellcraft spell; `docs/tavern.md` §7.4).
    pub const TEMPORARY: CardFlags = CardFlags(1 << 14);
    /// A Hero Power no Discover of Hero Powers offers (Sir Finley, Master Nguyen, Genn;
    /// `docs/heroes.md` §11.2).
    pub const NOT_DISCOVERABLE_POWER: CardFlags = CardFlags(1 << 15);
    /// A Hero Power not offered for a single turn (Master Nguyen; `docs/heroes.md` §11.2).
    pub const NOT_A_TURN_POWER: CardFlags = CardFlags(1 << 16);
    /// An Avenge minion (the Dark Gift offer rules read it: `docs/dark_gifts.md` §5.2).
    pub const AVENGE: CardFlags = CardFlags(1 << 17);
    /// A Dark Gift that gives stats: never offered on a Deathrattle minion unless it is also
    /// [`Self::GIFT_FOR_DEATHRATTLE`] (`docs/dark_gifts.md` §5.1).
    pub const GIFT_GIVES_STATS: CardFlags = CardFlags(1 << 18);
    /// A stat Dark Gift a Deathrattle minion can be offered (`Sharpened Sword`, `Death's Embrace`).
    pub const GIFT_FOR_DEATHRATTLE: CardFlags = CardFlags(1 << 19);
    /// A Dark Gift a Battlecry or Choose One minion can be offered (`docs/dark_gifts.md` §5.1).
    pub const GIFT_FOR_BATTLECRY: CardFlags = CardFlags(1 << 20);
    /// A Dark Gift whose minion takes no damage while attacking (`Invulnerability`).
    pub const GIFT_IMMUNE_ATTACKING: CardFlags = CardFlags(1 << 21);
    /// A Dark Gift whose minion's Spellcraft spell is not temporary (`Sunken Persistence`).
    pub const GIFT_KEEPS_SPELLCRAFT: CardFlags = CardFlags(1 << 22);
    /// A Hero Power or trinket of Dark Gift games: offered only to a player with
    /// `dark_gifts_enabled` (`docs/dark_gifts.md` §12).
    pub const DARK_GIFTS: CardFlags = CardFlags(1 << 23);
    /// A trinket whose text names a minion type (`{0}`), assigned to it when it is offered
    /// (`TrinketState::tribe`; `docs/trinkets.md` §3.4).
    pub const TRINKET_MINION_TYPE: CardFlags = CardFlags(1 << 24);
    /// Poisonous: its Venomous is never used up (`Tide Oracle Morgl`).
    pub const POISONOUS: CardFlags = CardFlags(1 << 25);
    /// Mission: has a one-time goal with a reward (`BACON_MISSION`; Patch 37.2).
    pub const MISSION: CardFlags = CardFlags(1 << 26);
    /// This minion costs 2 Gold in the Tavern (`Cut-rate Crewman`; Patch 37.2).
    pub const COSTS_TWO: CardFlags = CardFlags(1 << 27);

    /// The number of flag bits ([`Self::bit`]).
    pub const COUNT: u32 = 28;

    /// Each flag bit's name, in bit order (for the RL card features, `python::card_tags`).
    pub const NAMES: [&'static str; Self::COUNT as usize] = [
        "cleave",
        "excess_damage_to_neighbors",
        "no_triple",
        "triple_wildcard_elemental",
        "unbuyable",
        "rewinds_hero_damage",
        "choose_one_option",
        "health_refreshes",
        "combines_choose_one",
        "bounty",
        "not_in_pool",
        "not_tavern_spell",
        "blood_gem",
        "free_pass",
        "temporary",
        "not_discoverable_power",
        "not_a_turn_power",
        "avenge",
        "gift_gives_stats",
        "gift_for_deathrattle",
        "gift_for_battlecry",
        "gift_immune_attacking",
        "gift_keeps_spellcraft",
        "dark_gifts",
        "trinket_minion_type",
        "poisonous",
        "mission",
        "costs_two",
    ];

    /// Whether flag bit `i` (`0..COUNT`) is set.
    #[inline]
    pub const fn bit(self, i: u32) -> bool {
        self.0 & (1 << i) != 0
    }

    #[inline]
    pub const fn contains(self, other: CardFlags) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline]
    pub const fn union(self, other: CardFlags) -> CardFlags {
        CardFlags(self.0 | other.0)
    }
}

impl std::ops::BitOr for CardFlags {
    type Output = CardFlags;
    fn bitor(self, rhs: CardFlags) -> CardFlags {
        self.union(rhs)
    }
}

/// Numeric board-wide modifiers contributed by minions (see [`CardHooks::passive`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Passive {
    /// Times a played Battlecry triggers (max across the board, at least 1).
    BattlecryTriggers,
    /// Times End-of-Turn effects trigger (max across the board, at least 1).
    EndOfTurnTriggers,
    /// Times a Bounty spell is cast (max across the board, at least 1).
    BountyCasts,
    /// Times a targeted Tavern spell is cast (max across the board, at least 1).
    TargetedSpellCasts,
    /// Extra Deathrattle triggers (summed across living minions).
    ExtraDeathrattles,
    /// Extra casts of Blood Gems played from hand, each a cast of its own (summed across the board).
    ExtraHandBloodGemCasts,
    /// Choose One cards have both effects combined (any contribution: read from trinkets).
    CombinesChooseOne,
}

impl Passive {
    /// `true` if contributions combine by `max` with a floor of 1, `false` if they are summed.
    pub const fn is_multiplier(self) -> bool {
        matches!(
            self,
            Passive::BattlecryTriggers
                | Passive::EndOfTurnTriggers
                | Passive::BountyCasts
                | Passive::TargetedSpellCasts
        )
    }
}

/// A Start-of-Combat effect resolved by the engine in the minion's Start-of-Combat turn, right
/// after its `start_of_combat` hook (see [`CardHooks::start_of_combat_action`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SocAction {
    /// Destroy the friendly minion to the left (and to the right if `both_sides`), skipping
    /// copies of the source card, and store the victims inside the source.
    DestroyNeighbors { both_sides: bool },
    /// Deal `amount` damage to every other minion (both boards), `waves` times.
    DamageAll { amount: i32, waves: u32 },
    /// Attack immediately `times` times.
    Attack { times: u32 },
}

/// A minion played from hand (or a card Magnetized onto a friendly minion), as seen by
/// `after_friendly_play` observers.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    pub card_id: CardId,
    pub tribe: Tribe,
    /// The played (or Magnetized) card is Golden.
    pub golden: bool,
    /// Board index of the played minion (or of the minion it was Magnetized onto).
    pub board_pos: usize,
    pub magnetized: bool,
    /// `false` if this is not a play but a card effect: a Magnetization by a card (`Spark
    /// Snapper` and `Glambot` Satellites, `Polarizing Beatboxer` copies) or an extra one (`Drone
    /// Duplicator`).
    pub from_hand: bool,
}

/// What a spell is cast on (see [`CardHooks::spell_target`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpellTarget {
    /// Untargeted.
    None,
    /// A friendly minion.
    Friendly,
    /// A friendly minion of the given type.
    FriendlyTribe(Tribe),
    /// A friendly minion with a minion type (the spell uses its target's type).
    FriendlyTyped,
    /// Any minion ("a minion"): a friendly one or one in the Tavern (cast with `cast_at`).
    Minion,
    /// A minion in the Tavern, and only there ("a minion in the Tavern"; cast with `cast_at`).
    TavernMinion,
}

// --- Hook signatures --------------------------------------------------------------------

/// Battlecry / Choose One: `(state, played_unit, board_pos, pool, rng)`.
pub type PlayFn = fn(&mut TavernState, &mut Unit, usize, &mut CardPool, &mut Rng);
/// Activate: `(state, source_pos, target_pos, pool, rng)`.
pub type ActivateFn = fn(&mut TavernState, usize, Option<usize>, &mut CardPool, &mut Rng);
/// A trinket's `trinket_after_discover`: `(state, chosen, offered card ids, pool, rng)`.
pub type DiscoverFn = fn(&mut TavernState, &Unit, &[CardId], &mut CardPool, &mut Rng);
/// A trinket's `trinket_shop_tiers`: `(trinket, kind, (min, max))` to the Tiers a shop draw
/// offers.
pub type ShopTiersFn = fn(&TrinketState, crate::tavern::RefreshKind, (u32, u32)) -> (u32, u32);
/// On-sell / on-discard / on-choose for the card itself: `(state, card, pool, rng)`.
pub type CardEventFn = fn(&mut TavernState, &Unit, &mut CardPool, &mut Rng);
/// Generic Tavern observer: `(state, self_idx, pool, rng)`.
pub type TavernFn = fn(&mut TavernState, usize, &mut CardPool, &mut Rng);
/// Tavern hand-card hook: `(state, hand_idx, rng)`.
pub type HandFn = fn(&mut TavernState, usize, &mut Rng);
/// Per-unit state hook.
pub type UnitFn = fn(&mut Unit);
/// Deathrattle: `(dying, ctx)`.
pub type DeathrattleFn = fn(&Unit, &mut BoardCtx<'_>);
/// Rally (On-Attack): returns tokens to summon to the attacker's right.
pub type RallyFn = fn(&mut RallyCtx<'_>) -> Vec<Unit>;
/// Start of Combat: `(ctx, self_id, is_golden)`.
pub type SocFn = fn(&mut BoardCtx<'_>, UnitId, bool);
/// Combat observer: `(ctx, self_idx)`.
pub type CombatFn = fn(&mut BoardCtx<'_>, usize);
/// A Tavern spell is cast in combat: `(ctx, self_idx)`.
pub type CombatCastFn = fn(&mut CombatCastCtx<'_>, usize);
/// After a friendly minion is played or Magnetized: `(state, self_idx, played, pool, rng)`.
pub type PlayedFn = fn(&mut TavernState, usize, &Played, &mut CardPool, &mut Rng);
/// After a friendly Battlecry triggers: `(state, self_idx, played_unit_if_not_on_board)`.
pub type BattlecryObserverFn = fn(&mut TavernState, usize, Option<&mut Unit>);
/// After a card is Magnetized: `(state, self_idx, magnetized_card, target_pos, pool, rng)`.
pub type MagnetizeObserverFn = fn(&mut TavernState, usize, &Unit, usize, &mut CardPool, &mut Rng);
/// After a targeted spell is cast: `(state, self_idx, target, pool, rng)`; `target` is on the board
/// or in the Tavern.
pub type TargetedSpellFn = fn(&mut TavernState, usize, MinionSlot, &mut CardPool, &mut Rng);
/// Another friendly minion dealt damage: `(ctx, self_idx, source_id, source_tribe)`.
pub type DamageDealtObserverFn = fn(&mut BoardCtx<'_>, usize, UnitId, Tribe);
/// A friendly minion is being summoned: `(self, summoned, in_combat)`.
pub type SummonFn = fn(&mut Unit, &mut Unit, bool);
/// Spell cast: `(state, spell, target_pos, pool, rng)`.
pub type CastFn = fn(&mut TavernState, &Unit, usize, &mut CardPool, &mut Rng);
/// Spell cast on a friendly minion or one in the Tavern: `(state, spell, target, pool, rng)`.
pub type CastAtFn = fn(&mut TavernState, &Unit, MinionSlot, &mut CardPool, &mut Rng);
/// Player effect in the Tavern: `(state, effect)`.
pub type EffectFn = fn(&mut TavernState, &mut PlayerEffect);
/// Player effect after a shop Refresh: `(state, effect, rng)`.
pub type EffectRefreshFn = fn(&mut TavernState, &mut PlayerEffect, &mut Rng);
/// Player effect at Start of Combat: `(sides, effect)`.
pub type EffectSocFn = fn(&mut CombatSides<'_>, &mut PlayerEffect);
/// Player effect after combat: `(state, effect, result)`.
pub type EffectAfterCombatFn = fn(&mut TavernState, &mut PlayerEffect, CombatResult);
/// Player effect at the end of the turn: `(state, effect, pool, rng)`.
pub type EffectEndTurnFn = fn(&mut TavernState, &mut PlayerEffect, &mut CardPool, &mut Rng);
/// Observer of a card event (a Pass, a sale): `(state, self_idx, card, pool, rng)`.
pub type CardObserverFn = fn(&mut TavernState, usize, &Unit, &mut CardPool, &mut Rng);
/// A Tavern event for the player's Hero Power: `(state, pool, rng)`.
pub type TavernEventFn = fn(&mut TavernState, &mut CardPool, &mut Rng);
/// An end-of-turn hook of a Hero Power or trinket: `(state, repeats, pool, rng)`. `repeats` is the
/// end-of-turn repeat count (`docs/tavern.md` §7.5): the hook repeats its payoff that many times,
/// but advances a turn counter and uses a charge once.
pub type EndTurnFn = fn(&mut TavernState, u32, &mut CardPool, &mut Rng);
/// The `HeroPower` action: `(state, target, pool, rng)` (`docs/heroes.md` §5).
pub type HeroPowerFn = fn(&mut TavernState, Option<usize>, &mut CardPool, &mut Rng);

macro_rules! card_hooks {
    ($( $(#[$meta:meta])* $field:ident($builder:ident): $ty:ty ),* $(,)?) => {
        /// Behaviour table of a single card. Every hook is optional.
        #[derive(Clone, Copy, Debug)]
        pub struct CardHooks {
            pub flags: CardFlags,
            /// Gold cost of the card's `Activate` ability, if it has one.
            pub activate_cost: Option<u32>,
            /// Target domain of the card's `Activate` ability.
            pub activate_target: ActivateTargetKind,
            /// Board-aura bonus to Tavern spell stats while on board, `(atk, hp)` per
            /// non-Golden copy (doubled when Golden).
            pub spell_aura: (i32, i32),
            /// What this spell is cast on.
            pub spell_target: SpellTarget,
            $( $(#[$meta])* pub $field: Option<$ty>, )*
        }

        impl CardHooks {
            /// A card with no behaviour.
            pub const EMPTY: CardHooks = CardHooks {
                flags: CardFlags::NONE,
                activate_cost: None,
                activate_target: ActivateTargetKind::None,
                spell_aura: (0, 0),
                spell_target: SpellTarget::None,
                $( $field: None, )*
            };

            $(
                pub fn $builder(mut self, f: $ty) -> Self {
                    self.$field = Some(f);
                    self
                }
            )*

            /// The names of the optional hooks, in declaration order ([`Self::hook_presence`]).
            pub const HOOK_NAMES: &'static [&'static str] = &[ $( stringify!($field), )* ];

            /// Which optional hooks the card has, in [`Self::HOOK_NAMES`] order: what its text
            /// does, as the engine implements it (the RL effect tags).
            pub fn hook_presence(&self) -> Vec<bool> {
                vec![ $( self.$field.is_some(), )* ]
            }
        }

        impl crate::cards::CardTemplate {
            $(
                pub fn $builder(mut self, f: $ty) -> Self {
                    self.hooks.$field = Some(f);
                    self
                }
            )*
        }
    };
}

card_hooks! {
    // ---- Own card text: Tavern ------------------------------------------------------
    /// Battlecry (repeated by [`Passive::BattlecryTriggers`]).
    battlecry(on_battlecry): PlayFn,
    /// The friendly minion this card's Battlecry targets: `(state, played_unit, board_pos)` → its
    /// board index (`None`: no valid target). Picked before the first trigger: every trigger has
    /// that target ([`battlecry_target_pos`](super::battlecry_target_pos)), and the triggers after
    /// it has left the board do nothing.
    battlecry_target(on_battlecry_target): fn(&TavernState, &Unit, usize) -> Option<usize>,
    /// Choose One (presents or applies the option cards).
    choose_one(on_choose_one): PlayFn,
    /// First time this is played or Magnetized: `(state, card)`.
    play_or_magnetize(on_play_or_magnetize): fn(&mut TavernState, &mut Unit),
    /// Extra state carried over when this card is Magnetized onto `target`: `(card, target)`.
    magnetize_transfer(on_magnetize_transfer): fn(&Unit, &mut Unit),
    /// Extra times the next Magnetization onto this unit happens (consuming what queued them).
    extra_magnetizations(on_extra_magnetizations): fn(&mut Unit) -> u32,
    /// This card was sold.
    sell(on_sell): CardEventFn,
    /// "When you buy or Discover this": this card was bought (it is in the hand, its triple
    /// checked) or Discovered (added to the hand); `card` is the card as it reached the hand.
    obtained(on_obtained): CardEventFn,
    /// This card, given by the teammate (a `TeammateGift::Card`), arrives: in their Tavern (its
    /// incoming queue) or their combat hand, `(card, receiver's Tavern Tier)`.
    received(on_received): fn(&mut Unit, u32),
    /// Spellcraft: the spell this minion gives its player when it is played and at the start of
    /// each turn (a [`CardFlags::TEMPORARY`] card; `docs/tavern.md` §7.4).
    spellcraft(on_spellcraft): fn(&Unit) -> Unit,
    /// `Activate` ability (see also `activate_cost` / `activate_target`).
    activate(on_activate): ActivateFn,
    /// This option card was chosen from a Choose-One / Discover-style prompt.
    choose(on_chosen): CardEventFn,
    /// This card was discarded from hand.
    discarded(on_discarded): CardEventFn,
    /// Start of turn while this card is in hand.
    turn_start_in_hand(on_turn_start_in_hand): HandFn,
    /// Checked after hand-affecting phases (destroys, combat) while this card is in hand.
    ready_in_hand(on_ready_in_hand): HandFn,
    /// Reset per-turn charges (on creation and at the start of each turn).
    reset_turn_charges(on_reset_turn_charges): UnitFn,
    /// Adjust card-specific state when this unit becomes Golden.
    made_golden(on_made_golden): UnitFn,
    /// This Golden was merged from a triple: adjust its card-specific state `(copies, golden)`.
    merge_golden(on_merge_golden): fn(&[Unit], &mut Unit),
    /// Stats this unit's own "wherever this is" aura gives it under the player's auras (applied
    /// and kept in sync through `Unit::aura_applied`).
    aura_bonus(on_aura_bonus): fn(&Unit, &PlayerAuras) -> (i32, i32),
    /// Re-sync aura-driven state of this unit other than stats (see `aura_bonus`).
    sync_aura(on_sync_aura): fn(&mut Unit, &PlayerAuras),
    /// Check once-per-game stat thresholds after this unit's stats change.
    stat_threshold(on_stat_threshold): UnitFn,
    /// `count` Blood Gems were played on this unit.
    blood_gems_played(on_blood_gems_played): fn(&mut Unit, u32),
    /// Flush effects this unit queued (e.g. Blood Gem procs): `(board, self_idx, auras, rng)`.
    resolve_pending(on_resolve_pending): fn(&mut [Unit], usize, &PlayerAuras, &mut Rng),
    /// Copy combat results onto the Tavern copy: `(pre_combat, post_combat_units, tavern_unit)`.
    post_combat(on_post_combat): fn(&Unit, &[Unit], &mut Unit),
    /// Multiplier with which this unit itself permanently keeps what it gained in combat (see
    /// [`keep_combat_gains`](super::keep_combat_gains); 0 = none).
    post_combat_keep_mult(on_post_combat_keep_mult): fn(&Unit) -> i32,
    /// Multiplier with which the neighbour at `neighbour_idx` permanently keeps what it gained in
    /// combat (see [`keep_combat_gains`](super::keep_combat_gains); the largest across self and
    /// both neighbours applies, 0 = none): `(pre_board, self_idx, neighbour_idx)`.
    post_combat_neighbor_mult(on_post_combat_neighbor_mult): fn(&[Unit], usize, usize) -> i32,
    /// Multiplier with which any friendly minion at `target_idx` permanently keeps what it gained
    /// in combat (`Timewarped Poet`; 0 = none): `(board, self_idx, target_idx)`.
    post_combat_board_mult(on_post_combat_board_mult): fn(&[Unit], usize, usize) -> i32,

    // ---- Own card text: spells ----------------------------------------------------------
    /// This spell is cast on `target_pos` (0 if untargeted; see `spell_target`), once per cast. A
    /// spell without one adds its stats to the target.
    cast(on_cast): CastFn,
    /// This spell is cast on `target`, a friendly minion or one in the Tavern, once per cast
    /// (instead of `cast`; [`SpellTarget::Minion`] and [`SpellTarget::TavernMinion`] spells).
    cast_at(on_cast_at): CastAtFn,
    /// Which minions this targeted spell can be cast on, on top of its `spell_target` ("a
    /// non-Golden minion").
    spell_target_filter(on_spell_target_filter): fn(&Unit) -> bool,

    // ---- Observers: Tavern (fire for each friendly board unit, left to right) ----------
    /// Start of turn (after Gold is refreshed).
    turn_start(on_turn_start): TavernFn,
    /// Start of turn, for this unit only (before any other start-of-turn effect).
    turn_start_unit(on_turn_start_unit): UnitFn,
    /// End of turn (repeated by [`Passive::EndOfTurnTriggers`]).
    end_of_turn(on_end_of_turn): TavernFn,
    /// After a friendly minion is played or Magnetized: `(state, self_idx, played, pool, rng)`.
    after_friendly_play(on_after_friendly_play): PlayedFn,
    /// While this card is in hand, after a friendly minion is played or Magnetized.
    after_friendly_play_in_hand(on_after_friendly_play_in_hand): fn(&mut Unit, &Played),
    /// After a friendly Battlecry triggers: `(state, self_idx, played_unit_if_not_on_board)`.
    after_friendly_battlecry(on_after_friendly_battlecry): BattlecryObserverFn,
    /// After a Choose-One option is chosen.
    after_friendly_choose_one(on_after_friendly_choose_one): TavernFn,
    /// After a card is Magnetized onto another friendly minion:
    /// `(state, self_idx, magnetized_card, target_pos, pool, rng)`.
    after_friendly_magnetize(on_after_friendly_magnetize): MagnetizeObserverFn,
    /// After another friendly minion is sold.
    after_friendly_sell(on_after_friendly_sell): TavernFn,
    /// After each Tavern action (once it and the cards it made wait have resolved).
    after_action(on_after_action): TavernFn,
    /// A Tavern spell is cast.
    spell_cast(on_spell_cast): TavernFn,
    /// After any spell is cast.
    after_spell_cast(on_after_spell_cast): TavernFn,
    /// After a targeted spell is cast on a minion on the board or in the Tavern:
    /// `(state, self_idx, target, pool, rng)`.
    after_targeted_spell(on_after_targeted_spell): TargetedSpellFn,
    /// Gold was spent: `(state, self_idx, amount, pool, rng)`.
    gold_spent(on_gold_spent): fn(&mut TavernState, usize, u32, &mut CardPool, &mut Rng),
    /// A minion is being bought (before it reaches the hand): `(state, self_idx, bought)`.
    minion_bought(on_minion_bought): fn(&mut TavernState, usize, &mut Unit),
    /// After any card is bought: `(state, self_idx, bought, pool, rng)`.
    after_buy(on_after_buy): fn(&mut TavernState, usize, &Unit, &mut CardPool, &mut Rng),
    /// After a card is Discovered.
    discover(on_discover): TavernFn,
    /// After a card is discarded from hand: `(state, self_idx, discarded, pool, rng)`.
    after_friendly_discard(on_after_friendly_discard): CardObserverFn,
    /// A card was added to hand (Tavern or Combat): `(self, auras)`.
    card_added_to_hand(on_card_added_to_hand): fn(&Unit, &mut PlayerAuras),
    /// A card entered the hand in the Tavern (bought, Discovered, given, a triple's Golden):
    /// `(state, self_idx, card)`.
    card_gained(on_card_gained): fn(&mut TavernState, usize, &Unit),
    /// Hero is about to take Tavern damage: `(state, self_idx, amount)`. Whether the damage is
    /// rewound is decided by [`CardFlags::REWINDS_HERO_DAMAGE`].
    hero_damage(on_hero_damage): fn(&mut TavernState, usize, i32),
    /// After the hero took Tavern damage: `(state, self_idx, amount)`. Combat damage triggers
    /// no hero-damage hook (`docs/tavern.md` §7.2).
    after_hero_damage(on_after_hero_damage): fn(&mut TavernState, usize, i32),
    /// Numeric contribution to a board-wide [`Passive`] (0 = none).
    passive(with_passive): fn(&Unit, Passive) -> u32,
    /// After the player Refreshes the Tavern (`RefreshKind::Player`, not turn start):
    /// `(state, self_idx, pool, rng)`.
    after_player_refresh(on_after_player_refresh): TavernFn,
    /// After any minion is consumed (from the Tavern or board): `(state, self_idx, consumed)`.
    after_consume(on_after_consume): fn(&mut TavernState, usize, &Unit),
    /// Gold discount this board minion grants when buying `card` from the Tavern (`0` = none):
    /// `(state, self_idx, card) -> discount`.
    board_buy_discount(on_board_buy_discount): fn(&TavernState, usize, &Unit) -> u32,
    /// Stat buff `(atk, hp)` this board minion gives to a friendly minion whenever that minion
    /// gains Attack (`Timewarped Whelp Smuggler`): `(self_observer, target) -> (atk, hp)`.
    friendly_attack_gained_buff(on_friendly_attack_gained_buff): fn(&Unit, &Unit) -> (i32, i32),
    /// While this card is in hand, after a friendly minion on board gains stats
    /// (`Timewarped Astrogill`): `(self_in_hand, buffed_board_unit)`.
    hand_friendly_stat_gained(on_hand_friendly_stat_gained): fn(&mut Unit, &Unit),

    // ---- Own card text: Combat ---------------------------------------------------------
    deathrattle(on_deathrattle): DeathrattleFn,
    /// This minion attacked and killed the minion it attacked (before the deaths resolve):
    /// `(ctx, self_idx, victim)`.
    attack_kill(on_attack_kill): fn(&mut BoardCtx<'_>, usize, &Unit),
    rally(on_rally): RallyFn,
    /// Rally with full [`BoardCtx`] access (`Timewarped Greenskeeper`): `(ctx, self_idx)`.
    rally_board_ctx(on_rally_board_ctx): CombatFn,
    start_of_combat(on_start_of_combat): SocFn,
    /// Engine-resolved Start-of-Combat action (destroys, AoE, immediate attacks).
    start_of_combat_action(on_start_of_combat_action): fn(&Unit) -> SocAction,
    /// Copies of this card to summon at Start of Combat while it is in hand.
    combat_copies_from_hand(on_combat_copies_from_hand): fn(&Unit) -> u32,
    /// Reset per-combat state on the combat copy.
    combat_start(on_combat_start): UnitFn,
    /// This unit dealt `amount` damage: `(ctx, self_idx, amount)`.
    damage_dealt(on_damage_dealt): fn(&mut BoardCtx<'_>, usize, i32),
    /// This unit took damage: `(self, own_hand, rng)`.
    damage_taken(on_damage_taken): fn(&Unit, &mut [Unit], &mut Rng),
    /// Bonus damage dealt to the highest-Health enemy after this unit attacks.
    after_attack_damage(on_after_attack_damage): fn(&Unit) -> i32,
    /// This unit died (Tavern or Combat): `(self, auras)`.
    died(on_died): fn(&Unit, &mut PlayerAuras),
    /// This Deity awakened: `(ctx, self_idx)`.
    awaken(on_awaken): CombatFn,

    // ---- Observers: Combat (fire for each living friendly unit, left to right) ------------
    /// After a friendly Rally minion attacks: `(ctx, self_idx)`.
    after_friendly_rally(on_after_friendly_rally): CombatFn,
    /// A combat checkpoint: before and after Start of Combat, and after each attack turn (either
    /// side's): `(ctx, self_idx)`.
    combat_checkpoint(on_combat_checkpoint): CombatFn,
    /// A friendly minion attacks: `(ctx, self_idx, attacker_id)`.
    friendly_attack(on_friendly_attack): fn(&mut BoardCtx<'_>, usize, UnitId),
    /// Another friendly minion dealt damage: `(ctx, self_idx, source_id, source_tribe)`.
    after_friendly_damage_dealt(on_after_friendly_damage_dealt): DamageDealtObserverFn,
    /// A friendly minion died (Tavern or Combat): `(ctx, self_idx, dying)`.
    friendly_death(on_friendly_death): fn(&mut BoardCtx<'_>, usize, &Unit),
    /// A friendly minion is being summoned (Tavern or Combat): `(self, summoned, in_combat)`.
    friendly_summon(on_friendly_summon): SummonFn,
    /// A friendly minion is being summoned (Tavern or Combat), with player auras:
    /// `(self, summoned, auras, in_combat)`.
    friendly_summon_auras(on_friendly_summon_auras): fn(&mut Unit, &mut Unit, &mut PlayerAuras, bool),
    /// This minion itself is being summoned (Tavern or Combat): `(self, auras, in_combat)`
    /// (e.g. `Ancestral Automaton` counting its summons).
    summoned_self(on_summoned_self): fn(&mut Unit, &mut PlayerAuras, bool),
    /// After a friendly minion is Reborn: `(ctx, self_idx, reborn_attack)`.
    after_friendly_reborn(on_after_friendly_reborn): fn(&mut BoardCtx<'_>, usize, i32),
    /// A friendly minion lost its Divine Shield: `(self)`.
    friendly_divine_shield_lost(on_friendly_divine_shield_lost): UnitFn,
    /// After a friendly minion lost its Divine Shield (with full combat context): `(ctx, self_idx)`.
    after_friendly_divine_shield_lost(on_after_friendly_divine_shield_lost): CombatFn,
    /// After a friendly Divine Shield prevented `amount` damage (including multi-hit shields):
    /// `(ctx, self_idx, amount)`.
    after_friendly_divine_shield_prevented(on_after_friendly_divine_shield_prevented): fn(&mut BoardCtx<'_>, usize, i32),
    /// After a friendly minion killed an enemy minion in combat (for each living friendly board
    /// unit, left to right): `(ctx, self_idx, victim)`.
    friendly_enemy_killed(on_friendly_enemy_killed): fn(&mut BoardCtx<'_>, usize, &Unit),
    /// This minion is attacked in combat (before damage): `(ctx, self_idx)`.
    attacked(on_attacked): CombatFn,
    /// This unit took `amount` damage in combat (with full combat context):
    /// `(ctx, self_idx, amount)`.
    damage_taken_ctx(on_damage_taken_ctx): fn(&mut BoardCtx<'_>, usize, i32),
    /// A friendly minion would be summoned onto a full board (excess summon):
    /// `(ctx, self_idx, excess_unit)`.
    excess_summon(on_excess_summon): fn(&mut BoardCtx<'_>, usize, &Unit),
    /// A card was added to hand during combat: `(ctx, self_idx)`.
    combat_card_added_to_hand(on_combat_card_added_to_hand): CombatFn,
    /// A friendly minion gained a Bonus Keyword in combat:
    /// `(ctx, self_idx, target_idx, keyword)`.
    combat_bonus_keyword_gained(on_combat_bonus_keyword_gained): fn(&mut BoardCtx<'_>, usize, usize, Keyword),
    /// A friendly minion gained a Bonus Keyword in the Tavern:
    /// `(state, self_idx, target_idx, keyword, pool, rng)`.
    bonus_keyword_gained(on_bonus_keyword_gained): fn(&mut TavernState, usize, usize, Keyword, &mut CardPool, &mut Rng),
    /// This minion survived combat (reconciled in the Tavern after combat): `(state, self_idx)`.
    after_combat_survived(on_after_combat_survived): fn(&mut TavernState, usize),
    /// A friendly minion casts a Tavern spell in combat, before the spell takes effect: `(ctx,
    /// self_idx)`. The combat counterpart of `spell_cast` (see
    /// [`cast_tavern_spell_in_combat`](super::cast_tavern_spell_in_combat)).
    combat_spell_cast(on_combat_spell_cast): CombatCastFn,

    // ---- Player effects (fire for each of the player's effects of this card, in the order
    // they were recorded) ----------------------------------------------------------------
    /// Start of turn (after minions' start-of-turn upkeep, before hand cards').
    player_turn_start(on_player_turn_start): EffectFn,
    /// After a shop Refresh (including the start-of-turn one).
    player_after_refresh(on_player_after_refresh): EffectRefreshFn,
    /// Start of Combat, before any minion's trigger.
    player_start_of_combat(on_player_start_of_combat): EffectSocFn,
    /// Room may have opened on the board in combat (Start of Combat, after each round of deaths).
    player_combat_space(on_player_combat_space): fn(&mut BoardCtx<'_>, &mut PlayerEffect),
    /// A friendly minion is being summoned in combat: `(effect, summoned)`.
    player_combat_summon(on_player_combat_summon): fn(&PlayerEffect, &mut Unit),
    /// After combat.
    player_after_combat(on_player_after_combat): EffectAfterCombatFn,
    /// The price of a minion in the Tavern, given the price so far (after the Hero Power's rule,
    /// before `next_minion_discount`): `(effect, price) -> price` (`docs/darkmoon_prizes.md` §4.1).
    player_minion_cost(on_player_minion_cost): fn(&PlayerEffect, u32) -> u32,
    /// The price of a spell in the Tavern, given the price so far (before
    /// `next_spell_discount`): `(effect, cost) -> cost`.
    player_spell_cost(on_player_spell_cost): fn(&PlayerEffect, u32) -> u32,
    /// The minions a rolled shop holds, given the count so far (after the Hero Power's rule,
    /// before the trinkets'): `(effect, state, slots) -> slots`.
    player_shop_slots(on_player_shop_slots): fn(&PlayerEffect, &TavernState, usize) -> usize,
    /// A friendly Battlecry is about to resolve in the Tavern: the extra triggers this effect
    /// adds: `(effect) -> triggers`.
    player_extra_battlecries(on_player_extra_battlecries): fn(&PlayerEffect) -> u32,
    /// The player ends their turn, after the trinkets' end-of-turn hooks (not repeated).
    player_end_turn(on_player_end_turn): EffectEndTurnFn,

    // ---- Duos: Passes and the teammate (`docs/duos_tavern.md` §7) ------------------------
    /// This card was Passed to the teammate (its own text: "After this is Passed"), as it leaves
    /// the passer's hand.
    passed(on_passed): UnitFn,
    /// Observer on the passer's board: after the player Passes a card: `(state, self_idx,
    /// passed_card, pool, rng)`.
    after_pass(on_after_pass): CardObserverFn,
    /// Observer on both teammates' boards: after the team Passes a card (either teammate); the
    /// team's counters are in `auras.team_passes_this_turn` / `team_passes_this_game`.
    after_team_pass(on_after_team_pass): TavernFn,
    /// Observer on the teammate's board: after the player sold a minion: `(state, self_idx,
    /// sold, pool, rng)`, `state` being the teammate's Tavern.
    after_teammate_sell(on_after_teammate_sell): CardObserverFn,
    /// This card's `Effect` gift (`TeammateGift::Effect`), on a receiving Tavern: `(state,
    /// amount, rng)`. Returns the cards the receiver gets (they arrive like passed cards).
    teammate_gift(on_teammate_gift): fn(&mut TavernState, i32, &mut Rng) -> Vec<Unit>,
    /// This card's `Effect` gift given in a Duos combat, on the receiving warband, at once
    /// (`docs/duos.md` §2): `(warband, amount, rng)`. Without it, the gift waits for the
    /// receiver's Tavern (`teammate_gift`).
    teammate_combat_gift(on_teammate_combat_gift): fn(&mut TeammateWarband<'_>, i32, &mut Rng),

    // ---- Hero Powers (fire for the player whose hero has this Hero Power; `docs/heroes.md`
    // §4) -----------------------------------------------------------------------------------
    /// The `HeroPower` action: `(state, target, pool, rng)`. A Hero Power with this hook is active.
    hero_power(on_hero_power): HeroPowerFn,
    /// Extra conditions for the `HeroPower` action (unlock turns, once per game): `(state)`.
    hero_power_usable(on_hero_power_usable): fn(&TavernState) -> bool,
    /// Which targets the `HeroPower` action can take, on top of its target domain
    /// (`activate_target`): `(state, target)` ("a non-Golden minion", "a minion in the Tavern").
    hero_power_target(on_hero_power_target): fn(&TavernState, usize) -> bool,
    /// Start of turn, after `uses_left` was reset: `(hero)`.
    hero_turn_reset(on_hero_turn_reset): fn(&mut HeroState),
    /// Start of turn, before the uses are reset, for the hero's own Hero Power (its table power),
    /// whatever Hero Power the hero has now: `(state, pool)`.
    hero_base_turn_reset(on_hero_base_turn_reset): fn(&mut TavernState, &mut CardPool),
    /// This Hero Power is replaced by another (`heroes::replace_power`): `(state, its state, pool)`,
    /// to clean up what it keeps and undo what it gave for as long as it is the Hero Power.
    hero_power_removed(on_hero_power_removed): fn(&mut TavernState, &mut HeroPowerState, &mut CardPool),
    /// The player got this hero (its start-of-game text): `(state)`.
    hero_chosen(on_hero_chosen): fn(&mut TavernState),
    /// Gold was spent: `(state, amount)`.
    hero_gold_spent(on_hero_gold_spent): fn(&mut TavernState, u32),
    /// Start of Combat, before every other Start of Combat effect: `(ctx)`.
    hero_start_of_combat(on_hero_start_of_combat): fn(&mut HeroCombatCtx<'_>),
    /// Room may have opened on the board in combat (like `player_combat_space`): `(ctx)`.
    hero_combat_space(on_hero_combat_space): fn(&mut BoardCtx<'_>),
    /// A friendly minion killed an enemy minion in combat: `(ctx, killer_id, victim)`.
    hero_enemy_killed(on_hero_enemy_killed): fn(&mut BoardCtx<'_>, UnitId, &Unit),
    /// A friendly minion died in combat, once its side's round of deaths resolved (summons go
    /// to the right end): `(ctx, dying)`.
    hero_friendly_death(on_hero_friendly_death): fn(&mut BoardCtx<'_>, &Unit),
    /// Duos: the player's warband never stepped in, once the combat is over: `(auras, hero_tier,
    /// rng)`. A card it returns goes to the warband's hand if it has room.
    hero_sat_out(on_hero_sat_out): fn(&mut PlayerAuras, u32, &mut Rng) -> Option<Unit>,
    /// A friendly minion is being summoned in combat: `(hero, summoned)`.
    hero_combat_summon(on_hero_combat_summon): fn(&HeroState, &mut Unit),
    /// Start of turn, once the shop is filled: `(state, pool, rng)`.
    hero_turn_start(on_hero_turn_start): TavernEventFn,
    /// After a card is bought (once its own text and the `after_buy` observers resolved):
    /// `(state, bought, pool, rng)`.
    hero_after_buy(on_hero_after_buy): CardEventFn,
    /// After a minion is sold (once its sell triggers resolved): `(state, sold, pool, rng)`.
    hero_after_sell(on_hero_after_sell): CardEventFn,
    /// After a minion is played or Magnetized (once the `after_friendly_play` observers
    /// resolved): `(state, played, pool, rng)`.
    hero_after_play(on_hero_after_play): fn(&mut TavernState, &Played, &mut CardPool, &mut Rng),
    /// After the Tavern is upgraded: `(state, pool, rng)`.
    hero_after_upgrade(on_hero_after_upgrade): TavernEventFn,
    /// The Tavern was Refreshed (not a frozen shop kept), before the cards' after-Refresh
    /// effects: `(state, pool, rng)`.
    hero_after_refresh(on_hero_after_refresh): TavernEventFn,
    /// The player ends their turn, after the cards' end-of-turn triggers: `(state, repeats, pool,
    /// rng)` ([`EndTurnFn`]).
    hero_end_turn(on_hero_end_turn): EndTurnFn,
    /// The player chose an option of a Discover the Hero Power keeps (`Unit::to_hero_power`):
    /// `(state, chosen, unchosen, pool, rng)`.
    hero_option_chosen(on_hero_option_chosen): fn(&mut TavernState, Unit, Vec<Unit>, &mut CardPool, &mut Rng),
    /// The combat's results are back in the Tavern: `(state, dead)`, the player's minions that
    /// died in it.
    hero_after_combat(on_hero_after_combat): fn(&mut TavernState, &[Unit]),
    /// A friendly minion attacks (in combat or in the Tavern), once the friendly-attack
    /// observers resolved: `(ctx, attacker_id)`.
    hero_friendly_attack(on_hero_friendly_attack): fn(&mut BoardCtx<'_>, UnitId),
    /// A friendly minion dealt damage (in combat or in the Tavern), after the cards'
    /// `on_damage_dealt` observers: `(ctx, dealer_id, amount)`.
    hero_friendly_damage_dealt(on_hero_friendly_damage_dealt): fn(&mut BoardCtx<'_>, UnitId, i32),
    /// The Tavern's prices and rules the Hero Power changes, whenever they are read:
    /// `(rules)` (`docs/tavern.md` §3.3).
    hero_tavern_rules(on_hero_tavern_rules): fn(&mut crate::heroes::TavernRules),
    /// Duos: the team's turn is about to start, before either player's start of turn: `(state,
    /// teammate's state)`.
    hero_before_team_turn(on_hero_before_team_turn): fn(&mut TavernState, &TavernState),
    /// Whether the player skips the current turn (only `EndTurn` and `ChooseDiscover` are
    /// legal): `(state)`.
    hero_skips_turn(on_hero_skips_turn): fn(&TavernState) -> bool,

    // ---- Trinkets (fire for the player who owns this trinket, in the order the trinkets were
    // picked; `docs/trinkets.md` §6) -----------------------------------------------------------
    /// The player gets this trinket (its "Get a ..." text): `(state, pool, rng)`.
    trinket_bought(on_trinket_bought): TavernEventFn,
    /// Start of Combat, after both sides' Hero Powers (`docs/trinkets.md` §7.2): `(ctx)`.
    trinket_start_of_combat(on_trinket_start_of_combat): fn(&mut HeroCombatCtx<'_>),
    /// Start of turn, after the Hero Power's `hero_turn_start`: `(state, pool, rng)`.
    trinket_turn_start(on_trinket_turn_start): TavernEventFn,
    /// The player's Deity awakened in combat, after its own `awaken` hook: `(ctx, deity_idx)`.
    trinket_deity_awakened(on_trinket_deity_awakened): CombatFn,
    /// A friendly minion died in combat, once its side's round of deaths resolved, after the Hero
    /// Power's `hero_friendly_death` (summons go to the right end): `(ctx, dying)`.
    trinket_friendly_death(on_trinket_friendly_death): fn(&mut BoardCtx<'_>, &Unit),
    /// A friendly minion attacks (in combat or in the Tavern), after the Hero Power's
    /// `hero_friendly_attack`: `(ctx, attacker_id)`.
    trinket_friendly_attack(on_trinket_friendly_attack): fn(&mut BoardCtx<'_>, UnitId),
    /// A friendly minion is being summoned in combat, after the other summon modifiers (the Hero
    /// Power's `hero_combat_summon`, the `friendly_summon` observers): `(trinket, summoned)`.
    trinket_combat_summon(on_trinket_combat_summon): fn(&mut TrinketState, &mut Unit),
    /// After a card is bought, after the Hero Power's `hero_after_buy`: `(state, bought, pool,
    /// rng)`.
    trinket_after_buy(on_trinket_after_buy): CardEventFn,
    /// After the Tavern is upgraded, after the Hero Power's `hero_after_upgrade`: `(state, pool,
    /// rng)`.
    trinket_after_upgrade(on_trinket_after_upgrade): TavernEventFn,
    /// After a minion is played or Magnetized, after the Hero Power's `hero_after_play`:
    /// `(state, played, pool, rng)`.
    trinket_after_play(on_trinket_after_play): fn(&mut TavernState, &Played, &mut CardPool, &mut Rng),
    /// After a minion is sold, after the Hero Power's `hero_after_sell`: `(state, sold, pool, rng)`.
    trinket_after_sell(on_trinket_after_sell): CardEventFn,
    /// The player ends their turn, after the Hero Power's `hero_end_turn`: `(state, repeats, pool,
    /// rng)` ([`EndTurnFn`]).
    trinket_end_turn(on_trinket_end_turn): EndTurnFn,
    /// A Tavern spell is cast in the Tavern (each cast), after the cards' `spell_cast` observers:
    /// `(state, pool, rng)`.
    trinket_spell_cast(on_trinket_spell_cast): TavernEventFn,
    /// The Tavern was Refreshed, by any Refresh (the turn start's new shop too), after the Hero
    /// Power's `hero_after_refresh`, before the cards' after-Refresh effects: `(state, pool, rng)`.
    trinket_after_refresh(on_trinket_after_refresh): TavernEventFn,
    /// The player Refreshed (not the turn start's new shop: `docs/tavern.md` §4.1), after every
    /// trinket's `trinket_after_refresh`: `(state, pool, rng)`.
    trinket_after_player_refresh(on_trinket_after_player_refresh): TavernEventFn,
    /// Extra times the effects counted by a [`Passive`] trigger, on top of the board's: `(passive)`
    /// (only `EndOfTurnTriggers` is read).
    trinket_extra_triggers(on_trinket_extra_triggers): fn(Passive) -> u32,
    /// A combat starts (the player's side is set up): `(trinket)`, to restart per-combat counts.
    trinket_combat_start(on_trinket_combat_start): fn(&mut TrinketState),
    /// Gold was spent, after the Hero Power's `hero_gold_spent`: `(state, amount, pool, rng)`.
    trinket_gold_spent(on_trinket_gold_spent): fn(&mut TavernState, u32, &mut CardPool, &mut Rng),
    /// A friendly minion is summoned in the Tavern (played, or summoned by a card), after the
    /// minions' `friendly_summon` observers: `(trinket, summoned)`.
    trinket_tavern_summon(on_trinket_tavern_summon): fn(&mut TrinketState, &mut Unit),
    /// A spell was cast in the Tavern (all its casts resolved): `(state, cast, pool, rng)`.
    trinket_after_spell(on_trinket_after_spell): fn(&mut TavernState, &crate::trinkets::SpellCast, &mut CardPool, &mut Rng),
    /// A spell is about to be cast in the Tavern: extra casts this trinket adds, using up its
    /// charge: `(trinket)`.
    trinket_extra_spell_casts(on_trinket_extra_spell_casts): fn(&mut TrinketState) -> u32,
    /// A spell is about to be cast in the Tavern, before its extra casts are counted: `(state)`.
    trinket_before_spell(on_trinket_before_spell): fn(&mut TavernState),
    /// The hero took damage in the Tavern (not rewound): `(state, amount)`.
    trinket_hero_damage(on_trinket_hero_damage): fn(&mut TavernState, i32),
    /// A card entered the hand (`TavernState::add_to_hand`): `(state, card)`.
    trinket_card_added(on_trinket_card_added): fn(&mut TavernState, &Unit),
    /// A card is about to enter the hand (`TavernState::add_to_hand`, the combat hand's
    /// `BoardCtx::add_to_hand`): the card it becomes instead, if this trinket changes it:
    /// `(card) -> Option<card>` (`docs/darkmoon_prizes.md` §4.4).
    trinket_replace_gained(on_trinket_replace_gained): fn(&Unit) -> Option<Unit>,
    /// After each Tavern action (`TavernState::step`), once the waiting cards are delivered:
    /// `(state, pool, rng)`.
    trinket_after_action(on_trinket_after_action): TavernEventFn,
    /// A friendly Battlecry is about to resolve in the Tavern: extra triggers this trinket adds
    /// (it may use up a charge): `(trinket, unit)`.
    trinket_extra_battlecries(on_trinket_extra_battlecries): fn(&mut TrinketState, &Unit) -> u32,
    /// A friendly Battlecry triggered in the Tavern (each trigger): `(state, unit)`.
    trinket_battlecry_triggered(on_trinket_battlecry_triggered): fn(&mut TavernState, &Unit),
    /// A card was discarded from the hand, after the cards' discard observers: `(state, card,
    /// pool, rng)`.
    trinket_after_discard(on_trinket_after_discard): CardEventFn,
    /// What buying `card` costs, given the price so far (`TavernState::buy_price`): `(trinket,
    /// state, card, price)`.
    trinket_buy_price(on_trinket_buy_price): fn(&TrinketState, &TavernState, &Unit, crate::tavern::BuyPrice) -> crate::tavern::BuyPrice,
    /// The copies of a minion a Triple takes, if this trinket lowers it: `(card_id)`.
    trinket_triple_copies(on_trinket_triple_copies): fn(CardId) -> Option<usize>,
    /// The Tiers a shop draw offers, given the range so far (`TavernState::shop_tiers`), for the
    /// Refresh it fills: `(trinket, kind, (min, max))`.
    trinket_shop_tiers(on_trinket_shop_tiers): ShopTiersFn,
    /// The minions a rolled shop holds, given the count so far
    /// (`TavernState::shop_minion_slots`): `(state, slots)`.
    trinket_shop_slots(on_trinket_shop_slots): fn(&TavernState, usize) -> usize,
    /// The `Refresh` action's new shop, if this trinket makes it (returns `true` once it did):
    /// `(state, pool, rng)`.
    trinket_refresh(on_trinket_refresh): fn(&mut TavernState, &mut CardPool, &mut Rng) -> bool,
    /// A friendly minion (`consumer`: on the board, or in the Tavern) consumed `consumed`, a
    /// minion that left the Tavern, after the stats the consume gave: `(state, consumer,
    /// consumed)`.
    trinket_after_consume(on_trinket_after_consume): fn(&mut TavernState, MinionSlot, &Unit),
    /// A friendly minion came back with Reborn (`cards::reborn`, in combat or in the Tavern), at
    /// `ctx.board[pos]`, after the minions' `after_friendly_reborn`: `(ctx, pos)`.
    trinket_after_reborn(on_trinket_after_reborn): fn(&mut BoardCtx<'_>, usize),
    /// A Discover was resolved (not a Choose One, not an option a Hero Power keeps), after the
    /// chosen card went to the hand: `(state, chosen, offered, pool, rng)`, `offered` the card ids
    /// of all its options, the chosen one first ([`DiscoverFn`]).
    trinket_after_discover(on_trinket_after_discover): DiscoverFn,
    /// A friendly minion's Deathrattles are about to trigger in combat: extra triggers this trinket
    /// adds (it may use up a charge): `(trinket, unit)`.
    trinket_extra_deathrattles(on_trinket_extra_deathrattles): fn(&mut TrinketState, &Unit) -> u32,
    /// The stats this trinket gives `unit`, a minion on the board (in the Tavern or in combat), as
    /// an aura (`cards::sync_board_unit_auras`, kept in `Unit::aura_applied`): `(trinket, unit,
    /// auras)`.
    trinket_board_aura(on_trinket_board_aura): fn(&TrinketState, &Unit, &PlayerAuras) -> (i32, i32),
    /// A friendly minion was summoned in combat and is on the board (each `BoardCtx` summon; a
    /// Rally's summons once, after them): `(ctx)`.
    trinket_after_combat_summon(on_trinket_after_combat_summon): fn(&mut BoardCtx<'_>),
    /// A minion is being bought (before it reaches the hand), after the board's `minion_bought`
    /// observers: `(state, bought)`.
    trinket_minion_bought(on_trinket_minion_bought): fn(&mut TavernState, &mut Unit),
    /// Extra times the effect of a `HeroPower` action resolves (its `hero_power` hook), per use:
    /// `(trinket)`.
    trinket_hero_power_triggers(on_trinket_hero_power_triggers): fn(&TrinketState) -> u32,
    /// Extra uses an active Hero Power gets each turn (on top of its 1): `(trinket)`.
    trinket_hero_power_uses(on_trinket_hero_power_uses): fn(&TrinketState) -> u32,
    /// After the player used a Hero Power (its effect and its cost resolved): `(state, pool,
    /// rng)`.
    trinket_after_hero_power(on_trinket_after_hero_power): TavernEventFn,
    /// The kind of the turn start's scheduled offer, given the kind so far (`None`: no offer,
    /// `Some(greater)`), folded in pick order: `(trinket, state, kind)`.
    trinket_offer_kind(on_trinket_offer_kind): fn(&TrinketState, &TavernState, Option<bool>) -> Option<bool>,
    /// The player picked a trinket from an offer (it joined or replaced one), after its own text:
    /// `(state, picked, pool, rng)`.
    trinket_after_pick(on_trinket_after_pick): fn(&mut TavernState, CardId, &mut CardPool, &mut Rng),
    /// Duos: the teammate's Tavern, after each of the team's actions and at the team's turn
    /// start: `(state, teammate, pool, rng)`.
    trinket_teammate(on_trinket_teammate): fn(&mut TavernState, &crate::trinkets::TeammateView<'_>, &mut CardPool, &mut Rng),
    /// Whether the player skips the current turn (only `EndTurn`, and the prompts, are legal), as
    /// a Hero Power's `hero_skips_turn`: `(trinket, state)`.
    trinket_skips_turn(on_trinket_skips_turn): fn(&TrinketState, &TavernState) -> bool,
    /// `true` if this trinket changes the card `card_id`'s text ("Your Living Azerites also give
    /// stats to friendly Elementals"); the card's own hooks read it (`trinkets::modifies`).
    trinket_modifies(on_trinket_modifies): fn(CardId) -> bool,
    /// A friendly minion was destroyed in the Tavern (`TavernState::destroy_board_unit`), once its
    /// Deathrattles resolved: `(state, destroyed, pool, rng)`.
    trinket_tavern_destroy(on_trinket_tavern_destroy): CardEventFn,
    /// A minion in the Tavern died (a `Fishbait` a friendly minion attacked), once it left the
    /// Tavern: `(state, dead, pool, rng)`.
    trinket_shop_minion_died(on_trinket_shop_minion_died): CardEventFn,
    /// The hero is about to take fatal combat damage (Solo, or the team's in Duos): `true` to
    /// prevent all of it (using up what allowed it): `(trinket)`.
    trinket_prevent_fatal(on_trinket_prevent_fatal): fn(&mut TrinketState) -> bool,

    // ---- Dark Gifts (fire for the minion that has the gift, in the order it got its gifts;
    // `docs/dark_gifts.md` §6) -----------------------------------------------------------------
    /// The gift is given to a minion: `(unit, gift)` (keywords, stats, Golden, a type).
    gift_given(on_gift_given): fn(&mut Unit, &mut DarkGift),
    /// What the gift keeps giving its minion, applied again to a Golden a Triple made (`unit`).
    gift_reapply(on_gift_reapply): UnitFn,
    /// The gift's own offer rules (`docs/dark_gifts.md` §5.2): `(ctx, minion)`.
    gift_offerable(on_gift_offerable): fn(&crate::dark_gifts::OfferCtx<'_>, &crate::cards::CardTemplate) -> bool,
    /// The factor on the gift's weight for this minion (`Harpy's Talons` on a Rally minion).
    gift_weight_factor(on_gift_weight_factor): fn(&crate::cards::CardTemplate) -> u32,
    /// The gift's "most triggered" count (`docs/dark_gifts.md` §5.1 rule 4): `(auras)`.
    gift_trigger_count(on_gift_trigger_count): fn(&PlayerAuras) -> u32,
    /// The stats the gift gives its minion wherever it is: `(unit, gift, auras)`.
    gift_aura(on_gift_aura): fn(&Unit, &DarkGift, &PlayerAuras) -> (i32, i32),
    /// The minion was Discovered: `(state, card, pool, rng)` (`Double Vision`).
    gift_obtained(on_gift_obtained): CardEventFn,
    /// The player plays a card from the hand, for a board minion with the gift: `(state, pos,
    /// gift_idx)`.
    gift_card_played(on_gift_card_played): fn(&mut TavernState, usize, usize),
    /// End of turn, for a board minion with the gift: `(state, pos, gift_idx, repeats, pool, rng)`.
    gift_end_of_turn(on_gift_end_of_turn): fn(&mut TavernState, usize, usize, u32, &mut CardPool, &mut Rng),
    /// Start of turn, for a minion with the gift on the board or in the hand: `(state, zone,
    /// idx, gift_idx, pool, rng)`.
    gift_turn_start(on_gift_turn_start): fn(&mut TavernState, crate::dark_gifts::Zone, usize, usize, &mut CardPool, &mut Rng),
    /// The minion's Start of Combat trigger, after its card's: `(ctx, unit_id, gift_idx)`.
    gift_start_of_combat(on_gift_start_of_combat): fn(&mut BoardCtx<'_>, UnitId, usize),
    /// The minion's Deathrattle, after its card's and the given ones: `(dying, gift, ctx)`.
    gift_deathrattle(on_gift_deathrattle): fn(&Unit, &DarkGift, &mut BoardCtx<'_>),
    /// The minion's Rally, after its card's: summons to its right.
    gift_rally(on_gift_rally): RallyFn,
    /// The minion is Reborn: `(dying, copy)`, the Reborn copy.
    gift_reborn(on_gift_reborn): fn(&Unit, &mut Unit),
    /// Extra times the minion's `Activate` triggers: `(unit)`.
    gift_extra_activations(on_gift_extra_activations): fn(&Unit) -> u32,
    /// A combat starts (the combat copy is set up): `(gift)`, to restart per-combat counts.
    gift_combat_start(on_gift_combat_start): fn(&mut DarkGift),
    /// The minion's Divine Shield is hit in combat: `true` if the gift absorbs the hit (the
    /// shield stays), using up its count: `(gift)`.
    gift_absorb_shield_hit(on_gift_absorb_shield_hit): fn(&mut DarkGift) -> bool,
    /// The multiplier with which the minion keeps the stats it gained in combat: `(unit)`.
    gift_keep_combat_mult(on_gift_keep_combat_mult): fn(&Unit) -> i32,
    /// This minion killed an enemy minion in combat (attacking or defending, before deaths
    /// resolve): `(ctx, self_idx, victim)`.
    kill(on_kill): fn(&mut BoardCtx<'_>, usize, &Unit),
}

impl Default for CardHooks {
    fn default() -> Self {
        CardHooks::EMPTY
    }
}

impl CardHooks {
    #[inline]
    pub fn has(&self, flag: CardFlags) -> bool {
        self.flags.contains(flag)
    }

    pub fn with_flags(mut self, flags: CardFlags) -> Self {
        self.flags = self.flags | flags;
        self
    }

    pub fn with_spell_target(mut self, target: SpellTarget) -> Self {
        self.spell_target = target;
        self
    }

    /// The target domain of this card's `Activate` ability, or of this Hero Power
    /// (`docs/heroes.md` §3.3).
    pub fn with_activate_target(mut self, target: ActivateTargetKind) -> Self {
        self.activate_target = target;
        self
    }

    /// Contribution of `unit` to `passive` (0 if this card has no such passive).
    #[inline]
    pub fn passive_of(&self, unit: &Unit, passive: Passive) -> u32 {
        self.passive.map_or(0, |f| f(unit, passive))
    }
}
