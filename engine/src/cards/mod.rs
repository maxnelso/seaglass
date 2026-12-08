//! Card templates, catalogs, and generic per-card hook dispatch.
//!
//! Card definitions are organized by folder (`src/cards/minions/`, `src/cards/spells/`,
//! `src/cards/deities.rs`, `src/cards/tokens.rs`), with state and helpers shared by a family of
//! cards in their own module (`src/cards/ballers.rs`, `src/cards/volumizers.rs`). Each card
//! declares its behaviour as a [`CardHooks`] table (see [`hooks`](mod@hooks)); the dispatch
//! functions in this module look hooks up by `CardId` through the [registry](fn@hooks) and never
//! name a specific card.

pub mod ballers;
pub mod deities;
mod effects;
pub mod hooks;
pub mod minions;
mod registry;
pub mod spells;
pub mod tokens;
pub mod volumizers;

pub use deities::{
    deity_sacrifice_requirement, instantiate_deity, CARD_CTHUN, CARD_NZOTH, CARD_YSHAARJ,
    DEITY_SACRIFICE_REQUIREMENT,
};
pub use hooks::{CardFlags, CardHooks, Passive, Played, SocAction};
pub use registry::{
    all_templates, duos_exclusive_templates, duos_out_of_pool_templates, hooks, plain_instance,
    solo_out_of_pool_templates, template, timewarp_minion_templates, trinket_minion_templates,
};

use crate::combat::MAX_BOARD_SIZE;
use crate::events::Event;
use crate::model::{
    CardId, CombatResult, Keyword, PlayerAuras, PlayerEffect, Side, TeammateGift, Tribe, Unit,
    UnitId, BONUS_KEYWORDS,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState};

/// Target domain required by a minion's `Activate` ability (`docs/tavern.md` §5.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActivateTargetKind {
    /// Untargeted (`Clever Castaway`, `Decoy Conjurer`, `Fruit Vendor`, `Hired Mount`, `Drone Duplicator`, `Living Prison`, `Sacrificial Wrathguard`, `Soulkeeping Jailer`, `Deft Deserter`).
    None,
    /// Requires another friendly minion on `board` (`Suspicious Prisonguard`).
    BoardOther,
    /// Requires a different friendly Undead minion on `board` (`Dead Bellringer`).
    BoardOtherUndead,
    /// Requires a different friendly Murloc minion on `board` (`Sewer Escapee`).
    BoardOtherMurloc,
    /// Requires any friendly minion on `board`.
    BoardAny,
    /// Requires any friendly Battlecry minion on `board` (`Kelp Keeper`).
    BoardBattlecry,
    /// Requires any friendly Rally minion on `board` (`Sky-hatch Runaway`).
    BoardRally,
    /// Requires a card in `hand` (`Brain Rotter`, `Abyssal Envoy`, `Mangled Bandit`, `Mindbending Recruiter`, `N'raqi Frostcaller`).
    HandCard,
    /// Requires a card in `shop` (`Lurking Lionfish`).
    ShopCard,
    /// Requires a minion on `board` (`0..7`) or in `shop` (`7..14`: `shop[target - 7]`)
    /// (`Vol'jin`, `Cookie the Cook`; `docs/heroes.md` §3.3).
    BoardOrShopMinion,
    /// Requires a side (`0` or `1`) of a featured combat pair (`Lord Barov`; `docs/heroes.md` §3.3).
    PairSide,
}

/// One side's board plus everything a combat-style hook may touch (Deathrattles,
/// Start-of-Combat triggers, death/attack/summon observers).
///
/// Supports summoning tokens at the current board slot (`cursor`), buffing friendly
/// minions, mutating persistent `auras`, and adding/modifying cards in `hand`. Also used
/// in the Tavern (`in_combat = false`) when a minion is destroyed there.
pub struct BoardCtx<'a> {
    pub side: Side,
    pub in_combat: bool,
    pub board: &'a mut Vec<Unit>,
    /// This side's starting warband: its board as the combat started, before Start of Combat
    /// (`docs/combat.md` §2; empty outside combat).
    pub start_board: &'a [Unit],
    /// Duos: the teammate's warband as it entered the combat (`docs/duos.md` §2; empty in Solo
    /// and outside combat).
    pub teammate_board: &'a [Unit],
    /// Board slot where the next summon is inserted.
    pub cursor: usize,
    /// Board slots held for minions that aren't on the board yet (in the Tavern, the minion being
    /// played while its Battlecry resolves): summons leave them free.
    pub reserved_slots: usize,
    pub auras: &'a mut PlayerAuras,
    pub hand: &'a mut Vec<Unit>,
    pub hand_summoned: &'a mut Vec<bool>,
    /// For each card in `hand`, the friendly unit that gave it this combat through
    /// [`add_to_hand_from`](Self::add_to_hand_from) (`None` for the other cards).
    pub hand_given_by: &'a mut Vec<Option<UnitId>>,
    pub dead_aberrations: &'a [Unit],
    /// This side's minions that died this combat (empty outside combat).
    pub dead: &'a mut Vec<Unit>,
    /// Temporary combat Attack bonus for friendly Beasts.
    pub beast_bonus_atk: &'a mut i32,
    pub hero_tier: u32,
    /// Friendly minions queued to attack immediately.
    pub pending_attacks: &'a mut Vec<UnitId>,
    /// Minions (on either board) this effect destroys, resolved by the engine after the hook
    /// returns.
    pub destroys: Vec<UnitId>,
    /// Cards given outside combat that wait for room in a full hand
    /// ([`add_to_hand_or_wait`](Self::add_to_hand_or_wait)), queued by the Tavern once the effect
    /// resolves (`TavernState::add_to_hand_or_wait`).
    pub waiting: Vec<Unit>,
    /// Set by `N'Zoth`'s Deathrattle to return the side's Deity to sleep in combat (Patch 37.2).
    pub deity_return_to_sleep: bool,
    /// Damage `(source_unit_id, amount)` to deal to the highest-Health enemy minion once this hook
    /// returns (`Merciless Warden`; Patch 37.2).
    pub highest_hp_enemy_damage: Vec<(UnitId, i32)>,
    pub next_id: &'a mut UnitId,
    pub rng: &'a mut Rng,
    pub events: &'a mut Vec<Event>,
}

/// Former name of [`BoardCtx`].
pub type DeathrattleContext<'a> = BoardCtx<'a>;

impl<'a> BoardCtx<'a> {
    /// Summon `token` at the current board position (`self.cursor`) if the board has space
    /// (`< MAX_BOARD_SIZE`, counting the `reserved_slots`), applying all active summon modifiers.
    pub fn summon(&mut self, source_id: UnitId, token: Unit) {
        self.summon_as(source_id, token, "Deathrattle");
    }

    /// [`summon`](Self::summon), logging the summon with `reason`. Returns the summoned unit's
    /// board slot, or `None` if the board was full.
    pub fn summon_as(
        &mut self,
        source_id: UnitId,
        mut token: Unit,
        reason: &'static str,
    ) -> Option<usize> {
        if self.board.len() + self.reserved_slots >= MAX_BOARD_SIZE {
            on_excess_summon(self, &token);
            return None;
        }
        token.id = *self.next_id;
        *self.next_id += 1;
        if self.in_combat {
            apply_combat_summon_modifiers(
                self.board,
                self.auras,
                *self.beast_bonus_atk,
                &mut token,
            );
        } else {
            sync_board_unit_auras(&mut token, self.auras);
            token.sync_max_stats();
            check_stat_thresholds(&mut token);
        }
        self.events.push(Event::UnitSummoned {
            side: self.side,
            source: source_id,
            unit: token.id,
            name: token.name.clone(),
            attack: token.attack,
            health: token.health,
            reason,
        });
        let pos = self.cursor.min(self.board.len());
        self.board.insert(pos, token);
        self.cursor = pos + 1;
        if self.in_combat {
            crate::trinkets::after_combat_summon(self);
        } else {
            on_tavern_summon(self.board, self.auras, pos);
        }
        Some(pos)
    }

    /// Buff `self.board[board_idx]` by `(atk_delta, hp_delta)` and emit a `StatBuff` event.
    pub fn buff_unit(
        &mut self,
        board_idx: usize,
        atk_delta: i32,
        hp_delta: i32,
        reason: &'static str,
    ) {
        let Some((pre_atk, pre_hp)) = self.board.get(board_idx).map(|u| (u.attack, u.health)) else {
            return;
        };
        buff_board_unit(
            self.side,
            self.board,
            board_idx,
            atk_delta,
            hp_delta,
            reason,
            self.in_combat,
            self.events,
        );
        if self.in_combat && reason != "Friendly Attack Gained" {
            let (post_atk, post_hp) = (self.board[board_idx].attack, self.board[board_idx].health);
            let gained_atk = post_atk > pre_atk;
            if gained_atk || post_hp > pre_hp {
                on_combat_unit_gained_stats(
                    self.side,
                    self.board,
                    self.hand,
                    self.in_combat,
                    self.events,
                    board_idx,
                    gained_atk,
                );
            }
        }
    }

    /// Buff all friendly minions currently on `self.board` by `(atk_delta, hp_delta)`.
    pub fn buff_all_friendly(&mut self, atk_delta: i32, hp_delta: i32, reason: &'static str) {
        for idx in 0..self.board.len() {
            self.buff_unit(idx, atk_delta, hp_delta, reason);
        }
    }

    /// Add `card` to the player's `hand` if `hand.len() < 10`.
    pub fn add_to_hand(&mut self, card: Unit) {
        self.push_to_hand(card, None);
    }

    /// A card that waits for room in a full hand instead of being lost (a Dark Gift's card:
    /// `docs/dark_gifts.md` §2.2): outside combat it is queued for the Tavern's
    /// `add_to_hand_or_wait` once the effect resolves; in combat it goes to the combat hand like
    /// [`add_to_hand`](Self::add_to_hand).
    pub fn add_to_hand_or_wait(&mut self, card: Unit) {
        if self.in_combat {
            self.add_to_hand(card);
        } else {
            self.waiting.push(card);
        }
    }

    /// [`add_to_hand`](Self::add_to_hand), recording that the friendly unit `giver` gave the
    /// card (see `hand_given_by`).
    pub fn add_to_hand_from(&mut self, giver: UnitId, card: Unit) {
        self.push_to_hand(card, Some(giver));
    }

    fn push_to_hand(&mut self, card: Unit, giver: Option<UnitId>) {
        if self.hand.len() < 10 {
            let mut card = crate::trinkets::replace_gained(self.auras, card);
            sync_unit_auras(&mut card, self.auras);
            self.hand.push(card);
            self.hand_summoned.push(false);
            self.hand_given_by.push(giver);
            on_card_added_to_hand(self.board, self.auras);
            if self.in_combat {
                on_combat_card_added_to_hand(self);
            }
        }
    }

    /// Request that the minion `unit` (on either board) be destroyed once this hook returns.
    pub fn destroy(&mut self, unit: UnitId) {
        self.destroys.push(unit);
    }

    /// This side as seen by a Tavern spell a friendly minion casts in combat (see
    /// [`cast_tavern_spell_in_combat`]).
    pub fn cast_ctx(&mut self) -> CombatCastCtx<'_> {
        CombatCastCtx {
            side: self.side,
            in_combat: self.in_combat,
            board: &mut self.board[..],
            hand: &mut self.hand[..],
            auras: &mut *self.auras,
            events: &mut *self.events,
        }
    }
}

/// Multiplier (`1` or `2`) applied immediately to positive Attack/Health gains on `board[idx]`
/// during combat: `2` for `Golden Tarecgosa`, a minion with `Tarecgosa's Blessing`, or a Dragon
/// adjacent to a living `Golden Persistent Poet` (`1` otherwise; never stacks to `4`).
pub fn combat_gain_mult(board: &[Unit], idx: usize) -> i32 {
    let Some(unit) = board.get(idx) else {
        return 1;
    };
    let self_mult = hooks(unit.card_id)
        .post_combat_keep_mult
        .map_or(0, |f| f(unit))
        .max(crate::dark_gifts::keep_combat_mult(unit));
    let neighbor_mult = [idx.checked_sub(1), Some(idx + 1)]
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let neighbor = board.get(n).filter(|u| u.health > 0)?;
            let f = hooks(neighbor.card_id).post_combat_neighbor_mult?;
            Some(f(board, n, idx))
        })
        .max()
        .unwrap_or(0);
    let board_mult = board
        .iter()
        .enumerate()
        .filter(|(_, u)| u.health > 0)
        .filter_map(|(n, u)| {
            let f = hooks(u.card_id).post_combat_board_mult?;
            Some(f(board, n, idx))
        })
        .max()
        .unwrap_or(0);
    self_mult.max(neighbor_mult).max(board_mult).max(1)
}

fn scale_combat_deltas(
    board: &[Unit],
    idx: usize,
    atk_delta: i32,
    hp_delta: i32,
    in_combat: bool,
) -> (i32, i32) {
    if !in_combat || (atk_delta <= 0 && hp_delta <= 0) {
        return (atk_delta, hp_delta);
    }
    let m = combat_gain_mult(board, idx);
    (
        if atk_delta > 0 {
            atk_delta * m
        } else {
            atk_delta
        },
        if hp_delta > 0 { hp_delta * m } else { hp_delta },
    )
}

/// Buff `board[idx]` by `(atk_delta, hp_delta)` (doubling positive gains in combat when
/// [`combat_gain_mult`] is `2`) and emit a `StatBuff` event.
#[allow(clippy::too_many_arguments)]
pub fn buff_board_unit(
    side: Side,
    board: &mut [Unit],
    idx: usize,
    atk_delta: i32,
    hp_delta: i32,
    reason: &'static str,
    in_combat: bool,
    events: &mut Vec<Event>,
) {
    let (atk_delta, hp_delta) = scale_combat_deltas(board, idx, atk_delta, hp_delta, in_combat);
    if let Some(u) = board.get_mut(idx) {
        buff_logged(side, u, atk_delta, hp_delta, reason, events);
    }
}

/// Buff `board[idx]` by `(atk_delta, hp_delta)` without emitting a `StatBuff` event (for callers
/// whose caller logs board stat diffs, such as `Rally` or `C'Thun`).
pub fn buff_board_unit_quiet(
    board: &mut [Unit],
    idx: usize,
    atk_delta: i32,
    hp_delta: i32,
    in_combat: bool,
) {
    let (atk_delta, hp_delta) = scale_combat_deltas(board, idx, atk_delta, hp_delta, in_combat);
    if let Some(u) = board.get_mut(idx) {
        u.add_stats(atk_delta, hp_delta);
    }
}

/// Play `count` Blood Gems on `board[idx]`, scaling positive stat gains in combat when
/// [`combat_gain_mult`] is `2`, and return the `(atk_delta, hp_delta)` actually applied.
pub fn play_blood_gems_on_board_unit(
    board: &mut [Unit],
    idx: usize,
    count: u32,
    auras: &PlayerAuras,
    in_combat: bool,
) -> (i32, i32) {
    if count == 0 {
        return (0, 0);
    }
    let mult = if in_combat {
        combat_gain_mult(board, idx)
    } else {
        1
    };
    let Some(u) = board.get_mut(idx) else {
        return (0, 0);
    };
    let (pre_atk, pre_hp) = (u.attack, u.health);
    u.play_blood_gems(count, auras);
    if mult > 1 {
        let (g_atk, g_hp) = auras.blood_gem_stats();
        let extra_atk = g_atk.max(0) * (count as i32) * (mult - 1);
        let extra_hp = g_hp.max(0) * (count as i32) * (mult - 1);
        if extra_atk > 0 || extra_hp > 0 {
            u.add_stats(extra_atk, extra_hp);
        }
    }
    (u.attack - pre_atk, u.health - pre_hp)
}

/// `unit` gains `(atk_delta, hp_delta)`, logged as a `StatBuff` event of `side`.
fn buff_logged(
    side: Side,
    unit: &mut Unit,
    atk_delta: i32,
    hp_delta: i32,
    reason: &'static str,
    events: &mut Vec<Event>,
) {
    unit.add_stats(atk_delta, hp_delta);
    events.push(Event::StatBuff {
        side,
        unit: unit.id,
        atk_delta,
        hp_delta,
        attack: unit.attack,
        health: unit.health,
        reason,
    });
}

/// Everything a `Rally` (On-Attack) hook may touch.
pub struct RallyCtx<'a> {
    pub side: Side,
    /// `false` when the Rally is triggered in the Tavern (`Sky-hatch Runaway`).
    pub in_combat: bool,
    pub board: &'a mut [Unit],
    pub attacker_pos: usize,
    pub attacker_id: UnitId,
    pub is_golden: bool,
    /// The defending board and the attack target's index (combat only).
    pub def_target: Option<(&'a mut [Unit], usize)>,
    /// The defending player's hand (empty in the Tavern), for the "whenever this takes damage"
    /// effects of the enemy minions a Rally damages (`on_damage_taken`).
    pub def_hand: &'a mut [Unit],
    pub auras: &'a mut PlayerAuras,
    pub hand: &'a mut [Unit],
    pub hand_summoned: &'a mut [bool],
    /// Cards to add to hand once the Rally resolves.
    pub generated_hand: &'a mut Vec<Unit>,
    /// Spells the Rally casts when it is triggered in the Tavern (`Crimson Vindicator`): cast once
    /// it resolves, as spells your minion casts there (`docs/tavern.md` §7.7). Unused in combat.
    pub tavern_casts: &'a mut Vec<CardId>,
    /// Set by the hook if the returned summons should strike the attack target first.
    pub summons_attack_target: bool,
    pub rng: &'a mut Rng,
    pub events: &'a mut Vec<Event>,
}

impl RallyCtx<'_> {
    /// The attacking side as seen by a Tavern spell the Rally casts (see
    /// [`cast_tavern_spell_in_combat`]).
    pub fn cast_ctx(&mut self) -> CombatCastCtx<'_> {
        CombatCastCtx {
            side: self.side,
            in_combat: self.in_combat,
            board: &mut *self.board,
            hand: &mut *self.hand,
            auras: &mut *self.auras,
            events: &mut *self.events,
        }
    }
}

/// Both boards as seen by a player effect at Start of Combat (`player_start_of_combat` hooks).
pub struct CombatSides<'a> {
    /// The side whose effect resolves.
    pub side: Side,
    pub board: &'a mut [Unit],
    pub enemy_board: &'a mut [Unit],
    pub rng: &'a mut Rng,
    pub events: &'a mut Vec<Event>,
}

impl CombatSides<'_> {
    /// Buff `self.board[board_idx]` in combat by `(atk_delta, hp_delta)` and emit a `StatBuff`
    /// event.
    pub fn buff_unit(
        &mut self,
        board_idx: usize,
        atk_delta: i32,
        hp_delta: i32,
        reason: &'static str,
    ) {
        buff_board_unit(
            self.side,
            self.board,
            board_idx,
            atk_delta,
            hp_delta,
            reason,
            true,
            self.events,
        );
    }
}

/// One side as seen by a Tavern spell that a friendly minion casts in combat, and by the
/// `combat_spell_cast` observers it triggers (see [`cast_tavern_spell_in_combat`]): its board,
/// its hand and the player's auras.
pub struct CombatCastCtx<'a> {
    pub side: Side,
    pub in_combat: bool,
    pub board: &'a mut [Unit],
    pub hand: &'a mut [Unit],
    pub auras: &'a mut PlayerAuras,
    pub events: &'a mut Vec<Event>,
}

impl CombatCastCtx<'_> {
    /// Buff `self.board[board_idx]` by `(atk_delta, hp_delta)` and emit a `StatBuff` event.
    pub fn buff_unit(
        &mut self,
        board_idx: usize,
        atk_delta: i32,
        hp_delta: i32,
        reason: &'static str,
    ) {
        let Some((pre_atk, pre_hp)) = self.board.get(board_idx).map(|u| (u.attack, u.health)) else {
            return;
        };
        buff_board_unit(
            self.side,
            self.board,
            board_idx,
            atk_delta,
            hp_delta,
            reason,
            self.in_combat,
            self.events,
        );
        if self.in_combat && reason != "Friendly Attack Gained" {
            let (post_atk, post_hp) = (self.board[board_idx].attack, self.board[board_idx].health);
            let gained_atk = post_atk > pre_atk;
            if gained_atk || post_hp > pre_hp {
                on_combat_unit_gained_stats(
                    self.side,
                    self.board,
                    self.hand,
                    self.in_combat,
                    self.events,
                    board_idx,
                    gained_atk,
                );
            }
        }
    }

    /// Re-synchronize the "wherever this is" auras of the minions on the board and in the hand
    /// once the player's auras changed, emitting a `StatBuff` (logged with `reason`) for each
    /// minion on the board whose stats changed.
    pub fn sync_auras(&mut self, reason: &'static str) {
        let before = stat_snapshot(self.board);
        sync_combat_auras(self.board, self.hand, self.auras);
        push_stat_changes(self.side, self.board, &before, reason, self.events);
    }
}

/// A side as its Hero Power sees it at Start of Combat (`hero_start_of_combat` hooks;
/// `docs/heroes.md` §7.2): the player's side, the enemy board, and the damage the Hero Power deals
/// to enemy minions, which the engine resolves once the hook returns (each hit through the usual
/// damage rules, then the minions `own.destroy` named, then the deaths and immediate attacks).
pub struct HeroCombatCtx<'a> {
    pub own: BoardCtx<'a>,
    pub enemy_board: &'a mut [Unit],
    /// `(enemy unit, amount)`, dealt in order.
    pub enemy_damage: Vec<(UnitId, i32)>,
}

impl HeroCombatCtx<'_> {
    /// Buff the enemy minion `enemy_board[idx]` by `(atk_delta, hp_delta)` and emit a `StatBuff`
    /// event (of the enemy's side).
    pub fn buff_enemy(&mut self, idx: usize, atk_delta: i32, hp_delta: i32, reason: &'static str) {
        let side = self.own.side.other();
        buff_board_unit(
            side,
            self.enemy_board,
            idx,
            atk_delta,
            hp_delta,
            reason,
            self.own.in_combat,
            self.own.events,
        );
    }
}

/// Duos: the teammate's warband as an `Effect` gift reaches it in combat (a
/// `teammate_combat_gift` hook; `docs/duos.md` §2): its player's auras and its minions, a waiting
/// warband's board or a done warband's survivors. It is not on the team's side: nothing is logged.
pub struct TeammateWarband<'a> {
    pub auras: &'a mut PlayerAuras,
    pub minions: Vec<&'a mut Unit>,
}

/// Static definition of a purchasable minion in the shared card pool.
#[derive(Clone, Debug)]
pub struct CardTemplate {
    pub card_id: CardId,
    pub name: String,
    pub attack: i32,
    pub health: i32,
    pub tavern_tier: u32,
    pub tribe: Tribe,
    pub taunt: bool,
    pub divine_shield: bool,
    pub windfury: bool,
    pub reborn: bool,
    pub venomous: bool,
    pub stealth: bool,
    pub magnetic: bool,
    pub resilient: bool,
    pub intrinsic_golden: bool,
    /// The card's behaviour (see [`CardHooks`]).
    pub hooks: CardHooks,
}

impl CardTemplate {
    pub fn new(
        card_id: CardId,
        name: impl Into<String>,
        attack: i32,
        health: i32,
        tavern_tier: u32,
    ) -> Self {
        Self {
            card_id,
            name: name.into(),
            attack,
            health,
            tavern_tier,
            tribe: Tribe::None,
            taunt: false,
            divine_shield: false,
            windfury: false,
            reborn: false,
            venomous: false,
            stealth: false,
            magnetic: false,
            resilient: false,
            intrinsic_golden: false,
            hooks: CardHooks::EMPTY,
        }
    }

    pub fn with_tribe(mut self, tribe: Tribe) -> Self {
        self.tribe = tribe;
        self
    }

    pub fn with_keyword(mut self, kw: Keyword) -> Self {
        match kw {
            Keyword::Taunt => self.taunt = true,
            Keyword::DivineShield => self.divine_shield = true,
            Keyword::Windfury => self.windfury = true,
            Keyword::Reborn => self.reborn = true,
            Keyword::Venomous => self.venomous = true,
            Keyword::Stealth => self.stealth = true,
            Keyword::Magnetic => self.magnetic = true,
            Keyword::Resilient => self.resilient = true,
        }
        self
    }

    pub fn with_intrinsic_golden(mut self) -> Self {
        self.intrinsic_golden = true;
        self
    }

    pub fn with_activate_cost(mut self, cost: u32) -> Self {
        self.hooks.activate_cost = Some(cost);
        self
    }

    pub fn with_activate_target(mut self, target: ActivateTargetKind) -> Self {
        self.hooks.activate_target = target;
        self
    }

    pub fn with_flags(mut self, flags: CardFlags) -> Self {
        self.hooks.flags = self.hooks.flags | flags;
        self
    }

    /// Board-aura bonus to Tavern spell stats while this is on board (doubled when Golden).
    pub fn with_spell_aura(mut self, atk: i32, hp: i32) -> Self {
        self.hooks.spell_aura = (atk, hp);
        self
    }

    /// Gold cost of this card's `Activate` ability, if it has one.
    pub fn activate_cost(&self) -> Option<u32> {
        self.hooks.activate_cost
    }

    /// Return the printed keywords on this template.
    pub fn keywords(&self) -> Vec<Keyword> {
        let mut kws = Vec::new();
        if self.taunt {
            kws.push(Keyword::Taunt);
        }
        if self.divine_shield {
            kws.push(Keyword::DivineShield);
        }
        if self.windfury {
            kws.push(Keyword::Windfury);
        }
        if self.reborn {
            kws.push(Keyword::Reborn);
        }
        if self.venomous {
            kws.push(Keyword::Venomous);
        }
        if self.stealth {
            kws.push(Keyword::Stealth);
        }
        if self.magnetic {
            kws.push(Keyword::Magnetic);
        }
        if self.resilient {
            kws.push(Keyword::Resilient);
        }
        kws
    }

    /// Instantiate a fresh [`Unit`] from this template.
    pub fn instantiate(&self) -> Unit {
        let mut u = Unit::new(self.name.clone(), self.attack, self.health)
            .with_card_id(self.card_id)
            .with_tavern_tier(self.tavern_tier)
            .with_tribe(self.tribe);
        u.taunt = self.taunt;
        u.divine_shield = self.divine_shield;
        u.inherent_divine_shield = self.divine_shield;
        u.windfury = self.windfury;
        u.reborn = self.reborn;
        u.venomous = self.venomous;
        u.stealth = self.stealth;
        u.magnetic = self.magnetic;
        u.resilient = self.resilient;
        if self.intrinsic_golden {
            u.is_golden = true;
            u.intrinsic_golden = true;
        }
        if let Some(reset_turn_charges) = self.hooks.reset_turn_charges {
            reset_turn_charges(&mut u);
        }
        set_spell_aura(&mut u, self.hooks.spell_aura);
        u
    }
}

/// Initialize or reset per-turn charges on `unit` (the card's `reset_turn_charges` hook).
pub fn init_unit_turn_charges(unit: &mut Unit) {
    if let Some(f) = hooks(unit.card_id).reset_turn_charges {
        f(unit);
    }
}

/// Board index of the first (left-most) minion whose card has `flag` and that has `charges`
/// left.
fn charged_unit(board: &[Unit], flag: CardFlags) -> Option<usize> {
    board
        .iter()
        .position(|u| u.charges > 0 && hooks(u.card_id).has(flag))
}

/// `true` if a minion on `board` whose card has `flag` has `charges` left.
pub fn has_charge(board: &[Unit], flag: CardFlags) -> bool {
    charged_unit(board, flag).is_some()
}

/// Use a charge of the first (left-most) minion on `board` whose card has `flag` and that has
/// `charges` left (`false` if there is none).
pub fn use_charge(board: &mut [Unit], flag: CardFlags) -> bool {
    let Some(i) = charged_unit(board, flag) else {
        return false;
    };
    board[i].charges -= 1;
    true
}

/// The `charges` left on the minions on `board` whose card has `flag`, in total.
pub fn charges_left(board: &[Unit], flag: CardFlags) -> u32 {
    board
        .iter()
        .filter(|u| hooks(u.card_id).has(flag))
        .map(|u| u.charges)
        .sum()
}

/// Set `unit`'s board-aura spell bonus from its card's `spell_aura` (doubled when Golden).
pub fn init_spell_aura(unit: &mut Unit) {
    set_spell_aura(unit, hooks(unit.card_id).spell_aura);
}

fn set_spell_aura(unit: &mut Unit, (atk, hp): (i32, i32)) {
    if atk != 0 || hp != 0 {
        let m = if unit.is_golden { 2 } else { 1 };
        unit.spell_atk_aura = atk * m;
        unit.spell_hp_aura = hp * m;
    }
}

/// The spell aura `unit` has on top of its card's own `spell_aura` (e.g. from Magnetized
/// `Enchanted Sentinel`s).
pub fn gained_spell_aura(unit: &Unit) -> (i32, i32) {
    let (atk, hp) = hooks(unit.card_id).spell_aura;
    let m = unit.golden_mult();
    (
        unit.spell_atk_aura - unit.spell_atk_aura.min(atk * m),
        unit.spell_hp_aura - unit.spell_hp_aura.min(hp * m),
    )
}

/// A Golden was merged from the triple `copies`: let its card adjust card-specific state (its
/// `merge_golden` hook).
pub fn on_merge_golden(copies: &[Unit], golden: &mut Unit) {
    if let Some(merge_golden) = hooks(golden.card_id).merge_golden {
        merge_golden(copies, golden);
    }
}

/// All 21 active Solo Tier 1 minions (Patch 36.6.3, excluding rotated Naga & Dark Paradox).
pub fn tier1_catalog() -> Vec<CardTemplate> {
    tier_catalog(1)
}

/// Alias for [`tier1_catalog`].
pub fn solo_tier_1_catalog() -> Vec<CardTemplate> {
    tier1_catalog()
}

/// All 34 active Solo Tier 2 minions (Patch 36.6.3, including the 3 Volumizers).
pub fn tier2_catalog() -> Vec<CardTemplate> {
    tier_catalog(2)
}

/// Alias for [`tier2_catalog`].
pub fn solo_tier_2_catalog() -> Vec<CardTemplate> {
    tier2_catalog()
}

/// All 43 active Solo Tier 3 minions (Patch 36.6.3).
pub fn tier3_catalog() -> Vec<CardTemplate> {
    tier_catalog(3)
}

/// Alias for [`tier3_catalog`].
pub fn solo_tier_3_catalog() -> Vec<CardTemplate> {
    tier3_catalog()
}

/// All 58 active Solo Tier 4 minions (Patch 36.6.3).
pub fn tier4_catalog() -> Vec<CardTemplate> {
    tier_catalog(4)
}

/// Alias for [`tier4_catalog`].
pub fn solo_tier_4_catalog() -> Vec<CardTemplate> {
    tier4_catalog()
}

/// All 52 active Solo Tier 5 minions (Patch 36.6.3).
pub fn tier5_catalog() -> Vec<CardTemplate> {
    tier_catalog(5)
}

/// Alias for [`tier5_catalog`].
pub fn solo_tier_5_catalog() -> Vec<CardTemplate> {
    tier5_catalog()
}

/// All 32 active Solo Tier 6 minions (Patch 36.6.3).
pub fn tier6_catalog() -> Vec<CardTemplate> {
    tier_catalog(6)
}

/// Alias for [`tier6_catalog`].
pub fn solo_tier_6_catalog() -> Vec<CardTemplate> {
    tier6_catalog()
}

/// All 12 active Solo Tier 7 minions (Patch 36.6.3).
pub fn tier7_catalog() -> Vec<CardTemplate> {
    tier_catalog(7)
}

/// Alias for [`tier7_catalog`].
pub fn solo_tier_7_catalog() -> Vec<CardTemplate> {
    tier7_catalog()
}

/// Full active catalog (Solo Tier 1..=7 = 252 minions).
pub fn full_catalog() -> Vec<CardTemplate> {
    minions::catalog()
}

/// The active Solo minions of Tavern Tier `tier`, in catalog order.
fn tier_catalog(tier: u32) -> Vec<CardTemplate> {
    minions::catalog()
        .into_iter()
        .filter(|t| t.tavern_tier == tier)
        .collect()
}

/// Alias for [`full_catalog`].
pub fn solo_full_catalog() -> Vec<CardTemplate> {
    full_catalog()
}

/// The implemented Duos-exclusive minions of the Duos pool, in catalog order
/// (`docs/duos_tavern.md` §8): only in the Duos catalog, never in a Solo one. A minion whose only
/// type is Naga is in no pool ([`duos_out_of_pool_catalog`]).
pub fn duos_exclusive_catalog() -> Vec<CardTemplate> {
    minions::duos_catalog()
        .into_iter()
        .filter(|t| t.tribe != Tribe::Naga)
        .collect()
}

/// The implemented Duos-exclusive minions in no pool, in catalog order (`docs/duos_tavern.md`
/// §8): those whose only type is Naga, as no lobby has Naga. They are registered like any card,
/// but neither in the Duos pool nor in its random draws.
pub fn duos_out_of_pool_catalog() -> Vec<CardTemplate> {
    minions::duos_catalog()
        .into_iter()
        .filter(|t| t.tribe == Tribe::Naga)
        .collect()
}

/// The minions only trinkets give (`docs/trinkets.md` §11.9): the Portraits' and Stickers'
/// minions that are in no pool (`Doubloon Grifter`, the Mecha-Demons, ...). They are registered
/// like any card, but neither in a pool nor in its random draws.
pub fn trinket_minion_catalog() -> Vec<CardTemplate> {
    minions::trinket_catalog()
}

/// Solo minions rotated out of the active pool, kept registered for scenarios, replays, and the RL
/// card vocabulary, but in no pool and no random draws.
pub fn solo_out_of_pool_catalog() -> Vec<CardTemplate> {
    minions::solo_out_of_pool_catalog()
}

/// The minions a player's effects that generate random minions draw from
/// (`docs/duos_tavern.md` §8): the Duos catalog in a Duos game (`auras.duos_game`), else the
/// Solo catalog ([`all_templates`]).
pub fn game_templates(auras: &PlayerAuras) -> &'static [CardTemplate] {
    if auras.duos_game {
        registry::duos_templates()
    } else {
        all_templates()
    }
}

/// The Duos catalog: the full Solo catalog, then the implemented Duos-exclusive minions.
pub fn duos_catalog() -> Vec<CardTemplate> {
    let mut c = full_catalog();
    c.extend(duos_exclusive_catalog());
    c
}

/// Minimal test catalog for generic economy scenarios.
pub fn default_test_catalog() -> Vec<CardTemplate> {
    tier1_catalog()
}

/// Resolve a catalog name to its templates.
pub fn catalog_for(name: &str) -> Result<Vec<CardTemplate>, String> {
    match name {
        "tier1" | "solo_tier_1" | "test" => Ok(tier1_catalog()),
        "tier2" | "solo_tier_2" => Ok(tier2_catalog()),
        "tier3" | "solo_tier_3" => Ok(tier3_catalog()),
        "tier4" | "solo_tier_4" => Ok(tier4_catalog()),
        "tier5" | "solo_tier_5" => Ok(tier5_catalog()),
        "tier6" | "solo_tier_6" => Ok(tier6_catalog()),
        "tier7" | "solo_tier_7" => Ok(tier7_catalog()),
        "tier1_2" => {
            let mut c = tier1_catalog();
            c.extend(tier2_catalog());
            Ok(c)
        }
        "tier1_3" => {
            let mut c = tier1_catalog();
            c.extend(tier2_catalog());
            c.extend(tier3_catalog());
            Ok(c)
        }
        "tier1_4" => {
            let mut c = tier1_catalog();
            c.extend(tier2_catalog());
            c.extend(tier3_catalog());
            c.extend(tier4_catalog());
            Ok(c)
        }
        "tier1_5" => {
            let mut c = tier1_catalog();
            c.extend(tier2_catalog());
            c.extend(tier3_catalog());
            c.extend(tier4_catalog());
            c.extend(tier5_catalog());
            Ok(c)
        }
        "tier1_6" => {
            let mut c = tier1_catalog();
            c.extend(tier2_catalog());
            c.extend(tier3_catalog());
            c.extend(tier4_catalog());
            c.extend(tier5_catalog());
            c.extend(tier6_catalog());
            Ok(c)
        }
        "full" | "solo_full" | "tier1_7" => Ok(full_catalog()),
        "duos" | "duos_full" => Ok(duos_catalog()),
        other => Err(format!(
            "unknown catalog {other:?}; expected one of: tier1, solo_tier_1, tier2, solo_tier_2, tier3, solo_tier_3, tier4, solo_tier_4, tier5, solo_tier_5, tier6, solo_tier_6, tier7, solo_tier_7, tier1_2, tier1_3, tier1_4, tier1_5, tier1_6, tier1_7, full, solo_full, test, duos, duos_full"
        )),
    }
}

/// Instantiate a plain (non-Golden, unbuffed) copy of `unit`.
pub fn instantiate_plain_copy(unit: &Unit) -> Unit {
    if let Some(u) = plain_instance(unit) {
        u
    } else {
        let mut copy = unit.clone();
        copy.id = 0;
        copy.is_golden = copy.intrinsic_golden;
        copy.golden_from_effect = false;
        copy.golden_copies = 0;
        copy.attack = copy.base_attack;
        copy.health = copy.base_health;
        copy.max_attack = copy.base_attack;
        copy.max_health = copy.base_health;
        copy.aura_applied = (0, 0);
        copy.marked = false;
        copy.frozen = false;
        copy.hats = 0;
        copy.until_next_turn_atk = 0;
        copy.end_of_turn_stats = 0;
        copy.not_from_pool = false;
        copy.temp_divine_shield = false;
        copy.temp_reborn = false;
        copy.extra_deathrattles.clear();
        copy.magnetized_auras.clear();
        copy.dark_gifts.clear();
        copy
    }
}

/// Returns `true` if `card_id` has a Battlecry.
pub fn is_battlecry_minion(card_id: CardId) -> bool {
    hooks(card_id).battlecry.is_some()
}

/// Returns `true` if `card_id` has a Choose One.
pub fn is_choose_one_minion(card_id: CardId) -> bool {
    hooks(card_id).choose_one.is_some()
}

/// Returns `true` if `card_id` is a Choose One option presented in `discover_pending`
/// (distinct from Discover options — triggers `Turbo Hogrider` and similar Choose One observers).
pub fn is_choose_one_option(card_id: CardId) -> bool {
    hooks(card_id).has(CardFlags::CHOOSE_ONE_OPTION)
}

/// Returns `true` if `card_id` has a Rally.
pub fn is_rally_minion(card_id: CardId) -> bool {
    let h = hooks(card_id);
    h.rally.is_some() || h.rally_board_ctx.is_some()
}

/// Returns `true` if `card_id` has a Deathrattle.
pub fn is_deathrattle_minion(card_id: CardId) -> bool {
    hooks(card_id).deathrattle.is_some()
}

// ---------------------------------------------------------------------------
// Unified Tier-Agnostic Tavern & Combat Hook Dispatch
// ---------------------------------------------------------------------------

/// Board units carrying the hook selected by `get`, left to right: `(board_idx, card_id, hook)`.
fn observers<F>(board: &[Unit], get: impl Fn(&CardHooks) -> Option<F>) -> Vec<(usize, CardId, F)> {
    board
        .iter()
        .enumerate()
        .filter_map(|(idx, u)| get(hooks(u.card_id)).map(|f| (idx, u.card_id, f)))
        .collect()
}

/// Invoke the Tavern observer hook selected by `get` once for every friendly board unit that
/// carries it, left to right. Observers are snapshotted up front; an observer whose slot no
/// longer holds the same card when its turn comes (the board changed underneath it) is skipped.
/// The Triples the pass completes wait until it is over (`TavernState::with_deferred_triples`),
/// so they don't move its observers.
fn notify_tavern<F>(
    state: &mut TavernState,
    get: impl Fn(&CardHooks) -> Option<F>,
    mut call: impl FnMut(&mut TavernState, usize, F),
) {
    state.with_deferred_triples(|state| {
        for (idx, card_id, f) in observers(&state.board, get) {
            if state.board.get(idx).is_some_and(|u| u.card_id == card_id) {
                call(state, idx, f);
            }
        }
    });
}

/// Invoke the observer hook selected by `get` for every friendly unit on `ctx.board` carrying
/// it, left to right. Observers are snapshotted up front and re-located before each call: by unit
/// id in combat (where only living units observe), by slot in the Tavern.
fn notify_board<'a, F>(
    ctx: &mut BoardCtx<'a>,
    get: impl Fn(&CardHooks) -> Option<F>,
    mut call: impl FnMut(&mut BoardCtx<'a>, usize, F),
) {
    let snapshot: Vec<(usize, UnitId, CardId, F)> = ctx
        .board
        .iter()
        .enumerate()
        .filter_map(|(idx, u)| get(hooks(u.card_id)).map(|f| (idx, u.id, u.card_id, f)))
        .collect();
    for (idx, id, card_id, f) in snapshot {
        let pos = if ctx.in_combat {
            ctx.board.iter().position(|u| u.id == id && u.health > 0)
        } else {
            ctx.board
                .get(idx)
                .filter(|u| u.card_id == card_id)
                .map(|_| idx)
        };
        if let Some(pos) = pos {
            call(ctx, pos, f);
        }
    }
}

/// Combined value of `passive` across `board`: the largest contribution (at least 1) for
/// multipliers, the sum of contributions otherwise (see [`Passive`]).
pub fn board_passive(board: &[Unit], passive: Passive) -> u32 {
    let values = board
        .iter()
        .map(|u| hooks(u.card_id).passive_of(u, passive));
    if passive.is_multiplier() {
        values.fold(1, u32::max)
    } else {
        values.sum()
    }
}

thread_local! {
    static DEFER_STAT_THRESHOLDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static IN_COMBAT_RESOLUTION: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `true` while a battle (`resolve_battle` or `resolve_duos_battle`) is resolving on this thread.
pub fn in_combat_resolution() -> bool {
    IN_COMBAT_RESOLUTION.with(|c| c.get() > 0)
}

/// Mark `f` as running inside combat resolution (`resolve_battle` / `resolve_duos_battle`).
pub fn with_combat_resolution<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            IN_COMBAT_RESOLUTION.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
    IN_COMBAT_RESOLUTION.with(|c| c.set(c.get() + 1));
    let _guard = Guard;
    f()
}

/// Defer `stat_threshold` checks (`Scarlet Survivor`) until the current attack exchange finishes
/// combat damage, so a unit that dies in the strike does not gain its threshold effect mid-attack.
pub fn with_deferred_stat_thresholds<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            DEFER_STAT_THRESHOLDS.with(|d| d.set(d.get().saturating_sub(1)));
        }
    }
    DEFER_STAT_THRESHOLDS.with(|d| d.set(d.get() + 1));
    let _guard = Guard;
    f()
}

/// Run `stat_threshold` checks on all surviving units (`u.health > 0`) on `board`.
pub fn flush_stat_thresholds(board: &mut [Unit]) {
    for u in board.iter_mut() {
        if u.health > 0 {
            check_stat_thresholds(u);
        }
    }
}

/// Run the unit's stat-threshold checks (its `stat_threshold` hook) whenever its stats change
/// (in Tavern or Combat).
pub fn check_stat_thresholds(unit: &mut Unit) {
    if DEFER_STAT_THRESHOLDS.with(std::cell::Cell::get) > 0 {
        return;
    }
    if let Some(stat_threshold) = hooks(unit.card_id).stat_threshold {
        stat_threshold(unit);
    }
}

/// Synchronize a unit's persistent "wherever this is" auras: its aura stat bonus (player-wide
/// effects plus its card's `aura_bonus`, tracked in `aura_applied`), its board-aura spell bonus,
/// and its card's own `sync_aura` hook.
pub fn sync_unit_auras(unit: &mut Unit, auras: &PlayerAuras) {
    sync_unit_auras_in(unit, auras, false);
}

/// [`sync_unit_auras`] for a minion on the board (in the Tavern or in combat), which the board
/// auras of the player's trinkets reach too (`trinkets::board_aura`: `Hammer of Twilight`); a
/// minion that leaves the board loses them at its next [`sync_unit_auras`].
pub fn sync_board_unit_auras(unit: &mut Unit, auras: &PlayerAuras) {
    sync_unit_auras_in(unit, auras, true);
}

fn sync_unit_auras_in(unit: &mut Unit, auras: &PlayerAuras, on_board: bool) {
    if unit.is_spell {
        return;
    }
    let card = hooks(unit.card_id);
    let (mut atk, mut hp) = effects::aura_bonus(unit, auras);
    if let Some(aura_bonus) = card.aura_bonus {
        let (card_atk, card_hp) = aura_bonus(unit, auras);
        atk += card_atk;
        hp += card_hp;
    }
    // The auras of the cards Magnetized onto it keep applying (`Dr. Boom's Monster`).
    for &(card_id, golden) in &unit.magnetized_auras {
        if let Some(aura_bonus) = hooks(card_id).aura_bonus {
            let source = Unit::new("", 0, 0)
                .with_card_id(card_id)
                .with_golden(golden);
            let (card_atk, card_hp) = aura_bonus(&source, auras);
            atk += card_atk;
            hp += card_hp;
        }
    }
    if on_board {
        let (board_atk, board_hp) = crate::trinkets::board_aura(unit, auras);
        atk += board_atk;
        hp += board_hp;
    }
    if !unit.dark_gifts.is_empty() {
        let (gift_atk, gift_hp) = crate::dark_gifts::aura_bonus(unit, auras);
        atk += gift_atk;
        hp += gift_hp;
    }
    let (d_atk, d_hp) = (atk - unit.aura_applied.0, hp - unit.aura_applied.1);
    if d_atk != 0 || d_hp != 0 {
        unit.aura_applied = (atk, hp);
        unit.add_stats(d_atk, d_hp);
    }
    if unit.spell_atk_aura == 0 && unit.spell_hp_aura == 0 {
        init_spell_aura(unit);
    }
    if let Some(sync_aura) = card.sync_aura {
        sync_aura(unit, auras);
    }
}

/// Synchronize board-aura spell stat bonuses (`Enchanted Sentinel`, `Humon'gozz`) into `auras.spell_bonus_atk / hp`.
pub fn sync_board_spell_auras(board: &[Unit], auras: &mut PlayerAuras) {
    let total_atk: i32 = board.iter().map(|u| u.spell_atk_aura).sum();
    let total_hp: i32 = board.iter().map(|u| u.spell_hp_aura).sum();
    let (applied_atk, applied_hp) = auras.board_spell_bonus_applied;
    auras.spell_bonus_atk += total_atk - applied_atk;
    auras.spell_bonus_hp += total_hp - applied_hp;
    auras.board_spell_bonus_applied = (total_atk, total_hp);
}

/// The stats a spell giving `+atk/+hp` gives when cast with `board` as the friendly board (spells
/// cast in combat, `docs/combat.md` §2): the permanent spell power (`auras.spell_bonus_*` less
/// the board auras last synced into it) plus the spell auras of the living minions on `board`.
pub fn spell_stat_buff_on_board(
    board: &[Unit],
    auras: &PlayerAuras,
    atk: i32,
    hp: i32,
) -> (i32, i32) {
    let (synced_atk, synced_hp) = auras.board_spell_bonus_applied;
    let (board_atk, board_hp) = board
        .iter()
        .filter(|u| u.health > 0)
        .fold((0, 0), |(a, h), u| {
            (a + u.spell_atk_aura, h + u.spell_hp_aura)
        });
    auras.spell_stat_buff(atk + board_atk - synced_atk, hp + board_hp - synced_hp)
}

/// Construct the Reborn resummon copy of `dying` (base or Golden-base copy with `health = 1`, `reborn = false`,
/// printed keywords restored, and global auras applied).
pub fn make_reborn_copy(dying: &Unit, auras: &PlayerAuras) -> Unit {
    let mut copy = if let Some(mut u) = plain_instance(dying) {
        if dying.is_golden {
            u.make_golden();
            u.intrinsic_golden = dying.intrinsic_golden;
            u.golden_from_effect = dying.golden_from_effect;
        }
        u
    } else {
        let mut u = Unit::new(dying.name.clone(), dying.base_attack, dying.base_health)
            .with_card_id(dying.card_id)
            .with_tavern_tier(dying.tavern_tier)
            .with_tribe(dying.tribe)
            .with_golden(dying.is_golden);
        u.intrinsic_golden = dying.intrinsic_golden;
        u.golden_from_effect = dying.golden_from_effect;
        u.taunt = dying.taunt;
        u.divine_shield = dying.inherent_divine_shield;
        u.inherent_divine_shield = dying.inherent_divine_shield;
        u.windfury = dying.windfury;
        u.venomous = dying.venomous;
        u.stealth = dying.stealth;
        u.magnetic = dying.magnetic;
        u.resilient = dying.resilient;
        u
    };
    copy.health = 1;
    copy.reborn = false;
    if !dying.dark_gifts.is_empty() {
        crate::dark_gifts::on_reborn(dying, &mut copy);
    }
    sync_unit_auras(&mut copy, auras);
    copy.sync_max_stats();
    check_stat_thresholds(&mut copy);
    copy
}

/// Apply friendly-summon observers, then the trinkets' `trinket_tavern_summon`, to the minion just
/// summoned at `board[pos]` in the Tavern.
pub fn on_tavern_summon(board: &mut [Unit], auras: &mut PlayerAuras, pos: usize) {
    let mut summoned = board[pos].clone();
    if let Some(f) = hooks(summoned.card_id).summoned_self {
        f(&mut summoned, auras, false);
    }
    notify_friendly_summon(board, Some(pos), &mut summoned, auras, false);
    crate::trinkets::tavern_summon(auras, &mut summoned);
    board[pos] = summoned;
    for u in board.iter_mut() {
        sync_board_unit_auras(u, auras);
    }
}

/// Apply all combat summon modifiers (persistent auras, the player effects'
/// `player_combat_summon` hooks, the Hero Power's `hero_combat_summon`, the combat Beast bonus, `friendly_summon` observers, the
/// trinkets' `trinket_combat_summon`, stat thresholds) to `token` before it joins `board`.
pub fn apply_combat_summon_modifiers(
    board: &mut [Unit],
    auras: &mut PlayerAuras,
    combat_beast_bonus_atk: i32,
    token: &mut Unit,
) {
    if let Some(f) = hooks(token.card_id).summoned_self {
        f(token, auras, true);
    }
    sync_board_unit_auras(token, auras);
    effects::combat_summon(auras, token);
    crate::heroes::combat_summon(auras, token);
    if token.tribe.matches(Tribe::Beast) && combat_beast_bonus_atk != 0 {
        token.add_stats(combat_beast_bonus_atk, 0);
    }
    notify_friendly_summon(board, None, token, auras, true);
    crate::trinkets::combat_summon(auras, token);
    token.sync_max_stats();
    check_stat_thresholds(token);
}

/// Let friendly units react to `summoned` joining `board` (`friendly_summon` hooks, left to
/// right). `skip` is the summoned unit's own slot if it is already on the board; in combat only
/// living units observe.
fn notify_friendly_summon(
    board: &mut [Unit],
    skip: Option<usize>,
    summoned: &mut Unit,
    auras: &mut PlayerAuras,
    in_combat: bool,
) {
    for (idx, unit) in board.iter_mut().enumerate() {
        if Some(idx) == skip || (in_combat && (unit.health <= 0 || unit.id == summoned.id)) {
            continue;
        }
        let h = hooks(unit.card_id);
        if let Some(friendly_summon) = h.friendly_summon {
            friendly_summon(unit, summoned, in_combat);
        }
        if let Some(friendly_summon_auras) = h.friendly_summon_auras {
            friendly_summon_auras(unit, summoned, auras, in_combat);
        }
    }
}

/// Resummon `dying` with Reborn at `ctx.cursor` (if the board has room), then notify
/// `after_friendly_reborn` observers. Returns `true` if the copy was summoned.
pub fn reborn(ctx: &mut BoardCtx<'_>, dying: &Unit) -> bool {
    let copy = make_reborn_copy(dying, ctx.auras);
    let Some(pos) = ctx.summon_as(dying.id, copy, "Reborn") else {
        return false;
    };
    let reborn_attack = ctx.board[pos].attack;
    let reborn_id = ctx.board[pos].id;
    notify_board(
        ctx,
        |h| h.after_friendly_reborn,
        |c, idx, f| f(c, idx, reborn_attack),
    );
    if let Some(pos) = ctx.board.iter().position(|u| u.id == reborn_id) {
        crate::trinkets::after_reborn(ctx, pos);
    }
    true
}

/// Apply on-play Battlecry / Choose-One when `unit` is played from `hand` onto `board` at
/// `board_pos` (for the Battlecry, see [`trigger_battlecry`]).
pub fn on_play_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    board_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let card = hooks(unit.card_id);
    if card.battlecry.is_some() {
        trigger_battlecry(state, unit, board_pos, true, pool, rng);
    } else if let Some(choose_one) = card.choose_one {
        choose_one(state, unit, board_pos, pool, rng);
    }
}

/// Trigger the Battlecry of an existing minion at `state.board[board_pos]` (`Young Murk-Eye`, `Kelp Keeper`).
pub fn trigger_board_battlecry(
    state: &mut TavernState,
    board_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(mut unit) = state
        .board
        .get(board_pos)
        .filter(|u| hooks(u.card_id).battlecry.is_some())
        .cloned()
    else {
        return;
    };
    let old_atk = unit.attack;
    let old_hp = unit.health;
    trigger_battlecry(state, &mut unit, board_pos, false, pool, rng);
    if board_pos < state.board.len() && state.board[board_pos].card_id == unit.card_id {
        let d_atk = unit.attack - old_atk;
        let d_hp = unit.health - old_hp;
        if d_atk != 0 || d_hp != 0 {
            state.board[board_pos].add_stats(d_atk, d_hp);
        }
        state.board[board_pos].taunt |= unit.taunt;
        state.board[board_pos].granted_taunt |= unit.granted_taunt;
        state.board[board_pos].divine_shield |= unit.divine_shield;
        state.board[board_pos].windfury |= unit.windfury;
        state.board[board_pos].reborn |= unit.reborn;
        state.board[board_pos].venomous |= unit.venomous;
        state.board[board_pos].stealth |= unit.stealth;
        state.board[board_pos].resilient |= unit.resilient;
    }
}

/// Marks the target of the Battlecry being resolved (see [`CardHooks::battlecry_target`]): the
/// target's `id` (otherwise unused in the Tavern) while the Battlecry's triggers resolve, so that
/// it is found again however the board changes. Distinct from the spell-cast target marker
/// (`UnitId::MAX`), since a Battlecry may cast a targeted spell.
const BATTLECRY_TARGET_ID: UnitId = UnitId::MAX - 1;

/// Board index of the target of the Battlecry being resolved (see
/// [`CardHooks::battlecry_target`]), if it is still on the board.
pub fn battlecry_target_pos(board: &[Unit]) -> Option<usize> {
    board.iter().position(|u| u.id == BATTLECRY_TARGET_ID)
}

/// Resolve `unit`'s Battlecry: it triggers [`Passive::BattlecryTriggers`] times, each trigger
/// followed by the `after_friendly_battlecry` observers (which also see `unit` if it is being
/// `played`, i.e. not on the board yet). A Battlecry with a target (its card's
/// `battlecry_target`) keeps the one picked before the first trigger: the triggers after it has
/// left the board do nothing.
fn trigger_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    board_pos: usize,
    played: bool,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let card = hooks(unit.card_id);
    let Some(battlecry) = card.battlecry else {
        return;
    };
    let repeats = board_passive(&state.board, Passive::BattlecryTriggers)
        + crate::trinkets::extra_battlecries(&mut state.auras, unit)
        + effects::extra_battlecries(&state.auras);
    let target = card
        .battlecry_target
        .and_then(|pick| pick(state, unit, board_pos))
        .filter(|&pos| pos < state.board.len());
    let target_id =
        target.map(|pos| std::mem::replace(&mut state.board[pos].id, BATTLECRY_TARGET_ID));
    for _ in 0..repeats {
        if target_id.is_some() && battlecry_target_pos(&state.board).is_none() {
            break;
        }
        battlecry(state, unit, board_pos, pool, rng);
        state.auras.battlecries_triggered += 1;
        notify_tavern(
            state,
            |h| h.after_friendly_battlecry,
            |s, idx, f| f(s, idx, played.then_some(&mut *unit)),
        );
        crate::trinkets::battlecry_triggered(state, unit);
        flush_tavern_stat_gains_mapped(state, target_id.map(|orig| (BATTLECRY_TARGET_ID, orig)));
    }
    if let Some(id) = target_id {
        // Unmark the target (and any copy of it that went to the hand, shop, a prompt, or the
        // teammate via a Pass spell taught to a `Magicfin Apprentice`).
        let prompts = state
            .discover_pending
            .iter_mut()
            .chain(&mut state.discover_queue)
            .flatten();
        let gifts = state
            .auras
            .to_teammate
            .iter_mut()
            .filter_map(|gift| match gift {
                TeammateGift::Card(unit) | TeammateGift::Pass(unit) => Some(unit),
                TeammateGift::Effect { .. } => None,
            });
        for u in state
            .board
            .iter_mut()
            .chain(&mut state.hand)
            .chain(&mut state.shop)
            .chain(prompts)
            .chain(gifts)
        {
            if u.id == BATTLECRY_TARGET_ID {
                u.id = id;
            }
        }
    }
}

/// Apply first-time play or Magnetize triggers (`play_or_magnetize` hook).
pub fn on_first_play_or_magnetize(state: &mut TavernState, unit: &mut Unit) {
    if let Some(play_or_magnetize) = hooks(unit.card_id).play_or_magnetize {
        play_or_magnetize(state, unit);
    }
}

/// Transfer Magnetization state (enchantments carried by `source`, spell auras, Blood Gems,
/// Magnetization count, and the card's own `magnetize_transfer` hook) when `source` is
/// Magnetized onto `target`.
pub fn on_magnetize_transfer(source: &Unit, target: &mut Unit) {
    target.magnetizations_count += 1 + source.magnetizations_count;
    target.eot_health_bonus += source.eot_health_bonus;
    target.sot_gold_bonus += source.sot_gold_bonus;
    target.spell_atk_aura += source.spell_atk_aura;
    target.spell_hp_aura += source.spell_hp_aura;
    target.blood_gems_played += source.blood_gems_played;
    target.blood_gem_stats_applied.0 += source.blood_gem_stats_applied.0;
    target.blood_gem_stats_applied.1 += source.blood_gem_stats_applied.1;
    target.hats += source.hats;
    if let Some(transfer) = hooks(source.card_id).magnetize_transfer {
        transfer(source, target);
    }
}

/// Extra times the next Magnetization onto `unit` happens, consuming what its card queued (its
/// `extra_magnetizations` hook; 0 if none).
pub fn extra_magnetizations(unit: &mut Unit) -> u32 {
    hooks(unit.card_id)
        .extra_magnetizations
        .map_or(0, |f| f(unit))
}

/// Magnetize `card` onto `state.board[target_pos]` once: the target gains its stats, keywords,
/// and carried state, then `after_friendly_play` observers see the Magnetization (as a play if
/// `from_hand`, see [`Played::from_hand`]).
pub fn apply_magnetization(
    state: &mut TavernState,
    card: &Unit,
    target_pos: usize,
    from_hand: bool,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    merge_magnetization(&mut state.board[target_pos], card);
    state.auras.magnetizations += 1;
    let played = Played {
        card_id: card.card_id,
        tribe: card.tribe,
        golden: card.is_golden,
        board_pos: target_pos,
        magnetized: true,
        from_hand,
    };
    after_play_minion(state, &played, pool, rng);
}

/// `target` gains the Magnetized `card`'s stats, keywords and carried state (no observers: also
/// used for a minion in the Tavern, `Glambot`).
pub fn merge_magnetization(target: &mut Unit, card: &Unit) {
    target.add_stats(card.attack, card.health);
    target.taunt |= card.taunt;
    target.granted_taunt |= card.taunt;
    target.divine_shield |= card.divine_shield;
    target.inherent_divine_shield |= card.inherent_divine_shield;
    target.windfury |= card.windfury;
    target.reborn |= card.reborn;
    target.venomous |= card.venomous;
    target.stealth |= card.stealth;
    target.resilient |= card.resilient;
    on_magnetize_transfer(card, target);
}

/// A card effect Magnetizes `card` (from outside the board) onto `state.board[target_pos]`
/// (`Glambot` and `Spark Snapper` Satellites): its first play-or-Magnetize trigger, then one
/// application per Magnetization queued on the target, each followed by the
/// `after_friendly_magnetize` observers.
pub fn magnetize(
    state: &mut TavernState,
    card: &mut Unit,
    target_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    magnetize_card(state, card, target_pos, false, pool, rng);
}

/// The player plays the Magnetic `card` from hand onto `state.board[target_pos]`: as
/// [`magnetize`], but its first application is a play ([`Played::from_hand`]).
pub fn magnetize_from_hand(
    state: &mut TavernState,
    card: &mut Unit,
    target_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    magnetize_card(state, card, target_pos, true, pool, rng);
}

fn magnetize_card(
    state: &mut TavernState,
    card: &mut Unit,
    target_pos: usize,
    from_hand: bool,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    on_first_play_or_magnetize(state, card);
    let card: &Unit = card;
    let repeats = 1 + extra_magnetizations(&mut state.board[target_pos]);
    for i in 0..repeats {
        // The extra Magnetizations (`Drone Duplicator`) are not plays.
        apply_magnetization(state, card, target_pos, from_hand && i == 0, pool, rng);
        notify_tavern(
            state,
            |h| h.after_friendly_magnetize,
            |s, idx, f| f(s, idx, card, target_pos, pool, rng),
        );
    }
}

/// Apply board-wide observers after a minion is played (and thereby summoned) or Magnetized onto
/// `state.board[played.board_pos]`: summon observers (plays only), `after_friendly_play`
/// observers left to right (a played minion does not observe its own play), hand observers, the
/// Hero Power's `hero_after_play`, then a board spell-aura resync.
pub fn after_play_minion(
    state: &mut TavernState,
    played: &Played,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if !played.magnetized && played.board_pos < state.board.len() {
        on_tavern_summon(&mut state.board, &mut state.auras, played.board_pos);
    }
    notify_tavern(
        state,
        |h| h.after_friendly_play,
        |s, idx, f| {
            if played.magnetized || idx != played.board_pos {
                f(s, idx, played, pool, rng);
            }
        },
    );
    for unit in &mut state.hand {
        if let Some(after_play_in_hand) = hooks(unit.card_id).after_friendly_play_in_hand {
            after_play_in_hand(unit, played);
        }
    }
    crate::heroes::after_play(state, played, pool, rng);
    crate::trinkets::after_play(state, played, pool, rng);
    sync_board_spell_auras(&state.board, &mut state.auras);
}

/// Apply On-Sell triggers when `sold` is sold from the board: `after_friendly_sell` observers
/// (left to right), then the sold card's own `sell` hook.
pub fn on_sell(state: &mut TavernState, sold: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    sync_board_spell_auras(&state.board, &mut state.auras);
    notify_tavern(
        state,
        |h| h.after_friendly_sell,
        |s, idx, f| f(s, idx, pool, rng),
    );
    if let Some(sell) = hooks(sold.card_id).sell {
        sell(state, sold, pool, rng);
    }
}

/// Apply Start-of-Turn upkeep to a minion on `board`: its `turn_start_unit` hook, expiry of
/// temporary Divine Shield and Reborn, and per-turn charge resets.
pub fn on_start_turn(unit: &mut Unit) {
    if let Some(turn_start_unit) = hooks(unit.card_id).turn_start_unit {
        turn_start_unit(unit);
    }
    expire_temp_divine_shield(unit);
    init_unit_turn_charges(unit);
}

/// End `unit`'s temporary keywords, Attack, and copied Deathrattles if it only had them until
/// this turn.
pub(crate) fn expire_temp_divine_shield(unit: &mut Unit) {
    if unit.temp_divine_shield {
        unit.divine_shield = false;
        unit.temp_divine_shield = false;
    }
    if unit.temp_reborn {
        unit.reborn = false;
        unit.temp_reborn = false;
    }
    if unit.temp_taunt {
        unit.taunt = false;
        unit.temp_taunt = false;
    }
    if unit.temp_windfury {
        unit.windfury = false;
        unit.temp_windfury = false;
    }
    if unit.temp_venomous {
        unit.venomous = false;
        unit.temp_venomous = false;
    }
    if unit.temp_resilient {
        unit.resilient = false;
        unit.temp_resilient = false;
    }
    if !unit.temp_extra_deathrattles.is_empty() {
        unit.temp_extra_deathrattles.clear();
    }
    if unit.until_next_turn_atk != 0 {
        unit.attack = (unit.attack - unit.until_next_turn_atk).max(0);
        unit.max_attack = unit.attack;
        unit.until_next_turn_atk = 0;
    }
}

/// Apply board-wide Start-of-Turn triggers (after Gold is refreshed): Magnetized Gold bonuses,
/// then each minion's `turn_start` hook, left to right.
pub fn on_start_turn_board(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    let magnetized_gold: u32 = state.board.iter().map(|u| u.sot_gold_bonus).sum();
    state.gold += magnetized_gold;
    notify_tavern(state, |h| h.turn_start, |s, idx, f| f(s, idx, pool, rng));
    resolve_pending_effects(&mut state.board, &state.auras, rng);
}

/// Start of turn, after the minions' start-of-turn upkeep: the player effects'
/// `player_turn_start` hooks.
pub fn on_player_turn_start(state: &mut TavernState) {
    effects::turn_start(state);
}

/// The Spellcraft spell `unit` gives its player (its `spellcraft` hook), if it has one.
pub fn spellcraft_spell(unit: &Unit) -> Option<Unit> {
    hooks(unit.card_id).spellcraft.map(|spellcraft| {
        let mut spell = spellcraft(unit);
        if !unit.dark_gifts.is_empty() {
            crate::dark_gifts::mark_spellcraft(unit, &mut spell);
        }
        spell
    })
}

/// Start of turn, once the shop is filled: each Spellcraft minion on the board gives its spell,
/// left to right; with a full hand it waits for room (`docs/tavern.md` §4, §7.4).
pub fn on_start_turn_spellcrafts(state: &mut TavernState) {
    let spells: Vec<Unit> = state.board.iter().filter_map(spellcraft_spell).collect();
    for spell in spells {
        state.add_to_hand_or_wait(spell);
    }
}

/// `true` if `card` is a temporary card ([`CardFlags::TEMPORARY`]), discarded at the end of
/// its player's turn.
pub fn is_temporary(card: &Unit) -> bool {
    hooks(card.card_id).has(CardFlags::TEMPORARY) && !crate::dark_gifts::keeps_spellcraft(card)
}

/// The end-of-turn repeat count (`docs/tavern.md` §7.5): the board's
/// [`Passive::EndOfTurnTriggers`] (1, or `Drakkari Enchanter`'s) plus the trinkets' extra triggers
/// (`Ghastly Sticker`). Every end-of-turn effect resolves that many times.
pub fn end_of_turn_repeats(state: &TavernState) -> u32 {
    board_passive(&state.board, Passive::EndOfTurnTriggers)
        + crate::trinkets::extra_triggers(&state.auras, Passive::EndOfTurnTriggers)
}

/// Apply End-of-Turn triggers when `EndTurn` is taken, `repeats` times
/// ([`end_of_turn_repeats`]): Magnetized Health bonuses, then each minion's `end_of_turn` hook,
/// left to right.
pub fn on_end_turn(state: &mut TavernState, repeats: u32, pool: &mut CardPool, rng: &mut Rng) {
    for _ in 0..repeats {
        for unit in &mut state.board {
            if unit.eot_health_bonus > 0 {
                unit.add_stats(0, unit.eot_health_bonus);
            }
            if unit.end_of_turn_stats != 0 {
                unit.add_stats(unit.end_of_turn_stats, unit.end_of_turn_stats);
            }
        }
        notify_tavern(state, |h| h.end_of_turn, |s, idx, f| f(s, idx, pool, rng));
        resolve_pending_effects(&mut state.board, &state.auras, rng);
        flush_tavern_stat_gains(state);
    }
}

/// Apply `spell_cast` observers (left to right) when a Tavern spell is cast.
pub fn on_cast_tavern_spell(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(state, |h| h.spell_cast, |s, idx, f| f(s, idx, pool, rng));
    crate::trinkets::spell_cast(state, pool, rng);
}

/// Apply `after_targeted_spell` observers (left to right) after a spell targeted the minion at
/// `target` (on the board or in the Tavern).
pub fn after_cast_targeted_spell(
    state: &mut TavernState,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    notify_tavern(
        state,
        |h| h.after_targeted_spell,
        |s, idx, f| {
            if s.minion(target).is_some() {
                f(s, idx, target, pool, rng);
            }
        },
    );
}

/// Apply `after_spell_cast` observers (left to right) after any spell is cast.
pub fn after_cast_any_spell(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(
        state,
        |h| h.after_spell_cast,
        |s, idx, f| f(s, idx, pool, rng),
    );
}

/// Apply `gold_spent` observers (left to right) after `amount` Gold is spent.
pub fn on_gold_spent(state: &mut TavernState, amount: u32, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(
        state,
        |h| h.gold_spent,
        |s, idx, f| f(s, idx, amount, pool, rng),
    );
}

/// Apply `minion_bought` observers (left to right) to a minion being bought, before it reaches
/// the hand.
pub fn on_minion_bought(state: &mut TavernState, bought: &mut Unit) {
    notify_tavern(
        state,
        |h| h.minion_bought,
        |s, idx, f| f(s, idx, &mut *bought),
    );
}

/// Apply `after_buy` observers (left to right) after buying a card from the shop.
pub fn after_buy_card(state: &mut TavernState, bought: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(
        state,
        |h| h.after_buy,
        |s, idx, f| f(s, idx, bought, pool, rng),
    );
}

/// "When you buy or Discover this": `card`, as it reached the hand, was bought or Discovered
/// (its own `obtained` hook).
pub fn on_obtained(state: &mut TavernState, card: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    if let Some(obtained) = hooks(card.card_id).obtained {
        obtained(state, card, pool, rng);
    }
    if !card.dark_gifts.is_empty() {
        crate::dark_gifts::on_obtained(state, card, pool, rng);
    }
}

/// `card`, a teammate's gift, arrives for a player at Tavern Tier `tavern_tier` (its own
/// `received` hook).
pub fn on_received(card: &mut Unit, tavern_tier: u32) {
    if let Some(received) = hooks(card.card_id).received {
        received(card, tavern_tier);
    }
}

/// Apply `discover` observers (left to right) after a card is Discovered.
pub fn on_card_discovered(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(state, |h| h.discover, |s, idx, f| f(s, idx, pool, rng));
}

/// After a shop `Refresh` (including the start-of-turn one): resolve the player's Refresh
/// effects on the new shop.
pub fn after_shop_refresh(state: &mut TavernState, rng: &mut Rng) {
    effects::after_shop_refresh(state, rng);
}

/// Start-of-turn upkeep of the hand card at `state.hand[hand_idx]`: expiry of a temporary Divine
/// Shield, then its `turn_start_in_hand` hook.
pub fn on_turn_start_in_hand(state: &mut TavernState, hand_idx: usize, rng: &mut Rng) {
    expire_temp_divine_shield(&mut state.hand[hand_idx]);
    if let Some(turn_start_in_hand) = hooks(state.hand[hand_idx].card_id).turn_start_in_hand {
        turn_start_in_hand(state, hand_idx, rng);
    }
}

/// Let hand cards that wait for a condition resolve once it holds (`ready_in_hand` hooks, left
/// to right; e.g. a `Lockbox` whose countdown ended).
pub fn resolve_ready_hand_cards(state: &mut TavernState, rng: &mut Rng) {
    let mut idx = 0;
    while idx < state.hand.len() {
        if let Some(ready_in_hand) = hooks(state.hand[idx].card_id).ready_in_hand {
            ready_in_hand(state, idx, rng);
        }
        idx += 1;
    }
}

/// Returns `true` if `card_id` is an option card of a Choose-One / Discover-style prompt that
/// takes effect when chosen (it has a `choose` hook) instead of going to the hand.
pub fn is_option_card(card_id: CardId) -> bool {
    hooks(card_id).choose.is_some() && template(card_id).is_none()
}

/// Apply the option card `chosen`, picked from a Choose-One / Discover-style prompt (its
/// `choose` hook).
pub fn apply_chosen_option(
    state: &mut TavernState,
    chosen: &Unit,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if let Some(choose) = hooks(chosen.card_id).choose {
        choose(state, chosen, pool, rng);
    }
}

/// Apply `after_friendly_choose_one` observers (left to right) after a Choose One resolved with
/// `option` (Discover-style options without [`CardFlags::CHOOSE_ONE_OPTION`] don't count).
pub fn after_choose_one(
    state: &mut TavernState,
    option: &Unit,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if hooks(option.card_id).has(CardFlags::CHOOSE_ONE_OPTION) {
        notify_tavern(
            state,
            |h| h.after_friendly_choose_one,
            |s, idx, f| f(s, idx, pool, rng),
        );
    }
}

/// Apply `card_added_to_hand` observers (living minions on `board`, left to right) after a card
/// is added to the hand.
pub fn on_card_added_to_hand(board: &[Unit], auras: &mut PlayerAuras) {
    for unit in board.iter().filter(|u| u.health > 0) {
        if let Some(card_added_to_hand) = hooks(unit.card_id).card_added_to_hand {
            card_added_to_hand(unit, auras);
        }
    }
}

/// After each Tavern action: the `after_action` observers (friendly board minions, left to
/// right). Without one, nothing (not even the deferred triples' check).
pub fn after_action(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    if state
        .board
        .iter()
        .any(|u| hooks(u.card_id).after_action.is_some())
    {
        notify_tavern(state, |h| h.after_action, |s, idx, f| f(s, idx, pool, rng));
    }
}

/// A combat checkpoint (before and after Start of Combat, and after each attack turn): the
/// `combat_checkpoint` hooks of the living units on `ctx.board`, left to right
/// (`docs/combat.md` §1). Without one, nothing.
pub fn on_combat_checkpoint(ctx: &mut BoardCtx<'_>) {
    if ctx
        .board
        .iter()
        .any(|u| u.health > 0 && hooks(u.card_id).combat_checkpoint.is_some())
    {
        notify_board(ctx, |h| h.combat_checkpoint, |c, idx, f| f(c, idx));
    }
}

/// A card entered the hand in the Tavern: the `card_gained` observers (friendly board minions,
/// left to right). Without one, nothing (not even the deferred triples' check).
pub fn on_card_gained(state: &mut TavernState, card: &Unit) {
    if state
        .board
        .iter()
        .any(|u| hooks(u.card_id).card_gained.is_some())
    {
        notify_tavern(state, |h| h.card_gained, |s, idx, f| f(s, idx, card));
    }
}

/// Hook called whenever `count` Blood Gems are played on `unit` (its `blood_gems_played` hook).
pub fn on_blood_gems_played_on_unit(unit: &mut Unit, count: u32) {
    if let Some(blood_gems_played) = hooks(unit.card_id).blood_gems_played {
        blood_gems_played(unit, count);
    }
}

/// Flush effects queued by minions on `board` (their `resolve_pending` hooks), left to right.
pub fn resolve_pending_effects(board: &mut [Unit], auras: &PlayerAuras, rng: &mut Rng) {
    for idx in 0..board.len() {
        if let Some(resolve_pending) = hooks(board[idx].card_id).resolve_pending {
            resolve_pending(board, idx, auras, rng);
        }
    }
}

/// Resolve a discard from hand: `after_friendly_discard` observers (left to right), then the
/// discarded card's own `discarded` hook.
pub fn on_discard_hand_card(
    state: &mut TavernState,
    discarded: &Unit,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    state.auras.cards_discarded += 1;
    notify_tavern(
        state,
        |h| h.after_friendly_discard,
        |s, idx, f| f(s, idx, discarded, pool, rng),
    );
    if let Some(on_discarded) = hooks(discarded.card_id).discarded {
        on_discarded(state, discarded, pool, rng);
    }
    crate::trinkets::after_discard(state, discarded, pool, rng);
}

/// Returns `true` if a minion on `board` rewinds hero damage taken in the Tavern
/// ([`CardFlags::REWINDS_HERO_DAMAGE`]).
pub fn board_prevents_hero_damage(board: &[Unit]) -> bool {
    board
        .iter()
        .any(|u| hooks(u.card_id).has(CardFlags::REWINDS_HERO_DAMAGE))
}

/// Apply `hero_damage` observers (left to right) before the hero takes `amount` Tavern damage.
/// Returns `true` if the damage is rewound.
pub fn on_hero_damage(state: &mut TavernState, amount: i32) -> bool {
    let rewound = board_prevents_hero_damage(&state.board);
    notify_tavern(state, |h| h.hero_damage, |s, idx, f| f(s, idx, amount));
    rewound
}

/// Apply `after_hero_damage` observers (left to right) after the hero took `amount` Tavern damage.
pub fn after_hero_damage(state: &mut TavernState, amount: i32) {
    notify_tavern(
        state,
        |h| h.after_hero_damage,
        |s, idx, f| f(s, idx, amount),
    );
}

/// Returns the Gold cost of a minion's `Activate` ability, if it has one.
pub fn activate_cost(card_id: CardId) -> Option<u32> {
    hooks(card_id).activate_cost
}

/// Returns the target domain required by a minion's `Activate` ability.
pub fn activate_target_kind(card_id: CardId) -> ActivateTargetKind {
    hooks(card_id).activate_target
}

/// Execute the `Activate` ability of `state.board[source_pos]`.
pub fn on_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(unit) = state.board.get(source_pos) else {
        return;
    };
    let Some(activate) = hooks(unit.card_id).activate else {
        return;
    };
    // A Dark Gift can make it trigger more than once (`Efficiency`; `docs/dark_gifts.md` §11.2).
    let (card_id, times) = (unit.card_id, 1 + crate::dark_gifts::extra_activations(unit));
    for _ in 0..times {
        if state
            .board
            .get(source_pos)
            .is_none_or(|u| u.card_id != card_id)
        {
            break;
        }
        activate(state, source_pos, target_pos, pool, rng);
    }
}

/// Add the copies that hand cards summon at Start of Combat (`combat_copies_from_hand`) to
/// `board` (a preview of the combat board).
pub fn on_start_of_combat_hand(hand: &[Unit], board: &mut Vec<Unit>) {
    for card in hand {
        for _ in 0..combat_copies_from_hand(card) {
            if board.len() < MAX_BOARD_SIZE {
                board.push(card.clone());
            }
        }
    }
}

/// Number of copies of the hand card `card` it summons at Start of Combat.
fn combat_copies_from_hand(card: &Unit) -> u32 {
    hooks(card.card_id)
        .combat_copies_from_hand
        .map_or(0, |f| f(card))
}

/// Summon the copies that hand cards summon at Start of Combat (`combat_copies_from_hand`) at
/// the end of the board.
fn summon_copies_from_hand(ctx: &mut BoardCtx<'_>) {
    for hand_idx in 0..ctx.hand.len() {
        for _ in 0..combat_copies_from_hand(&ctx.hand[hand_idx]) {
            if ctx.board.len() >= MAX_BOARD_SIZE {
                break;
            }
            let mut copy = ctx.hand[hand_idx].clone();
            copy.id = *ctx.next_id;
            *ctx.next_id += 1;
            apply_combat_summon_modifiers(ctx.board, ctx.auras, *ctx.beast_bonus_atk, &mut copy);
            let reason = template(copy.card_id).map_or("Start of Combat", |t| t.name.as_str());
            ctx.events.push(Event::UnitSummoned {
                side: ctx.side,
                source: copy.id,
                unit: copy.id,
                name: copy.name.clone(),
                attack: copy.attack,
                health: copy.health,
                reason,
            });
            ctx.board.push(copy);
        }
    }
}

/// Resolve the player's own Start-of-Combat effects for `side`, before any minion's trigger
/// (the player effects' `player_start_of_combat` hooks).
pub fn on_player_start_of_combat(
    side: Side,
    board: &mut [Unit],
    auras: &mut PlayerAuras,
    enemy_board: &mut [Unit],
    rng: &mut Rng,
    events: &mut Vec<Event>,
) {
    effects::start_of_combat(side, board, auras, enemy_board, rng, events);
}

/// Summon what Start of Combat adds before any minion triggers (`docs/combat.md` §5.1.1
/// step 2): the copies hand cards summon (`combat_copies_from_hand`), then the effects that fill
/// open board slots (the Hero Power's `hero_combat_space`, then `player_combat_space`).
pub fn start_of_combat_summons(ctx: &mut BoardCtx<'_>) {
    summon_copies_from_hand(ctx);
    crate::heroes::combat_space(ctx);
    effects::combat_space(ctx);
}

/// `true` if `unit` has a Start-of-Combat trigger: a `start_of_combat` hook, a
/// `start_of_combat_action`, or a gift's `gift_start_of_combat` (`docs/dark_gifts.md` §7.2).
pub fn has_start_of_combat(unit: &Unit) -> bool {
    let card = hooks(unit.card_id);
    card.start_of_combat.is_some()
        || card.start_of_combat_action.is_some()
        || crate::dark_gifts::has_start_of_combat(unit)
}

/// `true` if the player has a Start-of-Combat effect of their own: a Hero Power or a trinket that
/// acts at Start of Combat (`hero_start_of_combat`, `trinket_start_of_combat`), a player effect that acts at Start of Combat (`player_start_of_combat`, `player_combat_space`) or a hand card that
/// summons copies (`combat_copies_from_hand`).
pub fn has_player_start_of_combat(hand: &[Unit], auras: &PlayerAuras) -> bool {
    crate::heroes::has_start_of_combat(auras)
        || crate::trinkets::has_start_of_combat(auras)
        || effects::has_start_of_combat(auras)
        || hand.iter().any(|card| combat_copies_from_hand(card) > 0)
}

/// Resolve the `start_of_combat` hook of the friendly minion `id`, if it is alive and has one.
pub fn on_minion_start_of_combat(ctx: &mut BoardCtx<'_>, id: UnitId) {
    let Some((card_id, is_golden)) = ctx
        .board
        .iter()
        .find(|u| u.id == id && u.health > 0)
        .map(|u| (u.card_id, u.is_golden))
    else {
        return;
    };
    if let Some(start_of_combat) = hooks(card_id).start_of_combat {
        start_of_combat(ctx, id, is_golden);
    }
}

/// The engine-resolved Start-of-Combat action of `unit` (its `start_of_combat_action` hook).
pub fn start_of_combat_action(unit: &Unit) -> Option<SocAction> {
    hooks(unit.card_id).start_of_combat_action.map(|f| f(unit))
}

/// Resolve the `awaken` hook of the Deity that just awakened at `ctx.board[idx]`, then the
/// player's trinkets' `trinket_deity_awakened` hooks.
pub fn on_awaken(ctx: &mut BoardCtx<'_>, idx: usize) {
    if let Some(awaken) = hooks(ctx.board[idx].card_id).awaken {
        awaken(ctx, idx);
    }
    crate::trinkets::on_deity_awakened(ctx, idx);
}

/// Resolve a minion's On-Attack (`Rally`) hook. `def_target` is the defending board and the
/// attack target's index (`None` when the Rally is triggered in the Tavern), and `def_hand` the
/// defending player's hand (empty in the Tavern).
/// Returns the token(s) to summon immediately to the attacker's right, and whether they attack
/// the target first ([`RallyCtx::summons_attack_target`]).
#[allow(clippy::too_many_arguments)]
pub fn on_rally(
    side: Side,
    board: &mut [Unit],
    attacker_pos: usize,
    def_target: Option<(&mut [Unit], usize)>,
    def_hand: &mut [Unit],
    auras: &mut PlayerAuras,
    hand: &mut [Unit],
    hand_summoned: &mut [bool],
    generated_hand: &mut Vec<Unit>,
    tavern_casts: &mut Vec<CardId>,
    rng: &mut Rng,
    events: &mut Vec<Event>,
) -> (Vec<Unit>, bool) {
    // Its own Rally, then its Dark Gifts' (`docs/dark_gifts.md` §7.3).
    let attacker = &board[attacker_pos];
    let gift_rallies: Vec<hooks::RallyFn> = attacker
        .dark_gifts
        .iter()
        .filter_map(|g| hooks(g.card_id).gift_rally)
        .collect();
    let mut def_target = def_target;
    let mut rallied = (Vec::new(), false);
    for rally in hooks(attacker.card_id)
        .rally
        .into_iter()
        .chain(gift_rallies)
    {
        let Some(attacker) = board.get(attacker_pos) else {
            break;
        };
        let mut ctx = RallyCtx {
            side,
            in_combat: def_target.is_some(),
            attacker_id: attacker.id,
            is_golden: attacker.is_golden,
            board: &mut *board,
            attacker_pos,
            def_target: def_target.as_mut().map(|(b, i)| (&mut **b, *i)),
            def_hand: &mut *def_hand,
            auras: &mut *auras,
            hand: &mut *hand,
            hand_summoned: &mut *hand_summoned,
            generated_hand: &mut *generated_hand,
            tavern_casts: &mut *tavern_casts,
            summons_attack_target: false,
            rng: &mut *rng,
            events: &mut *events,
        };
        rallied.0.extend(rally(&mut ctx));
        rallied.1 |= ctx.summons_attack_target;
    }
    resolve_pending_effects(board, auras, rng);
    rallied
}

/// First id given to the minions on the board while a Tavern Rally or attack resolves (see
/// [`with_distinct_board_ids`]): far above the ids of minions summoned in the Tavern, and below
/// the ids that mark the target of a spell or a Battlecry being resolved.
const TAVERN_BOARD_IDS: UnitId = 1 << 30;

/// Id that marks the target of a Tavern attack while it resolves (see [`tavern_attack`]).
const TAVERN_ATTACK_TARGET_ID: UnitId = TAVERN_BOARD_IDS - 1;

/// First id given to the minions summoned while a Tavern Rally or attack resolves.
pub(crate) const TAVERN_SUMMON_IDS: UnitId = 10_000;

/// Run `f` with distinct ids on the minions of `state.board` (from [`TAVERN_BOARD_IDS`] on), so
/// that the hooks that tell minions apart by id (`Wolf Pup`'s "your other minions", "another
/// friendly minion attacks") work in the Tavern as in combat, then give the minions their own ids
/// back, wherever they went. A minion whose id marks a target keeps it.
pub(crate) fn with_distinct_board_ids<R>(
    state: &mut TavernState,
    f: impl FnOnce(&mut TavernState) -> R,
) -> R {
    let saved: Vec<Option<UnitId>> = state
        .board
        .iter_mut()
        .enumerate()
        .map(|(i, unit)| {
            (unit.id < TAVERN_BOARD_IDS)
                .then(|| std::mem::replace(&mut unit.id, TAVERN_BOARD_IDS + i as UnitId))
        })
        .collect();
    let out = f(state);
    let units = state
        .board
        .iter_mut()
        .chain(&mut state.hand)
        .chain(&mut state.shop);
    for unit in units {
        let slot = unit.id.checked_sub(TAVERN_BOARD_IDS);
        if let Some(Some(id)) = slot.and_then(|i| saved.get(i as usize)) {
            unit.id = *id;
        }
    }
    out
}

/// Run `f` on a [`BoardCtx`] over the Tavern's board, hand and auras (`in_combat = false`;
/// summons take ids from `next_id`), then bring the Tavern up to date: the minions in the Tavern
/// get any change of the auras that buff them, hand cards that became ready resolve, and minions
/// added to the hand can triple.
fn with_tavern_ctx<R>(
    state: &mut TavernState,
    next_id: &mut UnitId,
    rng: &mut Rng,
    f: impl FnOnce(&mut BoardCtx<'_>) -> R,
) -> R {
    let old_tavern_all = (state.auras.tavern_all_atk, state.auras.tavern_all_hp);
    let reserved_slots = usize::from(state.play_slot.is_some());
    let mut hand_summoned: Vec<bool> = state.hand.iter().map(|u| u.is_locked()).collect();
    let mut hand_given_by = vec![None; state.hand.len()];
    let mut beast_bonus_atk = 0;
    let mut pending_attacks = Vec::new();
    let mut events = Vec::new();
    let mut ctx = BoardCtx {
        side: Side::A,
        in_combat: false,
        board: &mut state.board,
        start_board: &[],
        teammate_board: &[],
        cursor: 0,
        reserved_slots,
        auras: &mut state.auras,
        hand: &mut state.hand,
        hand_summoned: &mut hand_summoned,
        hand_given_by: &mut hand_given_by,
        dead_aberrations: &[],
        dead: &mut Vec::new(),
        beast_bonus_atk: &mut beast_bonus_atk,
        hero_tier: state.tavern_tier,
        pending_attacks: &mut pending_attacks,
        destroys: Vec::new(),
        waiting: Vec::new(),
        deity_return_to_sleep: false,
        highest_hp_enemy_damage: Vec::new(),
        next_id,
        rng: &mut *rng,
        events: &mut events,
    };
    let out = f(&mut ctx);
    let waiting = std::mem::take(&mut ctx.waiting);
    for card in waiting {
        state.add_to_hand_or_wait(card);
    }
    let d_atk = state.auras.tavern_all_atk - old_tavern_all.0;
    let d_hp = state.auras.tavern_all_hp - old_tavern_all.1;
    if d_atk != 0 || d_hp != 0 {
        for shop_unit in state.shop.iter_mut().filter(|u| !u.is_spell) {
            shop_unit.add_stats(d_atk, d_hp);
        }
    }
    resolve_ready_hand_cards(state, rng);
    let hand_cids: Vec<CardId> = state
        .hand
        .iter()
        .filter(|u| !u.is_spell)
        .map(|u| u.card_id)
        .collect();
    for cid in hand_cids {
        state.check_and_resolve_triple(cid);
    }
    out
}

/// Fire `on_excess_summon` observers (e.g. `Catacomb Crasher`, `Thundering Abomination`,
/// `Saronite Colossus`) when a Tavern effect attempts to summon `token` onto a full board.
pub fn on_tavern_excess_summon(state: &mut TavernState, token: &Unit, rng: &mut Rng) {
    let mut next_id = 10_000u32;
    with_tavern_ctx(state, &mut next_id, rng, |ctx| {
        on_excess_summon(ctx, token);
    });
}

/// Trigger a friendly minion's `Rally` effect on `state.board[target_pos]` during the Tavern Phase
/// (`Sky-hatch Runaway`; `docs/tavern.md` §7.7).
pub fn trigger_tavern_rally(
    state: &mut TavernState,
    target_pos: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    with_distinct_board_ids(state, |state| {
        let mut next_id = TAVERN_SUMMON_IDS;
        tavern_rally(state, target_pos, &mut next_id, pool, rng);
    });
    state.sync_all_auras();
}

/// The Rally of `state.board[target_pos]` in the Tavern, its board minions having distinct ids:
/// its own Rally (summons to its right, cards to the hand, then the spells it casts, as spells your
/// minion casts), then, for a Rally minion, the `after_friendly_rally` observers. Summons take ids
/// from `next_id`.
fn tavern_rally(
    state: &mut TavernState,
    target_pos: usize,
    next_id: &mut UnitId,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if target_pos >= state.board.len() {
        return;
    }
    let is_rally = has_rally(&state.board[target_pos]);
    let mut generated_hand = Vec::new();
    let mut tavern_casts = Vec::new();
    let mut hand_summoned: Vec<bool> = state.hand.iter().map(|u| u.is_locked()).collect();
    let mut events = Vec::new();
    let (summons, _) = on_rally(
        Side::A,
        &mut state.board,
        target_pos,
        None,
        &mut [],
        &mut state.auras,
        &mut state.hand,
        &mut hand_summoned,
        &mut generated_hand,
        &mut tavern_casts,
        rng,
        &mut events,
    );
    for card in generated_hand {
        state.add_to_hand(card);
    }
    let mut insert_pos = (target_pos + 1).min(state.board.len());
    for mut token in summons {
        if state.board.len() < MAX_BOARD_SIZE {
            state.apply_global_unit_auras(&mut token);
            token.id = *next_id;
            *next_id += 1;
            let cid = token.card_id;
            state.board.insert(insert_pos, token);
            on_tavern_summon(&mut state.board, &mut state.auras, insert_pos);
            insert_pos += 1;
            state.check_and_resolve_triple(cid);
        } else {
            with_tavern_ctx(state, next_id, rng, |ctx| {
                on_excess_summon(ctx, &token);
            });
        }
    }
    for spell in tavern_casts.into_iter().filter_map(spells::spell_by_id) {
        if !state.board.is_empty() {
            spells::cast_spell_by_effect(state, spell, MinionSlot::Board(0), pool, rng);
        }
    }
    let attacker_id = state.board.get(target_pos).map(|u| u.id);
    if let Some(attacker_id) = attacker_id {
        with_tavern_ctx(state, next_id, rng, |ctx| {
            on_rally_board_ctx(ctx, attacker_id);
        });
    }
    if is_rally {
        with_tavern_ctx(state, next_id, rng, after_friendly_rally);
    }
}

/// Trigger the Deathrattles of the living minion `state.board[pos]` during the Tavern Phase (its
/// card's, then those an effect gave it), as if it died but without removing it: summons go to its
/// right, and `Passive::ExtraDeathrattles` repeats them (`Wolfhead Flail`).
pub fn trigger_tavern_deathrattle(
    state: &mut TavernState,
    pos: usize,
    _pool: &mut CardPool,
    rng: &mut Rng,
) {
    if pos >= state.board.len() {
        return;
    }
    with_distinct_board_ids(state, |state| {
        let mut next_id = TAVERN_SUMMON_IDS;
        let unit = state.board[pos].clone();
        let repeats = 1 + board_passive(&state.board, Passive::ExtraDeathrattles);
        with_tavern_ctx(state, &mut next_id, rng, |ctx| {
            ctx.cursor = pos + 1;
            for _ in 0..repeats {
                on_deathrattle(&unit, ctx);
            }
        });
    });
    state.sync_all_auras();
}

/// Where the attacker and the target of a [`tavern_attack`] are once it resolved (`None`: gone).
#[derive(Clone, Copy, Debug)]
pub struct TavernAttack {
    /// The attacker's board slot.
    pub attacker: Option<usize>,
    /// The target's slot in the Tavern (`shop`), dead or alive.
    pub target: Option<usize>,
}

/// The friendly minion `state.board[attacker_pos]` attacks the minion `state.shop[target_idx]`
/// (a `Fishbait`), as a regular attack (`docs/tavern.md` §7.7): its Rally and the
/// `after_friendly_rally` observers, the `friendly_attack` observers, then its Attack as damage
/// to the target, unless a Divine Shield absorbs it, counted in full by the damage-dealt hooks
/// (`Treasure Parrot`). The attacker and the target are followed by identity. The target stays in
/// the Tavern, dead or alive: what its death does is up to the caller.
pub fn tavern_attack(
    state: &mut TavernState,
    attacker_pos: usize,
    target_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) -> TavernAttack {
    if attacker_pos >= state.board.len() || target_idx >= state.shop.len() {
        return TavernAttack {
            attacker: None,
            target: None,
        };
    }
    let target_own_id = std::mem::replace(&mut state.shop[target_idx].id, TAVERN_ATTACK_TARGET_ID);
    let attack = with_distinct_board_ids(state, |state| {
        let attacker_id = state.board[attacker_pos].id;
        let mut next_id = TAVERN_SUMMON_IDS;
        tavern_rally(state, attacker_pos, &mut next_id, pool, rng);
        if state.board.iter().any(|u| u.id == attacker_id) {
            with_tavern_ctx(state, &mut next_id, rng, |ctx| {
                on_friendly_attack(ctx, attacker_id)
            });
        }
        let attacker = state.board.iter().position(|u| u.id == attacker_id);
        let target = state
            .shop
            .iter()
            .position(|u| u.id == TAVERN_ATTACK_TARGET_ID);
        if let (Some(a), Some(t)) = (attacker, target) {
            let raw_damage = state.board[a].attack;
            let target = &mut state.shop[t];
            let damage = if target.resilient && raw_damage > 0 {
                (raw_damage + 1) / 2
            } else {
                raw_damage
            };
            if damage > 0 && target.divine_shield {
                target.divine_shield = false;
            } else if damage > 0 {
                target.health -= damage;
                with_tavern_ctx(state, &mut next_id, rng, |ctx| {
                    on_damage_dealt(ctx, attacker_id, damage)
                });
            }
        }
        TavernAttack {
            attacker: state.board.iter().position(|u| u.id == attacker_id),
            target: state
                .shop
                .iter()
                .position(|u| u.id == TAVERN_ATTACK_TARGET_ID),
        }
    });
    if let Some(t) = attack.target {
        state.shop[t].id = target_own_id;
    }
    state.sync_all_auras();
    attack
}

/// Notify friendly units after a friendly Rally minion attacked (`after_friendly_rally` hooks,
/// left to right).
pub fn after_friendly_rally(ctx: &mut BoardCtx<'_>) {
    notify_board(ctx, |h| h.after_friendly_rally, |c, idx, f| f(c, idx));
}

/// Notify friendly units that the friendly minion `attacker_id` attacks (`friendly_attack`
/// hooks, left to right), then flush queued effects.
pub fn on_friendly_attack(ctx: &mut BoardCtx<'_>, attacker_id: UnitId) {
    notify_board(
        ctx,
        |h| h.friendly_attack,
        |c, idx, f| f(c, idx, attacker_id),
    );
    resolve_pending_effects(ctx.board, ctx.auras, ctx.rng);
    crate::heroes::on_friendly_attack(ctx, attacker_id);
    crate::trinkets::on_friendly_attack(ctx, attacker_id);
}

/// Resolve damage-dealt triggers after the friendly unit `source_id` dealt `amount` damage: its
/// own `damage_dealt` hook, then the other friendly units' `after_friendly_damage_dealt` hooks.
pub fn on_damage_dealt(ctx: &mut BoardCtx<'_>, source_id: UnitId, amount: i32) {
    if amount <= 0 {
        return;
    }
    let Some(src_idx) = ctx.board.iter().position(|u| u.id == source_id) else {
        return;
    };
    let (src_card, src_tribe) = (ctx.board[src_idx].card_id, ctx.board[src_idx].tribe);
    if let Some(damage_dealt) = hooks(src_card).damage_dealt {
        damage_dealt(ctx, src_idx, amount);
    }
    notify_board(
        ctx,
        |h| h.after_friendly_damage_dealt,
        |c, idx, f| {
            if c.board[idx].id != source_id {
                f(c, idx, source_id, src_tribe);
            }
        },
    );
    crate::heroes::on_friendly_damage_dealt(ctx, source_id, amount);
}

/// Resolve `unit`'s own `damage_taken` hook after it took damage (`hand` is its owner's hand).
pub fn on_damage_taken(unit: &Unit, hand: &mut [Unit], rng: &mut Rng) {
    if let Some(damage_taken) = hooks(unit.card_id).damage_taken {
        damage_taken(unit, hand, rng);
    }
}

/// Notify `ctx.board[pos]` that it took `amount` damage in combat (`damage_taken_ctx` hook).
pub fn on_damage_taken_ctx(ctx: &mut BoardCtx<'_>, unit_id: UnitId, amount: i32) {
    if amount <= 0 {
        return;
    }
    if let Some(pos) = ctx.board.iter().position(|u| u.id == unit_id) {
        if let Some(f) = hooks(ctx.board[pos].card_id).damage_taken_ctx {
            f(ctx, pos, amount);
        }
    }
}

/// Notify the defender `target_id` that it is being attacked, before damage (`attacked` hook).
pub fn on_attacked(ctx: &mut BoardCtx<'_>, target_id: UnitId) {
    if let Some(pos) = ctx
        .board
        .iter()
        .position(|u| u.id == target_id && u.health > 0)
    {
        if let Some(f) = hooks(ctx.board[pos].card_id).attacked {
            f(ctx, pos);
        }
    }
}

/// Notify living friendly minions that a friendly minion lost Divine Shield (with full combat
/// context: `after_friendly_divine_shield_lost` hook).
pub fn on_after_friendly_divine_shield_lost(ctx: &mut BoardCtx<'_>) {
    notify_board(
        ctx,
        |h| h.after_friendly_divine_shield_lost,
        |c, idx, f| f(c, idx),
    );
}

/// Notify living friendly minions that a friendly Divine Shield prevented `amount` damage
/// (`after_friendly_divine_shield_prevented` hook, `Timewarped Hardlight`).
pub fn on_after_friendly_divine_shield_prevented(ctx: &mut BoardCtx<'_>, amount: i32) {
    if amount <= 0 {
        return;
    }
    notify_board(
        ctx,
        |h| h.after_friendly_divine_shield_prevented,
        |c, idx, f| f(c, idx, amount),
    );
}

/// `true` if any living minion on `board` has a `friendly_enemy_killed` hook (`Timewarped Henchman`).
pub fn has_friendly_enemy_killed(board: &[Unit]) -> bool {
    board
        .iter()
        .any(|u| u.health > 0 && hooks(u.card_id).friendly_enemy_killed.is_some())
}

/// Notify living friendly minions that a friendly minion killed `victim` in combat
/// (`friendly_enemy_killed` hook, `Timewarped Henchman`).
pub fn on_friendly_enemy_killed(ctx: &mut BoardCtx<'_>, victim: &Unit) {
    notify_board(
        ctx,
        |h| h.friendly_enemy_killed,
        |c, idx, f| f(c, idx, victim),
    );
}

/// Run the `rally_board_ctx` hook of `attacker_id`, if it is alive on `ctx.board` and has one
/// (`Timewarped Greenskeeper`).
pub fn on_rally_board_ctx(ctx: &mut BoardCtx<'_>, attacker_id: UnitId) {
    let Some(pos) = ctx
        .board
        .iter()
        .position(|u| u.id == attacker_id && u.health > 0)
    else {
        return;
    };
    if let Some(f) = hooks(ctx.board[pos].card_id).rally_board_ctx {
        f(ctx, pos);
    }
}

/// Notify board minions after the player Refreshes the Tavern (`after_player_refresh` hook,
/// `Timewarped Elise`).
pub fn on_after_player_refresh(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(
        state,
        |h| h.after_player_refresh,
        |s, idx, f| f(s, idx, pool, rng),
    );
}

/// Notify board minions after any minion is consumed (`after_consume` hook, `Timewarped Shivarra`).
pub fn on_after_consume(state: &mut TavernState, consumed: &Unit) {
    notify_tavern(state, |h| h.after_consume, |s, idx, f| {
        f(s, idx, consumed)
    });
}

/// Total Gold discount granted by board minions when buying `card` from the Tavern
/// (`board_buy_discount` hook: `Timewarped Future Fighter`, `Timewarped Concierge`).
pub fn board_buy_discount(state: &TavernState, card: &Unit) -> u32 {
    state
        .board
        .iter()
        .enumerate()
        .filter_map(|(idx, u)| hooks(u.card_id).board_buy_discount.map(|f| f(state, idx, card)))
        .sum()
}

/// Notify `friendly_attack_gained_buff` board observers and `hand_friendly_stat_gained` hand
/// observers after `board[target_idx]` gained stats in combat.
pub fn on_combat_unit_gained_stats(
    side: Side,
    board: &mut [Unit],
    hand: &mut [Unit],
    in_combat: bool,
    events: &mut Vec<Event>,
    target_idx: usize,
    gained_atk: bool,
) {
    if target_idx >= board.len() {
        return;
    }
    if gained_atk {
        let mut total_atk = 0i32;
        let mut total_hp = 0i32;
        for u in board.iter().filter(|u| u.health > 0) {
            if let Some(f) = hooks(u.card_id).friendly_attack_gained_buff {
                let (a, h) = f(u, &board[target_idx]);
                total_atk = total_atk.saturating_add(a);
                total_hp = total_hp.saturating_add(h);
            }
        }
        if total_atk != 0 || total_hp != 0 {
            buff_board_unit(
                side,
                board,
                target_idx,
                total_atk,
                total_hp,
                "Friendly Attack Gained",
                in_combat,
                events,
            );
        }
    }
    if hand
        .iter()
        .any(|h| hooks(h.card_id).hand_friendly_stat_gained.is_some())
    {
        let target_snapshot = board[target_idx].clone();
        for h in hand.iter_mut() {
            if let Some(f) = hooks(h.card_id).hand_friendly_stat_gained {
                f(h, &target_snapshot);
            }
        }
    }
}

// --- Zero-overhead Tavern stat-gain observer (`Timewarped Whelp Smuggler`, `Timewarped Astrogill`) ---

const STAT_OBS_ID_BASE: UnitId = 100_000;
const STAT_OBS_ID_LIMIT: UnitId = 200_000;

struct TavernStatObserver {
    /// `(temp_id, original_id, baseline_atk, baseline_hp)` for tracked board units.
    entries: Vec<(UnitId, UnitId, i32, i32)>,
    next_id: UnitId,
}

std::thread_local! {
    static TAVERN_STAT_OBS: std::cell::RefCell<Option<TavernStatObserver>> =
        const { std::cell::RefCell::new(None) };
}

fn has_tavern_stat_observers(state: &TavernState) -> bool {
    state
        .board
        .iter()
        .any(|u| hooks(u.card_id).friendly_attack_gained_buff.is_some())
        || state
            .hand
            .iter()
            .any(|h| hooks(h.card_id).hand_friendly_stat_gained.is_some())
}

fn init_tavern_stat_observer(state: &mut TavernState) -> TavernStatObserver {
    let mut entries = Vec::with_capacity(state.board.len() + 2);
    let mut next_id = STAT_OBS_ID_BASE;
    for u in &mut state.board {
        let orig = u.id;
        let tid = if (STAT_OBS_ID_BASE..STAT_OBS_ID_LIMIT).contains(&orig) {
            orig
        } else {
            let t = next_id;
            next_id += 1;
            u.id = t;
            t
        };
        entries.push((tid, orig, u.attack, u.health));
    }
    TavernStatObserver { entries, next_id }
}

/// Run `f` while observing board stat gains for `friendly_attack_gained_buff` and
/// `hand_friendly_stat_gained` hooks. Zero overhead when no such observer is present.
pub fn with_tavern_stat_observer<R>(
    state: &mut TavernState,
    f: impl FnOnce(&mut TavernState) -> R,
) -> R {
    let already_active = TAVERN_STAT_OBS.with(|cell| cell.borrow().is_some());
    if already_active || !has_tavern_stat_observers(state) {
        return f(state);
    }
    let obs = init_tavern_stat_observer(state);
    TAVERN_STAT_OBS.with(|cell| *cell.borrow_mut() = Some(obs));
    let out = f(state);
    flush_tavern_stat_gains(state);
    let obs = TAVERN_STAT_OBS.with(|cell| cell.borrow_mut().take());
    if let Some(obs) = obs {
        let restore = |u: &mut Unit| {
            if (STAT_OBS_ID_BASE..STAT_OBS_ID_LIMIT).contains(&u.id) {
                if let Some(&(_, orig, _, _)) = obs.entries.iter().find(|&&(tid, _, _, _)| tid == u.id) {
                    u.id = orig;
                } else {
                    u.id = 0;
                }
            }
        };
        for u in &mut state.board {
            restore(u);
        }
        for u in &mut state.hand {
            restore(u);
        }
        for u in &mut state.shop {
            restore(u);
        }
        for opts in state
            .discover_pending
            .iter_mut()
            .chain(&mut state.discover_queue)
        {
            for u in opts {
                restore(u);
            }
        }
    }
    out
}

/// Register a newly placed board unit at `state.board[pos]` with baseline `(base_atk, base_hp)`
/// so subsequent buffs (or its own Battlecry buff) trigger stat-gain observers.
pub fn register_tavern_board_unit(
    state: &mut TavernState,
    pos: usize,
    base_atk: i32,
    base_hp: i32,
) {
    if pos >= state.board.len() {
        return;
    }
    TAVERN_STAT_OBS.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(obs) = borrow.as_mut() else {
            return;
        };
        let u = &mut state.board[pos];
        if (STAT_OBS_ID_BASE..STAT_OBS_ID_LIMIT).contains(&u.id) {
            return;
        }
        let orig = u.id;
        let tid = obs.next_id;
        obs.next_id += 1;
        u.id = tid;
        obs.entries.push((tid, orig, base_atk, base_hp));
    });
}

/// Flush pending Tavern board stat gains to `friendly_attack_gained_buff` and
/// `hand_friendly_stat_gained` observers.
pub fn flush_tavern_stat_gains(state: &mut TavernState) {
    flush_tavern_stat_gains_mapped(state, None);
}

/// Like [`flush_tavern_stat_gains`], mapping temporary target `marker` id back to its tracked
/// unit id `orig` while a spell or Battlecry target is marked.
pub fn flush_tavern_stat_gains_mapped(
    state: &mut TavernState,
    marker_map: Option<(UnitId, UnitId)>,
) {
    let is_active = TAVERN_STAT_OBS.with(|cell| cell.borrow().is_some());
    if !is_active {
        return;
    }
    let mut triggered: Vec<(usize, bool)> = Vec::new();
    TAVERN_STAT_OBS.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(obs) = borrow.as_mut() else {
            return;
        };
        for (idx, u) in state.board.iter_mut().enumerate() {
            let lookup_id = match marker_map {
                Some((marker, orig)) if u.id == marker => orig,
                _ => u.id,
            };
            if let Some(entry) = obs.entries.iter_mut().find(|e| e.0 == lookup_id) {
                let gained_atk = u.attack > entry.2;
                let gained_hp = u.health > entry.3;
                if gained_atk || gained_hp {
                    triggered.push((idx, gained_atk));
                }
                entry.2 = u.attack;
                entry.3 = u.health;
            } else if u.id == 0 {
                let tid = obs.next_id;
                obs.next_id += 1;
                u.id = tid;
                obs.entries.push((tid, 0, u.attack, u.health));
            }
        }
    });
    if triggered.is_empty() {
        return;
    }
    for (idx, gained_atk) in triggered {
        if idx >= state.board.len() {
            continue;
        }
        if gained_atk {
            let mut total_atk = 0i32;
            let mut total_hp = 0i32;
            for u in &state.board {
                if let Some(f) = hooks(u.card_id).friendly_attack_gained_buff {
                    let (a, h) = f(u, &state.board[idx]);
                    total_atk = total_atk.saturating_add(a);
                    total_hp = total_hp.saturating_add(h);
                }
            }
            if total_atk != 0 || total_hp != 0 {
                state.board[idx].add_stats(total_atk, total_hp);
                let u = &state.board[idx];
                let lookup_id = match marker_map {
                    Some((marker, orig)) if u.id == marker => orig,
                    _ => u.id,
                };
                TAVERN_STAT_OBS.with(|cell| {
                    if let Some(obs) = cell.borrow_mut().as_mut() {
                        if let Some(entry) = obs.entries.iter_mut().find(|e| e.0 == lookup_id) {
                            entry.2 = u.attack;
                            entry.3 = u.health;
                        }
                    }
                });
            }
        }
        if state
            .hand
            .iter()
            .any(|h| hooks(h.card_id).hand_friendly_stat_gained.is_some())
        {
            let target_snapshot = state.board[idx].clone();
            for h in &mut state.hand {
                if let Some(f) = hooks(h.card_id).hand_friendly_stat_gained {
                    f(h, &target_snapshot);
                }
            }
        }
    }
}

/// Notify living friendly minions that `excess` could not be summoned because the board was full.
pub fn on_excess_summon(ctx: &mut BoardCtx<'_>, excess: &Unit) {
    notify_board(ctx, |h| h.excess_summon, |c, idx, f| f(c, idx, excess));
}

/// Notify living friendly minions that a card was added to hand during combat.
pub fn on_combat_card_added_to_hand(ctx: &mut BoardCtx<'_>) {
    notify_board(
        ctx,
        |h| h.combat_card_added_to_hand,
        |c, idx, f| f(c, idx),
    );
}

/// Notify friendly minions in the Tavern that `state.board[target_idx]` gained a Bonus Keyword.
pub fn on_bonus_keyword_gained(
    state: &mut TavernState,
    target_idx: usize,
    kw: Keyword,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if !BONUS_KEYWORDS.contains(&kw) {
        return;
    }
    notify_tavern(
        state,
        |h| h.bonus_keyword_gained,
        |s, idx, f| f(s, idx, target_idx, kw, pool, rng),
    );
}

/// Notify living friendly minions in combat that `ctx.board[target_idx]` gained a Bonus Keyword.
pub fn on_combat_bonus_keyword_gained(ctx: &mut BoardCtx<'_>, target_idx: usize, kw: Keyword) {
    if !BONUS_KEYWORDS.contains(&kw) {
        return;
    }
    notify_board(
        ctx,
        |h| h.combat_bonus_keyword_gained,
        |c, idx, f| f(c, idx, target_idx, kw),
    );
}

/// Grant `kw` (permanent or until next turn) to `state.board[target_idx]` and notify
/// `bonus_keyword_gained` observers if the unit did not already have it (and `kw` is a Bonus
/// Keyword). Returns `true` if the unit gained the keyword.
pub fn grant_board_keyword(
    state: &mut TavernState,
    target_idx: usize,
    kw: Keyword,
    temp: bool,
    pool: &mut CardPool,
    rng: &mut Rng,
) -> bool {
    if target_idx >= state.board.len() {
        return false;
    }
    let already = state.board[target_idx].has_keyword(kw);
    if temp {
        state.board[target_idx].apply_temp_keyword(kw);
    } else {
        state.board[target_idx].apply_keyword(kw, false);
    }
    if !already {
        on_bonus_keyword_gained(state, target_idx, kw, pool, rng);
        true
    } else {
        false
    }
}

/// Grant `kw` to `ctx.board[target_idx]` in combat and notify `combat_bonus_keyword_gained`
/// observers if the unit did not already have it. Returns `true` if the unit gained the keyword.
pub fn grant_combat_keyword(ctx: &mut BoardCtx<'_>, target_idx: usize, kw: Keyword) -> bool {
    if target_idx >= ctx.board.len() {
        return false;
    }
    let already = ctx.board[target_idx].has_keyword(kw);
    ctx.board[target_idx].apply_keyword(kw, false);
    if !already {
        on_combat_bonus_keyword_gained(ctx, target_idx, kw);
        true
    } else {
        false
    }
}

/// Notify a Tavern minion that survived combat (`after_combat_survived` hook).
pub fn on_after_combat_survived(state: &mut TavernState, board_idx: usize) {
    if board_idx < state.board.len() {
        if let Some(f) = hooks(state.board[board_idx].card_id).after_combat_survived {
            f(state, board_idx);
        }
    }
}

/// Returns `true` if `card_id`'s attacks also damage the enemies adjacent to the target
/// ([`CardFlags::CLEAVE`]).
pub fn cleaves_adjacent_enemies(card_id: CardId) -> bool {
    hooks(card_id).has(CardFlags::CLEAVE)
}

/// Returns `true` if `card_id` deals excess attack damage to the target's neighbour(s)
/// ([`CardFlags::EXCESS_DAMAGE_TO_NEIGHBORS`]).
pub fn deals_excess_damage_to_neighbors(card_id: CardId) -> bool {
    hooks(card_id).has(CardFlags::EXCESS_DAMAGE_TO_NEIGHBORS)
}

/// Bonus damage `attacker` deals to the highest-Health enemy after it attacks
/// (`after_attack_damage` hook; 0 = none).
pub fn after_attack_damage(attacker: &Unit) -> i32 {
    hooks(attacker.card_id)
        .after_attack_damage
        .map_or(0, |f| f(attacker))
}

/// Pop `board[idx]`'s Divine Shield, then notify the living units on `board` that carry a
/// `friendly_divine_shield_lost` hook.
pub fn pop_divine_shield(board: &mut [Unit], idx: usize, events: &mut Vec<Event>) {
    board[idx].divine_shield = false;
    events.push(Event::DivineShieldPopped {
        unit: board[idx].id,
    });
    for unit in board.iter_mut().filter(|u| u.health > 0) {
        if let Some(divine_shield_lost) = hooks(unit.card_id).friendly_divine_shield_lost {
            divine_shield_lost(unit);
        }
    }
}

/// Resolve a friendly minion's death for its side (Tavern or Combat): the dying card's own
/// `died` hook, then the surviving units' `friendly_death` hooks (e.g. Avenge), left to right.
pub fn on_friendly_death(ctx: &mut BoardCtx<'_>, dying: &Unit) {
    if let Some(died) = hooks(dying.card_id).died {
        died(dying, ctx.auras);
    }
    notify_board(ctx, |h| h.friendly_death, |c, idx, f| f(c, idx, dying));
}

/// One cast of a Tavern spell by a friendly minion in combat (`Runic Arcanist`, `Crimson
/// Vindicator`; `docs/combat.md` §2). It counts as the player casting a Tavern spell, in the order
/// of a cast in the Tavern: it counts toward `tavern_spells_cast`, then the `combat_spell_cast`
/// observers react (living friendly minions, left to right), then `effect`, the spell's effect,
/// resolves. It doesn't become the last Tavern spell cast (`last_tavern_spell_cast`), and the
/// `after_spell_cast` observers don't see it.
pub fn cast_tavern_spell_in_combat(
    ctx: &mut CombatCastCtx<'_>,
    effect: impl FnOnce(&mut CombatCastCtx<'_>),
) {
    ctx.auras.tavern_spells_cast += 1;
    ctx.auras.tavern_spells_cast_this_turn += 1;
    let observers: Vec<_> = ctx
        .board
        .iter()
        .filter(|u| u.health > 0)
        .filter_map(|u| hooks(u.card_id).combat_spell_cast.map(|f| (u.id, f)))
        .collect();
    for (id, f) in observers {
        if let Some(pos) = ctx.board.iter().position(|u| u.id == id && u.health > 0) {
            f(ctx, pos);
        }
    }
    effect(ctx);
}

/// Resolve a dying minion's `Deathrattle` hook (once; callers apply repeat multipliers). Each
/// trigger counts as a Deathrattle triggered, and the "wherever this is" auras are re-synchronized
/// right after it (logged as `Death Aura`), so the bonuses that count them (`Falling Sky Golem`)
/// apply at once, even when no minion dies (`Deathstrider`; `docs/combat.md` §1).
pub fn on_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let own = hooks(dying.card_id).deathrattle;
    // Deathrattles an effect gave it resolve after its own (`docs/heroes.md` §4), then its Dark
    // Gifts' (`docs/dark_gifts.md` §7.3).
    let extra = dying
        .extra_deathrattles
        .iter()
        .chain(dying.temp_extra_deathrattles.iter())
        .filter_map(|&card_id| hooks(card_id).deathrattle);
    let after_resolving = |ctx: &mut BoardCtx<'_>| {
        let before = stat_snapshot(ctx.board);
        sync_combat_auras(ctx.board, ctx.hand, ctx.auras);
        push_stat_changes(ctx.side, ctx.board, &before, "Death Aura", ctx.events);
    };
    for deathrattle in own.into_iter().chain(extra) {
        ctx.auras.deathrattles_triggered += 1;
        deathrattle(dying, ctx);
        after_resolving(ctx);
    }
    for gift in &dying.dark_gifts {
        if let Some(deathrattle) = hooks(gift.card_id).gift_deathrattle {
            ctx.auras.deathrattles_triggered += 1;
            deathrattle(dying, gift, ctx);
            after_resolving(ctx);
        }
    }
}

/// `true` if `unit` has a Deathrattle: its card's, one an effect gave it, or a Dark Gift's.
pub fn has_deathrattle(unit: &Unit) -> bool {
    is_deathrattle_minion(unit.card_id)
        || !unit.extra_deathrattles.is_empty()
        || crate::dark_gifts::has_deathrattle(unit)
}

/// `true` if `unit` has a Rally: its card's or a Dark Gift's (`docs/dark_gifts.md` §6).
pub fn has_rally(unit: &Unit) -> bool {
    is_rally_minion(unit.card_id) || crate::dark_gifts::has_rally(unit)
}

/// Resolve effects that trigger after a round of combat deaths resolved for one side (player
/// effects that fill open board slots, `player_combat_space`).
pub fn after_combat_deaths(ctx: &mut BoardCtx<'_>) {
    crate::heroes::combat_space(ctx);
    effects::combat_space(ctx);
}

/// Synchronize dynamic combat/player auras across `board` and `hand` after deaths resolve.
pub fn sync_combat_auras(board: &mut [Unit], hand: &mut [Unit], auras: &PlayerAuras) {
    for u in board.iter_mut() {
        sync_board_unit_auras(u, auras);
    }
    for h in hand.iter_mut() {
        sync_unit_auras(h, auras);
    }
}

/// `(id, attack, health)` of every unit on `board`, for [`push_stat_changes`].
pub fn stat_snapshot(board: &[Unit]) -> Vec<(UnitId, i32, i32)> {
    board.iter().map(|u| (u.id, u.attack, u.health)).collect()
}

/// Emit a `StatBuff` event (logged with `reason`) for every unit on `board` whose stats differ
/// from `before`, a [`stat_snapshot`] of the same board (compared slot by slot).
pub fn push_stat_changes(
    side: Side,
    board: &[Unit],
    before: &[(UnitId, i32, i32)],
    reason: &'static str,
    events: &mut Vec<Event>,
) {
    for (u, &(id, old_atk, old_hp)) in board.iter().zip(before) {
        if u.attack != old_atk || u.health != old_hp {
            events.push(Event::StatBuff {
                side,
                unit: id,
                atk_delta: u.attack - old_atk,
                hp_delta: u.health - old_hp,
                attack: u.attack,
                health: u.health,
                reason,
            });
        }
    }
}

/// Permanently give `tavern_unit` the stats (times `mult`) and Bonus Keywords its combat copy
/// gained in combat (`pre` / `post`: the combat copy before and after combat).
pub fn keep_combat_gains(pre: &Unit, post: &Unit, tavern_unit: &mut Unit, mult: i32) {
    let atk_gain = (post.attack - pre.attack).max(0) * mult;
    let hp_gain = (post.max_health - pre.health).max(0) * mult;
    if atk_gain > 0 || hp_gain > 0 {
        tavern_unit.add_stats(atk_gain, hp_gain);
    }
    for kw in BONUS_KEYWORDS {
        if post.has_keyword(kw) || (kw == Keyword::DivineShield && post.inherent_divine_shield) {
            tavern_unit.apply_keyword(kw, kw == Keyword::DivineShield);
        }
    }
    check_stat_thresholds(tavern_unit);
}

/// Apply post-combat persistence from a combat unit back to its Tavern counterpart: the card's
/// own `post_combat` hook, combat gains kept through `post_combat_keep_mult` /
/// `post_combat_neighbor_mult`, then permanent gains and improvements (`stacks`).
pub fn on_post_combat_unit(
    pre_board: &[Unit],
    idx: usize,
    post_combat_board: &[Unit],
    tavern_unit: &mut Unit,
) {
    let Some(pre_combat) = pre_board.get(idx) else {
        return;
    };
    // A minion that transformed into another card in combat (Duos `Sandy`) keeps nothing from it.
    if post_combat_board
        .iter()
        .any(|u| u.id == pre_combat.id && u.card_id != pre_combat.card_id)
    {
        return;
    }
    if let Some(post_combat) = hooks(tavern_unit.card_id).post_combat {
        post_combat(pre_combat, post_combat_board, tavern_unit);
    }
    let Some(post) = post_combat_board.iter().find(|u| u.id == pre_combat.id) else {
        return;
    };
    let self_mult = hooks(tavern_unit.card_id)
        .post_combat_keep_mult
        .map_or(0, |f| f(tavern_unit))
        .max(crate::dark_gifts::keep_combat_mult(tavern_unit));
    let neighbor_mult = [idx.checked_sub(1), Some(idx + 1)]
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let neighbor_mult = hooks(pre_board.get(n)?.card_id).post_combat_neighbor_mult?;
            Some(neighbor_mult(pre_board, n, idx))
        })
        .max()
        .unwrap_or(0);
    let board_mult = pre_board
        .iter()
        .enumerate()
        .filter_map(|(n, u)| {
            let f = hooks(u.card_id).post_combat_board_mult?;
            Some(f(pre_board, n, idx))
        })
        .max()
        .unwrap_or(0);
    let keep_mult = self_mult.max(neighbor_mult).max(board_mult);
    if keep_mult > 0 {
        // Positive combat stat gains were already scaled in combat (`combat_gain_mult`), so `post`
        // already holds the full kept total (`mult = 1` here).
        keep_combat_gains(pre_combat, post, tavern_unit, 1);
    } else if post.perm_atk_gained != 0 || post.perm_hp_gained != 0 {
        tavern_unit.add_stats(post.perm_atk_gained, post.perm_hp_gained);
    }
    if post.perm_blood_gems_gained > 0 {
        tavern_unit.blood_gems_played += post.perm_blood_gems_gained;
        tavern_unit.blood_gem_stats_applied.0 += post.perm_atk_gained;
        tavern_unit.blood_gem_stats_applied.1 += post.perm_hp_gained;
    }
    tavern_unit.stacks = post.stacks;
}

/// After combat, once the combat results are back in the Tavern: the player effects'
/// `player_after_combat` hooks.
pub fn on_player_after_combat(state: &mut TavernState, result: CombatResult) {
    effects::after_combat(state, result);
}

/// The price of a minion in the Tavern, given `price` so far: the player effects'
/// `player_minion_cost` hooks (`docs/darkmoon_prizes.md` §4.1).
pub fn player_minion_cost(auras: &PlayerAuras, price: u32) -> u32 {
    effects::minion_cost(auras, price)
}

/// The price of a spell in the Tavern, given `cost` so far: the player effects'
/// `player_spell_cost` hooks.
pub fn player_spell_cost(auras: &PlayerAuras, cost: u32) -> u32 {
    effects::spell_cost(auras, cost)
}

/// The minions a rolled shop holds, given `slots` so far: the player effects'
/// `player_shop_slots` hooks.
pub fn player_shop_slots(state: &TavernState, slots: usize) -> usize {
    effects::shop_slots(state, slots)
}

/// The player ends their turn: the player effects' `player_end_turn` hooks.
pub fn on_player_end_turn(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    effects::end_turn(state, pool, rng);
}

/// `true` if the player effect `effect` acts at Start of Combat (its card has a
/// `player_start_of_combat` or `player_combat_space` hook): a "next combat" effect such as
/// `Upper Hand`.
pub fn is_start_of_combat_effect(effect: &PlayerEffect) -> bool {
    effects::acts_at_start_of_combat(effect)
}

// ---------------------------------------------------------------------------
// Duos: Passes and the teammate (`docs/duos_tavern.md` §5.6, §7)
// ---------------------------------------------------------------------------

/// `card` is being Passed to the teammate: its own `passed` hook ("After this is Passed").
pub fn on_passed(card: &mut Unit) {
    if let Some(passed) = hooks(card.card_id).passed {
        passed(card);
    }
}

/// The player Passed `passed`: their `after_pass` observers, left to right.
pub fn after_pass(state: &mut TavernState, passed: &Unit, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(
        state,
        |h| h.after_pass,
        |s, idx, f| f(s, idx, passed, pool, rng),
    );
}

/// The player's team Passed a card (either teammate): their `after_team_pass` observers, left to
/// right.
pub fn after_team_pass(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    notify_tavern(
        state,
        |h| h.after_team_pass,
        |s, idx, f| f(s, idx, pool, rng),
    );
}

/// The player's teammate sold `sold`: the player's `after_teammate_sell` observers, left to
/// right (`state` is the player's Tavern, not the seller's).
pub fn after_teammate_sell(
    state: &mut TavernState,
    sold: &Unit,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    notify_tavern(
        state,
        |h| h.after_teammate_sell,
        |s, idx, f| f(s, idx, sold, pool, rng),
    );
}

/// A card Passes the friendly minion `state.board[pos]` (`Well Wishes`, `Portal in a Crystal`;
/// `docs/duos_tavern.md` §8.3): it leaves the board, without going back to the pool, and is
/// Passed with its stats (a `Pass` gift).
pub fn pass_board_minion(state: &mut TavernState, pos: usize) {
    if pos >= state.board.len() {
        return;
    }
    let minion = state.board.remove(pos);
    sync_board_spell_auras(&state.board, &mut state.auras);
    state.auras.give_teammate(TeammateGift::Pass(minion));
}

/// A card Passes the minion `state.shop[idx]` in the Tavern (`Portal in a Fountain`;
/// `docs/duos_tavern.md` §8.3): it leaves the shop, without going back to the pool, and is
/// Passed with its stats (a `Pass` gift).
pub fn pass_shop_minion(state: &mut TavernState, idx: usize) {
    if state.minion(MinionSlot::Shop(idx)).is_none() {
        return;
    }
    let minion = state.shop.remove(idx);
    state.auras.give_teammate(TeammateGift::Pass(minion));
}

/// The `Effect` gift of the card `card_id` reaches `state`'s Tavern with `amount` (its
/// `teammate_gift` hook; `docs/duos_tavern.md` §7.2). Returns the cards `state`'s player gets.
pub fn apply_teammate_gift(
    state: &mut TavernState,
    card_id: CardId,
    amount: i32,
    rng: &mut Rng,
) -> Vec<Unit> {
    match hooks(card_id).teammate_gift {
        Some(gift) => gift(state, amount, rng),
        None => Vec::new(),
    }
}

/// The `Effect` gift of the card `card_id` reaches the teammate's `warband` in a Duos combat
/// with `amount` (its `teammate_combat_gift` hook; `docs/duos.md` §2). Returns `false`, doing
/// nothing, if the card has no such hook: the gift waits for the teammate's Tavern.
pub fn apply_teammate_combat_gift(
    warband: &mut TeammateWarband<'_>,
    card_id: CardId,
    amount: i32,
    rng: &mut Rng,
) -> bool {
    match hooks(card_id).teammate_combat_gift {
        Some(gift) => {
            gift(warband, amount, rng);
            true
        }
        None => false,
    }
}
