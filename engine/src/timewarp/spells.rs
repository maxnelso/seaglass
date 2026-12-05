//! Timewarped Tavern spells (`docs/timewarp.md`, Patch 37.2).
//!
//! Covers all 38 implementable Season 15 non-Naga Timewarped spells:
//! - 13 `Power of <Hero>` (`Casts When Bought`) spells
//! - 2 `Casts When Bought` utility spells (`Timewarped Investment`, `Timewarped Armor Stash`)
//! - 23 playable Timewarped spells
//!
//! Unimplemented / deferred: `Power of Buttons` (`Buttons` hero deferred), `Timewarped Thief`,
//! `Timewarped Master Thief` (cross-game "warband from last game").

use crate::cards::spells::{
    make_tavern_dish_banana, spell, targeted, targeted_minion, SPELL_ENCHANTED_LASSO,
};
use crate::cards::{self, CardFlags, CardHooks, CardTemplate};
use crate::dark_gifts::{self, GiftPool, OfferRules, TypeRule};
use crate::darkmoon;
use crate::heroes;
use crate::model::{
    CardId, EffectDuration, Keyword, PlayerEffect, Tribe, Unit, BONUS_KEYWORDS, LOBBY_TRIBES,
};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState, MAX_SHOP_SIZE};

// ---- `Power of <Hero>` (`Casts When Bought`) ----
pub const POWER_OF_ALAKIR: CardId = 126_237;
pub const POWER_OF_CLOCKSWORTH: CardId = 136_058;
pub const POWER_OF_ELISE: CardId = 126_266;
pub const POWER_OF_GEORGE: CardId = 126_267;
pub const POWER_OF_GUFF: CardId = 126_276;
pub const POWER_OF_MUROZOND: CardId = 136_061;
pub const POWER_OF_SHUDDERWOCK: CardId = 126_269;
pub const POWER_OF_SNAKE_EYES: CardId = 136_057;
pub const POWER_OF_SYLVANAS: CardId = 127_401;
pub const POWER_OF_TERON: CardId = 126_270;
pub const POWER_OF_ZEPHRYS: CardId = 126_273;
pub const POWER_OF_ZEREK: CardId = 136_062;
pub const POWER_OF_THE_LICH_KING: CardId = 126_271;

// ---- Other `Casts When Bought` spells ----
pub const TIMEWARPED_INVESTMENT: CardId = 127_323;
pub const TIMEWARPED_ARMOR_STASH: CardId = 126_399;

// ---- Minor Timewarp spells ----
pub const TIMEWARPED_BEANSTALK: CardId = 127_324;
pub const TIMEWARPED_BIG_WINNER: CardId = 127_965;
pub const TIMEWARPED_EVOLVING_TAVERN: CardId = 126_154;
pub const TIMEWARPED_LASSO: CardId = 127_970;
pub const TIMEWARPED_NEW_RECRUIT: CardId = 126_262;
pub const TIMEWARPED_PIGGY_BANK: CardId = 136_063;
pub const TIMEWARPED_SCROLL: CardId = 127_972;
pub const TIMEWARPED_TELESCOPE: CardId = 135_959;
pub const TIMEWARPED_TRAINEE: CardId = 127_967;

// ---- Major Timewarp spells ----
pub const TIMEWARPED_BANANAS: CardId = 126_165;
pub const TIMEWARPED_CHEFS_CHOICE: CardId = 126_404;
pub const TIMEWARPED_CORPSE: CardId = 126_401;
pub const TIMEWARPED_EVOLUTION: CardId = 126_398;
pub const TIMEWARPED_FUEL: CardId = 135_974;
pub const TIMEWARPED_GOLDENIZER: CardId = 127_865;
pub const TIMEWARPED_ON_THE_HOUSE: CardId = 126_157;
pub const TIMEWARPED_RAT_IN_A_CAGE: CardId = 126_159;
pub const TIMEWARPED_REVELATION: CardId = 127_709;
pub const TIMEWARPED_RITE_OF_ATROCITY: CardId = 135_975;
pub const TIMEWARPED_RITUAL: CardId = 127_774;
pub const TIMEWARPED_SECRECY: CardId = 129_289;
pub const TIMEWARPED_STORY: CardId = 135_976;
pub const TIMEWARPED_STRIKE_OIL: CardId = 126_397;
pub const TIMEWARPED_WISDOMBALL: CardId = 136_340;

/// Mapping from `Power of <Hero>` spell `CardId` to the installed Hero Power `CardId`.
pub fn power_of_target(id: CardId) -> Option<CardId> {
    match id {
        POWER_OF_ALAKIR => Some(heroes::alakir::POWER),
        POWER_OF_CLOCKSWORTH => Some(heroes::mister_clocksworth::POWER),
        POWER_OF_ELISE => Some(heroes::elise_starseeker::POWER),
        POWER_OF_GEORGE => Some(heroes::george_the_fallen::POWER),
        POWER_OF_GUFF => Some(heroes::guff_runetotem::POWER),
        POWER_OF_MUROZOND => Some(heroes::murozond_unbounded::POWER),
        POWER_OF_SHUDDERWOCK => Some(heroes::shudderwock::POWER),
        POWER_OF_SNAKE_EYES => Some(heroes::snake_eyes::POWER),
        POWER_OF_SYLVANAS => Some(heroes::sylvanas_windrunner::POWER),
        POWER_OF_TERON => Some(heroes::teron_gorefiend::POWER),
        POWER_OF_ZEPHRYS => Some(heroes::zephrys_the_great::POWER),
        POWER_OF_ZEREK => Some(heroes::zerek_master_cloner::POWER),
        POWER_OF_THE_LICH_KING => Some(heroes::the_lich_king::POWER),
        _ => None,
    }
}

/// Every implemented Timewarped spell ID.
pub const IMPLEMENTED: &[CardId] = &[
    POWER_OF_ALAKIR,
    POWER_OF_CLOCKSWORTH,
    POWER_OF_ELISE,
    POWER_OF_GEORGE,
    POWER_OF_GUFF,
    POWER_OF_MUROZOND,
    POWER_OF_SHUDDERWOCK,
    POWER_OF_SNAKE_EYES,
    POWER_OF_SYLVANAS,
    POWER_OF_TERON,
    POWER_OF_ZEPHRYS,
    POWER_OF_ZEREK,
    POWER_OF_THE_LICH_KING,
    TIMEWARPED_INVESTMENT,
    TIMEWARPED_ARMOR_STASH,
    TIMEWARPED_BEANSTALK,
    TIMEWARPED_BIG_WINNER,
    TIMEWARPED_EVOLVING_TAVERN,
    TIMEWARPED_LASSO,
    TIMEWARPED_NEW_RECRUIT,
    TIMEWARPED_PIGGY_BANK,
    TIMEWARPED_SCROLL,
    TIMEWARPED_TELESCOPE,
    TIMEWARPED_TRAINEE,
    TIMEWARPED_BANANAS,
    TIMEWARPED_CHEFS_CHOICE,
    TIMEWARPED_CORPSE,
    TIMEWARPED_EVOLUTION,
    TIMEWARPED_FUEL,
    TIMEWARPED_GOLDENIZER,
    TIMEWARPED_ON_THE_HOUSE,
    TIMEWARPED_RAT_IN_A_CAGE,
    TIMEWARPED_REVELATION,
    TIMEWARPED_RITE_OF_ATROCITY,
    TIMEWARPED_RITUAL,
    TIMEWARPED_SECRECY,
    TIMEWARPED_STORY,
    TIMEWARPED_STRIKE_OIL,
    TIMEWARPED_WISDOMBALL,
];

pub fn is_implemented(id: CardId) -> bool {
    IMPLEMENTED.contains(&id)
}

fn tw_spell(f: fn(&mut TavernState, &Unit, usize, &mut CardPool, &mut Rng)) -> CardHooks {
    spell(f).with_flags(CardFlags::NOT_TAVERN_SPELL)
}

fn tw_targeted_minion(
    f: fn(&mut TavernState, &Unit, MinionSlot, &mut CardPool, &mut Rng),
) -> CardHooks {
    targeted_minion(f).with_flags(CardFlags::NOT_TAVERN_SPELL)
}

fn tw_targeted_friendly(
    f: fn(&mut TavernState, &Unit, usize, &mut CardPool, &mut Rng),
) -> CardHooks {
    targeted(f).with_flags(CardFlags::NOT_TAVERN_SPELL)
}

fn make_enchanted_lasso() -> Unit {
    cards::spells::all_spells()
        .into_iter()
        .find(|u| u.card_id == SPELL_ENCHANTED_LASSO)
        .expect("Enchanted Lasso in spells")
}

fn make_evolving_tavern() -> Unit {
    darkmoon::make_prize(darkmoon::evolving_tavern::ID).expect("Evolving Tavern prize")
}

pub fn behaviors() -> Vec<(CardId, CardHooks)> {
    let mut out = Vec::with_capacity(IMPLEMENTED.len());

    // 13 `Power of <Hero>` spells
    for &id in &[
        POWER_OF_ALAKIR,
        POWER_OF_CLOCKSWORTH,
        POWER_OF_ELISE,
        POWER_OF_GEORGE,
        POWER_OF_GUFF,
        POWER_OF_MUROZOND,
        POWER_OF_SHUDDERWOCK,
        POWER_OF_SNAKE_EYES,
        POWER_OF_SYLVANAS,
        POWER_OF_TERON,
        POWER_OF_ZEPHRYS,
        POWER_OF_ZEREK,
        POWER_OF_THE_LICH_KING,
    ] {
        out.push((id, tw_spell(cast_power_of)));
    }

    // Utility `Casts When Bought`
    out.push((TIMEWARPED_INVESTMENT, tw_spell(cast_investment)));
    out.push((TIMEWARPED_ARMOR_STASH, tw_spell(cast_armor_stash)));

    // Minor spells
    out.push((TIMEWARPED_BEANSTALK, tw_spell(cast_beanstalk)));
    out.push((TIMEWARPED_BIG_WINNER, tw_spell(cast_big_winner)));
    out.push((
        TIMEWARPED_EVOLVING_TAVERN,
        tw_spell(cast_evolving_tavern).on_player_turn_start(evolving_tavern_turn_start),
    ));
    out.push((
        TIMEWARPED_LASSO,
        tw_spell(cast_lasso).on_player_turn_start(lasso_turn_start),
    ));
    out.push((
        TIMEWARPED_NEW_RECRUIT,
        tw_spell(cast_new_recruit).on_player_shop_slots(new_recruit_shop_slots),
    ));
    out.push((
        TIMEWARPED_PIGGY_BANK,
        tw_spell(cast_piggy_bank).on_turn_start_in_hand(piggy_bank_in_hand),
    ));
    out.push((
        TIMEWARPED_SCROLL,
        CardHooks::EMPTY
            .with_flags(CardFlags::NOT_TAVERN_SPELL)
            .on_turn_start_in_hand(scroll_in_hand),
    ));
    out.push((TIMEWARPED_TELESCOPE, tw_spell(cast_telescope)));
    out.push((TIMEWARPED_TRAINEE, tw_spell(cast_trainee)));

    // Major spells
    out.push((TIMEWARPED_BANANAS, tw_spell(cast_bananas)));
    out.push((
        TIMEWARPED_CHEFS_CHOICE,
        tw_targeted_minion(cast_chefs_choice),
    ));
    out.push((TIMEWARPED_CORPSE, tw_spell(cast_corpse)));
    out.push((
        TIMEWARPED_EVOLUTION,
        tw_targeted_friendly(cast_evolution).on_chosen(evolution_chosen),
    ));
    out.push((TIMEWARPED_FUEL, tw_spell(cast_fuel)));
    out.push((TIMEWARPED_GOLDENIZER, tw_targeted_minion(cast_goldenizer)));
    out.push((TIMEWARPED_ON_THE_HOUSE, tw_spell(cast_on_the_house)));
    out.push((
        TIMEWARPED_RAT_IN_A_CAGE,
        tw_targeted_minion(cast_rat_in_a_cage),
    ));
    out.push((TIMEWARPED_REVELATION, tw_spell(cast_revelation)));
    out.push((
        TIMEWARPED_RITE_OF_ATROCITY,
        tw_targeted_minion(cast_rite_of_atrocity),
    ));
    out.push((TIMEWARPED_RITUAL, tw_spell(cast_ritual)));
    out.push((TIMEWARPED_SECRECY, tw_spell(cast_secrecy)));
    out.push((TIMEWARPED_STORY, tw_targeted_minion(cast_story)));
    out.push((TIMEWARPED_STRIKE_OIL, tw_spell(cast_strike_oil)));
    out.push((
        TIMEWARPED_WISDOMBALL,
        tw_spell(cast_wisdomball).on_player_after_refresh(wisdomball_after_refresh),
    ));

    out
}

/// Start-of-turn triggers for Timewarped spells that need `pool` and `rng` (`Timewarped Big Winner!`).
pub fn on_turn_start(state: &mut TavernState, pool: &mut CardPool, rng: &mut Rng) {
    let stacks = state.auras.effect_stacks(TIMEWARPED_BIG_WINNER);
    if stacks == 0 {
        return;
    }
    let cur_turn = state.turn as i32;
    let entry = state.auras.card_counters.entry(TIMEWARPED_BIG_WINNER).or_insert((0, 0));
    if entry.0 == 0 {
        entry.0 = cur_turn + 2;
    }
    if cur_turn >= entry.0 {
        entry.0 = cur_turn + 3;
        for _ in 0..stacks {
            darkmoon::discover_prize(state, 3, pool, rng);
        }
    }
}

fn cast_power_of(
    state: &mut TavernState,
    card: &Unit,
    _: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    if state.auras.hero.is_none() {
        return;
    }
    if let Some(power_id) = power_of_target(card.card_id) {
        heroes::install_power(state, power_id, true, pool, rng);
    }
}

fn cast_investment(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.auras.bonus_chronum += 1;
}

fn cast_armor_stash(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.armor += 10;
}

fn cast_beanstalk(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, rng: &mut Rng) {
    let mut opts = super::draw_discover_matching(
        state,
        3,
        |c| c.major && c.chronum_cost == 1 && !c.casts_when_bought,
        rng,
    );
    for opt in &mut opts {
        opt.locked_turns = 1;
    }
    state.push_discover(opts);
}

fn cast_big_winner(
    state: &mut TavernState,
    _: &Unit,
    _: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    darkmoon::discover_prize(state, 3, pool, rng);
    state
        .auras
        .add_effect(TIMEWARPED_BIG_WINNER, 1, EffectDuration::Game);
}

fn cast_evolving_tavern(
    state: &mut TavernState,
    _: &Unit,
    _: usize,
    _: &mut CardPool,
    _: &mut Rng,
) {
    state.add_to_hand(make_evolving_tavern());
    state
        .auras
        .add_effect(TIMEWARPED_EVOLVING_TAVERN, 1, EffectDuration::Game);
}

fn evolving_tavern_turn_start(state: &mut TavernState, effect: &mut PlayerEffect) {
    for _ in 0..effect.stacks {
        state.add_to_hand(make_evolving_tavern());
    }
}

fn cast_lasso(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.add_to_hand(make_enchanted_lasso());
    state
        .auras
        .add_effect(TIMEWARPED_LASSO, 1, EffectDuration::Game);
}

fn lasso_turn_start(state: &mut TavernState, effect: &mut PlayerEffect) {
    for _ in 0..effect.stacks {
        state.add_to_hand(make_enchanted_lasso());
    }
}

fn cast_new_recruit(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.auras.tavern_all_atk += 2;
    state.auras.tavern_all_hp += 2;
    state.sync_all_auras();
    state
        .auras
        .add_effect(TIMEWARPED_NEW_RECRUIT, 1, EffectDuration::Game);
}

fn new_recruit_shop_slots(_: &PlayerEffect, state: &TavernState, _: usize) -> usize {
    MAX_SHOP_SIZE - usize::from(state.include_shop_spells)
}

fn cast_piggy_bank(state: &mut TavernState, card: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    let gain = 2 + card.counter.max(0) as u32;
    state.gold += gain;
}

fn piggy_bank_in_hand(state: &mut TavernState, hand_idx: usize, _: &mut Rng) {
    if let Some(u) = state.hand.get_mut(hand_idx) {
        u.counter += 1;
    }
}

fn scroll_in_hand(state: &mut TavernState, hand_idx: usize, rng: &mut Rng) {
    let mut opts = super::draw_discover_matching(
        state,
        1,
        |c| !c.major && c.chronum_cost == 2 && !c.casts_when_bought,
        rng,
    );
    if let Some(mut replacement) = opts.pop() {
        replacement.not_from_pool = true;
        if let Some(slot) = state.hand.get_mut(hand_idx) {
            *slot = replacement;
        }
    }
}

fn cast_telescope(
    state: &mut TavernState,
    _: &Unit,
    _: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let rules = OfferRules {
        turn: state.turn.max(5),
        tiers: vec![state.tavern_tier],
        most_common: TypeRule::All,
        gifts: GiftPool::Turn,
        golden: false,
    };
    dark_gifts::discover(state, pool, rng, &rules);
}

fn cast_trainee(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, rng: &mut Rng) {
    for tier in 1..=3 {
        let cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
            .iter()
            .filter(|t| t.tavern_tier == tier)
            .collect();
        if cands.is_empty() {
            continue;
        }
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

fn cast_bananas(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.auras.spell_bonus_atk += 3;
    state.auras.spell_bonus_hp += 3;
    while state.hand.len() < 10 {
        state.add_to_hand(make_tavern_dish_banana());
    }
}

fn shares_tribe(a: Tribe, b: Tribe) -> bool {
    if a == Tribe::None || b == Tribe::None {
        return false;
    }
    if a == Tribe::All || b == Tribe::All {
        return true;
    }
    LOBBY_TRIBES
        .into_iter()
        .any(|t| a.matches(t) && b.matches(t))
}

fn cast_chefs_choice(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(unit) = state.minion(target) else {
        return;
    };
    let target_tribe = unit.tribe;
    let target_cid = unit.card_id;
    if target_tribe == Tribe::None {
        return;
    }
    for tier in 4..=6 {
        let cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
            .iter()
            .filter(|t| {
                t.tavern_tier == tier
                    && t.card_id != target_cid
                    && shares_tribe(t.tribe, target_tribe)
            })
            .collect();
        if cands.is_empty() {
            continue;
        }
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

fn cast_corpse(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, rng: &mut Rng) {
    let mut cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier >= 5 && cards::is_deathrattle_minion(t.card_id))
        .collect();
    let mut opts = Vec::with_capacity(3);
    while opts.len() < 3 && !cands.is_empty() {
        let idx = if cands.len() == 1 {
            0
        } else {
            rng.below(cands.len())
        };
        let mut u = cands.remove(idx).instantiate();
        u.not_from_pool = true;
        u.apply_keyword(Keyword::Reborn, false);
        state.apply_global_unit_auras(&mut u);
        opts.push(u);
    }
    state.push_discover(opts);
}

fn cast_evolution(state: &mut TavernState, _: &Unit, pos: usize, _: &mut CardPool, rng: &mut Rng) {
    if pos >= state.board.len() {
        return;
    }
    state.pending_choice_target = Some(MinionSlot::Board(pos));
    let mut cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier == 6)
        .collect();
    let mut opts = Vec::with_capacity(3);
    while opts.len() < 3 && !cands.is_empty() {
        let idx = if cands.len() == 1 {
            0
        } else {
            rng.below(cands.len())
        };
        let mut u = cands.remove(idx).instantiate();
        u.not_from_pool = true;
        u.discover_callback = Some(TIMEWARPED_EVOLUTION);
        u.pending = pos as u32;
        state.apply_global_unit_auras(&mut u);
        opts.push(u);
    }
    state.push_discover(opts);
}

fn evolution_chosen(state: &mut TavernState, chosen: &Unit, _: &mut CardPool, _: &mut Rng) {
    let target_pos = state.choice_target().or_else(|| {
        let p = chosen.pending as usize;
        (p < state.board.len()).then_some(p)
    });
    let Some(pos) = target_pos else {
        return;
    };
    let Some(tpl) = cards::template(chosen.card_id) else {
        return;
    };
    let mut new_u = tpl.instantiate();
    new_u.not_from_pool = true;
    new_u.attack = 30;
    new_u.health = 30;
    new_u.max_health = 30;
    state.board[pos] = new_u;
    state.sync_all_auras();
}

fn cast_fuel(state: &mut TavernState, _: &Unit, _: usize, pool: &mut CardPool, rng: &mut Rng) {
    let rules = OfferRules {
        turn: state.turn.max(5),
        tiers: vec![6],
        most_common: TypeRule::None,
        gifts: GiftPool::Turn,
        golden: false,
    };
    for _ in 0..2 {
        dark_gifts::discover(state, pool, rng, &rules);
    }
}

fn cast_goldenizer(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    _: &mut CardPool,
    _: &mut Rng,
) {
    if let Some(u) = state.minion_mut(target) {
        if !u.is_golden {
            u.make_golden();
        }
    }
    state.sync_all_auras();
}

fn cast_on_the_house(
    state: &mut TavernState,
    _: &Unit,
    _: usize,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let tier = state.tavern_tier;
    for _ in 0..3 {
        let mut opts = pool.draw_discover_options(tier, 3, rng);
        for opt in &mut opts {
            state.apply_global_unit_auras(opt);
        }
        state.push_discover(opts);
    }
}

fn cast_rat_in_a_cage(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    _: &mut CardPool,
    _: &mut Rng,
) {
    let (atk, hp) = state.auras.spell_stat_buff(2, 2);
    if let Some(u) = state.minion_mut(target) {
        u.add_stats(atk, hp);
        let extra_atk = u.attack.max(0);
        let extra_hp = u.health.max(0);
        u.add_stats(extra_atk, extra_hp);
    }
}

fn cast_revelation(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, rng: &mut Rng) {
    for cost in [1u32, 2u32] {
        let opts = super::draw_discover_matching(
            state,
            3,
            |c| !c.major && !c.is_spell && c.chronum_cost == cost,
            rng,
        );
        state.push_discover(opts);
    }
}

fn cast_rite_of_atrocity(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(unit) = state.minion(target) else {
        return;
    };
    let cid = unit.card_id;
    let Some(tpl) = cards::template(cid) else {
        return;
    };
    let turn = state.turn.max(5);
    let mut gifts: Vec<&'static dark_gifts::DarkGiftData> = dark_gifts::table()
        .iter()
        .filter(|g| dark_gifts::is_implemented(g.id))
        .collect();
    if gifts.is_empty() {
        let mut plain = tpl.instantiate();
        plain.not_from_pool = true;
        state.apply_global_unit_auras(&mut plain);
        state.add_to_hand(plain);
        return;
    }
    let mut opts = Vec::with_capacity(3);
    while opts.len() < 3 && !gifts.is_empty() {
        let idx = if gifts.len() == 1 {
            0
        } else {
            rng.below(gifts.len())
        };
        let gift = gifts.remove(idx);
        let mut copy = tpl.instantiate();
        copy.not_from_pool = true;
        state.apply_global_unit_auras(&mut copy);
        dark_gifts::give(&mut copy, gift.id, turn);
        opts.push(copy);
    }
    state.push_discover(opts);
}

fn cast_ritual(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, rng: &mut Rng) {
    for _ in 0..2 {
        let mut cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
            .iter()
            .filter(|t| t.tavern_tier == 7)
            .collect();
        let mut opts = Vec::with_capacity(3);
        while opts.len() < 3 && !cands.is_empty() {
            let idx = if cands.len() == 1 {
                0
            } else {
                rng.below(cands.len())
            };
            let mut u = cands.remove(idx).instantiate();
            u.not_from_pool = true;
            state.apply_global_unit_auras(&mut u);
            opts.push(u);
        }
        state.push_discover(opts);
    }
}

fn cast_secrecy(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, rng: &mut Rng) {
    let mut cands: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier == 7)
        .collect();
    let mut opts = Vec::with_capacity(3);
    while opts.len() < 3 && !cands.is_empty() {
        let idx = if cands.len() == 1 {
            0
        } else {
            rng.below(cands.len())
        };
        let mut u = cands.remove(idx).instantiate();
        u.not_from_pool = true;
        u.make_golden();
        u.intrinsic_golden = true;
        state.apply_global_unit_auras(&mut u);
        opts.push(u);
    }
    state.push_discover(opts);
}

fn cast_story(
    state: &mut TavernState,
    _: &Unit,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    match target {
        MinionSlot::Board(pos) => {
            if pos < state.board.len() {
                for &kw in &BONUS_KEYWORDS {
                    cards::grant_board_keyword(state, pos, kw, false, pool, rng);
                }
            }
        }
        MinionSlot::Shop(idx) => {
            if let Some(u) = state.shop.get_mut(idx) {
                for &kw in &BONUS_KEYWORDS {
                    u.apply_keyword(kw, false);
                }
            }
        }
    }
}

fn cast_strike_oil(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state.auras.base_max_gold_bonus += 4;
    state.max_gold += 4;
    state.gold += 4;
}

fn cast_wisdomball(state: &mut TavernState, _: &Unit, _: usize, _: &mut CardPool, _: &mut Rng) {
    state
        .auras
        .add_effect(TIMEWARPED_WISDOMBALL, 1, EffectDuration::Turn);
}

fn wisdomball_after_refresh(state: &mut TavernState, _: &mut PlayerEffect, rng: &mut Rng) {
    // 40% chance of a helpful Refresh: give minions in the Tavern +2/+2 (or copy a friendly minion).
    if rng.below(5) >= 2 {
        return;
    }
    if !state.board.is_empty() && state.shop.len() < MAX_SHOP_SIZE && rng.below(2) == 0 {
        let pick = rng.below(state.board.len());
        if let Some(tpl) = cards::template(state.board[pick].card_id) {
            let mut copy = tpl.instantiate();
            copy.not_from_pool = true;
            state.apply_global_unit_auras(&mut copy);
            state.shop.push(copy);
            return;
        }
    }
    for u in &mut state.shop {
        if !u.is_spell {
            u.add_stats(2, 2);
        }
    }
}
