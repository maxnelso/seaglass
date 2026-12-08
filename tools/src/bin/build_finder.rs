//! CLI entry point for the non-RL, engine-driven Battlegrounds build finder.
//!
//! Usage:
//!   cargo run --release -p seaglass_tools --bin build_finder -- \
//!     --tribes undead,beast,dragon,elemental,quilboar --top 20
//!   cargo run --release -p seaglass_tools --bin build_finder -- \
//!     --all-tribes --top 20 --markdown builds.md --json builds.json
//!   cargo run --release -p seaglass_tools --bin build_finder -- \
//!     --cards "Catacomb Crasher,Titus Rivendare,Handless Forsaken,Cadaver Caretaker"

use std::env;
use std::fs;
use std::process::ExitCode;

use seaglass::DeityKind;
use seaglass_tools::build_finder::pool::PoolModel;
use seaglass_tools::build_finder::report::{format_json, format_markdown};
use seaglass_tools::build_finder::{find_builds, CardSetSpec, FinderConfig};

fn usage() {
    eprintln!(
        "Usage: build_finder [OPTIONS]\n\
         \n\
         Card Pool Selection (default: --all-tribes):\n\
           --tribes <t1,t2,...>     Lobby tribes (e.g. undead,beast,dragon,elemental,quilboar)\n\
           --random-tribes          Sample 5 random lobby tribes from --seed\n\
           --all-tribes             Full active Solo catalog (Tiers 1-6)\n\
           --cards <c1,c2,...>      Comma-separated custom card names or IDs\n\
           --cards-file <path>      File containing custom card names/IDs (comma or newline separated)\n\
           --tier7                  Include Tier 7 Solo minions and Tier 7 Tavern spells\n\
           --timewarp               Include Solo Timewarped minions (under realistic Chronum budget)\n\
           --golden                 Start all core warband minions as Golden (cycled shop cards stay plain)\n\
           --deity <kind>           Aberration Deity: none (default), cthun, nzoth, yshaarj\n\
         \n\
         Search Parameters:\n\
           --top <N>                    Number of diverse top builds to output (default: 20)\n\
           --turns <K>                  Late-game rollout turns per build (default: 8)\n\
           --beam <W>                   Beam width per expansion depth (default: 240)\n\
           --evo-gens <G>               Full-board evolutionary generations (default: 24; 0=off)\n\
           --max-apm <N>                Max cycle/spell actions per turn (default: 35)\n\
           --diversity <0..1>           Max multiset Jaccard overlap in Top-K (default: 0.50)\n\
           --max-card-appearances <N>   Max Top-K builds sharing any single minion (default: 3)\n\
           --max-golden <M>             Golden upgrades evaluated per finalist (default: 2)\n\
           --tournament-battles <N>     Battles per finalist pair in round-robin (default: 64)\n\
           --threads <N>                Worker threads (default: all CPU cores)\n\
           --seed <u64>                 Master deterministic RNG seed (default: 42)\n\
         \n\
         Output:\n\
           --markdown <path>        Write Markdown report to <path>\n\
           --json <path>            Write JSON report to <path>\n\
           --quiet, -q              Suppress progress logs on stderr\n\
           --help, -h               Show this help message"
    );
}

fn parse_deity(raw: &str) -> Result<DeityKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Ok(DeityKind::None),
        "cthun" | "c'thun" => Ok(DeityKind::CThun),
        "nzoth" | "n'zoth" => Ok(DeityKind::NZoth),
        "yshaarj" | "y'shaarj" => Ok(DeityKind::YShaarj),
        _ => Err(format!("unknown --deity value: '{raw}'")),
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut cfg = FinderConfig::default();
    let mut card_set_mode: Option<CardSetSpec> = None;
    let mut random_tribes = false;
    let mut markdown_out: Option<String> = None;
    let mut json_out: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next_val = |idx: &mut usize, name: &str| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("missing value for {name}"))
        };
        match flag {
            "--help" | "-h" => {
                usage();
                return Ok(());
            }
            "--tribes" => {
                let raw = next_val(&mut i, "--tribes")?;
                let tribes = PoolModel::parse_tribes(&raw)?;
                card_set_mode = Some(CardSetSpec::Tribes(tribes));
            }
            "--random-tribes" => {
                random_tribes = true;
            }
            "--all-tribes" => {
                card_set_mode = Some(CardSetSpec::FullCatalog {
                    include_tier7: false,
                });
            }
            "--cards" => {
                let raw = next_val(&mut i, "--cards")?;
                let cards: Vec<String> = raw
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                card_set_mode = Some(CardSetSpec::CustomCards(cards));
            }
            "--cards-file" => {
                let path = next_val(&mut i, "--cards-file")?;
                let text = fs::read_to_string(&path)
                    .map_err(|e| format!("failed to read --cards-file '{path}': {e}"))?;
                let cards: Vec<String> = text
                    .split(|c| c == ',' || c == '\n' || c == '\r')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && !s.starts_with('#'))
                    .collect();
                card_set_mode = Some(CardSetSpec::CustomCards(cards));
            }
            "--tier7" => {
                cfg.include_tier7 = true;
            }
            "--timewarp" => {
                cfg.include_timewarp = true;
            }
            "--golden" => {
                cfg.golden_core = true;
            }
            "--deity" => {
                let raw = next_val(&mut i, "--deity")?;
                cfg.deity = parse_deity(&raw)?;
            }
            "--top" => {
                let raw = next_val(&mut i, "--top")?;
                cfg.top_k = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --top: '{raw}'"))?;
            }
            "--turns" => {
                let raw = next_val(&mut i, "--turns")?;
                cfg.rollout_turns = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --turns: '{raw}'"))?;
            }
            "--beam" => {
                let raw = next_val(&mut i, "--beam")?;
                cfg.beam_width = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --beam: '{raw}'"))?;
            }
            "--evo-gens" => {
                let raw = next_val(&mut i, "--evo-gens")?;
                cfg.evo_generations = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --evo-gens: '{raw}'"))?;
            }
            "--max-apm" => {
                let raw = next_val(&mut i, "--max-apm")?;
                cfg.max_apm_actions = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-apm: '{raw}'"))?;
            }
            "--diversity" => {
                let raw = next_val(&mut i, "--diversity")?;
                cfg.max_jaccard = raw
                    .parse::<f64>()
                    .map_err(|_| format!("invalid --diversity: '{raw}'"))?;
            }
            "--max-card-appearances" => {
                let raw = next_val(&mut i, "--max-card-appearances")?;
                cfg.max_card_appearances = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-card-appearances: '{raw}'"))?;
            }
            "--max-golden" => {
                let raw = next_val(&mut i, "--max-golden")?;
                cfg.max_golden = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-golden: '{raw}'"))?;
            }
            "--tournament-battles" => {
                let raw = next_val(&mut i, "--tournament-battles")?;
                cfg.tournament_battles = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --tournament-battles: '{raw}'"))?;
            }
            "--threads" => {
                let raw = next_val(&mut i, "--threads")?;
                cfg.threads = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --threads: '{raw}'"))?;
            }
            "--seed" => {
                let raw = next_val(&mut i, "--seed")?;
                cfg.seed = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --seed: '{raw}'"))?;
            }
            "--markdown" => {
                markdown_out = Some(next_val(&mut i, "--markdown")?);
            }
            "--json" => {
                json_out = Some(next_val(&mut i, "--json")?);
            }
            "--quiet" | "-q" => {
                cfg.quiet = true;
            }
            other => {
                return Err(format!("unknown argument: '{other}' (try --help)"));
            }
        }
        i += 1;
    }

    cfg.card_set = if random_tribes {
        CardSetSpec::RandomFiveTribes { seed: cfg.seed }
    } else if let Some(spec) = card_set_mode {
        match spec {
            CardSetSpec::FullCatalog { .. } => CardSetSpec::FullCatalog {
                include_tier7: cfg.include_tier7,
            },
            other => other,
        }
    } else {
        CardSetSpec::FullCatalog {
            include_tier7: cfg.include_tier7,
        }
    };

    let report = find_builds(&cfg)?;

    let md = format_markdown(&report);
    if let Some(ref path) = markdown_out {
        fs::write(path, &md).map_err(|e| format!("failed to write '{path}': {e}"))?;
        if !cfg.quiet {
            eprintln!("[build_finder] Wrote Markdown report to {path}");
        }
    }

    if let Some(ref path) = json_out {
        let js = format_json(&report)?;
        fs::write(path, &js).map_err(|e| format!("failed to write '{path}': {e}"))?;
        if !cfg.quiet {
            eprintln!("[build_finder] Wrote JSON report to {path}");
        }
    }

    if markdown_out.is_none() && json_out.is_none() {
        print!("{md}");
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
