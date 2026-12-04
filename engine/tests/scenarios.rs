//! The YAML scenario suite (`tests/scenarios/`, `docs/scenarios.md`).
//!
//! Every scenario is its own test, named `<dir>::<file>::<scenario>`
//! (`cargo test --test scenarios -- tavern::joyous::`). Scenarios marked `known_bug` must
//! fail with a mismatch; they are listed after the run. Two more tests check the card data:
//! `catalog` (against `tests/scenarios/catalog.yaml`) and `coverage` (every card source file
//! has a scenario file in `combat/` or `tavern/`, every hero file one in `heroes/`, every trinket
//! file one in `trinkets/`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use libtest_mimic::{Arguments, Failed, Trial};
use seaglass::cards::{self, spells, tokens};
use seaglass::scenario::{card_index, slug, CardKind, Failure, Header, Scenario, ScenarioFile};
use seaglass::{
    base_copies_for_tier, base_upgrade_cost, CardTemplate, DeityKind, DeityState, Unit,
};
use serde::Deserialize;

fn main() {
    let args = Arguments::from_args();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("tests/scenarios");

    let mut trials = Vec::new();
    let mut known_bugs = BTreeMap::new();
    for path in yaml_files(&root) {
        let rel = path.strip_prefix(&root).expect("under the scenario root");
        let prefix: Vec<String> = rel
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let prefix = prefix.join("::");
        if prefix == "catalog" {
            continue;
        }
        match ScenarioFile::load(&path) {
            Ok(file) => {
                for scenario in file.scenarios {
                    let name = format!("{prefix}::{}", scenario.name);
                    let trial = match scenario.known_bug.clone() {
                        None => Trial::test(name, move || scenario.run().map_err(Failed::from)),
                        Some(bug) => {
                            known_bugs.insert(name.clone(), bug.clone());
                            Trial::test(name, move || reproduces(&scenario, &bug))
                                .with_kind("known_bug")
                        }
                    };
                    trials.push(trial);
                }
            }
            Err(e) => {
                let message = format!("{}: {e}", rel.display());
                trials.push(Trial::test(format!("{prefix}::<file>"), move || {
                    Err(message.into())
                }));
            }
        }
    }
    let catalog = root.join("catalog.yaml");
    trials.push(Trial::test("catalog", move || check_catalog(&catalog)));
    let (src, scenarios) = (manifest.join("src/cards"), root.clone());
    trials.push(Trial::test("coverage", move || {
        check_coverage(&src, &scenarios)
    }));

    let ledger: Vec<String> = trials
        .iter()
        .filter(|t| t.kind() == "known_bug" && !args.is_filtered_out(t) && !args.is_ignored(t))
        .map(|t| format!("  {}: {}", t.name(), known_bugs[t.name()]))
        .collect();
    let conclusion = libtest_mimic::run(&args, trials);
    if !args.list && !ledger.is_empty() {
        println!("known bugs ({} scenarios expected to fail):", ledger.len());
        for line in &ledger {
            println!("{line}");
        }
        println!();
    }
    conclusion.exit();
}

/// A `known_bug` scenario must fail with a mismatch (the bug), not pass or be invalid.
fn reproduces(scenario: &Scenario, bug: &str) -> Result<(), Failed> {
    match scenario.run() {
        Err(Failure::Mismatch(_)) => Ok(()),
        Err(invalid @ Failure::Invalid(_)) => Err(invalid.into()),
        Ok(()) => Err(format!(
            "known bug no longer reproduces ({bug}): the scenario passes, remove `known_bug`"
        )
        .into()),
    }
}

/// Every `.yaml` file under `dir`, recursively, sorted.
fn yaml_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()));
        for entry in entries {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "yaml") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// `catalog.yaml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    minions: BTreeMap<u32, Vec<String>>,
    minion_ids: BTreeMap<u32, [u32; 2]>,
    #[serde(default)]
    tier_moved_minion_ids: BTreeMap<u32, Vec<u32>>,
    #[serde(default)]
    solo_out_of_pool: BTreeMap<u32, Vec<String>>,
    duos_minions: BTreeMap<u32, Vec<String>>,
    duos_out_of_pool: BTreeMap<u32, Vec<String>>,
    trinket_minions: BTreeMap<u32, Vec<String>>,
    tiers: BTreeMap<u32, TierRow>,
    spells: BTreeMap<u32, Vec<String>>,
    duos_spells: BTreeMap<u32, Vec<String>>,
    not_in_pool: Vec<String>,
    token_minions: Vec<String>,
    token_spells: Vec<String>,
    duos_token_spells: Vec<String>,
    deities: Vec<String>,
    prize_spells: BTreeMap<u32, Vec<String>>,
}

/// One Tavern Tier's row of `catalog.yaml`'s `tiers` (Tier 7 is never a Tavern's tier: it
/// has no shop capacity or upgrade cost).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TierRow {
    copies: u32,
    shop_capacity: Option<usize>,
    upgrade_cost: Option<u32>,
}

/// How `got` differs from `want` (`None` if they are equal).
fn list_diff(what: &str, got: &[&str], want: &[String]) -> Option<String> {
    if got.iter().copied().eq(want.iter().map(String::as_str)) {
        return None;
    }
    let got_set: BTreeSet<&str> = got.iter().copied().collect();
    let want_set: BTreeSet<&str> = want.iter().map(String::as_str).collect();
    let missing: Vec<&str> = want_set.difference(&got_set).copied().collect();
    let extra: Vec<&str> = got_set.difference(&want_set).copied().collect();
    Some(if missing.is_empty() && extra.is_empty() {
        format!("{what}: same cards in a different order (got {got:?})")
    } else {
        format!(
            "{what}: missing {missing:?}, unexpected {extra:?} ({} cards, expected {})",
            got.len(),
            want.len()
        )
    })
}

fn template_names(templates: &[CardTemplate]) -> Vec<&str> {
    templates.iter().map(|t| t.name.as_str()).collect()
}

fn unit_names(units: &[Unit]) -> Vec<&str> {
    units.iter().map(|u| u.name.as_str()).collect()
}

/// How Tier `tier`'s pool copies, shop capacity and upgrade cost differ from `want`.
fn tier_row_diff(tier: u32, want: Option<&TierRow>) -> Option<String> {
    let Some(want) = want else {
        return Some(format!("catalog.yaml has no `tiers: {tier}:` row"));
    };
    // Tier 7 is never a Tavern's tier: no shop of its own, no upgrade from it.
    let tavern = (tier <= 6).then(|| (seaglass::shop_capacity(tier), base_upgrade_cost(tier)));
    let got = (
        base_copies_for_tier(tier),
        tavern.map(|t| t.0),
        tavern.map(|t| t.1),
    );
    let expected = (want.copies, want.shop_capacity, want.upgrade_cost);
    (got != expected).then(|| {
        format!(
            "tier {tier}: (copies, shop_capacity, upgrade_cost) is {got:?}, expected {expected:?}"
        )
    })
}

/// Check the catalogs, spell lists and card ids against `catalog.yaml`.
fn check_catalog(path: &Path) -> Result<(), Failed> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let want: Catalog =
        serde_yaml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut errors = Vec::new();
    let mut check = |diff: Option<String>| errors.extend(diff);

    let tiers: [fn() -> Vec<CardTemplate>; 7] = [
        seaglass::tier1_catalog,
        seaglass::tier2_catalog,
        seaglass::tier3_catalog,
        seaglass::tier4_catalog,
        seaglass::tier5_catalog,
        seaglass::tier6_catalog,
        seaglass::tier7_catalog,
    ];
    let solo: [fn() -> Vec<CardTemplate>; 7] = [
        cards::solo_tier_1_catalog,
        cards::solo_tier_2_catalog,
        cards::solo_tier_3_catalog,
        cards::solo_tier_4_catalog,
        cards::solo_tier_5_catalog,
        cards::solo_tier_6_catalog,
        cards::solo_tier_7_catalog,
    ];
    let spell_tiers: [fn() -> Vec<Unit>; 7] = [
        spells::tier1_spells,
        spells::tier2_spells,
        spells::tier3_spells,
        spells::tier4_spells,
        spells::tier5_spells,
        spells::tier6_spells,
        spells::tier7_spells,
    ];
    let mut all_minions: Vec<String> = Vec::new();
    let mut spells_so_far: Vec<String> = Vec::new();
    for (i, (catalog, tier_spells)) in tiers.iter().zip(spell_tiers).enumerate() {
        let tier = i as u32 + 1;
        let minions = want.minions.get(&tier).cloned().unwrap_or_default();
        let cards = catalog();
        check(list_diff(
            &format!("tier{tier}_catalog()"),
            &template_names(&cards),
            &minions,
        ));
        let by_name = seaglass::catalog_for(&format!("tier{tier}")).map_err(|e| e.to_string())?;
        check(list_diff(
            &format!("catalog_for(\"tier{tier}\")"),
            &template_names(&by_name),
            &minions,
        ));
        check(list_diff(
            &format!("solo_tier_{tier}_catalog()"),
            &template_names(&solo[i]()),
            &minions,
        ));
        let [lo, hi] = want.minion_ids.get(&tier).copied().unwrap_or_default();
        let moved = want
            .tier_moved_minion_ids
            .get(&tier)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for card in &cards {
            if card.tavern_tier != tier {
                check(Some(format!(
                    "{} is in tier{tier}_catalog() but has tavern_tier {}",
                    card.name, card.tavern_tier
                )));
            }
            if !(lo..=hi).contains(&card.card_id) && !moved.contains(&card.card_id) {
                check(Some(format!(
                    "{} has card id {}, outside tier {tier}'s range {lo}..={hi}",
                    card.name, card.card_id
                )));
            }
        }
        all_minions.extend(minions);
        check(tier_row_diff(tier, want.tiers.get(&tier)));

        let tier_spell_names = want.spells.get(&tier).cloned().unwrap_or_default();
        check(list_diff(
            &format!("spells::tier{tier}_spells()"),
            &unit_names(&tier_spells()),
            &tier_spell_names,
        ));
        spells_so_far.extend(tier_spell_names);
        let up_to = spells::spells_up_to_tier(tier);
        check(list_diff(
            &format!("spells::spells_up_to_tier({tier})"),
            &unit_names(&up_to),
            &spells_so_far,
        ));
    }
    check(list_diff(
        "full_catalog()",
        &template_names(&seaglass::full_catalog()),
        &all_minions,
    ));

    // Duos-exclusive minions: only in the Duos catalog, after the full Solo catalog.
    let duos_exclusive = seaglass::duos_exclusive_catalog();
    let duos_minions: Vec<String> = want.duos_minions.values().flatten().cloned().collect();
    check(list_diff(
        "duos_exclusive_catalog()",
        &template_names(&duos_exclusive),
        &duos_minions,
    ));
    for (tier, names) in &want.duos_minions {
        for card in duos_exclusive.iter().filter(|c| names.contains(&c.name)) {
            if card.tavern_tier != *tier {
                check(Some(format!(
                    "{} is a Tier {tier} Duos minion in catalog.yaml but has tavern_tier {}",
                    card.name, card.tavern_tier
                )));
            }
        }
    }
    // Retired Solo minions in no pool: registered, in no catalog.
    let solo_out_of_pool = cards::solo_out_of_pool_catalog();
    check(list_diff(
        "solo_out_of_pool_catalog()",
        &template_names(&solo_out_of_pool),
        &want
            .solo_out_of_pool
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>(),
    ));
    for (tier, names) in &want.solo_out_of_pool {
        for card in solo_out_of_pool.iter().filter(|c| names.contains(&c.name)) {
            if card.tavern_tier != *tier {
                check(Some(format!(
                    "{} is a Tier {tier} Solo out-of-pool minion in catalog.yaml but has tavern_tier {}",
                    card.name, card.tavern_tier
                )));
            }
        }
    }
    // Duos-exclusive minions in no pool (Naga-only): registered, in no catalog.
    let out_of_pool = cards::duos_out_of_pool_catalog();
    check(list_diff(
        "duos_out_of_pool_catalog()",
        &template_names(&out_of_pool),
        &want
            .duos_out_of_pool
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>(),
    ));
    for (tier, names) in &want.duos_out_of_pool {
        for card in out_of_pool.iter().filter(|c| names.contains(&c.name)) {
            if card.tavern_tier != *tier {
                check(Some(format!(
                    "{} is a Tier {tier} Duos minion in catalog.yaml but has tavern_tier {}",
                    card.name, card.tavern_tier
                )));
            }
        }
    }
    // The minions only trinkets give: registered, in no catalog (`docs/trinkets.md` §11.9).
    let trinket_minions = cards::trinket_minion_catalog();
    check(list_diff(
        "trinket_minion_catalog()",
        &template_names(&trinket_minions),
        &want
            .trinket_minions
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>(),
    ));
    for (tier, names) in &want.trinket_minions {
        for card in trinket_minions.iter().filter(|c| names.contains(&c.name)) {
            if card.tavern_tier != *tier {
                check(Some(format!(
                    "{} is a Tier {tier} trinket minion in catalog.yaml but has tavern_tier {}",
                    card.name, card.tavern_tier
                )));
            }
        }
    }
    let mut duos_all = all_minions.clone();
    duos_all.extend(duos_minions);
    for name in ["duos", "duos_full"] {
        let by_name = seaglass::catalog_for(name).map_err(|e| e.to_string())?;
        check(list_diff(
            &format!("catalog_for(\"{name}\")"),
            &template_names(&by_name),
            &duos_all,
        ));
    }

    let tavern_spells = spells::spells_up_to_tier(7);
    let not_in_pool: Vec<Unit> = tavern_spells
        .iter()
        .filter(|s| !spells::is_pool_tavern_spell(s.card_id))
        .cloned()
        .collect();
    check(list_diff(
        "Tavern spells not in the pool",
        &unit_names(&not_in_pool),
        &want.not_in_pool,
    ));
    let all_spells = spells::all_spells();
    check(list_diff(
        "token spells",
        &unit_names(&all_spells[tavern_spells.len()..]),
        &want.token_spells,
    ));
    // Duos spells: only in Duos games, so in none of the Solo lists above.
    let duos_spells = spells::duos_spells();
    check(list_diff(
        "spells::duos_spells()",
        &unit_names(&duos_spells),
        &want
            .duos_spells
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>(),
    ));
    for (tier, names) in &want.duos_spells {
        for spell in duos_spells.iter().filter(|s| names.contains(&s.name)) {
            if spell.tavern_tier != *tier {
                check(Some(format!(
                    "{} is a Tier {tier} Duos spell in catalog.yaml but has tavern_tier {}",
                    spell.name, spell.tavern_tier
                )));
            }
        }
    }
    let duos_token_spells = spells::duos_token_spells();
    check(list_diff(
        "spells::duos_token_spells()",
        &unit_names(&duos_token_spells),
        &want.duos_token_spells,
    ));
    let token_minions = tokens::all_token_minions();
    check(list_diff(
        "token minions",
        &unit_names(&token_minions),
        &want.token_minions,
    ));
    let deities = [DeityKind::CThun, DeityKind::YShaarj, DeityKind::NZoth]
        .map(|kind| cards::instantiate_deity(&DeityState::new(kind)));
    check(list_diff("deities", &unit_names(&deities), &want.deities));
    // The Darkmoon Prize spells by prize Tier (`docs/darkmoon_prizes.md` §2.2).
    let prize_spells = seaglass::darkmoon::prize_spells();
    check(list_diff(
        "darkmoon::prize_spells()",
        &unit_names(&prize_spells),
        &want
            .prize_spells
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>(),
    ));
    for (tier, names) in &want.prize_spells {
        for spell in prize_spells.iter().filter(|s| names.contains(&s.name)) {
            if spell.tavern_tier != *tier {
                check(Some(format!(
                    "{} is a Tier {tier} prize in catalog.yaml but has tavern_tier {}",
                    spell.name, spell.tavern_tier
                )));
            }
        }
    }

    // Card ids and names are unique across every card.
    let mut ids: BTreeMap<u32, String> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let timewarp_minions = seaglass::timewarp::minion_templates();
    let timewarp_spells = seaglass::timewarp::all_spells();
    let everything = seaglass::full_catalog()
        .into_iter()
        .chain(duos_exclusive)
        .chain(solo_out_of_pool)
        .chain(out_of_pool)
        .chain(trinket_minions)
        .chain(timewarp_minions)
        .map(|t| (t.card_id, t.name))
        .chain(
            all_spells
                .iter()
                .chain(&duos_spells)
                .chain(&duos_token_spells)
                .chain(&token_minions)
                .chain(&deities)
                .chain(&prize_spells)
                .chain(&timewarp_spells)
                .map(|u| (u.card_id, u.name.clone())),
        );
    for (id, name) in everything {
        if let Some(other) = ids.insert(id, name.clone()) {
            check(Some(format!(
                "card id {id} is used by both {other} and {name}"
            )));
        }
        if let Some(other) = names.insert(name.to_ascii_lowercase(), name.clone()) {
            check(Some(format!(
                "card name {name:?} is used twice (also {other:?})"
            )));
        }
    }
    if card_index().cards().len() != ids.len() {
        check(Some(format!(
            "the scenario card index has {} cards, expected {}",
            card_index().cards().len(),
            ids.len()
        )));
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n").into())
    }
}

/// The stems of the files in `dir` with extension `ext`.
fn stems(dir: &Path, ext: &str) -> BTreeSet<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == ext))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect()
}

/// Every card source file has a scenario file in `combat/` or `tavern/`, and every scenario
/// file belongs to a card or a topic.
fn check_coverage(src: &Path, root: &Path) -> Result<(), Failed> {
    let mut errors = Vec::new();
    let mut minions = stems(&src.join("minions"), "rs");
    minions.remove("mod");
    let mut spells = stems(&src.join("spells"), "rs");
    spells.remove("mod");

    let combat_files = stems(&root.join("combat"), "yaml");
    let tavern_files = stems(&root.join("tavern"), "yaml");

    for stem in &minions {
        if !combat_files.contains(stem) && !tavern_files.contains(stem) {
            errors.push(format!(
                "missing scenario file for src/cards/minions/{stem}.rs (expected in combat/ or tavern/)"
            ));
        }
    }
    for stem in &spells {
        if combat_files.contains(stem) {
            errors.push(format!(
                "combat/{stem}.yaml: spell scenarios belong in tavern/{stem}.yaml"
            ));
        } else if !tavern_files.contains(stem) {
            errors.push(format!(
                "tavern/{stem}.yaml is missing (for src/cards/spells/{stem}.rs)"
            ));
        }
    }

    for (dir, files) in [("combat", &combat_files), ("tavern", &tavern_files)] {
        for stem in files {
            let file = format!("{dir}/{stem}.yaml");
            let expected_kind = if minions.contains(stem) {
                Some(CardKind::Minion)
            } else if dir == "tavern" && spells.contains(stem) {
                Some(CardKind::Spell)
            } else {
                None
            };
            match ScenarioFile::load(&root.join(&file)).map(|f| f.header) {
                Ok(Header::Card(name)) => match expected_kind {
                    Some(kind) => errors.extend(misplaced(&file, stem, &name, kind)),
                    None => errors.push(format!(
                        "{file} has no src/cards/{{minions,spells}}/{stem}.rs"
                    )),
                },
                Ok(Header::Topic(_)) => {
                    if expected_kind.is_some() {
                        errors.push(format!("{file} must start with `card:`"));
                    }
                }
                Ok(Header::Hero(_)) => {
                    errors.push(format!("{file}: hero scenarios belong in heroes/"));
                }
                Ok(Header::Trinket(_)) => {
                    errors.push(format!("{file}: trinket scenarios belong in trinkets/"));
                }
                Ok(Header::DarkGift(_)) => {
                    errors.push(format!("{file}: Dark Gift scenarios belong in dark_gifts/"));
                }
                Ok(Header::Prize(_)) => {
                    errors.push(format!(
                        "{file}: Darkmoon Prize scenarios belong in darkmoon/"
                    ));
                }
                Ok(Header::Wheel(_)) => {
                    errors.push(format!(
                        "{file}: Wheel of Yogg-Saron scenarios belong in yogg/"
                    ));
                }
                Err(e) => errors.push(format!("{file}: {e}")),
            }
        }
    }

    // Every hero file has its scenario file, `heroes/<hero>.yaml`, starting with `hero:`.
    let mut heroes = stems(&src.join("../heroes"), "rs");
    heroes.remove("mod");
    heroes.remove("table");
    let hero_files = stems(&root.join("heroes"), "yaml");
    for stem in &heroes {
        if !hero_files.contains(stem) {
            errors.push(format!(
                "heroes/{stem}.yaml is missing (for src/heroes/{stem}.rs)"
            ));
        }
    }
    for stem in &hero_files {
        let file = format!("heroes/{stem}.yaml");
        match ScenarioFile::load(&root.join(&file)).map(|f| f.header) {
            Ok(Header::Hero(name)) if slug(&name) == *stem && heroes.contains(stem) => {}
            Ok(Header::Hero(name)) => errors.push(format!(
                "{file} is about {name}: it must be heroes/{}.yaml, for src/heroes/{}.rs",
                slug(&name),
                slug(&name)
            )),
            Ok(_) => errors.push(format!("{file} must start with `hero:`")),
            Err(e) => errors.push(format!("{file}: {e}")),
        }
    }

    // Every trinket file has its scenario file, `trinkets/<trinket>.yaml`, starting with
    // `trinket:` (`docs/trinkets.md` §9).
    let mut trinkets = stems(&src.join("../trinkets"), "rs");
    trinkets.remove("mod");
    trinkets.remove("table");
    trinkets.remove("vocab");
    let trinket_files = stems(&root.join("trinkets"), "yaml");
    for stem in &trinkets {
        if !trinket_files.contains(stem) {
            errors.push(format!(
                "trinkets/{stem}.yaml is missing (for src/trinkets/{stem}.rs)"
            ));
        }
    }
    for stem in &trinket_files {
        let file = format!("trinkets/{stem}.yaml");
        match ScenarioFile::load(&root.join(&file)).map(|f| f.header) {
            Ok(Header::Trinket(_)) if trinkets.contains(stem) => {}
            Ok(Header::Trinket(name)) => errors.push(format!(
                "{file} is about {name}: there is no src/trinkets/{stem}.rs"
            )),
            Ok(_) => errors.push(format!("{file} must start with `trinket:`")),
            Err(e) => errors.push(format!("{file}: {e}")),
        }
    }

    // Every gift file has its scenario file, `dark_gifts/<gift>.yaml`, starting with `dark_gift:`
    // (`docs/dark_gifts.md` §9).
    let mut gifts = stems(&src.join("../dark_gifts"), "rs");
    gifts.remove("mod");
    gifts.remove("table");
    gifts.remove("vocab");
    let gift_files = stems(&root.join("dark_gifts"), "yaml");
    for stem in &gifts {
        if !gift_files.contains(stem) {
            errors.push(format!(
                "dark_gifts/{stem}.yaml is missing (for src/dark_gifts/{stem}.rs)"
            ));
        }
    }
    for stem in &gift_files {
        let file = format!("dark_gifts/{stem}.yaml");
        match ScenarioFile::load(&root.join(&file)).map(|f| f.header) {
            Ok(Header::DarkGift(_)) if gifts.contains(stem) => {}
            Ok(Header::DarkGift(name)) => errors.push(format!(
                "{file} is about {name}: there is no src/dark_gifts/{stem}.rs"
            )),
            Ok(_) => errors.push(format!("{file} must start with `dark_gift:`")),
            Err(e) => errors.push(format!("{file}: {e}")),
        }
    }

    // Every prize file has its scenario file, `darkmoon/<prize>.yaml`, starting with `prize:`
    // (`docs/darkmoon_prizes.md` §9).
    let mut prizes = stems(&src.join("../darkmoon"), "rs");
    prizes.remove("mod");
    prizes.remove("table");
    let prize_files = stems(&root.join("darkmoon"), "yaml");
    for stem in &prizes {
        if !prize_files.contains(stem) {
            errors.push(format!(
                "darkmoon/{stem}.yaml is missing (for src/darkmoon/{stem}.rs)"
            ));
        }
    }
    for stem in &prize_files {
        let file = format!("darkmoon/{stem}.yaml");
        match ScenarioFile::load(&root.join(&file)).map(|f| f.header) {
            Ok(Header::Prize(_)) if prizes.contains(stem) => {}
            Ok(Header::Prize(name)) => errors.push(format!(
                "{file} is about {name}: there is no src/darkmoon/{stem}.rs"
            )),
            Ok(_) => errors.push(format!("{file} must start with `prize:`")),
            Err(e) => errors.push(format!("{file}: {e}")),
        }
    }

    // Every outcome file of the Wheel of Yogg-Saron has its scenario file, `yogg/<outcome>.yaml`,
    // starting with `wheel:` (`docs/wheel_of_yogg.md` §6).
    let mut outcomes = stems(&src.join("../yogg"), "rs");
    outcomes.remove("mod");
    let outcome_files = stems(&root.join("yogg"), "yaml");
    for stem in &outcomes {
        if !outcome_files.contains(stem) {
            errors.push(format!(
                "yogg/{stem}.yaml is missing (for src/yogg/{stem}.rs)"
            ));
        }
    }
    for stem in &outcome_files {
        let file = format!("yogg/{stem}.yaml");
        match ScenarioFile::load(&root.join(&file)).map(|f| f.header) {
            Ok(Header::Wheel(_)) if outcomes.contains(stem) => {}
            Ok(Header::Wheel(name)) => errors.push(format!(
                "{file} is about {name}: there is no src/yogg/{stem}.rs"
            )),
            Ok(_) => errors.push(format!("{file} must start with `wheel:`")),
            Err(e) => errors.push(format!("{file}: {e}")),
        }
    }

    let known = [
        "combat",
        "tavern",
        "heroes",
        "trinkets",
        "dark_gifts",
        "darkmoon",
        "yogg",
        "catalog.yaml",
    ];
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let name = entry
            .map_err(|e| e.to_string())?
            .file_name()
            .to_string_lossy()
            .into_owned();
        if !known.contains(&name.as_str()) {
            errors.push(format!(
                "unexpected {name} in tests/scenarios (expected {})",
                known.join(", ")
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n").into())
    }
}

/// Why the card scenario file `file` (named `stem`, about the card `name`) is misplaced, if
/// it is: its name must be the card's slug, and its directory must match the card's kind.
fn misplaced(file: &str, stem: &str, name: &str, kind: CardKind) -> Option<String> {
    if slug(name) != stem {
        return Some(format!(
            "{file} is about {name}, whose file would be {}.yaml",
            slug(name)
        ));
    }
    match card_index().resolve(name).map(|c| c.kind) {
        Ok(k) if k != kind => Some(format!("{file}: {name} is a {k:?}, expected a {kind:?}")),
        Ok(_) => None,
        Err(e) => Some(format!("{file}: {e}")),
    }
}
