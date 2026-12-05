//! Timewarped Tavern Pirate and Quilboar minions (`docs/timewarp.md`, Patch 37.2).
//!
//! Implemented (25 of 25):
//! - Minor (10): `Timewarped Breakout`, `Timewarped Busker`, `Timewarped Cutlassier`,
//!   `Timewarped Geomancer`, `Timewarped Jazzer`, `Timewarped Pagle`, `Timewarped Piper`,
//!   `Timewarped Prophet of the Boar`, `Timewarped Sailor`, `Timewarped Scrapsmith`
//! - Major (15): `Timewarped Bandit`, `Timewarped Bloodbinder`, `Timewarped Bonker`,
//!   `Timewarped Collector`, `Timewarped Concierge`, `Timewarped Deliverer`,
//!   `Timewarped Endurer`, `Timewarped Flat Tusk`, `Timewarped Gem Smuggler`,
//!   `Timewarped Gemsplitter`, `Timewarped Lil' Quilboar`, `Timewarped Looter`,
//!   `Timewarped Peggy`, `Timewarped Plunderer`, `Timewarped Raider`

use crate::cards::{
    self, spells, tokens, ActivateTargetKind, BoardCtx, CardFlags, CardTemplate,
    DeathrattleContext, Played, RallyCtx,
};
use crate::events::Event;
use crate::model::{CardId, EffectDuration, Keyword, PlayerEffect, Tribe, Unit};
use crate::rng::Rng;
use crate::tavern::{CardPool, MinionSlot, TavernState, MAX_SHOP_SIZE};

use super::base;

// ---- Minor Timewarp minions ----
pub const TIMEWARPED_BREAKOUT: CardId = 136_278;
pub const TIMEWARPED_BUSKER: CardId = 126_235;
pub const TIMEWARPED_CUTLASSIER: CardId = 135_989;
pub const TIMEWARPED_GEOMANCER: CardId = 127_430;
pub const TIMEWARPED_JAZZER: CardId = 127_431;
pub const TIMEWARPED_PAGLE: CardId = 127_182;
pub const TIMEWARPED_PIPER: CardId = 127_096;
pub const TIMEWARPED_PROPHET_OF_THE_BOAR: CardId = 135_964;
pub const TIMEWARPED_SAILOR: CardId = 127_733;
pub const TIMEWARPED_SCRAPSMITH: CardId = 135_966;

// ---- Major Timewarp minions ----
pub const TIMEWARPED_BANDIT: CardId = 127_868;
pub const TIMEWARPED_BLOODBINDER: CardId = 126_583;
pub const TIMEWARPED_BONKER: CardId = 126_974;
pub const TIMEWARPED_COLLECTOR: CardId = 129_114;
pub const TIMEWARPED_CONCIERGE: CardId = 136_300;
pub const TIMEWARPED_DELIVERER: CardId = 136_302;
pub const TIMEWARPED_ENDURER: CardId = 136_133;
pub const TIMEWARPED_FLAT_TUSK: CardId = 135_904;
pub const TIMEWARPED_GEM_SMUGGLER: CardId = 136_135;
pub const TIMEWARPED_GEMSPLITTER: CardId = 128_117;
pub const TIMEWARPED_LIL_QUILBOAR: CardId = 127_877;
pub const TIMEWARPED_LOOTER: CardId = 136_304;
pub const TIMEWARPED_PEGGY: CardId = 127_508;
pub const TIMEWARPED_PLUNDERER: CardId = 126_580;
pub const TIMEWARPED_RAIDER: CardId = 126_578;

pub fn templates() -> Vec<CardTemplate> {
    vec![
        timewarped_breakout(),
        timewarped_busker(),
        timewarped_cutlassier(),
        timewarped_geomancer(),
        timewarped_jazzer(),
        timewarped_pagle(),
        timewarped_piper(),
        timewarped_prophet_of_the_boar(),
        timewarped_sailor(),
        timewarped_scrapsmith(),
        timewarped_bandit(),
        timewarped_bloodbinder(),
        timewarped_bonker(),
        timewarped_collector(),
        timewarped_concierge(),
        timewarped_deliverer(),
        timewarped_endurer(),
        timewarped_flat_tusk(),
        timewarped_gem_smuggler(),
        timewarped_gemsplitter(),
        timewarped_lil_quilboar(),
        timewarped_looter(),
        timewarped_peggy(),
        timewarped_plunderer(),
        timewarped_raider(),
    ]
}

// ============================================================================
// 1. Timewarped Breakout (`136278`, `BG37_Giant_230`)
// Battlecry, Deathrattle, and Rally: Get a Lockbox. If you already have one,
// it opens 1 (2 if Golden) turn(s) sooner instead.
// ============================================================================

fn timewarped_breakout() -> CardTemplate {
    base(TIMEWARPED_BREAKOUT)
        .on_battlecry(|state, unit, _, _, rng| breakout_battlecry(state, unit, rng))
        .on_deathrattle(breakout_deathrattle)
        .on_rally(breakout_rally)
}

fn breakout_battlecry(state: &mut TavernState, unit: &Unit, rng: &mut Rng) {
    let accel = unit.golden_mult() as u32;
    if let Some(idx) = state
        .hand
        .iter()
        .position(|c| c.card_id == tokens::SPELL_LOCKBOX && c.lockbox_turns_left > 0)
    {
        state.hand[idx].lockbox_turns_left =
            state.hand[idx].lockbox_turns_left.saturating_sub(accel);
        if state.hand[idx].lockbox_turns_left == 0 {
            spells::lockbox::open_lockbox(state, idx, rng);
        }
    } else {
        state.add_to_hand(tokens::make_lockbox());
    }
}

fn breakout_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let accel = dying.golden_mult() as u32;
    if let Some(idx) = ctx
        .hand
        .iter()
        .position(|c| c.card_id == tokens::SPELL_LOCKBOX && c.lockbox_turns_left > 0)
    {
        ctx.hand[idx].lockbox_turns_left = ctx.hand[idx].lockbox_turns_left.saturating_sub(accel);
    } else {
        ctx.add_to_hand(tokens::make_lockbox());
    }
}

fn breakout_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let accel = if ctx.is_golden { 2 } else { 1 };
    if let Some(lb) = ctx
        .hand
        .iter_mut()
        .chain(ctx.generated_hand.iter_mut())
        .find(|c| c.card_id == tokens::SPELL_LOCKBOX && c.lockbox_turns_left > 0)
    {
        lb.lockbox_turns_left = lb.lockbox_turns_left.saturating_sub(accel);
    } else {
        ctx.generated_hand.push(tokens::make_lockbox());
    }
    Vec::new()
}

// ============================================================================
// 2. Timewarped Busker (`126235`, `BG34_Giant_001`)
// Battlecry and Deathrattle: Gain 1 (2 if Golden) Gold next turn.
// ============================================================================

fn timewarped_busker() -> CardTemplate {
    base(TIMEWARPED_BUSKER)
        .on_battlecry(|state, unit, _, _, _| {
            state.bonus_gold_next_turn += unit.golden_mult() as u32;
        })
        .on_deathrattle(|dying, ctx| {
            ctx.auras.add_effect(
                TIMEWARPED_BUSKER,
                dying.golden_mult() as u32,
                EffectDuration::Game,
            );
        })
        .on_player_after_combat(|state, effect, _| {
            let stacks = std::mem::take(&mut effect.stacks);
            state.bonus_gold_next_turn += stacks;
        })
        .on_player_turn_start(|state, effect| {
            let stacks = std::mem::take(&mut effect.stacks);
            state.bonus_gold_next_turn += stacks;
        })
}

// ============================================================================
// 3. Timewarped Cutlassier (`135989`, `BG37_516`)
// Mission: Add 15 cards to your hand for your Tavern spells to give an extra
// +5/+5 (+10/+10 if Golden) this game. (15 left!)
// ============================================================================

const CUTLASSIER_THRESHOLD: i32 = 15;

fn timewarped_cutlassier() -> CardTemplate {
    base(TIMEWARPED_CUTLASSIER)
        .with_flags(CardFlags::MISSION)
        .on_card_gained(cutlassier_card_gained)
        .on_combat_card_added_to_hand(cutlassier_combat_card_added)
        .on_post_combat(cutlassier_post_combat)
}

fn cutlassier_card_gained(state: &mut TavernState, self_idx: usize, _card: &Unit) {
    let unit = &mut state.board[self_idx];
    if unit.threshold_triggered {
        return;
    }
    unit.counter += 1;
    if unit.counter >= CUTLASSIER_THRESHOLD {
        unit.threshold_triggered = true;
        let bonus = 5 * unit.golden_mult();
        state.auras.spell_bonus_atk += bonus;
        state.auras.spell_bonus_hp += bonus;
    }
}

fn cutlassier_combat_card_added(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let unit = &mut ctx.board[self_idx];
    if unit.threshold_triggered {
        return;
    }
    unit.counter += 1;
    if unit.counter >= CUTLASSIER_THRESHOLD {
        unit.threshold_triggered = true;
        let bonus = 5 * unit.golden_mult();
        ctx.auras.spell_bonus_atk += bonus;
        ctx.auras.spell_bonus_hp += bonus;
    }
}

fn cutlassier_post_combat(pre_combat: &Unit, post_combat_units: &[Unit], tavern_unit: &mut Unit) {
    if let Some(post) = post_combat_units.iter().find(|u| u.id == pre_combat.id) {
        tavern_unit.counter = post.counter;
        tavern_unit.threshold_triggered = post.threshold_triggered;
    }
}

// ============================================================================
// 4. Timewarped Geomancer (`127430`, `BG34_Giant_305`)
// Avenge (5): Get a (2 if Golden) Blood Gem(s). Your Blood Gems give an extra
// +1/+1 (+2/+2 if Golden) this game.
// ============================================================================

fn timewarped_geomancer() -> CardTemplate {
    base(TIMEWARPED_GEOMANCER)
        .with_flags(CardFlags::AVENGE)
        .on_friendly_death(geomancer_friendly_death)
}

fn geomancer_friendly_death(ctx: &mut BoardCtx<'_>, self_idx: usize, _dying: &Unit) {
    if !ctx.in_combat || !ctx.board[self_idx].avenge(5) {
        return;
    }
    let mult = ctx.board[self_idx].golden_mult();
    ctx.auras.blood_gem_bonus_atk += mult;
    ctx.auras.blood_gem_bonus_hp += mult;
    for _ in 0..mult {
        ctx.add_to_hand(tokens::make_blood_gem());
    }
}

// ============================================================================
// 5. Timewarped Jazzer (`127431`, `BG34_Giant_306`)
// Deathrattle: Your Blood Gems give an extra +2 (+4 if Golden) Health this game.
// ============================================================================

fn timewarped_jazzer() -> CardTemplate {
    base(TIMEWARPED_JAZZER).on_deathrattle(|dying, ctx| {
        ctx.auras.blood_gem_bonus_hp += 2 * dying.golden_mult();
    })
}

// ============================================================================
// 6. Timewarped Pagle (`127182`, `BG34_Giant_208`)
// Once per combat, when this attacks and kills a minion, get a (2 if Golden)
// Triple Reward(s).
// ============================================================================

fn timewarped_pagle() -> CardTemplate {
    base(TIMEWARPED_PAGLE)
        .on_combat_start(|u| u.counter = 0)
        .on_attack_kill(pagle_attack_kill)
}

fn pagle_attack_kill(ctx: &mut BoardCtx<'_>, self_idx: usize, _victim: &Unit) {
    if !ctx.in_combat || ctx.board[self_idx].counter > 0 {
        return;
    }
    ctx.board[self_idx].counter = 1;
    let mult = ctx.board[self_idx].golden_mult();
    let tier = ctx.hero_tier;
    for _ in 0..mult {
        ctx.add_to_hand(tokens::make_triple_reward(tier));
    }
}

// ============================================================================
// 7. Timewarped Piper (`127096`, `BG34_Giant_069`)
// Whenever this takes damage, your Blood Gems give an extra +1 (+2 if Golden)
// Attack this game. (3 times per combat.)
// ============================================================================

fn timewarped_piper() -> CardTemplate {
    base(TIMEWARPED_PIPER)
        .on_combat_start(|u| u.counter = 0)
        .on_damage_taken_ctx(piper_damage_taken)
}

fn piper_damage_taken(ctx: &mut BoardCtx<'_>, self_idx: usize, amount: i32) {
    if !ctx.in_combat || amount <= 0 {
        return;
    }
    let unit = &mut ctx.board[self_idx];
    if unit.counter >= 3 {
        return;
    }
    unit.counter += 1;
    ctx.auras.blood_gem_bonus_atk += unit.golden_mult();
}

// ============================================================================
// 8. Timewarped Prophet of the Boar (`135964`, `BG37_Giant_815`)
// Taunt. After you play a Quilboar, get a (2 if Golden) Blood Gem(s) and play
// another (2 more if Golden) on this.
// ============================================================================

fn timewarped_prophet_of_the_boar() -> CardTemplate {
    base(TIMEWARPED_PROPHET_OF_THE_BOAR).on_after_friendly_play(prophet_after_friendly_play)
}

fn prophet_after_friendly_play(
    state: &mut TavernState,
    self_idx: usize,
    played: &Played,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    if played.magnetized || !played.from_hand || !played.tribe.matches(Tribe::Quilboar) {
        return;
    }
    let mult = state.board[self_idx].golden_mult();
    for _ in 0..mult {
        state.add_to_hand(tokens::make_blood_gem());
    }
    state.board[self_idx].play_blood_gems(mult as u32, &state.auras);
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}

// ============================================================================
// 9. Timewarped Sailor (`127733`, `BG34_Giant_589`)
// Divine Shield. The Tavern offers an extra Pirate (2 extra Pirates if Golden)
// whenever it is Refreshed.
// ============================================================================

fn ensure_board_effect(state: &mut TavernState, card_id: CardId) {
    if state.auras.effect_stacks(card_id) == 0 {
        state.auras.add_effect(card_id, 1, EffectDuration::Game);
    }
}

fn clear_board_effect_if_absent(state: &mut TavernState, card_id: CardId) {
    if !state.board.iter().any(|u| u.card_id == card_id) {
        state.auras.effects.retain(|e| e.card_id != card_id);
    }
}

fn timewarped_sailor() -> CardTemplate {
    base(TIMEWARPED_SAILOR)
        .on_play_or_magnetize(|state, _| ensure_board_effect(state, TIMEWARPED_SAILOR))
        .on_turn_start(|state, _, _, _| ensure_board_effect(state, TIMEWARPED_SAILOR))
        .on_after_action(|state, _, _, _| ensure_board_effect(state, TIMEWARPED_SAILOR))
        .on_sell(|state, _, _, _| clear_board_effect_if_absent(state, TIMEWARPED_SAILOR))
        .on_player_after_refresh(sailor_after_refresh)
}

fn sailor_after_refresh(state: &mut TavernState, effect: &mut PlayerEffect, rng: &mut Rng) {
    let extra: usize = state
        .board
        .iter()
        .filter(|u| u.card_id == TIMEWARPED_SAILOR)
        .map(|u| u.golden_mult() as usize)
        .sum();
    if extra == 0 {
        effect.stacks = 0;
        return;
    }
    let tier = state.tavern_tier.max(1);
    let pirates: Vec<&CardTemplate> = cards::game_templates(&state.auras)
        .iter()
        .filter(|t| t.tavern_tier <= tier && t.tribe.matches(Tribe::Pirate))
        .collect();
    if pirates.is_empty() {
        return;
    }
    for _ in 0..extra {
        if state.shop.len() >= MAX_SHOP_SIZE {
            break;
        }
        let pick = if pirates.len() == 1 {
            0
        } else {
            rng.below(pirates.len())
        };
        let mut minion = pirates[pick].instantiate();
        minion.not_from_pool = true;
        state.apply_shop_auras(&mut minion);
        state.shop.push(minion);
    }
}

// ============================================================================
// 10. Timewarped Scrapsmith (`135966`, `BG37_Giant_816`)
// Battlecry and Deathrattle: Get a (2 if Golden) Blood Gem(s) that gives a
// Quilboar Taunt, Divine Shield, or Reborn.
// ============================================================================

fn timewarped_scrapsmith() -> CardTemplate {
    base(TIMEWARPED_SCRAPSMITH)
        .on_battlecry(|state, unit, _, _, rng| {
            for _ in 0..unit.golden_mult() {
                let code = 1 + rng.below(3) as i32;
                state.add_to_hand(tokens::make_blood_gem_with_keyword(code));
            }
        })
        .on_deathrattle(|dying, ctx| {
            for _ in 0..dying.golden_mult() {
                let code = 1 + ctx.rng.below(3) as i32;
                ctx.add_to_hand(tokens::make_blood_gem_with_keyword(code));
            }
        })
}

// ============================================================================
// 11. Timewarped Bandit (`127868`, `BG34_PreMadeChamp_078`)
// Activate (0): Discard a card for this to play 4 (8 if Golden) Blood Gems on
// all your minions.
// ============================================================================

fn timewarped_bandit() -> CardTemplate {
    base(TIMEWARPED_BANDIT)
        .with_activate_target(ActivateTargetKind::HandCard)
        .on_activate(bandit_activate)
}

fn bandit_activate(
    state: &mut TavernState,
    source_pos: usize,
    target_pos: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let Some(hand_idx) = target_pos else {
        return;
    };
    if hand_idx >= state.hand.len() {
        return;
    }
    let gems = (4 * state.board[source_pos].golden_mult()) as u32;
    state.discard_hand_card(hand_idx, pool, rng);
    for u in &mut state.board {
        u.play_blood_gems(gems, &state.auras);
    }
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}

// ============================================================================
// 13. Timewarped Bonker (`126974`, `BG34_Giant_102`)
// Windfury. Rally: This plays 2 (4 if Golden) permanent Blood Gems on all your
// other minions.
// ============================================================================

fn timewarped_bonker() -> CardTemplate {
    base(TIMEWARPED_BONKER).on_rally(bonker_rally)
}

fn bonker_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let gems = if ctx.is_golden { 4 } else { 2 };
    for idx in 0..ctx.board.len() {
        if idx == ctx.attacker_pos || ctx.board[idx].health <= 0 {
            continue;
        }
        let (da, dh) = cards::play_blood_gems_on_board_unit(
            ctx.board,
            idx,
            gems,
            ctx.auras,
            ctx.in_combat,
        );
        if ctx.in_combat {
            let u = &mut ctx.board[idx];
            u.perm_atk_gained += da;
            u.perm_hp_gained += dh;
            u.perm_blood_gems_gained += gems;
        }
        let u = &ctx.board[idx];
        ctx.events.push(Event::StatBuff {
            side: ctx.side,
            unit: u.id,
            atk_delta: da,
            hp_delta: dh,
            attack: u.attack,
            health: u.health,
            reason: "Timewarped Bonker",
        });
    }
    Vec::new()
}

// ============================================================================
// 14. Timewarped Collector (`129114`, `BG34_Giant_680`)
// Also damages adjacent minions. Rally: If you control another Golden minion,
// gain Divine Shield.
// ============================================================================

fn timewarped_collector() -> CardTemplate {
    base(TIMEWARPED_COLLECTOR)
        .with_flags(CardFlags::CLEAVE)
        .on_rally(collector_rally)
}

fn collector_rally(ctx: &mut RallyCtx<'_>) -> Vec<Unit> {
    let has_other_golden = ctx
        .board
        .iter()
        .enumerate()
        .any(|(i, u)| i != ctx.attacker_pos && u.health > 0 && u.is_golden);
    if has_other_golden {
        ctx.board[ctx.attacker_pos].apply_keyword(Keyword::DivineShield, false);
    }
    Vec::new()
}

// ============================================================================
// 16. Timewarped Deliverer (`136302`, `BG37_Giant_232`)
// Activate (2): Discover a (two if Golden) Golden Tier 4 minion(s).
// ============================================================================

fn timewarped_deliverer() -> CardTemplate {
    base(TIMEWARPED_DELIVERER).on_activate(deliverer_activate)
}

fn deliverer_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let count = state.board[source_pos].golden_mult();
    for _ in 0..count {
        let mut opts = pool.draw_discover_options(4, 3, rng);
        for opt in &mut opts {
            opt.make_golden();
            state.apply_global_unit_auras(opt);
        }
        if !opts.is_empty() {
            state.push_discover(opts);
        }
    }
}

// ============================================================================
// 17. Timewarped Endurer (`136133`, `BG37_Giant_811`)
// After you play a Blood Gem on a minion, give it Resilient until next turn.
// (3 times per turn, 6 if Golden.)
// ============================================================================

fn total_blood_gems_played(state: &TavernState) -> i32 {
    state
        .board
        .iter()
        .chain(&state.shop)
        .map(|u| u.blood_gems_played as i32)
        .sum()
}

fn timewarped_endurer() -> CardTemplate {
    base(TIMEWARPED_ENDURER)
        .on_reset_turn_charges(|u| u.charges = (3 * u.golden_mult()) as u32)
        .on_made_golden(|u| u.charges = (u.charges + 3).min(6))
        .on_play_or_magnetize(|state, unit| {
            unit.counter = total_blood_gems_played(state);
        })
        .on_turn_start(|state, self_idx, _, _| {
            state.board[self_idx].counter = total_blood_gems_played(state);
            state.board[self_idx].threshold_triggered = false;
        })
        .on_after_action(|state, self_idx, _, _| {
            state.board[self_idx].counter = total_blood_gems_played(state);
            state.board[self_idx].threshold_triggered = false;
        })
        .on_spell_cast(|state, self_idx, _, _| {
            // Mark that the spell currently resolving is a Tavern spell (not a Blood Gem).
            state.board[self_idx].threshold_triggered = true;
        })
        .on_after_targeted_spell(endurer_after_targeted_spell)
        .on_after_spell_cast(|state, self_idx, _, _| {
            state.board[self_idx].threshold_triggered = false;
            state.board[self_idx].counter = total_blood_gems_played(state);
        })
}

fn endurer_after_targeted_spell(
    state: &mut TavernState,
    self_idx: usize,
    target: MinionSlot,
    pool: &mut CardPool,
    rng: &mut Rng,
) {
    let total = total_blood_gems_played(state);
    let endurer = &mut state.board[self_idx];
    let is_tavern_spell = endurer.threshold_triggered;
    let gem_played = !is_tavern_spell && total > endurer.counter;
    endurer.counter = total;
    if !gem_played || endurer.charges == 0 {
        return;
    }
    endurer.charges -= 1;
    match target {
        MinionSlot::Board(pos) => {
            cards::grant_board_keyword(state, pos, Keyword::Resilient, true, pool, rng);
        }
        MinionSlot::Shop(idx) => {
            if let Some(u) = state.shop.get_mut(idx) {
                u.apply_temp_keyword(Keyword::Resilient);
            }
        }
    }
}

// ============================================================================
// 18. Timewarped Flat Tusk (`135904`, `BG37_Giant_810`)
// Whenever you spend 5 Gold, this plays a (two if Golden) Blood Gem(s) on all
// your Quilboar. (5 Gold left!)
// ============================================================================

fn timewarped_flat_tusk() -> CardTemplate {
    base(TIMEWARPED_FLAT_TUSK).on_gold_spent(flat_tusk_gold_spent)
}

fn flat_tusk_gold_spent(
    state: &mut TavernState,
    self_idx: usize,
    amount: u32,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let tusk = &mut state.board[self_idx];
    tusk.counter += amount as i32;
    let mut gems = 0u32;
    while tusk.counter >= 5 {
        tusk.counter -= 5;
        gems += tusk.golden_mult() as u32;
    }
    if gems == 0 {
        return;
    }
    for u in &mut state.board {
        if u.tribe.matches(Tribe::Quilboar) {
            u.play_blood_gems(gems, &state.auras);
        }
    }
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}

// ============================================================================
// 19. Timewarped Gem Smuggler (`136135`, `BG37_Giant_812`)
// Battlecry and Activate (0): This plays 2 (4 if Golden) Blood Gems on all
// your other minions.
// ============================================================================

fn timewarped_gem_smuggler() -> CardTemplate {
    base(TIMEWARPED_GEM_SMUGGLER)
        .on_battlecry(gem_smuggler_battlecry)
        .on_activate(gem_smuggler_activate)
}

fn gem_smuggler_battlecry(
    state: &mut TavernState,
    unit: &mut Unit,
    board_pos: usize,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let gems = (2 * unit.golden_mult()) as u32;
    let skip_pos = if unit.id != 0 {
        state
            .board
            .get(board_pos)
            .filter(|u| u.id == unit.id)
            .map(|_| board_pos)
    } else {
        None
    };
    for (idx, u) in state.board.iter_mut().enumerate() {
        if skip_pos != Some(idx) {
            u.play_blood_gems(gems, &state.auras);
        }
    }
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}

fn gem_smuggler_activate(
    state: &mut TavernState,
    source_pos: usize,
    _: Option<usize>,
    _: &mut CardPool,
    rng: &mut Rng,
) {
    let gems = (2 * state.board[source_pos].golden_mult()) as u32;
    for (idx, u) in state.board.iter_mut().enumerate() {
        if idx != source_pos {
            u.play_blood_gems(gems, &state.auras);
        }
    }
    cards::resolve_pending_effects(&mut state.board, &state.auras, rng);
}

// ============================================================================
// 20. Timewarped Gemsplitter (`128117`, `BG34_Giant_644`)
// Divine Shield. After a friendly minion loses Divine Shield, your Blood Gems
// give an extra +1 (+2 if Golden) Attack this game.
// ============================================================================

fn timewarped_gemsplitter() -> CardTemplate {
    base(TIMEWARPED_GEMSPLITTER).on_after_friendly_divine_shield_lost(|ctx, self_idx| {
        ctx.auras.blood_gem_bonus_atk += ctx.board[self_idx].golden_mult();
    })
}

// ============================================================================
// 21. Timewarped Lil' Quilboar (`127877`, `BG34_Giant_608`)
// Reborn. Deathrattle: This plays 3 (6 if Golden) Blood Gems on all your
// Quilboar.
// ============================================================================

fn timewarped_lil_quilboar() -> CardTemplate {
    base(TIMEWARPED_LIL_QUILBOAR).on_deathrattle(lil_quilboar_deathrattle)
}

fn lil_quilboar_deathrattle(dying: &Unit, ctx: &mut DeathrattleContext<'_>) {
    let gems = (3 * dying.golden_mult()) as u32;
    for idx in 0..ctx.board.len() {
        if ctx.board[idx].health > 0 && ctx.board[idx].tribe.matches(Tribe::Quilboar) {
            let (atk_delta, hp_delta) = cards::play_blood_gems_on_board_unit(
                ctx.board,
                idx,
                gems,
                ctx.auras,
                ctx.in_combat,
            );
            if atk_delta != 0 || hp_delta != 0 {
                let u = &ctx.board[idx];
                ctx.events.push(Event::StatBuff {
                    side: ctx.side,
                    unit: u.id,
                    atk_delta,
                    hp_delta,
                    attack: u.attack,
                    health: u.health,
                    reason: "Timewarped Lil' Quilboar",
                });
            }
        }
    }
    cards::resolve_pending_effects(ctx.board, ctx.auras, ctx.rng);
}

// ============================================================================
// 22. Timewarped Looter (`136304`, `BG37_Giant_233`)
// Whenever the Tavern would offer a minion from Tier 2 (Tier 3 if Golden) or
// below, it offers a Bounty instead.
// ============================================================================

fn timewarped_looter() -> CardTemplate {
    base(TIMEWARPED_LOOTER)
        .on_play_or_magnetize(|state, _| ensure_board_effect(state, TIMEWARPED_LOOTER))
        .on_turn_start(|state, _, _, _| ensure_board_effect(state, TIMEWARPED_LOOTER))
        .on_after_action(|state, _, _, _| ensure_board_effect(state, TIMEWARPED_LOOTER))
        .on_sell(|state, _, _, _| clear_board_effect_if_absent(state, TIMEWARPED_LOOTER))
        .on_player_after_refresh(looter_after_refresh)
}

fn looter_after_refresh(state: &mut TavernState, effect: &mut PlayerEffect, rng: &mut Rng) {
    let max_tier = state
        .board
        .iter()
        .filter(|u| u.card_id == TIMEWARPED_LOOTER)
        .map(|u| if u.is_golden { 3 } else { 2 })
        .max();
    let Some(max_tier) = max_tier else {
        effect.stacks = 0;
        return;
    };
    for slot in &mut state.shop {
        if !slot.is_spell && slot.tavern_tier <= max_tier {
            *slot = spells::draw_random_bounty(rng);
        }
    }
}

// ============================================================================
// 23. Timewarped Peggy (`127508`, `BG34_Giant_327`)
// Whenever a card is added to your hand, give your Pirates +1/+1 (twice if
// Golden).
// ============================================================================

fn timewarped_peggy() -> CardTemplate {
    base(TIMEWARPED_PEGGY)
        .on_card_gained(peggy_card_gained)
        .on_combat_card_added_to_hand(peggy_combat_card_added)
}

fn peggy_card_gained(state: &mut TavernState, self_idx: usize, _card: &Unit) {
    let repeats = state.board[self_idx].golden_mult();
    for _ in 0..repeats {
        for u in &mut state.board {
            if u.tribe.matches(Tribe::Pirate) {
                u.add_stats(1, 1);
            }
        }
    }
}

fn peggy_combat_card_added(ctx: &mut BoardCtx<'_>, self_idx: usize) {
    let repeats = ctx.board[self_idx].golden_mult();
    for _ in 0..repeats {
        for idx in 0..ctx.board.len() {
            if ctx.board[idx].health > 0 && ctx.board[idx].tribe.matches(Tribe::Pirate) {
                ctx.buff_unit(idx, 1, 1, "Timewarped Peggy");
            }
        }
    }
}

// ============================================================================
// 24. Timewarped Plunderer (`126580`, `BG34_PreMadeChamp_067`)
// Deathrattle: Increase your maximum Gold by 2 (4 if Golden).
// ============================================================================

fn timewarped_plunderer() -> CardTemplate {
    base(TIMEWARPED_PLUNDERER).on_deathrattle(|dying, ctx| {
        ctx.auras.base_max_gold_bonus += (2 * dying.golden_mult()) as u32;
    })
}

// ============================================================================
// 25. Timewarped Raider (`126578`, `BG34_PreMadeChamp_065`)
// After you play a card from Tier 4 or above, give your Pirates +3/+2 (twice
// if Golden).
// ============================================================================

fn timewarped_raider() -> CardTemplate {
    base(TIMEWARPED_RAIDER)
        .on_after_friendly_play(raider_after_friendly_play)
        .on_spell_cast(raider_spell_cast)
}

fn raider_buff_pirates(state: &mut TavernState, self_idx: usize) {
    let repeats = state.board[self_idx].golden_mult();
    for _ in 0..repeats {
        for u in &mut state.board {
            if u.tribe.matches(Tribe::Pirate) {
                u.add_stats(3, 2);
            }
        }
    }
}

fn raider_after_friendly_play(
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
        .or_else(|| crate::timewarp::data(played.card_id).map(|d| d.tier))
        .unwrap_or_else(|| {
            if !played.magnetized && played.board_pos < state.board.len() {
                state.board[played.board_pos].tavern_tier
            } else {
                0
            }
        });
    if tier >= 4 {
        raider_buff_pirates(state, self_idx);
    }
}

fn raider_spell_cast(state: &mut TavernState, self_idx: usize, _: &mut CardPool, _: &mut Rng) {
    let Some(spell_id) = state.auras.last_tavern_spell_cast else {
        return;
    };
    let tier = spells::spell_by_id(spell_id)
        .map(|s| s.tavern_tier)
        .unwrap_or(0);
    if tier >= 4 {
        raider_buff_pirates(state, self_idx);
    }
}

// ============================================================================
// 24. Timewarped Bloodbinder (`126583`, `BG34_PreMadeChamp_076`)
// Activate (0): Get 5 (10 if Golden) Blood Gems. They also count as Tavern spells.
// ============================================================================

fn timewarped_bloodbinder() -> CardTemplate {
    base(TIMEWARPED_BLOODBINDER).on_activate(bloodbinder_activate)
}

fn bloodbinder_activate(
    state: &mut TavernState,
    source_pos: usize,
    _target_pos: Option<usize>,
    _pool: &mut CardPool,
    _rng: &mut Rng,
) {
    let count = 5 * state.board[source_pos].golden_mult();
    for _ in 0..count {
        state.add_to_hand(tokens::make_tavern_blood_gem());
    }
}

// ============================================================================
// 25. Timewarped Concierge (`136300`, `BG37_Giant_231`)
// Tavern spells that give stats cost (1) ((2) if Golden) less.
// ============================================================================

fn timewarped_concierge() -> CardTemplate {
    base(TIMEWARPED_CONCIERGE).on_board_buy_discount(concierge_buy_discount)
}

fn concierge_buy_discount(state: &TavernState, self_idx: usize, card: &Unit) -> u32 {
    if card.is_spell
        && spells::is_tavern_spell(card.card_id)
        && spells::is_stat_giving_tavern_spell(card.card_id)
    {
        state.board[self_idx].golden_mult() as u32
    } else {
        0
    }
}
