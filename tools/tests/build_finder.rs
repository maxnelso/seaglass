use seaglass::DeityKind;
use seaglass_tools::build_finder::cycle::{plan_turn_cycles, ProbeMode};
use seaglass_tools::build_finder::pool::PoolModel;
use seaglass_tools::build_finder::report::{format_json, format_markdown};
use seaglass_tools::build_finder::rollout::{
    heuristic_order_board, instantiate_core, simulate_growth_turns,
};
use seaglass_tools::build_finder::search::multiset_jaccard;
use seaglass_tools::build_finder::{find_builds, CardSetSpec, FinderConfig};

#[test]
fn tier_probabilities_and_economy_cycle_detection() {
    let cards: Vec<String> = vec![
        "Alleycat",
        "Sellemental",
        "Kalecgos, Arcane Aspect",
        "Brann Bronzebeard",
        "Electric Synthesizer",
        "Emerald Proto-Whelp",
        "Catacomb Crasher",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let model = PoolModel::from_spec(&CardSetSpec::CustomCards(cards), false, false)
        .expect("custom card pool should build");

    let alley_id = model
        .minions
        .iter()
        .find(|t| t.name == "Alleycat")
        .unwrap()
        .card_id;
    let crasher_id = model
        .minions
        .iter()
        .find(|t| t.name == "Catacomb Crasher")
        .unwrap()
        .card_id;
    let selle_id = model
        .minions
        .iter()
        .find(|t| t.name == "Sellemental")
        .unwrap()
        .card_id;
    let kalec_id = model
        .minions
        .iter()
        .find(|t| t.name == "Kalecgos, Arcane Aspect")
        .unwrap()
        .card_id;
    let brann_id = model
        .minions
        .iter()
        .find(|t| t.name == "Brann Bronzebeard")
        .unwrap()
        .card_id;

    // Tier 1 (15 copies) vs Tier 6 (7 copies) exact ratio on an empty board.
    let p_t1 = model.expected_minion_per_roll(alley_id, &[]);
    let p_t6 = model.expected_minion_per_roll(crasher_id, &[]);
    let ratio = p_t1 / p_t6;
    assert!(
        (ratio - (15.0 / 7.0)).abs() < 1e-9,
        "expected Tier 1 / Tier 6 shop odds ratio 15/7, got {ratio}"
    );

    // Core board: Kalecgos + Brann + Emerald Proto-Whelp (3 units -> open cycle slots).
    let whelp_id = model
        .minions
        .iter()
        .find(|t| t.name == "Emerald Proto-Whelp")
        .unwrap()
        .card_id;
    let core = instantiate_core(&[(kalec_id, false), (brann_id, false), (whelp_id, false)], &model);
    let pool = model.make_card_pool(&core);

    let mut state = seaglass::TavernState::new();
    state.turn = 9;
    state.tavern_tier = model.shop_tier;
    state.include_shop_spells = true;
    state.board = core.clone();
    state.sync_all_auras();

    let plan = plan_turn_cycles(
        &state,
        core.len(),
        &model,
        &pool,
        10.0,
        20,
        ProbeMode::Full,
        false,
        123,
    );
    assert!(
        !plan.selected.is_empty(),
        "Kalecgos + Brann board must discover positive-value cycle cards"
    );

    // Verify Battlecry minion (`Alleycat` or `Electric Synthesizer`) is selected and has strong
    // economy refund (`Alleycat` + `Brann` summons 2 Tabbycats -> net cost <= 0g!).
    let alley_probe = plan.selected.iter().find(|(p, _)| p.unit.card_id == alley_id);
    assert!(
        alley_probe.is_some(),
        "Alleycat should be selected by Kalecgos + Brann cycle solver"
    );
    let (alley_p, _) = alley_probe.unwrap();
    assert!(
        alley_p.net_gold_cost <= 0.5,
        "Alleycat with Brann should refund gold via Tabbycats, got net_gold_cost={}",
        alley_p.net_gold_cost
    );
    assert!(
        alley_p.marginal_value > 0.0,
        "Alleycat with Kalecgos + Brann should buff Dragons, got {}",
        alley_p.marginal_value
    );

    // Verify Sellemental refunds Water Droplet (net cost ~ 1.0g instead of 2.0g) when probed on a
    // board with an Elemental / general play trigger, and verify 2x plain copies on core skip cycling.
    let double_selle = instantiate_core(&[(selle_id, false), (selle_id, false)], &model);
    let mut state2 = seaglass::TavernState::new();
    state2.turn = 9;
    state2.tavern_tier = model.shop_tier;
    state2.board = double_selle.clone();
    state2.sync_all_auras();
    let pool2 = model.make_card_pool(&double_selle);
    let plan2 = plan_turn_cycles(
        &state2,
        double_selle.len(),
        &model,
        &pool2,
        10.0,
        20,
        ProbeMode::Full,
        false,
        456,
    );
    assert!(
        !plan2.selected.iter().any(|(p, _)| p.unit.card_id == selle_id),
        "cycle probe must skip cycling a minion when 2 plain copies are already on core board"
    );
}

#[test]
fn catacomb_crasher_scales_permanently_via_combat_overflow() {
    let cards: Vec<String> = vec![
        "Catacomb Crasher",
        "Titus Rivendare",
        "Handless Forsaken",
        "Harmless Bonehead",
        "Ghastcoiler",
        "Sewer Rat",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let model = PoolModel::from_spec(&CardSetSpec::CustomCards(cards), false, false)
        .expect("crasher custom pool should build");

    let by_name = |n: &str| {
        model
            .minions
            .iter()
            .find(|t| t.name == n)
            .unwrap_or_else(|| panic!("missing {n}"))
            .card_id
    };

    let spec = vec![
        (by_name("Catacomb Crasher"), false),
        (by_name("Titus Rivendare"), false),
        (by_name("Ghastcoiler"), false),
        (by_name("Ghastcoiler"), false),
        (by_name("Handless Forsaken"), false),
        (by_name("Harmless Bonehead"), false),
        (by_name("Sewer Rat"), false),
    ];
    let mut units = instantiate_core(&spec, &model);
    heuristic_order_board(&mut units);

    // Titus & Catacomb Crasher must be protected on the right side of the board.
    let crasher_pos = units
        .iter()
        .position(|u| u.name == "Catacomb Crasher")
        .unwrap();
    let titus_pos = units
        .iter()
        .position(|u| u.name == "Titus Rivendare")
        .unwrap();
    assert!(
        crasher_pos >= 4 && titus_pos >= 4,
        "expected Catacomb Crasher ({crasher_pos}) and Titus ({titus_pos}) on right half of board"
    );

    let res = simulate_growth_turns(&units, &model, DeityKind::None, 3, 15, ProbeMode::Fast, 12, 77);
    assert!(
        res.total_combat_perm_growth > 10.0,
        "Catacomb Crasher overflow should generate permanent combat stat growth across turns, got {}",
        res.total_combat_perm_growth
    );
    let crasher_id = by_name("Catacomb Crasher");
    let final_crasher = res
        .final_state
        .board
        .iter()
        .find(|u| u.card_id == crasher_id)
        .unwrap();
    assert!(
        final_crasher.attack > 4 && final_crasher.health > 10,
        "Catacomb Crasher should permanently grow above base 4/10, got {}/{}",
        final_crasher.attack,
        final_crasher.health
    );

    // Also verify a 2-unit Stage 0 pair (`Catacomb Crasher` + `Harmless Bonehead`) triggers
    // excess summons via partial-board combat padding so bottom-up discovery sees its synergy!
    let pair_units = instantiate_core(
        &[
            (by_name("Catacomb Crasher"), false),
            (by_name("Harmless Bonehead"), false),
        ],
        &model,
    );
    let pair_res =
        simulate_growth_turns(&pair_units, &model, DeityKind::None, 2, 10, ProbeMode::Fast, 6, 88);
    assert!(
        pair_res.total_combat_perm_growth > 0.0,
        "2-unit Crasher + Bonehead pair must trigger excess summons during Stage 0 probing, got {}",
        pair_res.total_combat_perm_growth
    );
}

#[test]
fn end_to_end_pipeline_is_deterministic_across_threads_and_diverse() {
    let cards: Vec<String> = vec![
        // Dragon APM / Battlecry
        "Kalecgos, Arcane Aspect",
        "Brann Bronzebeard",
        "Emerald Proto-Whelp",
        "Electric Synthesizer",
        "Amber Guardian",
        "Persistent Poet",
        // Undead Crasher / Deathrattle
        "Catacomb Crasher",
        "Titus Rivendare",
        "Handless Forsaken",
        "Harmless Bonehead",
        "Ghastcoiler",
        // EoT / Murloc
        "Drakkari Enchanter",
        "Young Murk-Eye",
        "Primalfin Lookout",
        "Hackerfin",
        "Alleycat",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let mut cfg1 = FinderConfig {
        card_set: CardSetSpec::CustomCards(cards.clone()),
        top_k: 6,
        rollout_turns: 2,
        beam_width: 24,
        evo_generations: 3,
        max_apm_actions: 12,
        max_jaccard: 0.55,
        max_golden: 1,
        tournament_battles: 16,
        threads: 1,
        seed: 99,
        quiet: true,
        ..FinderConfig::default()
    };

    let rep1 = find_builds(&cfg1).expect("1-thread run should succeed");
    cfg1.threads = 4;
    let rep4 = find_builds(&cfg1).expect("4-thread run should succeed");

    assert!(!rep1.builds.is_empty(), "should discover at least one build");
    assert_eq!(rep1.builds.len(), rep4.builds.len());

    // Exact bit-for-bit determinism across thread counts.
    for (b1, b4) in rep1.builds.iter().zip(&rep4.builds) {
        let ids1: Vec<u32> = b1.units.iter().map(|u| u.card_id).collect();
        let ids4: Vec<u32> = b4.units.iter().map(|u| u.card_id).collect();
        assert_eq!(ids1, ids4, "build #{} unit IDs must match across thread counts", b1.rank);
        assert!(
            (b1.tournament_win_rate - b4.tournament_win_rate).abs() < 1e-12,
            "tournament winrate must be deterministic across thread counts"
        );
    }

    // Verify Markdown & JSON formatters succeed cleanly.
    let md = format_markdown(&rep1);
    assert!(md.contains("# Seaglass Build Finder Report"));
    assert!(md.contains("Optimal Warband"));
    let js = format_json(&rep1).expect("JSON report should serialize");
    assert!(js.contains("\"tournament_win_rate\""));

    // Verify Jaccard helper sanity.
    assert!((multiset_jaccard(&[1, 1, 2], &[1, 2, 3]) - 0.5).abs() < 1e-9);
}

#[test]
fn threshold_observers_and_refreshable_activates_are_detected() {
    let cards: Vec<String> = vec![
        "Sky Admiral Rogers",
        "Unbound Tempest",
        "Scaled Sovereign",
        "Sellemental",
        "Emerald Proto-Whelp",
        "Alleycat",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let model = PoolModel::from_spec(&CardSetSpec::CustomCards(cards), false, false)
        .expect("threshold pool should build");

    let by_name = |n: &str| {
        model
            .minions
            .iter()
            .find(|t| t.name == n)
            .unwrap_or_else(|| panic!("missing {n}"))
            .card_id
    };

    // 1. Unbound Tempest (play 3 Elementals -> gain highest-HP Tavern minion's stats) must detect
    //    Sellemental as a high-value cycle card under 3x batch threshold probing.
    let tempest_core = instantiate_core(&[(by_name("Unbound Tempest"), false)], &model);
    let tempest_pool = model.make_card_pool(&tempest_core);
    let mut st = seaglass::TavernState::new();
    st.turn = 9;
    st.tavern_tier = model.shop_tier;
    st.board = tempest_core;
    st.sync_all_auras();
    let plan = plan_turn_cycles(
        &st,
        1,
        &model,
        &tempest_pool,
        10.0,
        20,
        ProbeMode::Full,
        false,
        321,
    );
    let selle_id = by_name("Sellemental");
    assert!(
        plan.selected
            .iter()
            .any(|(p, _)| p.unit.card_id == selle_id && p.marginal_value > 1.0),
        "3x threshold probing must detect Sellemental triggering Unbound Tempest"
    );

    // 2. Sky Admiral Rogers (spend 9 Gold -> random Bounty) must detect cycling minions as positive EV.
    let rogers_core = instantiate_core(&[(by_name("Sky Admiral Rogers"), false)], &model);
    let rogers_pool = model.make_card_pool(&rogers_core);
    let mut st_r = seaglass::TavernState::new();
    st_r.turn = 9;
    st_r.tavern_tier = model.shop_tier;
    st_r.board = rogers_core;
    st_r.sync_all_auras();
    let plan_r = plan_turn_cycles(
        &st_r,
        1,
        &model,
        &rogers_pool,
        10.0,
        20,
        ProbeMode::Full,
        false,
        654,
    );
    assert!(
        !plan_r.selected.is_empty(),
        "3x threshold probing must detect spending 9 Gold triggering Sky Admiral Rogers"
    );

    // 3. Scaled Sovereign (Activate 2: Dragonstorm; refresh after playing a Dragon) must credit
    //    cycling Dragons (`Emerald Proto-Whelp`) with positive value via mid-turn re-activation.
    let sov_core = instantiate_core(
        &[
            (by_name("Scaled Sovereign"), false),
            (by_name("Scaled Sovereign"), false),
        ],
        &model,
    );
    let sov_pool = model.make_card_pool(&sov_core);
    let mut st_s = seaglass::TavernState::new();
    st_s.turn = 9;
    st_s.tavern_tier = model.shop_tier;
    st_s.board = sov_core;
    st_s.sync_all_auras();
    let plan_s = plan_turn_cycles(
        &st_s,
        2,
        &model,
        &sov_pool,
        10.0,
        20,
        ProbeMode::Full,
        false,
        987,
    );
    let whelp_id = by_name("Emerald Proto-Whelp");
    let summary: Vec<(String, f64, f64)> = plan_s
        .selected
        .iter()
        .map(|(p, _)| (p.unit.name.clone(), p.net_gold_cost, p.marginal_value))
        .collect();
    assert!(
        plan_s
            .selected
            .iter()
            .any(|(p, _)| p.unit.card_id == whelp_id && p.marginal_value > 0.5),
        "Scaled Sovereign must detect Dragon cycling refreshing Dragonstorm Activate; got: {:?}",
        summary
    );
}

#[test]
fn eot_keyword_scalers_value_and_target_bonus_keywords() {
    let model = PoolModel::from_spec(
        &CardSetSpec::Tribes(vec![
            seaglass::Tribe::Quilboar,
            seaglass::Tribe::Murloc,
            seaglass::Tribe::Dragon,
        ]),
        false,
        false,
    )
    .expect("pool model");
    let by_name = |name: &str| -> seaglass::CardId {
        model
            .minions
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .card_id
    };

    // Core board with `Earthsong Shaman` (plays Blood Gems per Bonus Keyword at End of Turn) +
    // `Drakkari Enchanter` + `Sanguine Champion` + `Temple Keeper` (Activate 0: +2 Bonus Keywords).
    let core = instantiate_core(
        &[
            (by_name("Sanguine Champion"), true),
            (by_name("Young Murk-Eye"), true),
            (by_name("Earthsong Shaman"), true),
            (by_name("Drakkari Enchanter"), true),
            (by_name("Temple Keeper"), true),
        ],
        &model,
    );
    let mut pool = model.make_card_pool(&core);
    let mut st = seaglass::TavernState::new();
    st.turn = 9;
    st.gold = 10;
    st.tavern_tier = model.shop_tier;
    st.auras.blood_gem_bonus_atk = 10;
    st.auras.blood_gem_bonus_hp = 10;
    st.board = core;
    st.sync_all_auras();

    // 1. `Temple Keeper`'s Activate(0) must empirically target `Earthsong Shaman` (not bigger-stat
    //    `Young Murk-Eye` or `Sanguine Champion`) because EoT Blood Gems scale with its keywords.
    let shaman_id = by_name("Earthsong Shaman");
    let mut rng = seaglass::Rng::new(777);
    seaglass_tools::build_finder::cycle::fire_board_activates(&mut st, 5, &mut pool, &mut rng);
    let shaman = st.board.iter().find(|u| u.card_id == shaman_id).unwrap();
    let shaman_kws = seaglass::model::BONUS_KEYWORDS
        .iter()
        .filter(|&&kw| shaman.has_keyword(kw))
        .count();
    assert!(
        shaman_kws >= 4,
        "Temple Keeper must direct its Bonus Keywords onto Earthsong Shaman, got {} keywords",
        shaman_kws
    );

    // 2. On a fresh board without Temple Keeper, `Fortify` (Taunt) and `Hog Watcher` (Divine Shield
    //    Blood Gem) must be selected in `plan_turn_cycles` with huge EoT keyword lift.
    let core2 = instantiate_core(
        &[
            (by_name("Sanguine Champion"), true),
            (by_name("Young Murk-Eye"), true),
            (by_name("Earthsong Shaman"), true),
            (by_name("Drakkari Enchanter"), true),
        ],
        &model,
    );
    let pool2 = model.make_card_pool(&core2);
    let mut st2 = seaglass::TavernState::new();
    st2.turn = 9;
    st2.gold = 10;
    st2.tavern_tier = model.shop_tier;
    st2.auras.blood_gem_bonus_atk = 10;
    st2.auras.blood_gem_bonus_hp = 10;
    st2.board = core2;
    st2.sync_all_auras();
    let plan = plan_turn_cycles(
        &st2,
        4,
        &model,
        &pool2,
        10.0,
        20,
        ProbeMode::Full,
        false,
        888,
    );
    let hog_id = by_name("Hog Watcher");
    assert!(
        plan.selected
            .iter()
            .any(|(p, _)| p.unit.card_id == hog_id && p.marginal_value > 100.0),
        "Hog Watcher (Divine Shield Blood Gem) must get large EoT lift on Earthsong Shaman board"
    );
    assert!(
        plan.selected
            .iter()
            .any(|(p, _)| p.unit.name == "Fortify" && p.marginal_value > 100.0),
        "Fortify (Taunt) must get large EoT lift on Earthsong Shaman board"
    );
}

#[test]
fn in_combat_power_ladder_measures_goldrinn_and_banana_slamma_largeness() {
    let model = PoolModel::from_spec(&CardSetSpec::Tribes(vec![seaglass::Tribe::Beast]), false, false)
        .expect("beast pool");
    let by_name = |name: &str| -> seaglass::CardId {
        model
            .minions
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .card_id
    };

    // Golden Goldrinn + Macaw + Banana Slamma + Sewer Lord + Titus has modest Tavern stats after
    // 6 turns, yet explodes in combat via mid-combat Goldrinn triggers + Banana Slamma tripling.
    let core = instantiate_core(
        &[
            (by_name("Monstrous Macaw"), true),
            (by_name("Goldrinn, the Great Wolf"), true),
            (by_name("Goldrinn, the Great Wolf"), true),
            (by_name("Sewer Lord"), true),
            (by_name("Banana Slamma"), true),
            (by_name("Banana Slamma"), true),
            (by_name("Titus Rivendare"), true),
        ],
        &model,
    );
    let res = simulate_growth_turns(
        &core,
        &model,
        DeityKind::None,
        6,
        20,
        ProbeMode::Full,
        16,
        0xBEE5_7777,
    );
    let avg_tavern_atk = res
        .final_state
        .board
        .iter()
        .map(|u| u.attack.max(0) as f64)
        .sum::<f64>()
        / (res.final_state.board.len().max(1) as f64);

    // Compare against a plain vanilla 7-unit board with the EXACT same Tavern stats.
    let mut vanilla_st = seaglass::TavernState::new();
    vanilla_st.tavern_tier = 6;
    let avg_i = avg_tavern_atk.round() as i32;
    for i in 0..7 {
        vanilla_st
            .board
            .push(seaglass::Unit::new(format!("Vanilla {i}"), avg_i, avg_i).with_tavern_tier(6));
    }
    let base_scale = seaglass_tools::build_finder::rollout::base_curve_scale(6, 7);
    let base_g = seaglass_tools::build_finder::rollout::curve_gauntlet_at_scale(base_scale, 7);
    let (v_wr, _) = seaglass_tools::build_finder::rollout::evaluate_against_gauntlet(
        &vanilla_st,
        &base_g,
        16,
        0xBEE5_8888,
    );
    let vanilla_eff = seaglass_tools::build_finder::rollout::measure_combat_power_rating(
        &vanilla_st,
        base_scale,
        v_wr,
        7,
        12,
        0xBEE5_9999,
    );

    assert!(
        res.effective_combat_scale > avg_tavern_atk * 1.5
            && res.effective_combat_scale > vanilla_eff * 1.8,
        "in-combat power ladder must reflect Goldrinn + Banana Slamma combat largeness above Tavern stats (effective={:.1}, avg_tavern_atk={:.1}, vanilla_eff={:.1})",
        res.effective_combat_scale,
        avg_tavern_atk,
        vanilla_eff
    );
}

#[test]
fn tier7_and_timewarp_include_immortal_and_respect_shop_rules() {
    // 1. `--tier7` includes Tier 7 minions AND Tier 7 Tavern spells (`Sacred Gift`).
    let t7_model = PoolModel::from_spec(&CardSetSpec::FullCatalog { include_tier7: true }, true, false)
        .expect("tier7 pool");
    assert!(
        t7_model.minions.iter().any(|t| t.tavern_tier == 7),
        "Tier 7 pool must contain Tier 7 minions"
    );
    assert!(
        t7_model.spells.iter().any(|s| s.name == "Sacred Gift"),
        "Tier 7 pool must include Tier 7 Tavern spells (Sacred Gift)"
    );
    assert_eq!(t7_model.shop_tier, 6);
    assert_eq!(t7_model.max_pool_tier, 7);

    // 2. `--timewarp` includes `Timewarped Immortal` as a core candidate, NEVER rolls it in Bob's
    //    shop, and `heuristic_order_board` flanks it between the two biggest minions so its Start
    //    of Combat stats-copying triggers for full double-neighbor value.
    let tw_model = PoolModel::from_spec(
        &CardSetSpec::Tribes(vec![seaglass::Tribe::Mech]),
        false,
        true,
    )
    .expect("timewarp mech pool");
    let immortal = tw_model
        .minions
        .iter()
        .find(|t| t.name == "Timewarped Immortal")
        .expect("Timewarped Immortal must be in Mech Timewarp pool");
    assert!(tw_model.is_timewarp_card(immortal.card_id));
    assert_eq!(
        tw_model.expected_minion_per_roll(immortal.card_id, &[]),
        0.0,
        "Timewarped minions must never be rolled from Bob's Tavern shop"
    );

    let mut board = vec![
        seaglass::Unit::new("Small Support", 4, 8),
        immortal.instantiate(),
        seaglass::Unit::new("Big A", 2000, 2000),
        seaglass::Unit::new("Tiny Support", 2, 4),
        seaglass::Unit::new("Big B", 1800, 1800),
    ];
    board[1].make_golden();
    seaglass_tools::build_finder::rollout::heuristic_order_board(&mut board);
    let pos = board
        .iter()
        .position(|u| u.card_id == immortal.card_id)
        .unwrap();
    assert_eq!(
        pos, 1,
        "Timewarped Immortal must be placed at index 1 between the two largest minions"
    );
    assert!(
        board[0].attack >= 1800 && board[2].attack >= 1800,
        "Timewarped Immortal's neighbors must be the two biggest bodies"
    );

    // Verify in-combat power ladder registers `Timewarped Immortal`'s huge Start-of-Combat stats
    // compared to the exact same board with a plain 16/16 in its slot.
    let mut st = seaglass::TavernState::new();
    st.tavern_tier = 6;
    st.board = board.clone();
    let base_scale = seaglass_tools::build_finder::rollout::base_curve_scale(8, 5);
    let base_g = seaglass_tools::build_finder::rollout::curve_gauntlet_at_scale(base_scale, 5);
    let (wr, _) = seaglass_tools::build_finder::rollout::evaluate_against_gauntlet(
        &st,
        &base_g,
        16,
        0x71DE_1111,
    );
    let eff = seaglass_tools::build_finder::rollout::measure_combat_power_rating(
        &st,
        base_scale,
        wr,
        5,
        12,
        0x71DE_2222,
    );

    let mut plain_board = board;
    plain_board[pos] = seaglass::Unit::new("Plain 16/16", 16, 16);
    let mut st_plain = seaglass::TavernState::new();
    st_plain.tavern_tier = 6;
    st_plain.board = plain_board;
    let (wr_plain, _) = seaglass_tools::build_finder::rollout::evaluate_against_gauntlet(
        &st_plain,
        &base_g,
        16,
        0x71DE_1111,
    );
    let eff_plain = seaglass_tools::build_finder::rollout::measure_combat_power_rating(
        &st_plain,
        base_scale,
        wr_plain,
        5,
        12,
        0x71DE_2222,
    );
    assert!(
        eff > eff_plain * 2.0 && eff >= 1200.0,
        "Golden Timewarped Immortal flanked by 2000/2000 + 1800/1800 must register >2x combat scale vs plain 16/16 (eff={:.1}, plain={:.1})",
        eff,
        eff_plain
    );
}

#[test]
fn futurefin_flighty_scout_and_bloodfin_scholar_hand_support() {
    let model = PoolModel::from_spec(&CardSetSpec::Tribes(vec![seaglass::Tribe::Murloc]), true, false)
        .expect("murloc tier7 pool");
    let by_name = |name: &str| -> seaglass::CardId {
        model
            .minions
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .card_id
    };

    // 1. `Futurefin` + `Drakkari Enchanter` + `Flighty Scout`:
    //    `Flighty Scout` must seat in `state.hand` (not on board), get pumped by `Futurefin` every
    //    End of Turn, and summon its buffed copies at Start of Combat without filler blocking it.
    let ff_id = by_name("Futurefin");
    let scout_id = by_name("Flighty Scout");
    let drak_id = by_name("Drakkari Enchanter");
    let choral_id = by_name("Choral Mrrrglr");
    let core_ff = instantiate_core(
        &[
            (ff_id, true),
            (ff_id, true),
            (drak_id, true),
            (choral_id, true),
            (scout_id, true),
        ],
        &model,
    );
    let res_ff = seaglass_tools::build_finder::rollout::simulate_growth_turns(
        &core_ff,
        &model,
        seaglass::DeityKind::None,
        6,
        24,
        ProbeMode::Full,
        16,
        0xF070_F1A1,
    );
    assert!(
        !res_ff.final_state.board.iter().any(|u| u.card_id == scout_id),
        "Flighty Scout must be seated in hand, not on the board"
    );
    let scout_in_hand = res_ff
        .final_state
        .hand
        .iter()
        .find(|u| u.card_id == scout_id)
        .expect("Flighty Scout must remain in state.hand");
    assert!(
        scout_in_hand.attack >= 500 && scout_in_hand.health >= 500,
        "Futurefin + Drakkari must massively buff Flighty Scout in hand (got {}/{})",
        scout_in_hand.attack,
        scout_in_hand.health
    );
    assert!(
        res_ff.effective_combat_scale >= 400.0,
        "Futurefin + Golden Flighty Scout + Choral Mrrrglr must achieve strong combat scale (got {:.1})",
        res_ff.effective_combat_scale
    );

    // 2. `Bloodfin Scholar` + `Drakkari Enchanter`:
    //    Must empirically detect `board_reads_hand_tavern_spell`, buy & hold a Tavern spell in hand
    //    via `KeepInHand`, keep it across turns, and loop copies of it at End of Turn.
    let scholar_id = by_name("Bloodfin Scholar");
    let core_bs = instantiate_core(&[(scholar_id, true), (scholar_id, true), (drak_id, true)], &model);
    let pool_bs = model.make_card_pool(&core_bs);
    let mut st_bs = seaglass::TavernState::new();
    st_bs.turn = 9;
    st_bs.tavern_tier = model.shop_tier;
    st_bs.board = core_bs.clone();
    st_bs.sync_all_auras();
    assert!(
        seaglass_tools::build_finder::cycle::board_reads_hand_tavern_spell(
            &st_bs,
            core_bs.len(),
            &pool_bs,
            &model.spells,
            0xB100_DF1A,
        ),
        "Bloodfin Scholar must be detected purely empirically as reading a hand Tavern spell"
    );
    let res_bs = seaglass_tools::build_finder::rollout::simulate_growth_turns(
        &core_bs,
        &model,
        seaglass::DeityKind::None,
        6,
        24,
        ProbeMode::Full,
        16,
        0xB100_DF1B,
    );
    let held_spell = res_bs
        .final_state
        .hand
        .iter()
        .find(|c| c.is_spell && seaglass::cards::spells::is_tavern_spell(c.card_id));
    assert!(
        held_spell.is_some(),
        "Bloodfin Scholar rollout must acquire and hold a Tavern spell in hand across turns"
    );
    assert!(
        res_bs.total_eot_growth > 100.0,
        "Bloodfin Scholar looping a held Tavern spell with Drakkari must produce large EoT growth (got {:.1})",
        res_bs.total_eot_growth
    );
}

#[test]
fn drain_discovers_handles_deep_eot_chains_and_preserves_murk_eye_adjacency() {
    let model = PoolModel::from_spec(
        &CardSetSpec::Tribes(vec![
            seaglass::Tribe::Demon,
            seaglass::Tribe::Mech,
            seaglass::Tribe::Murloc,
        ]),
        true,
        false,
    )
    .expect("pool model");
    let by_name = |name: &str| -> seaglass::CardId {
        model
            .minions
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .card_id
    };

    let drak_id = by_name("Drakkari Enchanter");
    let murk_id = by_name("Young Murk-Eye");
    let junker_id = by_name("Clunker Junker");
    let boxer_id = by_name("Polarizing Beatboxer");
    let champ_id = by_name("Champion of Sargeras");

    let core = instantiate_core(
        &[
            (drak_id, true),
            (murk_id, true),
            (murk_id, true),
            (junker_id, true),
            (boxer_id, true),
            (boxer_id, true),
            (champ_id, true),
        ],
        &model,
    );
    let mut res = seaglass_tools::build_finder::rollout::simulate_growth_turns(
        &core,
        &model,
        seaglass::DeityKind::None,
        4,
        24,
        ProbeMode::Full,
        12,
        0xD15C_07E4,
    );
    assert!(
        res.final_state.discover_pending.is_none(),
        "drain_discovers must completely empty >8-Discover EoT chains (Clunker Junker + 2x Murk-Eye + Drakkari)"
    );

    let g = seaglass_tools::build_finder::rollout::curve_gauntlet_at_scale(
        res.effective_combat_scale.round().max(520.0) as i32,
        7,
    );
    let _ = seaglass_tools::build_finder::rollout::optimize_positioning(
        &mut res.final_state,
        &model,
        &g,
        16,
        0xD15C_07E5,
    );

    // Every `Young Murk-Eye` must remain adjacent to at least one Battlecry minion (`Clunker Junker`
    // or `Champion of Sargeras`) after `optimize_positioning`.
    let b = &res.final_state.board;
    for (i, u) in b.iter().enumerate() {
        if u.card_id == murk_id {
            let adj_bc = (i > 0 && seaglass::cards::hooks(b[i - 1].card_id).battlecry.is_some())
                || (i + 1 < b.len()
                    && seaglass::cards::hooks(b[i + 1].card_id).battlecry.is_some());
            assert!(
                adj_bc,
                "Young Murk-Eye at pos {i} lost Battlecry adjacency after optimize_positioning: {:?}",
                b.iter().map(|x| &x.name).collect::<Vec<_>>()
            );
        }
    }
}
