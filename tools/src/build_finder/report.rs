//! Markdown and JSON report formatters for [`FinderReport`].

use std::fmt::Write;

use crate::build_finder::{DiscoveredBuild, FinderReport};

fn fmt_num(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + usize::from(neg));
    if neg {
        out.push('-');
    }
    for (i, ch) in s.chars().enumerate() {
        let rem = s.len() - i;
        if i > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Render a human-readable Markdown report summarizing the discovered top builds.
pub fn format_markdown(report: &FinderReport) -> String {
    let mut out = String::with_capacity(8192);

    let _ = writeln!(out, "# Seaglass Build Finder Report");
    let _ = writeln!(out);
    let _ = writeln!(out, "- **Card Pool:** {}", report.pool_description);
    if !report.active_tribes.is_empty() {
        let _ = writeln!(out, "- **Active Tribes:** {}", report.active_tribes.join(", "));
    }
    if report.active_tribes.len() > 5 {
        let _ = writeln!(
            out,
            "- **Finalist Evaluation:** Each finalist is re-evaluated in a realistic 5-tribe lobby containing its required tribes (true 5-tribe shop odds)"
        );
    }
    if report.include_tier7 || report.include_timewarp {
        let mut mods = Vec::new();
        if report.include_tier7 {
            mods.push("Tier 7 (minions + Tavern spells)");
        }
        if report.include_timewarp {
            mods.push("Timewarp (Solo Timewarped minions, Chronum-budgeted)");
        }
        let _ = writeln!(out, "- **Pool Modifiers:** {}", mods.join(", "));
    }
    if report.golden_core {
        let _ = writeln!(
            out,
            "- **Core Minions:** All Golden (cycled shop cards remain plain)"
        );
    }
    let _ = writeln!(
        out,
        "- **Catalog Size:** {} minions ({} core candidates), {} pool Tavern spells (max tier {})",
        report.minion_pool_size, report.core_candidate_count, report.spell_pool_size, report.max_tier
    );
    let _ = writeln!(
        out,
        "- **Search Stats:** {} pairs (Stage 0) -> {} boards (Stage 1) -> {} finalists (Stage 2/3) in {:.2}s (seed={}, turns={}, max_apm={}, max_jaccard={:.2})",
        report.stage0_pairs_evaluated,
        report.stage1_boards_evaluated,
        report.finalists_evaluated,
        (report.elapsed_ms as f64) / 1000.0,
        report.seed,
        report.rollout_turns,
        report.max_apm_actions,
        report.max_jaccard,
    );
    let _ = writeln!(out);

    // Leaderboard summary table
    let _ = writeln!(out, "## Top {} Diverse Builds", report.builds.len());
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| # | Build | Req Tribes | Archetype | Slots | Tourney WR | Avg Dmg | Curve WR | Total Atk/HP | Avg Unit | Board Stats (L->R) | Cycles/Turn |"
    );
    let _ = writeln!(
        out,
        "|---:|---|---|---|---:|---:|---:|---:|---:|---:|---|---:|"
    );
    for b in &report.builds {
        let req_tribes = if b.required_tribes.is_empty() {
            "any".to_string()
        } else {
            b.required_tribes.join(", ")
        };
        let mut slots = if b.flex_slots > 0 {
            format!("{}+{}c", b.units.len(), b.flex_slots)
        } else if b.ramp_in_hold.is_some() {
            let until = b.ramp_in_lock_turn.saturating_sub(1).max(1);
            format!("{} (hold T1-{})", b.units.len(), until)
        } else {
            format!("{} fixed", b.units.len())
        };
        if !b.hand_units.is_empty() {
            slots.push_str(&format!(" +{}h", b.hand_units.len()));
        }
        let total_atk: i64 = b.units.iter().map(|u| u.final_attack as i64).sum();
        let total_hp: i64 = b.units.iter().map(|u| u.final_health as i64).sum();
        let unit_count = b.units.len().max(1) as i64;
        let avg_atk = (total_atk + unit_count / 2) / unit_count;
        let avg_hp = (total_hp + unit_count / 2) / unit_count;
        let board_stats = b
            .units
            .iter()
            .map(|u| format!("{}/{}", u.final_attack, u.final_health))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {:.1}% | {:+.1} | {:.1}% | {}/{} | {}/{} | {} | {:.1} |",
            b.rank,
            b.label,
            req_tribes,
            b.archetype.label(),
            slots,
            b.tournament_win_rate * 100.0,
            b.tournament_mean_damage,
            b.curve_win_rate * 100.0,
            fmt_num(total_atk),
            fmt_num(total_hp),
            fmt_num(avg_atk),
            fmt_num(avg_hp),
            board_stats,
            b.expected_cycles_per_turn,
        );
    }
    let _ = writeln!(out);

    // Per-build detail cards
    for b in &report.builds {
        write_build_detail(&mut out, b);
    }

    out
}

fn write_build_detail(out: &mut String, b: &DiscoveredBuild) {
    let _ = writeln!(out, "---");
    let _ = writeln!(out);
    let _ = writeln!(out, "### #{}. {}", b.rank, b.label);
    let _ = writeln!(out);
    let flex_desc = if b.flex_slots > 0 {
        format!("{} core + {} open cycle slot(s)", b.units.len(), b.flex_slots)
    } else if let Some(ref held) = b.ramp_in_hold {
        let lock_t = b.ramp_in_lock_turn.max(3);
        format!(
            "{} fixed (hold {} in hand T1-{} to cycle upgrades, lock T{}+)",
            b.units.len(),
            held,
            lock_t - 1,
            lock_t
        )
    } else {
        format!("{} fixed board units (spells / magnetics / combat)", b.units.len())
    };
    let total_atk: i64 = b.units.iter().map(|u| u.final_attack as i64).sum();
    let total_hp: i64 = b.units.iter().map(|u| u.final_health as i64).sum();
    let unit_count = b.units.len().max(1) as i64;
    let avg_atk = (total_atk + unit_count / 2) / unit_count;
    let avg_hp = (total_hp + unit_count / 2) / unit_count;
    let combat_scale = b.effective_combat_scale.round().max(0.0) as i64;
    let _ = writeln!(
        out,
        "**Archetype:** {} | **Layout:** {} | **Board Stats:** {}/{} (avg {}/{}, combat scale ~{}/{}) | **Tourney WR:** {:.1}% ({:.1}% draw, {:+.1} dmg) | **Curve WR:** {:.1}%",
        b.archetype.label(),
        flex_desc,
        fmt_num(total_atk),
        fmt_num(total_hp),
        fmt_num(avg_atk),
        fmt_num(avg_hp),
        fmt_num(combat_scale),
        fmt_num(combat_scale),
        b.tournament_win_rate * 100.0,
        b.tournament_draw_rate * 100.0,
        b.tournament_mean_damage,
        b.curve_win_rate * 100.0,
    );
    if !b.eval_lobby_tribes.is_empty() {
        let req_str = if b.required_tribes.is_empty() {
            "none (neutral/all)".to_string()
        } else {
            b.required_tribes.join(", ")
        };
        let fillers: Vec<&str> = b
            .eval_lobby_tribes
            .iter()
            .filter(|t| !b.required_tribes.contains(t))
            .map(String::as_str)
            .collect();
        if fillers.is_empty() {
            let _ = writeln!(out, "**5-Tribe Eval Lobby:** {}", req_str);
        } else {
            let _ = writeln!(
                out,
                "**5-Tribe Eval Lobby:** {} *(+ {})*",
                req_str,
                fillers.join(", ")
            );
        }
    }
    let _ = writeln!(out);

    // Warband in optimal left-to-right order
    let _ = writeln!(out, "**Optimal Warband (Left -> Right):**");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Pos | Minion | Tier | Tribe | Final Stats | Keywords |");
    let _ = writeln!(out, "|---:|---|---:|---|---:|---|");
    for (i, u) in b.units.iter().enumerate() {
        let base_name = u.name.strip_prefix("Golden ").unwrap_or(u.name.as_str());
        let mut name = if u.is_golden {
            format!("{base_name} [Golden]")
        } else {
            base_name.to_string()
        };
        if !u.is_core {
            name.push_str(" *(bonus drop)*");
        }
        let kws = if u.keywords.is_empty() {
            "-".to_string()
        } else {
            u.keywords.join(", ")
        };
        let tier_label = if let Some(tw) = seaglass::timewarp::data(u.card_id) {
            if tw.major {
                format!("TW-M ({}c)", tw.chronum_cost)
            } else {
                format!("TW-m ({}c)", tw.chronum_cost)
            }
        } else {
            format!("T{}", u.tavern_tier)
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {}/{} | {} |",
            i + 1,
            name,
            tier_label,
            u.tribe,
            u.final_attack,
            u.final_health,
            kws
        );
    }
    if !b.hand_units.is_empty() {
        for u in &b.hand_units {
            let base_name = u.name.strip_prefix("Golden ").unwrap_or(u.name.as_str());
            let name = if u.is_golden {
                format!("{base_name} [Golden]")
            } else {
                base_name.to_string()
            };
            let kws = if u.keywords.is_empty() {
                "In Hand".to_string()
            } else {
                u.keywords.join(", ")
            };
            let stats = if u.tribe == "Tavern Spell" {
                "-".to_string()
            } else {
                format!("{}/{}", u.final_attack, u.final_health)
            };
            let _ = writeln!(
                out,
                "| Hand | {} | T{} | {} | {} | {} |",
                name, u.tavern_tier, u.tribe, stats, kws
            );
        }
    }
    let _ = writeln!(out);

    // Top cycle cards
    if !b.top_cycle_cards.is_empty() {
        let _ = writeln!(
            out,
            "**Top Cycle Cards (~{:.1} plays/turn):**",
            b.expected_cycles_per_turn
        );
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "| Card | Kind | Tier | Exp/Roll | Net Gold | Marginal Δ | Plays/Turn |"
        );
        let _ = writeln!(out, "|---|---|---:|---:|---:|---:|---:|");
        for c in &b.top_cycle_cards {
            let kind = if c.is_spell { "Spell" } else { "Minion" };
            let _ = writeln!(
                out,
                "| {} | {} | T{} | {:.3} | {:+.2}g | {:+.1} | {:.2} |",
                c.name,
                kind,
                c.tavern_tier,
                c.expected_per_roll,
                c.net_gold_cost,
                c.marginal_value,
                c.expected_plays_per_turn,
            );
        }
        let _ = writeln!(out);
    }

    // Turn trajectory
    if !b.turn_trajectory.is_empty() {
        let _ = writeln!(out, "**Scaling Trajectory:**");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "| Turn | Total Stats | Cycles | Tavern Δ | EoT Δ | Combat Perm Δ |"
        );
        let _ = writeln!(out, "|---:|---:|---:|---:|---:|---:|");
        for snap in &b.turn_trajectory {
            let _ = writeln!(
                out,
                "| +{} | {}/{} | {} | {:+.1} | {:+.1} | {:+.1} |",
                snap.turn_offset,
                snap.total_attack,
                snap.total_health,
                snap.cycle_actions,
                snap.tavern_growth,
                snap.eot_growth,
                snap.combat_perm_growth,
            );
        }
        let _ = writeln!(out);
    }

    // Golden upgrades
    if !b.golden_upgrades.is_empty() {
        let _ = writeln!(out, "**Top Golden Upgrade Targets (Scarcity-Weighted):**");
        let _ = writeln!(out);
        for g in &b.golden_upgrades {
            let _ = writeln!(
                out,
                "- **{}** (T{}, {} pool copies): {:+.1}% mirror WR lift (weighted score `{:+.3}`)",
                g.name,
                g.tavern_tier,
                g.base_pool_copies,
                g.raw_winrate_lift * 100.0,
                g.scarcity_weighted_lift,
            );
        }
        let _ = writeln!(out);
    }
}

/// Serialize a [`FinderReport`] as pretty-printed JSON.
pub fn format_json(report: &FinderReport) -> Result<String, String> {
    serde_json::to_string_pretty(report).map_err(|e| format!("failed to serialize JSON report: {e}"))
}
