//! Timewarped Tavern Murloc and Demon minions (`docs/timewarp.md`, Patch 37.2).
//!
//! Implements all 30 of the 30 Murloc and Demon Timewarped minions.

use crate::cards::{
    self, spells, tokens, ActivateTargetKind, BoardCtx, CardFlags, CardTemplate, Played, RallyCtx,
};
use crate::model::{
    CardId, EffectDuration, Keyword, PlayerEffect, Tribe, Unit, UnitId, BONUS_KEYWORDS,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState, MAX_SHOP_SIZE};

// ---- Minor Timewarp Murloc & Demon minions ----
pub const TIMEWARPED_ACOLYTE: CardId = 127_761;
pub const TIMEWARPED_ASSISTANT: CardId = 136_388;
pub const TIMEWARPED_BASSGILL: CardId = 127_128;
pub const TIMEWARPED_CONTORTIONIST: CardId = 135_912;
pub const TIMEWARPED_DEVOURER: CardId = 127_721;
pub const TIMEWARPED_HOLMES: CardId = 136_149;
pub const TIMEWARPED_KILREK: CardId = 127_723;
pub const TIMEWARPED_MURCULES: CardId = 127_181;
pub const TIMEWARPED_MYCOLOGIST: CardId = 136_342;
pub const TIMEWARPED_PICKY_EATER: CardId = 136_443;
pub const TIMEWARPED_REWINDER: CardId = 127_539;
pub const TIMEWARPED_SCOURFIN: CardId = 126_351;
pub const TIMEWARPED_SHADOWDANCER: CardId = 128_003;
pub const TIMEWARPED_SKIPPER: CardId = 127_129;

// ---- Major Timewarp Murloc & Demon minions ----
pub const TIMEWARPED_ARCHIMONDE: CardId = 127_771;
pub const TIMEWARPED_ASTROGILL: CardId = 130_290;
pub const TIMEWARPED_IMP_FILTRATOR: CardId = 126_560;
pub const TIMEWARPED_KILJAEDEN: CardId = 127_780;
pub const TIMEWARPED_MOSHER: CardId = 136_433;
pub const TIMEWARPED_MRRRGLR: CardId = 127_498;
pub const TIMEWARPED_MURK_EYE: CardId = 127_799;
pub const TIMEWARPED_MURKY: CardId = 127_180;
pub const TIMEWARPED_MYSTIC: CardId = 127_801;
pub const TIMEWARPED_OVERFIEND: CardId = 126_558;
pub const TIMEWARPED_PAINTER: CardId = 127_800;
pub const TIMEWARPED_SHIVARRA: CardId = 127_567;
pub const TIMEWARPED_SLINGER: CardId = 135_902;
pub const TIMEWARPED_SQUALLFIN: CardId = 126_574;
pub const TIMEWARPED_TERRORGUARD: CardId = 136_435;
pub const TIMEWARPED_TICKATUS: CardId = 135_972;

pub fn templates() -> Vec<CardTemplate> {
    vec![
        // ---- Minor ----
        // Timewarped Acolyte: At the start of your turn, spin the Wheel of Yogg-Saron
        // (and double its effect if Golden).
        super::base(TIMEWARPED_ACOLYTE).on_turn_start(acolyte_turn_start),
        // Timewarped Assistant: Battlecry and Rally: Add a (2) Fodder(s) to your next 3 Refreshes.
        super::base(TIMEWARPED_ASSISTANT)
            .on_battlecry(assistant_battlecry)
            .on_rally(assistant_rally),
        // Timewarped Bassgill: Deathrattle: Summon the highest-Health (2 highest-Health) minion(s)
        // from your hand and give it/them Divine Shield for this combat only.
        super::base(TIMEWARPED_BASSGILL).on_deathrattle(bassgill_deathrattle),
        // Timewarped Contortionist: Rally: Your Tavern spells give an extra +1/+1 (+2/+2) this game.
        super::base(TIMEWARPED_CONTORTIONIST).on_rally(contortionist_rally),
        // Timewarped Devourer: Activate (0): Consume another friendly minion to gain (double) its
        // stats and 3 (6) Gold.
        super::base(TIMEWARPED_DEVOURER)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(devourer_activate),
        // Timewarped Holmes: Activate (0): Guess which minion is in your next opponent's warband
        // to get a (2) copy(ies) of it.
        super::base(TIMEWARPED_HOLMES)
            .on_activate(holmes_activate)
            .on_chosen(holmes_chosen),
        // Timewarped Kil'rek: Taunt. Deathrattle: Get a (2) random Demon(s).
        super::base(TIMEWARPED_KILREK).on_deathrattle(kilrek_deathrattle),
        // Timewarped Murcules: Divine Shield. Whenever this kills a minion, give the left-most
        // minion in your hand +4/+4 (+8/+8).
        super::base(TIMEWARPED_MURCULES).on_kill(murcules_on_kill),
        // Timewarped Mycologist: Activate (1): Discover a Tavern spell and get a 1/1 Murloc to
        // teach that spell (twice if Golden).
        super::base(TIMEWARPED_MYCOLOGIST)
            .on_activate(mycologist_activate)
            .on_chosen(mycologist_chosen),
        // Timewarped Picky Eater: Activate (0): Choose a minion in the Tavern. Consume it to gain
        // its Bonus Keywords and (double) its stats.
        super::base(TIMEWARPED_PICKY_EATER)
            .with_activate_target(ActivateTargetKind::ShopCard)
            .on_activate(picky_eater_activate),
        // Timewarped Rewinder: After your hero takes damage, rewind it and give your Demons
        // +2 (+4) Health.
        super::base(TIMEWARPED_REWINDER)
            .with_flags(CardFlags::REWINDS_HERO_DAMAGE)
            .on_hero_damage(rewinder_hero_damage),
        // Timewarped Scourfin: Taunt. Deathrattle: Give a random minion in your hand +7/+7
        // (+14/+14) and summon it for this combat only.
        super::base(TIMEWARPED_SCOURFIN).on_deathrattle(scourfin_deathrattle),
        // Timewarped Shadowdancer: Taunt. At the end of your turn, cast Staff of Enrichment (twice).
        super::base(TIMEWARPED_SHADOWDANCER).on_end_of_turn(shadowdancer_end_of_turn),
        // Timewarped Skipper: After you sell a Tier 2 minion, get a (two) random Tier 1 minion(s).
        super::base(TIMEWARPED_SKIPPER).on_after_friendly_sell(skipper_after_sell),
        // ---- Major ----
        // Timewarped Archimonde: After your hero takes damage, rewind it and reduce the Cost of
        // your next Tavern spell by (1) ((2)).
        super::base(TIMEWARPED_ARCHIMONDE)
            .with_flags(CardFlags::REWINDS_HERO_DAMAGE)
            .on_hero_damage(archimonde_hero_damage),
        // Timewarped Astrogill: While this is in your hand, after a different friendly Murloc gains
        // stats, gain +3/+2 (+6/+4).
        super::base(TIMEWARPED_ASTROGILL).on_hand_friendly_stat_gained(astrogill_hand_stat_gained),
        // Timewarped Imp-filtrator: After you spend 7 Gold, give minions in the Tavern +3/+3
        // (+6/+6) this game.
        super::base(TIMEWARPED_IMP_FILTRATOR).on_gold_spent(imp_filtrator_gold_spent),
        // Timewarped Kil'jaeden: The Tavern offers two extra Demons with +7/+7 (+14/+14) whenever
        // it is Refreshed. (Upgrades each turn!)
        super::base(TIMEWARPED_KILJAEDEN)
            .on_play_or_magnetize(|state, _| kiljaeden_ensure_effect(state))
            .on_turn_start_unit(|u| u.counter += 1)
            .on_turn_start(|state, _, _, _| kiljaeden_ensure_effect(state))
            .on_after_action(|state, _, _, _| kiljaeden_ensure_effect(state))
            .on_merge_golden(|copies, golden| {
                golden.counter = copies.iter().map(|c| c.counter).max().unwrap_or(0);
            })
            .on_player_after_refresh(kiljaeden_after_refresh),
        // Timewarped Mosher: Resilient. Activate (1): Give another Demon +15 (+30) Health and
        // Resilient.
        super::base(TIMEWARPED_MOSHER)
            .with_activate_target(ActivateTargetKind::BoardOther)
            .on_activate(mosher_activate),
        // Timewarped Mrrrglr: Start of Combat: Give adjacent Murlocs the stats of all the minions
        // in your hand (twice if Golden).
        super::base(TIMEWARPED_MRRRGLR).on_start_of_combat(mrrrglr_start_of_combat),
        // Timewarped Murk-Eye: At the end of your turn, trigger all friendly Battlecries (twice).
        super::base(TIMEWARPED_MURK_EYE).on_end_of_turn(murk_eye_end_of_turn),
        // Timewarped Murky: At the end of your turn, gain +2/+2 (+4/+4). (Improved by each
        // Battlecry you've triggered this game!)
        super::base(TIMEWARPED_MURKY).on_end_of_turn(murky_end_of_turn),
        // Timewarped Mystic: After you sell 3 Murlocs, your Tavern spells give an extra +2/+1
        // (+4/+2) this game.
        super::base(TIMEWARPED_MYSTIC).on_after_friendly_sell(mystic_after_sell),
        // Timewarped Overfiend: After you buy a card, give your Demons +4/+4 (+8/+8).
        super::base(TIMEWARPED_OVERFIEND).on_after_buy(overfiend_after_buy),
        // Timewarped Painter: At the end of your turn, give your minions +1/+1 (+2/+2). After you
        // play a card from Tier 3 or below, improve this.
        super::base(TIMEWARPED_PAINTER)
            .on_after_friendly_play(painter_after_play)
            .on_spell_cast(painter_spell_cast)
            .on_end_of_turn(painter_end_of_turn)
            .on_merge_golden(|copies, golden| {
                golden.counter = copies.iter().map(|c| c.counter).sum();
            }),
        // Timewarped Shivarra: Whenever a minion is consumed, this gains (double) its stats.
        super::base(TIMEWARPED_SHIVARRA).on_after_consume(shivarra_after_consume),
        // Timewarped Slinger: Battlecry: Make another Murloc (two other Murlocs) Golden.
        super::base(TIMEWARPED_SLINGER)
            .on_battlecry_target(slinger_pick_target)
            .on_battlecry(slinger_battlecry),
        // Timewarped Squallfin: After you play a Murloc, give minions in your hand and board
        // +2/+2 (+4/+4).
        super::base(TIMEWARPED_SQUALLFIN).on_after_friendly_play(squallfin_after_play),
        // Timewarped Terrorguard: After you cast a Tavern spell, add 2 (4) Fodders to your next
        // Refresh.
        super::base(TIMEWARPED_TERRORGUARD).on_spell_cast(terrorguard_spell_cast),
        // Timewarped Tickatus: Activate (3): Discover a (two) Tier 3 Darkmoon Prize(s).
        super::base(TIMEWARPED_TICKATUS).on_activate(tickatus_activate),
    ]
}

// ============================================================================
// Minor Timewarp implementations
// ============================================================================

fn acolyte_turn_start(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let is_golden = state.board[self_idx].is_golden;
    let outcome_id = crate::yogg::spin_wheel(state, pool, rng);
    if is_golden {
        crate::yogg::resolve(state, outcome_id, pool, rng);
    }
}

fn assistant_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    _: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    tokens::add_fodder_to_refreshes(&mut state.auras, unit.golden_mult() as u32, 3);
}

fn assistant_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let count = if ctx.is_golden { 2 } else { 1 };
    tokens::add_fodder_to_refreshes(ctx.auras, count, 3);
    Vec::new()
}

fn bassgill_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    for _ in 0..dying.golden_mult() {
        let minions: Vec<usize> = (0..ctx.hand.len())
            .filter(|&i| {
                let card = &ctx.hand[i];
                !ctx.hand_summoned.get(i).copied().unwrap_or(true)
                    && !card.is_spell
                    && !card.unplayable
            })
            .collect();
        let Some(best) = minions.iter().map(|&i| ctx.hand[i].health).max() else {
            return;
        };
        let tied: Vec<usize> = minions
            .into_iter()
            .filter(|&i| ctx.hand[i].health == best)
            .collect();
        let hand_idx = if tied.len() == 1 {
            tied[0]
        } else {
            tied[ctx.rng.below(tied.len())]
        };
        let copy = ctx.hand[hand_idx].clone();
        let Some(pos) = ctx.summon_as(dying.id, copy, "Timewarped Bassgill") else {
            return;
        };
        ctx.hand_summoned[hand_idx] = true;
        cards::grant_combat_keyword(ctx, pos, Keyword::DivineShield);
    }
}

fn contortionist_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let bonus = if ctx.is_golden { 2 } else { 1 };
    ctx.auras.spell_bonus_atk += bonus;
    ctx.auras.spell_bonus_hp += bonus;
    Vec::new()
}

fn devourer_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    _: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    let consumed = state.board.remove(t_pos);
    pool.return_unit(&consumed);
    let devourer_pos = if t_pos < source_pos {
        source_pos - 1
    } else {
        source_pos
    };
    let mult = state.board[devourer_pos].golden_mult();
    state.board[devourer_pos].add_stats(
        consumed.attack.max(0) * mult,
        consumed.health.max(0) * mult,
    );
    state.gold += 3 * mult as u32;
    crate::trinkets::after_consume(state, MinionSlot::Board(devourer_pos), &consumed);
    state.sync_all_auras();
}

fn holmes_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let warband = state.next_opponent_warband();
    if warband.is_empty() {
        return;
    }
    let copies = state.board[source_pos].golden_mult() as u32;
    let pick = match warband.len() {
        1 => 0,
        k => rng.below(k),
    };
    let mut opt = cards::instantiate_plain_copy(&warband[pick]);
    opt.not_from_pool = true;
    opt.discover_callback = Some(TIMEWARPED_HOLMES);
    opt.pending = copies;
    state.apply_global_unit_auras(&mut opt);
    state.push_discover(vec![opt]);
}

fn holmes_chosen(state: &mut TavernState, chosen: &Unit, _: &mut CardPool, _: &mut Rng) {
    let copies = chosen.pending.max(1);
    for _ in 0..copies {
        let mut copy = cards::instantiate_plain_copy(chosen);
        copy.not_from_pool = true;
        state.apply_global_unit_auras(&mut copy);
        state.add_to_hand(copy);
    }
}

fn kilrek_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let max_tier = ctx.hero_tier.clamp(1, 6);
    let mut cands: Vec<&CardTemplate> = cards::game_templates(ctx.auras)
        .iter()
        .filter(|t| t.tribe.matches(Tribe::Demon) && t.tavern_tier <= max_tier)
        .collect();
    if cands.is_empty() {
        cands = cards::game_templates(ctx.auras)
            .iter()
            .filter(|t| t.tribe.matches(Tribe::Demon))
            .collect();
    }
    if cands.is_empty() {
        return;
    }
    for _ in 0..dying.golden_mult() {
        let pick = if cands.len() == 1 {
            0
        } else {
            ctx.rng.below(cands.len())
        };
        let mut demon = cands[pick].instantiate();
        demon.not_from_pool = true;
        cards::sync_unit_auras(&mut demon, ctx.auras);
        ctx.add_to_hand(demon);
    }
}

fn murcules_on_kill(ctx: &mut BoardCtx<'_>, self_idx: usize, _: &Unit) {
    if let Some(u) = ctx
        .hand
        .iter_mut()
        .find(|u| !u.is_spell && !u.unplayable && !u.is_locked())
    {
        let buff = 4 * ctx.board[self_idx].golden_mult();
        u.add_stats(buff, buff);
    }
}

fn mycologist_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        let mut opts = spells::draw_discover_tavern_spells(state.tavern_tier, 3, rng);
        for opt in &mut opts {
            opt.discover_callback = Some(TIMEWARPED_MYCOLOGIST);
        }
        state.push_discover(opts);
    }
}

fn mycologist_chosen(state: &mut TavernState, chosen: &Unit, _: &mut CardPool, _: &mut Rng) {
    state.add_to_hand(chosen.clone());
    state.add_to_hand(tokens::make_magicfin_apprentice(chosen.card_id));
}

fn picky_eater_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(shop_idx) = target_pos else {
        return;
    };
    if shop_idx >= state.shop.len() || state.shop[shop_idx].is_spell {
        return;
    }
    let consumed = state.shop.remove(shop_idx);
    pool.return_unit(&consumed);
    let mult = state.board[source_pos].golden_mult();
    state.board[source_pos].add_stats(consumed.attack * mult, consumed.health * mult);
    for kw in BONUS_KEYWORDS {
        if consumed.has_keyword(kw) {
            cards::grant_board_keyword(state, source_pos, kw, false, pool, rng);
        }
    }
    crate::trinkets::after_consume(state, MinionSlot::Board(source_pos), &consumed);
}

fn rewinder_hero_damage(state: &mut TavernState, self_idx: usize, _amount: i32) {
    let gain = 2 * state.board[self_idx].golden_mult();
    for u in state
        .board
        .iter_mut()
        .filter(|u| u.tribe.matches(Tribe::Demon))
    {
        u.add_stats(0, gain);
    }
}

fn scourfin_deathrattle(dying: &Unit, ctx: &mut BoardCtx<'_>) {
    let mut cands: Vec<usize> = (0..ctx.hand.len())
        .filter(|&i| {
            let u = &ctx.hand[i];
            !u.is_spell
                && !u.unplayable
                && !u.is_locked()
                && !ctx.hand_summoned.get(i).copied().unwrap_or(true)
        })
        .collect();
    if cands.is_empty() {
        cands = (0..ctx.hand.len())
            .filter(|&i| {
                let u = &ctx.hand[i];
                !u.is_spell && !u.unplayable && !u.is_locked()
            })
            .collect();
    }
    if cands.is_empty() {
        return;
    }
    let hand_idx = if cands.len() == 1 {
        cands[0]
    } else {
        cands[ctx.rng.below(cands.len())]
    };
    let buff = 7 * dying.golden_mult();
    ctx.hand[hand_idx].add_stats(buff, buff);
    if !ctx.hand_summoned.get(hand_idx).copied().unwrap_or(true) {
        let copy = ctx.hand[hand_idx].clone();
        if ctx
            .summon_as(dying.id, copy, "Timewarped Scourfin")
            .is_some()
        {
            ctx.hand_summoned[hand_idx] = true;
        }
    }
}

fn shadowdancer_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let casts = state.board[self_idx].golden_mult();
    for _ in 0..casts {
        if let Some(staff) = spells::spell_by_id(spells::SPELL_STAFF_OF_ENRICHMENT) {
            spells::cast_spell_by_effect(state, staff, MinionSlot::Board(0), pool, rng);
        }
    }
}

fn skipper_after_sell(
    state: &mut TavernState,
    self_idx: usize,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(sold) = state.sold_this_step.last() else {
        return;
    };
    if sold.tavern_tier != 2 {
        return;
    }
    let count = state.board[self_idx].golden_mult();
    let cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier == 1)
        .collect();
    if cands.is_empty() {
        return;
    }
    for _ in 0..count {
        let pick = if cands.len() == 1 {
            0
        } else {
            rng.below(cands.len())
        };
        let mut u = cands[pick].instantiate();
        u.not_from_pool = true;
        state.apply_global_unit_auras(&mut u);
        state.add_to_hand(u);
    }
}

// ============================================================================
// Major Timewarp implementations
// ============================================================================

fn archimonde_hero_damage(state: &mut TavernState, self_idx: usize, _amount: i32) {
    state.auras.next_spell_discount += state.board[self_idx].golden_mult();
}

fn imp_filtrator_gold_spent(
    state: &mut TavernState,
    self_idx: usize,
    amount: u32,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let u = &mut state.board[self_idx];
    u.counter += amount as i32;
    let triggers = u.counter / 7;
    u.counter %= 7;
    if triggers > 0 {
        let bonus = 3 * u.golden_mult() * triggers;
        state.auras.tavern_all_atk += bonus;
        state.auras.tavern_all_hp += bonus;
        for s in &mut state.shop {
            if !s.is_spell {
                s.add_stats(bonus, bonus);
            }
        }
    }
}

fn kiljaeden_ensure_effect(state: &mut TavernState) {
    if state.auras.effect_stacks(TIMEWARPED_KILJAEDEN) == 0 {
        state
            .auras
            .add_effect(TIMEWARPED_KILJAEDEN, 1, EffectDuration::Game);
    }
}

fn kiljaeden_after_refresh(state: &mut TavernState, effect: &mut PlayerEffect, rng: &mut Rng) {
    let bonuses: Vec<i32> = state
        .board
        .iter()
        .filter(|u| u.card_id == TIMEWARPED_KILJAEDEN)
        .map(|u| 7 * (1 + u.counter) * u.golden_mult())
        .collect();
    if bonuses.is_empty() {
        effect.stacks = 0;
        return;
    }
    let max_tier = state.tavern_tier.clamp(1, 6);
    let mut cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tribe.matches(Tribe::Demon) && t.tavern_tier <= max_tier)
        .collect();
    if cands.is_empty() {
        cands = cards::game_templates(&state.auras)
            .iter()
            .filter(|t| t.tribe.matches(Tribe::Demon))
            .collect();
    }
    if cands.is_empty() {
        return;
    }
    for bonus in bonuses {
        for _ in 0..2 {
            if state.shop.len() >= MAX_SHOP_SIZE {
                return;
            }
            let pick = if cands.len() == 1 {
                0
            } else {
                rng.below(cands.len())
            };
            let mut demon = cands[pick].instantiate();
            demon.not_from_pool = true;
            state.apply_shop_auras(&mut demon);
            demon.add_stats(bonus, bonus);
            state.shop.push(demon);
        }
    }
}

fn mosher_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(t_pos) = target_pos else {
        return;
    };
    if t_pos >= state.board.len() || t_pos == source_pos {
        return;
    }
    if !state.board[t_pos].tribe.matches(Tribe::Demon) {
        return;
    }
    let hp_gain = 15 * state.board[source_pos].golden_mult();
    state.board[t_pos].add_stats(0, hp_gain);
    cards::grant_board_keyword(state, t_pos, Keyword::Resilient, false, pool, rng);
}

fn mrrrglr_start_of_combat(ctx: &mut BoardCtx<'_>, source_id: UnitId, is_golden: bool) {
    let mult = if is_golden { 2 } else { 1 };
    let mut total_atk = 0i32;
    let mut total_hp = 0i32;
    for h in ctx.hand.iter() {
        if !h.is_spell {
            total_atk += h.attack.max(0);
            total_hp += h.health.max(0);
        }
    }
    let d_atk = total_atk * mult;
    let d_hp = total_hp * mult;
    if d_atk <= 0 && d_hp <= 0 {
        return;
    }
    let Some(idx) = ctx
        .board
        .iter()
        .position(|u| u.id == source_id && u.health > 0)
    else {
        return;
    };
    let mut neighbors = Vec::with_capacity(2);
    if idx > 0 {
        neighbors.push(idx - 1);
    }
    if idx + 1 < ctx.board.len() {
        neighbors.push(idx + 1);
    }
    for adj in neighbors {
        if ctx.board[adj].health > 0 && ctx.board[adj].tribe.matches(Tribe::Murloc) {
            ctx.buff_unit(adj, d_atk, d_hp, "Timewarped Mrrrglr");
        }
    }
}

fn murk_eye_end_of_turn(
    state: &mut TavernState,
    self_idx: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let repeats = state.board[self_idx].golden_mult();
    for _ in 0..repeats {
        let len = state.board.len();
        for i in 0..len {
            if i >= state.board.len() {
                break;
            }
            if cards::is_battlecry_minion(state.board[i].card_id) {
                cards::trigger_board_battlecry(state, i, pool, rng);
            }
        }
    }
}

fn murky_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let mult = state.board[self_idx].golden_mult();
    let buff = 2 * (1 + state.auras.battlecries_triggered as i32) * mult;
    state.board[self_idx].add_stats(buff, buff);
}

fn mystic_after_sell(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let Some(sold) = state.sold_this_step.last() else {
        return;
    };
    if !sold.tribe.matches(Tribe::Murloc) {
        return;
    }
    let u = &mut state.board[self_idx];
    u.counter += 1;
    if u.counter >= 3 {
        u.counter -= 3;
        let mult = u.golden_mult();
        state.auras.spell_bonus_atk += 2 * mult;
        state.auras.spell_bonus_hp += mult;
    }
}

fn overfiend_after_buy(
    state: &mut TavernState,
    self_idx: usize,
    _: &Unit,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let buff = 4 * state.board[self_idx].golden_mult();
    for u in state
        .board
        .iter_mut()
        .filter(|u| u.tribe.matches(Tribe::Demon))
    {
        u.add_stats(buff, buff);
    }
}

fn painter_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.from_hand {
        return;
    }
    let tier = cards::template(played.card_id)
        .map(|t| t.tavern_tier)
        .or_else(|| state.board.get(played.board_pos).map(|u| u.tavern_tier));
    if tier.is_some_and(|t| t <= 3) {
        state.board[self_idx].counter += 1;
    }
}

fn painter_spell_cast(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    if state.repeating_cast {
        return;
    }
    if let Some(spell) = state
        .auras
        .last_tavern_spell_cast
        .and_then(spells::spell_by_id)
    {
        if spell.tavern_tier <= 3 {
            state.board[self_idx].counter += 1;
        }
    }
}

fn painter_end_of_turn(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let u = &state.board[self_idx];
    let buff = (1 + u.counter) * u.golden_mult();
    for unit in &mut state.board {
        unit.add_stats(buff, buff);
    }
}

fn slinger_is_self(state: &TavernState, idx: usize, board_pos: usize) -> bool {
    state.play_slot.is_none()
        && idx == board_pos
        && state
            .board
            .get(idx)
            .is_some_and(|u| u.card_id == TIMEWARPED_SLINGER)
}

fn slinger_eligible(state: &TavernState, idx: usize, board_pos: usize) -> bool {
    !slinger_is_self(state, idx, board_pos)
        && state
            .board
            .get(idx)
            .is_some_and(|u| u.tribe.matches(Tribe::Murloc) && !u.is_golden)
}

fn slinger_pick_target(state: &TavernState, _: &Unit, board_pos: usize) -> Option<usize> {
    if slinger_eligible(state, board_pos, board_pos) {
        Some(board_pos)
    } else if board_pos > 0 && slinger_eligible(state, board_pos - 1, board_pos) {
        Some(board_pos - 1)
    } else {
        (0..state.board.len()).find(|&i| slinger_eligible(state, i, board_pos))
    }
}

fn slinger_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    board_pos: usize,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    if let Some(t) =
        cards::battlecry_target_pos(&state.board).filter(|&i| slinger_eligible(state, i, board_pos))
    {
        state.board[t].make_golden();
    }
    if unit.is_golden {
        let rest: Vec<usize> = (0..state.board.len())
            .filter(|&i| slinger_eligible(state, i, board_pos))
            .collect();
        if !rest.is_empty() {
            let pick = if rest.len() == 1 {
                rest[0]
            } else {
                rest[rng.below(rest.len())]
            };
            state.board[pick].make_golden();
        }
    }
    state.sync_all_auras();
}

fn squallfin_after_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if !played.from_hand || played.magnetized || !played.tribe.matches(Tribe::Murloc) {
        return;
    }
    let buff = 2 * state.board[self_idx].golden_mult();
    for u in &mut state.board {
        u.add_stats(buff, buff);
    }
    for h in &mut state.hand {
        if !h.is_spell && !h.unplayable {
            h.add_stats(buff, buff);
        }
    }
}

fn terrorguard_spell_cast(
    state: &mut TavernState,
    self_idx: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let count = 2 * state.board[self_idx].golden_mult() as u32;
    tokens::add_fodder_to_refreshes(&mut state.auras, count, 1);
}

fn tickatus_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        crate::darkmoon::discover_prize(state, 3, pool, rng);
    }
}

fn astrogill_hand_stat_gained(self_card: &mut Unit, target: &Unit) {
    if target.tribe.matches(Tribe::Murloc) {
        let m = self_card.golden_mult();
        self_card.add_stats(3 * m, 2 * m);
    }
}

fn shivarra_after_consume(state: &mut TavernState, self_idx: usize, consumed: &Unit) {
    let mult = state.board[self_idx].golden_mult();
    let atk = consumed.attack.max(0).saturating_mul(mult);
    let hp = consumed.health.max(0).saturating_mul(mult);
    state.board[self_idx].add_stats(atk, hp);
}
