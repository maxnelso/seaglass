//! Timewarped Tavern Dragon and Elemental minions (Batch 4, Patch 37.2).
//!
//! Implemented (26 of 27):
//! - Minor: `Timewarped Avalanche Caller`, `Timewarped Greenskeeper`, `Timewarped Lubber`,
//!   `Timewarped Outpourer`, `Timewarped Ragnaros`, `Timewarped Reverber Drake`,
//!   `Timewarped Sellemental`, `Timewarped Snow Elemental`, `Timewarped Traverser`,
//!   `Timewarped Vaelastrasz`, `Timewarped Whelp Smuggler`.
//! - Major: `Timewarped Behemoth`, `Timewarped Centurion`, `Timewarped Engineer`,
//!   `Timewarped Future Fighter`, `Timewarped Molten Rock`, `Timewarped Mount`,
//!   `Timewarped Murozond`, `Timewarped Nomi`, `Timewarped Poet`, `Timewarped Prismscale`,
//!   `Timewarped Sea Glass`, `Timewarped Stormcloud`, `Timewarped Substrate`,
//!   `Timewarped Thunder Knight`, `Timewarped Trumpeter`.
//!
//! Deferred (1 of 27 — Spellcraft outside Duos, `docs/deferred.md`):
//! - `Timewarped Summoner` (`127830`): Spellcraft transforming Tavern minions into target's type
//!   keeping Tiers.

use crate::cards::{
    self, minions, spells, tokens, ActivateTargetKind, BoardCtx, CardFlags, CardTemplate, Passive,
    Played, RallyCtx,
};
use crate::events::Event;
use crate::model::{
    CardId, EffectDuration, PlayerEffect, Tribe, Unit, UnitId, BONUS_KEYWORDS,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState, MAX_SHOP_SIZE};

// ---- Minor Timewarp ----
pub const TIMEWARPED_AVALANCHE_CALLER: CardId = 135_962;
pub const TIMEWARPED_GREENSKEEPER: CardId = 126_524;
pub const TIMEWARPED_LUBBER: CardId = 126_756;
pub const TIMEWARPED_OUTPOURER: CardId = 135_960;
pub const TIMEWARPED_RAGNAROS: CardId = 127_246;
pub const TIMEWARPED_REVERBER_DRAKE: CardId = 136_445;
pub const TIMEWARPED_SELLEMENTAL: CardId = 126_757;
pub const TIMEWARPED_SNOW_ELEMENTAL: CardId = 127_727;
pub const TIMEWARPED_TRAVERSER: CardId = 136_447;
pub const TIMEWARPED_VAELASTRASZ: CardId = 127_725;
pub const TIMEWARPED_WHELP_SMUGGLER: CardId = 126_754;

// ---- Major Timewarp ----
pub const TIMEWARPED_BEHEMOTH: CardId = 127_710;
pub const TIMEWARPED_CENTURION: CardId = 127_293;
pub const TIMEWARPED_ENGINEER: CardId = 136_407;
pub const TIMEWARPED_FUTURE_FIGHTER: CardId = 136_409;
pub const TIMEWARPED_MOLTEN_ROCK: CardId = 126_285;
pub const TIMEWARPED_MOUNT: CardId = 136_405;
pub const TIMEWARPED_MUROZOND: CardId = 136_067;
pub const TIMEWARPED_NOMI: CardId = 126_514;
pub const TIMEWARPED_POET: CardId = 127_441;
pub const TIMEWARPED_PRISMSCALE: CardId = 126_565;
pub const TIMEWARPED_SEA_GLASS: CardId = 127_167;
pub const TIMEWARPED_STORMCLOUD: CardId = 126_568;
pub const TIMEWARPED_SUBSTRATE: CardId = 127_647;
pub const TIMEWARPED_THUNDER_KNIGHT: CardId = 135_896;
pub const TIMEWARPED_TRUMPETER: CardId = 129_101;

/// Sentinel id used transiently to re-locate `Timewarped Avalanche Caller` after `sell_minion`.
const AVALANCHE_SELF_MARKER: UnitId = UnitId::MAX - 10;

pub fn templates() -> Vec<CardTemplate> {
    vec![
        // ---- Minor Timewarp ----
        super::base(TIMEWARPED_AVALANCHE_CALLER)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(avalanche_caller_activate),
        super::base(TIMEWARPED_GREENSKEEPER).on_rally_board_ctx(greenskeeper_rally),
        super::base(TIMEWARPED_LUBBER)
            .with_spell_aura(2, 2)
            .on_play_or_magnetize(|state, _| ensure_effect(state, TIMEWARPED_LUBBER))
            .on_turn_start(|state, _, _, _| ensure_effect(state, TIMEWARPED_LUBBER))
            .on_after_action(|state, _, _, _| ensure_effect(state, TIMEWARPED_LUBBER))
            .on_sell(|state, _, _, _| prune_effect_if_absent(state, TIMEWARPED_LUBBER))
            .on_player_after_refresh(lubber_after_refresh),
        super::base(TIMEWARPED_OUTPOURER).on_after_friendly_play(outpourer_after_play),
        super::base(TIMEWARPED_RAGNAROS).on_start_of_combat(ragnaros_start_of_combat),
        super::base(TIMEWARPED_REVERBER_DRAKE)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(reverber_drake_activate),
        super::base(TIMEWARPED_SELLEMENTAL).on_end_of_turn(sellemental_end_of_turn),
        super::base(TIMEWARPED_SNOW_ELEMENTAL)
            .on_play_or_magnetize(|state, _| ensure_effect(state, TIMEWARPED_SNOW_ELEMENTAL))
            .on_turn_start(|state, _, _, _| ensure_effect(state, TIMEWARPED_SNOW_ELEMENTAL))
            .on_after_action(|state, _, _, _| ensure_effect(state, TIMEWARPED_SNOW_ELEMENTAL))
            .on_sell(|state, _, _, _| prune_effect_if_absent(state, TIMEWARPED_SNOW_ELEMENTAL))
            .on_player_after_refresh(snow_elemental_after_refresh),
        super::base(TIMEWARPED_TRAVERSER).on_end_of_turn(traverser_end_of_turn),
        super::base(TIMEWARPED_VAELASTRASZ).on_rally(vaelastrasz_rally),
        super::base(TIMEWARPED_WHELP_SMUGGLER)
            .on_friendly_attack_gained_buff(whelp_smuggler_attack_gained),
        // ---- Major Timewarp ----
        super::base(TIMEWARPED_BEHEMOTH).on_after_buy(behemoth_after_buy),
        super::base(TIMEWARPED_CENTURION)
            .on_reset_turn_charges(|u| u.charges = 3)
            .on_spell_cast(centurion_spell_cast),
        super::base(TIMEWARPED_ENGINEER).on_activate(engineer_activate),
        super::base(TIMEWARPED_FUTURE_FIGHTER).on_board_buy_discount(future_fighter_buy_discount),
        super::base(TIMEWARPED_MOLTEN_ROCK).on_after_friendly_play(molten_rock_after_play),
        super::base(TIMEWARPED_MOUNT)
            .on_battlecry(mount_battlecry)
            .on_deathrattle(mount_deathrattle)
            .on_rally(mount_rally),
        super::base(TIMEWARPED_MUROZOND).on_activate(murozond_activate),
        super::base(TIMEWARPED_NOMI).on_after_friendly_play(nomi_after_play),
        super::base(TIMEWARPED_POET).on_post_combat_board_mult(poet_board_mult),
        super::base(TIMEWARPED_PRISMSCALE).on_end_of_turn(prismscale_end_of_turn),
        super::base(TIMEWARPED_SEA_GLASS)
            .on_reset_turn_charges(|u| u.charges = 2)
            .on_combat_start(|u| u.charges = 2)
            .on_rally(sea_glass_rally),
        super::base(TIMEWARPED_STORMCLOUD)
            .with_flags(CardFlags::AVENGE)
            .on_deathrattle(stormcloud_deathrattle)
            .on_friendly_death(stormcloud_friendly_death),
        super::base(TIMEWARPED_SUBSTRATE).on_end_of_turn(substrate_end_of_turn),
        super::base(TIMEWARPED_THUNDER_KNIGHT)
            .on_battlecry(thunder_knight_battlecry)
            .on_deathrattle(thunder_knight_deathrattle),
        super::base(TIMEWARPED_TRUMPETER).on_after_friendly_sell(trumpeter_after_sell),
    ]
}

// ---- Shared helpers ----

fn ensure_effect(state: &mut TavernState, card_id: CardId) {
    if state.auras.effect_stacks(card_id) == 0 {
        state.auras.add_effect(card_id, 1, EffectDuration::Game);
    }
}

fn prune_effect_if_absent(state: &mut TavernState, card_id: CardId) {
    if !state.board.iter().any(|u| u.card_id == card_id) {
        state.auras.effects.retain(|e| e.card_id != card_id);
    }
}

fn board_multiplier_sum(state: &TavernState, card_id: CardId) -> usize {
    state
        .board
        .iter()
        .filter(|u| u.card_id == card_id)
        .map(|u| u.golden_mult() as usize)
        .sum()
}

fn draw_random_tribe_template(
    auras: &crate::model::PlayerAuras,
    tribe: Tribe,
    max_tier: u32,
    rng: &mut Rng,
) -> Option<Unit> {
    let mut cands: Vec<&CardTemplate> = cards::game_templates(auras)
        .iter()
        .filter(|t| t.tavern_tier <= max_tier && t.tribe.matches(tribe))
        .collect();
    if cands.is_empty() {
        cands = cards::game_templates(auras)
            .iter()
            .filter(|t| t.tavern_tier <= 6 && t.tribe.matches(tribe))
            .collect();
    }
    if cands.is_empty() {
        return None;
    }
    let idx = if cands.len() == 1 {
        0
    } else {
        rng.below(cands.len())
    };
    let mut u = cands[idx].instantiate();
    u.not_from_pool = true;
    Some(u)
}

// ---- Minor Timewarp implementations ----

/// `Timewarped Avalanche Caller`: Activate (0): Sell a friendly minion to gain its Bonus Keywords
/// and stats (`double` its stats if Golden).
fn avalanche_caller_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if source_pos >= state.board.len() || t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let old_id = std::mem::replace(&mut state.board[source_pos].id, AVALANCHE_SELF_MARKER);
    let sold = state.sell_minion(t_pos, pool, rng);
    let Some(self_idx) = state
        .board
        .iter()
        .position(|u| u.id == AVALANCHE_SELF_MARKER)
    else {
        return;
    };
    state.board[self_idx].id = old_id;
    let mult = state.board[self_idx].golden_mult();
    state.board[self_idx].add_stats(sold.attack * mult, sold.health * mult);
    for kw in BONUS_KEYWORDS {
        if sold.has_keyword(kw) {
            cards::grant_board_keyword(state, self_idx, kw, false, pool, rng);
        }
    }
}

/// `Timewarped Lubber`: The Tavern always offers 1 (`2` if Golden) extra Tavern spell.
fn lubber_after_refresh(state: &mut TavernState, effect: &mut PlayerEffect, rng: &mut Rng) {
    let extra = board_multiplier_sum(state, TIMEWARPED_LUBBER);
    if extra == 0 {
        effect.stacks = 0;
        return;
    }
    for _ in 0..extra {
        if state.shop.len() >= MAX_SHOP_SIZE {
            break;
        }
        let spell = spells::draw_shop_spell(state.tavern_tier, state.auras.duos_game, rng);
        state.shop.push(spell);
    }
}

/// `Timewarped Outpourer`: Whenever you play an Elemental, cast a (`2` if Golden) random
/// Elemental Invocation(s) on it.
fn outpourer_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if !played.from_hand || !played.tribe.matches(Tribe::Elemental) {
        return;
    }
    let count = state.board[self_idx].golden_mult();
    let target_pos = played.board_pos;
    for _ in 0..count {
        if target_pos >= state.board.len() {
            break;
        }
        let spell = spells::draw_random_elemental_invocation(rng);
        spells::cast_spell_by_effect(state, spell, MinionSlot::Board(target_pos), pool, rng);
    }
}

/// `Timewarped Reverber Drake`: Activate (0): Cast `Echoing Roar` on this and another friendly
/// minion (`twice` if Golden).
fn reverber_drake_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if source_pos >= state.board.len() || t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let times = state.board[source_pos].golden_mult();
    for _ in 0..times {
        if source_pos < state.board.len() {
            spells::cast_spell_by_effect(
                state,
                spells::make_echoing_roar(),
                MinionSlot::Board(source_pos),
                pool,
                rng,
            );
        }
        if t_pos < state.board.len() {
            spells::cast_spell_by_effect(
                state,
                spells::make_echoing_roar(),
                MinionSlot::Board(t_pos),
                pool,
                rng,
            );
        }
    }
}

/// `Timewarped Sellemental`: At the end of your turn, get a (`2` if Golden) `Sellemental`(s).
fn sellemental_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        if state.hand.len() >= 10 {
            break;
        }
        let mut s = minions::sellemental::template().instantiate();
        s.not_from_pool = true;
        state.apply_global_unit_auras(&mut s);
        state.add_to_hand(s);
    }
}

/// `Timewarped Snow Elemental`: The Tavern offers an (`2` if Golden) extra Frozen Elemental(s)
/// whenever it is Refreshed.
fn snow_elemental_after_refresh(state: &mut TavernState, effect: &mut PlayerEffect, rng: &mut Rng) {
    let extra = board_multiplier_sum(state, TIMEWARPED_SNOW_ELEMENTAL);
    if extra == 0 {
        effect.stacks = 0;
        return;
    }
    for _ in 0..extra {
        if state.shop.len() >= MAX_SHOP_SIZE {
            break;
        }
        let Some(mut elem) =
            draw_random_tribe_template(&state.auras, Tribe::Elemental, state.tavern_tier, rng)
        else {
            break;
        };
        elem.frozen = true;
        state.apply_shop_auras(&mut elem);
        state.shop.push(elem);
    }
}

/// `Timewarped Traverser`: At the end of your turn, get a (`2` if Golden) random Chromadrake(s)
/// and trigger its/their Battlecry(ies).
fn traverser_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        let cid = tokens::CHROMADRAKE_IDS[rng.below(tokens::CHROMADRAKE_IDS.len())];
        let mut drake = tokens::make_chromadrake(cid, false);
        drake.not_from_pool = true;
        state.apply_global_unit_auras(&mut drake);
        state.add_to_hand(drake.clone());
        cards::on_play_battlecry(state, &mut drake, self_idx, pool, rng);
    }
}

/// `Timewarped Vaelastrasz`: Rally: Get a (`2` if Golden) random Dragon(s).
fn vaelastrasz_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let count = if ctx.is_golden { 2 } else { 1 };
    for _ in 0..count {
        if let Some(mut dragon) = draw_random_tribe_template(ctx.auras, Tribe::Dragon, 6, ctx.rng) {
            cards::sync_unit_auras(&mut dragon, ctx.auras);
            ctx.generated_hand.push(dragon);
        }
    }
    Vec::new()
}

// ---- Major Timewarp implementations ----

/// `Timewarped Behemoth`: Taunt. After you buy an Elemental, gain its stats (`double` if Golden).
fn behemoth_after_buy(
    state: &mut TavernState,
    self_idx: usize,
    bought: &Unit,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if bought.is_spell || !bought.tribe.matches(Tribe::Elemental) {
        return;
    }
    let mult = state.board[self_idx].golden_mult();
    state.board[self_idx].add_stats(bought.attack * mult, bought.health * mult);
}

/// `Timewarped Centurion`: After you cast a Tavern spell, get an (`2` if Golden) extra copy(ies)
/// of it. (3 times per turn.)
fn centurion_spell_cast(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    if state.board[self_idx].charges == 0 {
        return;
    }
    let Some(spell_id) = state.auras.last_tavern_spell_cast else {
        return;
    };
    let Some(copy) = spells::spell_by_id(spell_id) else {
        return;
    };
    state.board[self_idx].charges -= 1;
    let copies = state.board[self_idx].golden_mult();
    for _ in 0..copies {
        state.add_to_hand(copy.clone());
    }
}

/// `Timewarped Engineer`: Activate (3): Trigger all friendly end of turn effects (`twice` if
/// Golden).
fn engineer_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if source_pos >= state.board.len() {
        return;
    }
    let mult = state.board[source_pos].golden_mult() as u32;
    let repeats = mult * cards::end_of_turn_repeats(state);
    cards::on_end_turn(state, repeats, pool, rng);
    crate::dark_gifts::on_end_of_turn(state, repeats, pool, rng);
}

/// `Timewarped Molten Rock`: After you play an Elemental, gain +1/+1 (`+2/+2` if Golden) and
/// improve this.
fn molten_rock_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.from_hand || !played.tribe.matches(Tribe::Elemental) {
        return;
    }
    let unit = &mut state.board[self_idx];
    let mult = unit.golden_mult();
    let gain = (1 + unit.stacks) * mult;
    unit.add_stats(gain, gain);
    unit.stacks += 1;
}

/// `Timewarped Mount`: Battlecry, Deathrattle, and Rally: Get a (`2` if Golden) `Dragonstorm`(s).
fn mount_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    _: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::make_dragonstorm());
    }
}

fn mount_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(spells::make_dragonstorm());
    }
}

fn mount_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let count = if ctx.is_golden { 2 } else { 1 };
    for _ in 0..count {
        ctx.generated_hand.push(spells::make_dragonstorm());
    }
    Vec::new()
}

/// `Timewarped Murozond`: Activate (0): Discover a (`two` if Golden) 2-Cost card(s) from the
/// Major Timewarp.
fn murozond_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    if source_pos >= state.board.len() {
        return;
    }
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        let opts = crate::timewarp::draw_discover_matching(
            state,
            3,
            |c| c.major && c.chronum_cost == 2 && !c.casts_when_bought,
            rng,
        );
        state.push_discover(opts);
    }
}

/// `Timewarped Nomi`: After you play an Elemental, give minions in the Tavern +5/+5 (`+10/+10`
/// if Golden) this game.
fn nomi_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.from_hand || !played.tribe.matches(Tribe::Elemental) {
        return;
    }
    let delta = 5 * state.board[self_idx].golden_mult();
    state.auras.tavern_all_atk += delta;
    state.auras.tavern_all_hp += delta;
    for s in &mut state.shop {
        if !s.is_spell {
            s.add_stats(delta, delta);
        }
    }
}

/// `Timewarped Prismscale`: At the end of your turn, cast `Azerite Empowerment` twice (`four`
/// times if Golden).
fn prismscale_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let casts = 2 * state.board[self_idx].golden_mult();
    for _ in 0..casts {
        if let Some(spell) = spells::spell_by_id(spells::SPELL_AZERITE_EMPOWERMENT) {
            spells::cast_spell_by_effect(state, spell, MinionSlot::Board(0), pool, rng);
        }
    }
}

/// `Timewarped Sea Glass`: Divine Shield. Rally: Double (`Triple` if Golden) this minion's stats.
/// (2 times per combat.)
fn sea_glass_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    if ctx.board[ctx.attacker_pos].charges == 0 {
        return Vec::new();
    }
    ctx.board[ctx.attacker_pos].charges -= 1;
    let cur_atk = ctx.board[ctx.attacker_pos].attack.max(0);
    let cur_hp = ctx.board[ctx.attacker_pos].health.max(0);
    let add_mult = if ctx.is_golden { 2 } else { 1 };
    cards::buff_board_unit_quiet(
        ctx.board,
        ctx.attacker_pos,
        cur_atk.saturating_mul(add_mult),
        cur_hp.saturating_mul(add_mult),
        ctx.in_combat,
    );
    Vec::new()
}

/// `Timewarped Stormcloud`: Deathrattle and Avenge (3): Get a (`2` if Golden) `Tavern Tempest`(s).
fn stormcloud_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        let mut tempest = minions::tavern_tempest::template().instantiate();
        tempest.not_from_pool = true;
        ctx.add_to_hand(tempest);
    }
}

fn stormcloud_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(3) {
        return;
    }
    let count = ctx.board[self_idx].golden_mult();
    for _ in 0..count {
        let mut tempest = minions::tavern_tempest::template().instantiate();
        tempest.not_from_pool = true;
        ctx.add_to_hand(tempest);
    }
}

/// `Timewarped Substrate`: Divine Shield. At the end of your turn, get a (`2` if Golden)
/// `Temperature Shift`(s).
fn substrate_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        if let Some(spell) = spells::spell_by_id(spells::SPELL_TEMPERATURE_SHIFT) {
            state.add_to_hand(spell);
        }
    }
}

/// `Timewarped Thunder Knight`: Battlecry and Deathrattle: Get a (`2` copies of if Golden)
/// `Command the Elements`.
fn thunder_knight_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    _: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    for _ in 0..unit.golden_mult() {
        state.add_to_hand(spells::make_command_the_elements());
    }
}

fn thunder_knight_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        ctx.add_to_hand(spells::make_command_the_elements());
    }
}

/// `Timewarped Trumpeter`: After you sell 5 Elementals, get a (`two` if Golden) random
/// Elemental(s). (5 left!)
fn trumpeter_after_sell(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(sold) = state.sold_this_step.last() else {
        return;
    };
    if !sold.tribe.matches(Tribe::Elemental) {
        return;
    }
    state.board[self_idx].counter += 1;
    if state.board[self_idx].counter < 5 {
        return;
    }
    state.board[self_idx].counter -= 5;
    let count = state.board[self_idx].golden_mult();
    for _ in 0..count {
        if state.hand.len() >= 10 {
            break;
        }
        let drawn = pool
            .draw_by_tribe(Tribe::Elemental, None, state.tavern_tier, rng)
            .or_else(|| {
                draw_random_tribe_template(&state.auras, Tribe::Elemental, state.tavern_tier, rng)
            });
        if let Some(mut elem) = drawn {
            state.apply_global_unit_auras(&mut elem);
            state.add_to_hand(elem);
        }
    }
}

/// `Timewarped Greenskeeper`: Rally: Trigger your right-most Battlecry and Deathrattle (twice if
/// Golden).
fn greenskeeper_rally(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let source_id = ctx.board[self_idx].id;
    let repeats = ctx.board[self_idx].golden_mult();
    let bc_id = ctx
        .board
        .iter()
        .rev()
        .find(|u| u.health > 0 && cards::hooks(u.card_id).battlecry.is_some())
        .map(|u| u.id);
    let dr_id = ctx
        .board
        .iter()
        .rev()
        .find(|u| {
            u.health > 0 && (cards::has_deathrattle(u) || !u.temp_extra_deathrattles.is_empty())
        })
        .map(|u| u.id);

    let mut pool = bc_id.map(|_| CardPool::new(cards::game_templates(ctx.auras).to_vec()));

    for _ in 0..repeats {
        if let (Some(target_bc), Some(pool)) = (bc_id, pool.as_mut()) {
            if let Some(bc_pos) = ctx
                .board
                .iter()
                .position(|u| u.id == target_bc && u.health > 0)
            {
                let before_stats: Vec<(UnitId, i32, i32)> =
                    ctx.board.iter().map(|u| (u.id, u.attack, u.health)).collect();

                let mut tmp = TavernState::new();
                tmp.tavern_tier = ctx.hero_tier.max(1);
                tmp.triples_deferred = true;
                tmp.board = ctx.board.clone();
                tmp.auras = ctx.auras.clone();

                cards::trigger_board_battlecry(&mut tmp, bc_pos, pool, ctx.rng);

                while let Some(opts) = tmp.discover_pending.take() {
                    if !opts.is_empty() {
                        let pick = if opts.len() == 1 {
                            0
                        } else {
                            ctx.rng.below(opts.len())
                        };
                        let chosen = opts[pick].clone();
                        if let Some(cb) = chosen.discover_callback {
                            if let Some(f) = cards::hooks(cb).choose {
                                f(&mut tmp, &chosen, pool, ctx.rng);
                            }
                        } else if cards::hooks(chosen.card_id).has(CardFlags::CHOOSE_ONE_OPTION) {
                            if let Some(f) = cards::hooks(chosen.card_id).choose {
                                f(&mut tmp, &chosen, pool, ctx.rng);
                            }
                        } else {
                            tmp.add_to_hand(chosen);
                        }
                    }
                    if tmp.discover_pending.is_none() && !tmp.discover_queue.is_empty() {
                        tmp.discover_pending = Some(tmp.discover_queue.remove(0));
                    }
                }

                *ctx.auras = tmp.auras;
                for u in &mut tmp.board {
                    if u.id == 0 {
                        if ctx.in_combat {
                            u.id = *ctx.next_id;
                            *ctx.next_id += 1;
                            if u.tribe.matches(Tribe::Beast) && *ctx.beast_bonus_atk != 0 {
                                u.add_stats(*ctx.beast_bonus_atk, 0);
                            }
                            ctx.events.push(Event::UnitSummoned {
                                side: ctx.side,
                                source: source_id,
                                unit: u.id,
                                name: u.name.clone(),
                                attack: u.attack,
                                health: u.health,
                                reason: "Timewarped Greenskeeper",
                            });
                        }
                    } else if let Some(&(_, old_atk, old_hp)) =
                        before_stats.iter().find(|&&(id, _, _)| id == u.id)
                    {
                        if u.attack != old_atk || u.health != old_hp {
                            ctx.events.push(Event::StatBuff {
                                side: ctx.side,
                                unit: u.id,
                                atk_delta: u.attack - old_atk,
                                hp_delta: u.health - old_hp,
                                attack: u.attack,
                                health: u.health,
                                reason: "Timewarped Greenskeeper",
                            });
                        }
                    }
                }

                let old_len = ctx.board.len();
                *ctx.board = tmp.board;
                if ctx.board.len() > old_len {
                    ctx.cursor = (ctx.cursor + ctx.board.len() - old_len).min(ctx.board.len());
                } else {
                    ctx.cursor = ctx.cursor.min(ctx.board.len());
                }

                for card in tmp.hand.into_iter().chain(tmp.waiting_for_hand) {
                    ctx.add_to_hand(card);
                }
            }
        }

        if let Some(target_dr) = dr_id {
            if let Some(dr_pos) = ctx
                .board
                .iter()
                .position(|u| u.id == target_dr && u.health > 0)
            {
                let dr_unit = ctx.board[dr_pos].clone();
                ctx.cursor = dr_pos + 1;
                let dr_mult = 1 + cards::board_passive(ctx.board, Passive::ExtraDeathrattles);
                let extra = if ctx.in_combat {
                    crate::trinkets::extra_deathrattles(ctx.auras, &dr_unit)
                } else {
                    0
                };
                for _ in 0..dr_mult + extra {
                    cards::on_deathrattle(&dr_unit, ctx);
                }
            }
        }
    }
}

/// `Timewarped Ragnaros`: Start of Combat: Deal (double if Golden) this minion's Attack to the
/// highest-Health enemy minion.
fn ragnaros_start_of_combat(ctx: &mut BoardCtx<'_>, self_id: UnitId, is_golden: bool) {
    let Some(unit) = ctx.board.iter().find(|u| u.id == self_id && u.health > 0) else {
        return;
    };
    let mult = if is_golden { 2 } else { 1 };
    let dmg = unit.attack.max(0).saturating_mul(mult);
    if dmg > 0 {
        ctx.highest_hp_enemy_damage.push((self_id, dmg));
    }
}

/// `Timewarped Whelp Smuggler`: Whenever a friendly minion gains Attack, give it +3 (+6 if Golden)
/// Health.
fn whelp_smuggler_attack_gained(self_unit: &Unit, _target: &Unit) -> (i32, i32) {
    (0, 3 * self_unit.golden_mult())
}

/// `Timewarped Future Fighter`: Battlecry minions in the Tavern cost (1) ((2) if Golden) less.
fn future_fighter_buy_discount(state: &TavernState, self_idx: usize, card: &Unit) -> u32 {
    if !card.is_spell && cards::is_battlecry_minion(card.card_id) {
        state.board[self_idx].golden_mult() as u32
    } else {
        0
    }
}

/// `Timewarped Poet`: Divine Shield. All your Dragons keep Bonus Keywords and (double if Golden)
/// stats gained in combat.
fn poet_board_mult(board: &[Unit], self_idx: usize, target_idx: usize) -> i32 {
    if board[target_idx].tribe.matches(Tribe::Dragon) {
        board[self_idx].golden_mult()
    } else {
        0
    }
}
