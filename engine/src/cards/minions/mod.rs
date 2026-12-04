//! Minion card definitions: every active Solo minion (Tavern Tiers 1-7, Patch 37.2), and the
//! implemented Duos-exclusive minions ([`duos_catalog`]), retired Solo pool minions
//! ([`solo_out_of_pool_catalog`]), and the minions only trinkets give ([`trinket_catalog`]), one
//! module per card.
//!
//! Each module declares its card's `ID`, `NAME` and `template()` (stats, tribe, keywords and
//! [`CardHooks`](crate::cards::CardHooks)) plus the functions implementing its effects. All
//! Tavern and Combat hook dispatch lives in [`crate::cards`].

pub mod abyssal_envoy;
pub mod accord_o_tron;
pub mod air_baller;
pub mod air_revenant;
pub mod all_seeing_elder;
pub mod alleycat;
pub mod amber_guardian;
pub mod ambitious_cannoneer;
pub mod ambitious_recruit;
pub mod ancestral_automaton;
pub mod annoy_o_module;
pub mod apprentice_of_sefin;
pub mod arcane_behemoth;
pub mod ashen_corruptor;
pub mod aureate_laureate;
pub mod auto_accelerator;
pub mod auto_assembler;
pub mod auto_reveille;
pub mod azsharan_cutlassier;
pub mod balinda_stonehearth;
pub mod baltharak;
pub mod banana_slamma;
pub mod barrier_banshee;
pub mod bassgill;
pub mod batty_terrorguard;
pub mod bigwig_bandit;
pub mod bile_spitter;
pub mod bilgewater_breakout;
pub mod blade_collector;
pub mod bloodfin_scholar;
pub mod bloodsnout_warlord;
pub mod blue_volumizer;
pub mod blue_whelp;
pub mod bonker;
pub mod boom_in_a_box;
pub mod bot_launcher;
pub mod bottom_feeder;
pub mod brain_rotter;
pub mod bramble_tunneler;
pub mod brann_bronzebeard;
pub mod bream_counter;
pub mod bristleback_bully;
pub mod bronze_timewalker;
pub mod bronze_warden;
pub mod brutal_bristlethorn;
pub mod bubble_gunner;
pub mod buzzing_vermin;
pub mod cadaver_caretaker;
pub mod cage_gnawer;
pub mod captain_sanders;
pub mod cataclysmic_harbinger;
pub mod catacomb_crasher;
pub mod champion_of_sargeras;
pub mod charging_czarina;
pub mod choral_mrrrglr;
pub mod clever_castaway;
pub mod clunker_junker;
pub mod conveyor_construct;
pub mod cord_puller;
pub mod costume_enthusiast;
pub mod crackling_cyclone;
pub mod crafty_cookfire;
pub mod crater_miner;
pub mod crimson_vindicator;
pub mod crooked_banker;
pub mod crypt_crawler;
pub mod cthrax_wrecker;
pub mod cunning_chameleon;
pub mod cut_rate_crewman;
pub mod cutthroat_kthir;
pub mod dark_dazzler;
pub mod dark_paradox;
pub mod dark_puppeteer;
pub mod dauntless_adventurer;
pub mod de_volition_ist;
pub mod dead_bellringer;
pub mod deadly_spore;
pub mod deathly_striker;
pub mod deathstrider;
pub mod decoy_conjurer;
pub mod deepwater_chieftain;
pub mod defense_mechanism;
pub mod deflect_o_bot;
pub mod deft_deserter;
pub mod desert_duelist;
pub mod devilish_distractor;
pub mod devout_hellcaller;
pub mod diremuck_forager;
pub mod disguised_graverobber;
pub mod divine_sparkbot;
pub mod doting_dracthyr;
pub mod doubloon_grifter;
pub mod dr_booms_monster;
pub mod draconic_warden;
pub mod drakkari_enchanter;
pub mod dream_inquisitor;
pub mod driftaway_djinni;
pub mod drifting_sacrifice;
pub mod drone_duplicator;
pub mod drustfallen_butcher;
pub mod dune_dweller;
pub mod earthsong_shaman;
pub mod eclectic_musician;
pub mod efficient_engineer;
pub mod effusive_dancer;
pub mod elder_moonbeast;
pub mod electric_synthesizer;
pub mod elemental_of_surprise;
pub mod elite_navigator;
pub mod emerald_proto_whelp;
pub mod en_djinn_blazer;
pub mod enchanted_sentinel;
pub mod enterprising_escapee;
pub mod eredar_escapist;
pub mod erupting_eyestalk;
pub mod eternal_knight;
pub mod eternal_summoner;
pub mod eternal_tycoon;
pub mod expert_aviator;
pub mod faceless_converter;
pub mod faceless_manipulator;
pub mod faceless_necromancer;
pub mod faceless_operative;
pub mod falling_sky_golem;
pub mod fearless_foodie;
pub mod feisty_freshwater;
pub mod felboar;
pub mod felfire_conjurer;
pub mod fetid_corroder;
pub mod fire_baller;
pub mod fire_forged_evoker;
pub mod firelands_fugitive;
pub mod firescale_hoarder;
pub mod flaming_enforcer;
pub mod flighty_scout;
pub mod flittering_bat;
pub mod flourishing_frostling;
pub mod flying_monkey;
pub mod forest_rover;
pub mod forsaken_weaver;
pub mod free_travel_winner;
pub mod freedom_fighter;
pub mod friendly_geist;
pub mod friendly_saloonkeeper;
pub mod fruit_vendor;
pub mod future_fighter;
pub mod futurefin;
pub mod gatekeeper_amalgam;
pub mod gathering_stormer;
pub mod gearfin;
pub mod gem_rat;
pub mod generous_geomancer;
pub mod gentle_djinni;
pub mod geomagus_roogug;
pub mod ghastcoiler;
pub mod glambot;
pub mod glim_guardian;
pub mod goldrinn_the_great_wolf;
pub mod gorloc_gardener;
pub mod gormling_gourmet;
pub mod grave_narrator;
pub mod graveyard_skulker;
pub mod great_direwolf;
pub mod great_wolf_cub;
pub mod greedy_conniver;
pub mod green_volumizer;
pub mod greymist_infiltrator;
pub mod gunpowder_courier;
pub mod hackerfin;
pub mod hammer_hero;
pub mod handless_forsaken;
pub mod harbinger_aphlass;
pub mod hardy_felhound;
pub mod harmless_bonehead;
pub mod headhunter_gryphon;
pub mod heroic_broodmother;
pub mod heroic_underdog;
pub mod highkeeper_ra;
pub mod hired_mount;
pub mod hoarding_hyena;
pub mod hog_watcher;
pub mod holy_vanguard;
pub mod hooktusk_master_marauder;
pub mod hopebringer;
pub mod hostile_haggler;
pub mod hot_air_surveyor;
pub mod humming_bird;
pub mod humongozz;
pub mod ichoron_the_protector;
pub mod ignition_specialist;
pub mod imp_erial;
pub mod imp_lusionist;
pub mod imposing_percussionist;
pub mod insatiable_urzul;
pub mod intrepid_botanist;
pub mod iron_groundskeeper;
pub mod jailbird_juggernaut;
pub mod joyous;
pub mod jumping_jack;
pub mod junk_jouster;
pub mod kalecgos_arcane_aspect;
pub mod kangors_apprentice;
pub mod kelp_keeper;
pub mod laboratory_assistant;
pub mod land_upheaver;
pub mod leeroy_the_reckless;
pub mod leyline_surfacer;
pub mod lichling_hoarder;
pub mod light_generator;
pub mod living_azerite;
pub mod living_prison;
pub mod locked_up_mutineer;
pub mod loti_devilsaur_form;
pub mod lovesick_balladist;
pub mod loyal_mobster;
pub mod lullabot;
pub mod lurking_leviathan;
pub mod lurking_lionfish;
pub mod magicfin_mycologist;
pub mod magtheridon_prime;
pub mod malchezaar_prince_of_dance;
pub mod manari_messenger;
pub mod manasaber;
pub mod mangled_bandit;
pub mod mantid_king;
pub mod mantid_queen;
pub mod maritime_extortionist;
pub mod maw_caster;
pub mod mechagnome_interpreter;
pub mod merciless_warden;
pub mod mind_muck;
pub mod mindbender_ghursha;
pub mod mindbending_recruiter;
pub mod mirror_monster;
pub mod mishmash;
pub mod monstrous_macaw;
pub mod moon_bacon_jazzer;
pub mod mummifier;
pub mod murcules;
pub mod mysterious_kthir;
pub mod nadina_the_red;
pub mod nerubian_deathswarmer;
pub mod nether_drake;
pub mod nightmare_corroder;
pub mod nightmare_par_tea_guest;
pub mod nonchalant_napper;
pub mod nraqi_frostcaller;
pub mod nraqi_sapper;
pub mod obsessive_artisan;
pub mod obsidian_ravager;
pub mod ominous_ooze;
pub mod ominous_seer;
pub mod orc_estra_conductor;
pub mod ossifier;
pub mod pain_promoter;
pub mod parasitic_fleshling;
pub mod passenger;
pub mod patient_scout;
pub mod patrolling_gargoyle;
pub mod patron_gatherer;
pub mod peggy_sturdybone;
pub mod persistent_poet;
pub mod plaguerunner;
pub mod plunder_pal;
pub mod polarizing_beatboxer;
pub mod prickly_piper;
pub mod primalfin_lookout;
pub mod primitive_painter;
pub mod private_chef;
pub mod prodigious_tusker;
pub mod prosthetic_hand;
pub mod prototype_builder;
pub mod proud_privateer;
pub mod puddle_prancer;
pub mod ravaging_scorpid;
pub mod razorfen_flapper;
pub mod razorfen_geomancer;
pub mod razorfen_vineweaver;
pub mod red_volumizer;
pub mod redtusk_thornraiser;
pub mod reef_explorer;
pub mod refreshing_anomaly;
pub mod relentless_deflector;
pub mod rescue_bot;
pub mod resourceful_robot;
pub mod reverber_drake;
pub mod ribbiting_magician;
pub mod risen_rider;
pub mod roadboar;
pub mod roaring_recruiter;
pub mod rodeo_performer;
pub mod rot_hide_gnoll;
pub mod runic_arcanist;
pub mod rusted_reggie;
pub mod ruthless_pursuer;
pub mod sacrificial_wrathguard;
pub mod sandy;
pub mod sanguine_champion;
pub mod sanguine_refiner;
pub mod sanlayn_scribe;
pub mod saronite_colossus;
pub mod scaled_sovereign;
pub mod scaretaker;
pub mod scarlet_skull;
pub mod scarlet_survivor;
pub mod scrap_scraper;
pub mod selfless_sightseer;
pub mod sellemental;
pub mod sewer_escapee;
pub mod sewer_lord;
pub mod sewer_rat;
pub mod sha_of_fear;
pub mod shackled_shade;
pub mod shadowdancer;
pub mod shamanic_tidecaller;
pub mod shambling_shadowfiend;
pub mod shield_of_the_legion;
pub mod shifty_snake;
pub mod ship_master_eudora;
pub mod shipwrecked_rascal;
pub mod shoalfin_mystic;
pub mod sickly_ooze;
pub mod silent_deliverer;
pub mod sindorei_straight_shot;
pub mod sky_admiral_rogers;
pub mod sky_hatch_runaway;
pub mod sly_infiltrator;
pub mod snare_trapper;
pub mod snarky_shark;
pub mod snazzy_phantom;
pub mod snow_baller;
pub mod soul_rewinder;
pub mod soulkeeping_jailer;
pub mod southsea_busker;
pub mod spark_snapper;
pub mod sprightly_scarab;
pub mod squirky;
pub mod stalwart_kodo;
pub mod stitched_salvager;
pub mod stone_age_slab;
pub mod storm_splitter;
pub mod support_system;
pub mod surfing_sylvar;
pub mod surging_sanctifier;
pub mod suspicious_prisonguard;
pub mod tad;
pub mod tainted_tormentor;
pub mod tarecgosa;
pub mod tasty_lobster;
pub mod tavern_tempest;
pub mod temple_keeper;
pub mod tenacious_thorn_witch;
pub mod the_last_one_standing;
pub mod the_shadow_of_doubt;
pub mod thorned_trailblazer;
pub mod three_lil_quilboar;
pub mod thunder_knight;
pub mod thundering_abomination;
pub mod tichondrius;
pub mod tide_oracle_morgl;
pub mod timecapn_hooktail;
pub mod timeless_mount;
pub mod titus_rivendare;
pub mod tortollan_blue_shell;
pub mod transport_reactor;
pub mod trapped_clapper;
pub mod treasure_parrot;
pub mod trench_fighter;
pub mod tsunami_surfer;
pub mod turbo_hogrider;
pub mod turquoise_skitterer;
pub mod tusked_camper;
pub mod twilight_tidehunter;
pub mod twilight_traverser;
pub mod twisted_wrathguard;
pub mod tyrael;
pub mod ucha_the_mighty;
pub mod ultraviolet_ascendant;
pub mod unbound_tempest;
pub mod underrot_infestor;
pub mod underrot_spawn;
pub mod unwilling_slacker;
pub mod utility_drone;
pub mod very_hungry_winterfinner;
pub mod veteran_brigand;
pub mod vicious_mindslasher;
pub mod victorious_geomant;
pub mod vindictive_preacher;
pub mod void_pup_trainer;
pub mod voidpriest_cloner;
pub mod voidtouched_geopriestess;
pub mod wanderer_cho;
pub mod wandering_willbreaker;
pub mod wave_watcher;
pub mod waveling;
pub mod well_wisher;
pub mod wheeled_crewmate;
pub mod wildfire_elemental;
pub mod wintergrasp_ghoul;
pub mod wizened_captain;
pub mod wolf_pup;
pub mod wrath_weaver;
pub mod young_mukla;
pub mod young_murk_eye;
pub mod zoatroid;

use crate::cards::CardTemplate;

/// All 251 active Solo minions, grouped by Tavern Tier.
///
/// The order matters: it is the order of the shared card pool and of random picks among a
/// tier's minions, so add new cards at the end of their tier's group.
pub fn catalog() -> Vec<CardTemplate> {
    vec![
        // Tier 1
        joyous::template(),
        zoatroid::template(),
        wrath_weaver::template(),
        ominous_seer::template(),
        scarlet_survivor::template(),
        crackling_cyclone::template(),
        dune_dweller::template(),
        cord_puller::template(),
        lullabot::template(),
        bubble_gunner::template(),
        flighty_scout::template(),
        aureate_laureate::template(),
        razorfen_geomancer::template(),
        tusked_camper::template(),
        harmless_bonehead::template(),
        risen_rider::template(),
        alleycat::template(),
        cut_rate_crewman::template(),
        emerald_proto_whelp::template(),
        manasaber::template(),
        patron_gatherer::template(),
        rot_hide_gnoll::template(),
        // Tier 2
        bilgewater_breakout::template(),
        brain_rotter::template(),
        decoy_conjurer::template(),
        electric_synthesizer::template(),
        fire_baller::template(),
        humming_bird::template(),
        laboratory_assistant::template(),
        mechagnome_interpreter::template(),
        nerubian_deathswarmer::template(),
        patient_scout::template(),
        roadboar::template(),
        scarlet_skull::template(),
        sellemental::template(),
        snow_baller::template(),
        soul_rewinder::template(),
        tad::template(),
        tarecgosa::template(),
        underrot_spawn::template(),
        very_hungry_winterfinner::template(),
        wandering_willbreaker::template(),
        annoy_o_module::template(),
        shoalfin_mystic::template(),
        ambitious_cannoneer::template(),
        ancestral_automaton::template(),
        bristleback_bully::template(),
        free_travel_winner::template(),
        future_fighter::template(),
        hardy_felhound::template(),
        hostile_haggler::template(),
        moon_bacon_jazzer::template(),
        obsessive_artisan::template(),
        patrolling_gargoyle::template(),
        sewer_rat::template(),
        young_mukla::template(),
        // Tier 3
        intrepid_botanist::template(),
        surfing_sylvar::template(),
        abyssal_envoy::template(),
        accord_o_tron::template(),
        amber_guardian::template(),
        blue_whelp::template(),
        deadly_spore::template(),
        diremuck_forager::template(),
        disguised_graverobber::template(),
        drifting_sacrifice::template(),
        fearless_foodie::template(),
        handless_forsaken::template(),
        iron_groundskeeper::template(),
        locked_up_mutineer::template(),
        malchezaar_prince_of_dance::template(),
        mangled_bandit::template(),
        mummifier::template(),
        prosthetic_hand::template(),
        sprightly_scarab::template(),
        timecapn_hooktail::template(),
        trapped_clapper::template(),
        treasure_parrot::template(),
        waveling::template(),
        wildfire_elemental::template(),
        bot_launcher::template(),
        crypt_crawler::template(),
        deflect_o_bot::template(),
        driftaway_djinni::template(),
        erupting_eyestalk::template(),
        faceless_necromancer::template(),
        flying_monkey::template(),
        graveyard_skulker::template(),
        great_wolf_cub::template(),
        greymist_infiltrator::template(),
        imp_erial::template(),
        monstrous_macaw::template(),
        peggy_sturdybone::template(),
        prickly_piper::template(),
        prototype_builder::template(),
        reverber_drake::template(),
        ruthless_pursuer::template(),
        sickly_ooze::template(),
        squirky::template(),
        tenacious_thorn_witch::template(),
        tsunami_surfer::template(),
        // Tier 4
        rescue_bot::template(),
        ashen_corruptor::template(),
        banana_slamma::template(),
        bigwig_bandit::template(),
        blade_collector::template(),
        bonker::template(),
        boom_in_a_box::template(),
        bream_counter::template(),
        cutthroat_kthir::template(),
        en_djinn_blazer::template(),
        enchanted_sentinel::template(),
        faceless_operative::template(),
        flaming_enforcer::template(),
        geomagus_roogug::template(),
        gormling_gourmet::template(),
        gunpowder_courier::template(),
        headhunter_gryphon::template(),
        heroic_underdog::template(),
        imp_lusionist::template(),
        imposing_percussionist::template(),
        lovesick_balladist::template(),
        maw_caster::template(),
        mindbending_recruiter::template(),
        persistent_poet::template(),
        plaguerunner::template(),
        runic_arcanist::template(),
        sindorei_straight_shot::template(),
        tavern_tempest::template(),
        tortollan_blue_shell::template(),
        ambitious_recruit::template(),
        apprentice_of_sefin::template(),
        auto_assembler::template(),
        brutal_bristlethorn::template(),
        clunker_junker::template(),
        crafty_cookfire::template(),
        crooked_banker::template(),
        cunning_chameleon::template(),
        deepwater_chieftain::template(),
        divine_sparkbot::template(),
        effusive_dancer::template(),
        great_direwolf::template(),
        hammer_hero::template(),
        ossifier::template(),
        pain_promoter::template(),
        redtusk_thornraiser::template(),
        reef_explorer::template(),
        saronite_colossus::template(),
        scaretaker::template(),
        shadowdancer::template(),
        temple_keeper::template(),
        timeless_mount::template(),
        twilight_traverser::template(),
        ucha_the_mighty::template(),
        underrot_infestor::template(),
        vindictive_preacher::template(),
        // Tier 5
        air_revenant::template(),
        brann_bronzebeard::template(),
        costume_enthusiast::template(),
        devilish_distractor::template(),
        draconic_warden::template(),
        drakkari_enchanter::template(),
        firescale_hoarder::template(),
        ghastcoiler::template(),
        hackerfin::template(),
        kalecgos_arcane_aspect::template(),
        leeroy_the_reckless::template(),
        living_azerite::template(),
        lurking_leviathan::template(),
        mindbender_ghursha::template(),
        primalfin_lookout::template(),
        proud_privateer::template(),
        razorfen_vineweaver::template(),
        rodeo_performer::template(),
        sanguine_refiner::template(),
        sewer_lord::template(),
        shamanic_tidecaller::template(),
        shipwrecked_rascal::template(),
        titus_rivendare::template(),
        harbinger_aphlass::template(),
        bloodfin_scholar::template(),
        dauntless_adventurer::template(),
        defense_mechanism::template(),
        dream_inquisitor::template(),
        eclectic_musician::template(),
        efficient_engineer::template(),
        freedom_fighter::template(),
        gentle_djinni::template(),
        gorloc_gardener::template(),
        hog_watcher::template(),
        ignition_specialist::template(),
        junk_jouster::template(),
        kangors_apprentice::template(),
        loti_devilsaur_form::template(),
        nether_drake::template(),
        nonchalant_napper::template(),
        ominous_ooze::template(),
        ribbiting_magician::template(),
        scrap_scraper::template(),
        shackled_shade::template(),
        shambling_shadowfiend::template(),
        tainted_tormentor::template(),
        three_lil_quilboar::template(),
        thunder_knight::template(),
        thundering_abomination::template(),
        void_pup_trainer::template(),
        voidtouched_geopriestess::template(),
        wave_watcher::template(),
        wintergrasp_ghoul::template(),
        // Tier 6
        felfire_conjurer::template(),
        goldrinn_the_great_wolf::template(),
        tichondrius::template(),
        balinda_stonehearth::template(),
        choral_mrrrglr::template(),
        deathly_striker::template(),
        forsaken_weaver::template(),
        gatekeeper_amalgam::template(),
        hooktusk_master_marauder::template(),
        sanguine_champion::template(),
        sky_admiral_rogers::template(),
        the_shadow_of_doubt::template(),
        twisted_wrathguard::template(),
        unbound_tempest::template(),
        young_murk_eye::template(),
        batty_terrorguard::template(),
        bloodsnout_warlord::template(),
        catacomb_crasher::template(),
        desert_duelist::template(),
        earthsong_shaman::template(),
        elder_moonbeast::template(),
        fire_forged_evoker::template(),
        land_upheaver::template(),
        light_generator::template(),
        mantid_queen::template(),
        merciless_warden::template(),
        primitive_painter::template(),
        scaled_sovereign::template(),
        surging_sanctifier::template(),
        wizened_captain::template(),
        // Tier 7
        captain_sanders::template(),
        champion_of_sargeras::template(),
        futurefin::template(),
        highkeeper_ra::template(),
        jailbird_juggernaut::template(),
        obsidian_ravager::template(),
        polarizing_beatboxer::template(),
        sha_of_fear::template(),
        stalwart_kodo::template(),
        stitched_salvager::template(),
        stone_age_slab::template(),
        the_last_one_standing::template(),
    ]
}

/// The implemented Duos-exclusive minions, grouped by Tavern Tier (`docs/duos_tavern.md` §8):
/// only in the Duos catalog, after every Solo minion. Add new cards at the end of their tier's
/// group.
pub fn duos_catalog() -> Vec<CardTemplate> {
    vec![
        // Tier 1
        passenger::template(),
        // Tier 2
        wanderer_cho::template(),
        generous_geomancer::template(),
        friendly_saloonkeeper::template(),
        gathering_stormer::template(),
        // Tier 3
        wheeled_crewmate::template(),
        jumping_jack::template(),
        orc_estra_conductor::template(),
        puddle_prancer::template(),
        voidpriest_cloner::template(),
        bottom_feeder::template(),
        doting_dracthyr::template(),
        plunder_pal::template(),
        // Tier 4
        feisty_freshwater::template(),
        grave_narrator::template(),
        sanlayn_scribe::template(),
        shifty_snake::template(),
        mantid_king::template(),
        mirror_monster::template(),
        private_chef::template(),
        // Tier 5
        cthrax_wrecker::template(),
        storm_splitter::template(),
        well_wisher::template(),
        manari_messenger::template(),
        selfless_sightseer::template(),
        support_system::template(),
        // Tier 6
        transport_reactor::template(),
        dark_dazzler::template(),
        loyal_mobster::template(),
        // Tier 7
        sandy::template(),
    ]
}

/// The minions only trinkets give (`docs/trinkets.md` §11.9) and the minion Darkmoon Prize
/// (`All-Seeing Elder`, `docs/darkmoon_prizes.md` §2.2), in no pool and no catalog, grouped by
/// Tavern Tier. Add new cards at the end of their tier's group.
pub fn trinket_catalog() -> Vec<CardTemplate> {
    vec![
        // Tier 1
        faceless_manipulator::template(),
        rusted_reggie::template(),
        magtheridon_prime::template(),
        baltharak::template(),
        shield_of_the_legion::template(),
        // Tier 3
        bassgill::template(),
        mishmash::template(),
        // Tier 4
        doubloon_grifter::template(),
        all_seeing_elder::template(),
        // Tier 5
        flourishing_frostling::template(),
        // Tier 6
        dr_booms_monster::template(),
        // Tier 7
        arcane_behemoth::template(),
        tide_oracle_morgl::template(),
    ]
}

/// Solo minions rotated out of the active pool (`Expert Aviator` in Patch 37.2), kept registered
/// for scenarios, replays, and the RL card vocabulary, but in no pool and no random draws.
pub fn solo_out_of_pool_catalog() -> Vec<CardTemplate> {
    vec![
        // Tier 1
        buzzing_vermin::template(),
        flittering_bat::template(),
        glim_guardian::template(),
        southsea_busker::template(),
        suspicious_prisonguard::template(),
        // Tier 2
        expert_aviator::template(),
        blue_volumizer::template(),
        bronze_warden::template(),
        clever_castaway::template(),
        crater_miner::template(),
        eternal_knight::template(),
        forest_rover::template(),
        green_volumizer::template(),
        lurking_lionfish::template(),
        mind_muck::template(),
        prodigious_tusker::template(),
        red_volumizer::template(),
        murcules::template(),
        // Tier 3
        auto_accelerator::template(),
        azsharan_cutlassier::template(),
        cadaver_caretaker::template(),
        devout_hellcaller::template(),
        fetid_corroder::template(),
        fruit_vendor::template(),
        gem_rat::template(),
        greedy_conniver::template(),
        hired_mount::template(),
        relentless_deflector::template(),
        roaring_recruiter::template(),
        sly_infiltrator::template(),
        tasty_lobster::template(),
        thorned_trailblazer::template(),
        trench_fighter::template(),
        unwilling_slacker::template(),
        vicious_mindslasher::template(),
        wolf_pup::template(),
        // Tier 4
        air_baller::template(),
        bramble_tunneler::template(),
        bronze_timewalker::template(),
        cage_gnawer::template(),
        conveyor_construct::template(),
        dark_paradox::template(),
        dead_bellringer::template(),
        drone_duplicator::template(),
        friendly_geist::template(),
        gearfin::template(),
        glambot::template(),
        hoarding_hyena::template(),
        holy_vanguard::template(),
        humongozz::template(),
        ichoron_the_protector::template(),
        kelp_keeper::template(),
        leyline_surfacer::template(),
        living_prison::template(),
        maritime_extortionist::template(),
        nightmare_corroder::template(),
        parasitic_fleshling::template(),
        razorfen_flapper::template(),
        refreshing_anomaly::template(),
        sacrificial_wrathguard::template(),
        sky_hatch_runaway::template(),
        snare_trapper::template(),
        snarky_shark::template(),
        soulkeeping_jailer::template(),
        twilight_tidehunter::template(),
        // Tier 5
        barrier_banshee::template(),
        bile_spitter::template(),
        cataclysmic_harbinger::template(),
        charging_czarina::template(),
        de_volition_ist::template(),
        deft_deserter::template(),
        drustfallen_butcher::template(),
        elite_navigator::template(),
        enterprising_escapee::template(),
        eternal_summoner::template(),
        eternal_tycoon::template(),
        faceless_converter::template(),
        felboar::template(),
        firelands_fugitive::template(),
        hopebringer::template(),
        insatiable_urzul::template(),
        lichling_hoarder::template(),
        mysterious_kthir::template(),
        nightmare_par_tea_guest::template(),
        nraqi_frostcaller::template(),
        nraqi_sapper::template(),
        resourceful_robot::template(),
        sewer_escapee::template(),
        ship_master_eudora::template(),
        spark_snapper::template(),
        turquoise_skitterer::template(),
        hot_air_surveyor::template(),
        // Tier 6
        auto_reveille::template(),
        crimson_vindicator::template(),
        dark_puppeteer::template(),
        deathstrider::template(),
        elemental_of_surprise::template(),
        eredar_escapist::template(),
        falling_sky_golem::template(),
        heroic_broodmother::template(),
        magicfin_mycologist::template(),
        nadina_the_red::template(),
        ravaging_scorpid::template(),
        silent_deliverer::template(),
        snazzy_phantom::template(),
        turbo_hogrider::template(),
        tyrael::template(),
        ultraviolet_ascendant::template(),
        utility_drone::template(),
        veteran_brigand::template(),
        victorious_geomant::template(),
    ]
}
