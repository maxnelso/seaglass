#!/usr/bin/env python3
"""Rebuild the engine's Timewarped Tavern table (`engine/src/timewarp/table.rs`) from
HearthstoneJSON's `CardDefs.xml` and `cards.json` (`engine/docs/timewarp.md`).

    python3 tools/gen_timewarp.py path/to/CardDefs.xml path/to/cards.json \
        [-o engine/src/timewarp/table.rs]

The active pool is every non-golden card with `BACON_TIMEWARPED` (tag 4503 = 1) and active
Timewarp pool flag (tag 4408 = 1), classified as Minor (tag 4466 = 1, Turn 6) or Major
(tag 4467 = 1, Turn 9), with its Chronum cost (`COST`, 48), Tavern Tier (`TECH_LEVEL`, 1440),
card type (Minion vs Spell), base stats, printed keywords, and associated tribes.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from gen_heroes import clean_text, parse, rust_str  # noqa: E402

TAG_SCRIPT_DATA_NUM_1 = "2"
TAG_SCRIPT_DATA_NUM_2 = "3"
TAG_SCRIPT_DATA_NUM_3 = "2889"
TAG_HEALTH = "45"
TAG_ATK = "47"
TAG_COST = "48"
TAG_CARDTEXT = "184"
TAG_CARDNAME = "185"
TAG_WINDFURY = "189"
TAG_TAUNT = "190"
TAG_STEALTH = "191"
TAG_DIVINE_SHIELD = "194"
TAG_CARDTYPE = "202"
TAG_MAGNETIC = "849"
TAG_REBORN = "1085"
TAG_TECH_LEVEL = "1440"
TAG_VENOMOUS = "2853"
TAG_DUOS_EXCLUSIVE = "3166"
TAG_ACTIVATE = "4089"
TAG_ACTIVATE_COST = "4090"
TAG_TW_POOL = "4408"
TAG_TW_MINOR = "4466"
TAG_TW_MAJOR = "4467"
TAG_TIMEWARPED = "4503"
TAG_SUBSET_ABERRATION = "4757"
TAG_RESILIENT = "4983"

TRIBE_MAP = {
    "ABERRATION": "Aberration",
    "BEAST": "Beast",
    "DEMON": "Demon",
    "DRAGON": "Dragon",
    "ELEMENTAL": "Elemental",
    "MECHANICAL": "Mech",
    "MURLOC": "Murloc",
    "NAGA": "Naga",
    "PIRATE": "Pirate",
    "QUILBOAR": "Quilboar",
    "UNDEAD": "Undead",
    "ALL": "All",
}


def single_or_dual_tribe(races: list[str]) -> str:
    if not races:
        return "Tribe::None"
    if "ALL" in races:
        return "Tribe::All"
    mapped = [TRIBE_MAP[r] for r in races if r in TRIBE_MAP]
    if not mapped:
        return "Tribe::None"
    if len(mapped) == 1:
        return f"Tribe::{mapped[0]}"
    pair = frozenset(mapped[:2])
    duals = {
        frozenset(("Undead", "Mech")): "UndeadMech",
        frozenset(("Dragon", "Pirate")): "DragonPirate",
        frozenset(("Beast", "Pirate")): "BeastPirate",
        frozenset(("Elemental", "Demon")): "ElementalDemon",
        frozenset(("Mech", "Murloc")): "MechMurloc",
        frozenset(("Demon", "Dragon")): "DemonDragon",
        frozenset(("Demon", "Quilboar")): "DemonQuilboar",
        frozenset(("Dragon", "Naga")): "DragonNaga",
        frozenset(("Demon", "Naga")): "DemonNaga",
        frozenset(("Dragon", "Murloc")): "DragonMurloc",
        frozenset(("Mech", "Demon")): "MechDemon",
        frozenset(("Demon", "Aberration")): "DemonAberration",
    }
    if pair in duals:
        return f"Tribe::{duals[pair]}"
    return f"Tribe::{mapped[0]}"


def collect(entities: dict[str, dict], hsjson: dict[str, dict]) -> list[dict]:
    by_dbf = {c["dbfId"]: c for c in hsjson.values() if "dbfId" in c}
    rows = []
    for cid, e in entities.items():
        if cid.endswith(("_G", "_Gt", "t", "e")):
            continue
        t = e["tags"]
        if t.get(TAG_TW_POOL) != "1":
            continue
        is_major = t.get(TAG_TW_MAJOR) == "1"
        is_minor = t.get(TAG_TW_MINOR) == "1"
        if not is_major and not is_minor:
            continue
        h = hsjson.get(cid, {})
        if h.get("battlegroundsNormalDbfId"):
            continue
        ctype = h.get("type")
        is_spell = ctype == "BATTLEGROUND_SPELL" or t.get(TAG_CARDTYPE) == "42"
        races = h.get("races") or ([h["race"]] if h.get("race") else [])
        assoc = list(h.get("battlegroundsAssociatedRaces") or [])
        if not assoc and t.get(TAG_SUBSET_ABERRATION) == "1":
            assoc = ["ABERRATION"]
        if not assoc and races:
            assoc = [r for r in races if r != "ALL"]
        assoc_tribes = [TRIBE_MAP[r] for r in assoc if r in TRIBE_MAP and r != "ALL"]
        text = clean_text(
            t.get(TAG_CARDTEXT, h.get("text", "")),
            (
                t.get(TAG_SCRIPT_DATA_NUM_1, "0"),
                t.get(TAG_SCRIPT_DATA_NUM_2, "0"),
                t.get(TAG_SCRIPT_DATA_NUM_3, "0"),
            ),
        )
        g_h = by_dbf.get(h.get("battlegroundsPremiumDbfId")) or hsjson.get(cid + "_G")
        g_e = entities.get(g_h["id"]) if g_h else entities.get(cid + "_G")
        if g_e:
            gt = g_e["tags"]
            golden_text = clean_text(
                gt.get(TAG_CARDTEXT, (g_h or {}).get("text", "")),
                (
                    gt.get(TAG_SCRIPT_DATA_NUM_1, "0"),
                    gt.get(TAG_SCRIPT_DATA_NUM_2, "0"),
                    gt.get(TAG_SCRIPT_DATA_NUM_3, "0"),
                ),
            )
        elif g_h:
            golden_text = clean_text(g_h.get("text", ""))
        else:
            golden_text = ""
        activate_cost = (
            int(t.get(TAG_ACTIVATE_COST, "0"))
            if t.get(TAG_ACTIVATE) == "1"
            else None
        )
        casts_when_bought = is_spell and text.startswith("Casts When Bought")
        rows.append(
            {
                "id": e["dbf"],
                "card_id": cid,
                "name": clean_text(t.get(TAG_CARDNAME, h.get("name", cid))),
                "major": is_major,
                "is_spell": is_spell,
                "casts_when_bought": casts_when_bought,
                "chronum_cost": int(t.get(TAG_COST, "1")),
                "tier": int(t.get(TAG_TECH_LEVEL, "5" if is_major else "3")),
                "attack": int(t.get(TAG_ATK, "0")) if not is_spell else 0,
                "health": int(t.get(TAG_HEALTH, "0")) if not is_spell else 0,
                "tribe": single_or_dual_tribe(races) if not is_spell else "Tribe::None",
                "assoc_tribes": assoc_tribes,
                "duos_only": t.get(TAG_DUOS_EXCLUSIVE) == "1",
                "taunt": t.get(TAG_TAUNT) == "1",
                "divine_shield": t.get(TAG_DIVINE_SHIELD) == "1",
                "windfury": t.get(TAG_WINDFURY) == "1",
                "reborn": t.get(TAG_REBORN) == "1",
                "venomous": t.get(TAG_VENOMOUS) == "1",
                "stealth": t.get(TAG_STEALTH) == "1",
                "magnetic": t.get(TAG_MAGNETIC) == "1",
                "resilient": t.get(TAG_RESILIENT) == "1",
                "activate_cost": activate_cost,
                "text": text,
                "golden_text": golden_text,
            }
        )
    rows.sort(key=lambda r: (r["major"], r["name"], r["card_id"]))
    return rows


def render(build: int, rows: list[dict]) -> str:
    minor = sum(1 for r in rows if not r["major"])
    major = sum(1 for r in rows if r["major"])
    lines = [
        "//! The Timewarped Tavern pool: GENERATED by `tools/gen_timewarp.py` from HearthstoneJSON's",
        f"//! `CardDefs.xml` (build {build}) and `cards.json`. Do not edit: rerun the generator",
        "//! (`docs/timewarp.md`).",
        "",
        "use super::TimewarpData;",
        "use crate::model::Tribe;",
        "",
        "/// The CardDefs build this table was generated from.",
        f"pub const CARD_DEFS_BUILD: u32 = {build};",
        "",
        f"/// Every active Timewarped Tavern card ({len(rows)} cards: {minor} Minor, {major} Major).",
        "pub static TIMEWARP_CARDS: &[TimewarpData] = &[",
    ]
    for r in rows:
        assoc = ", ".join(f"Tribe::{tr}" for tr in r["assoc_tribes"])
        act = f"Some({r['activate_cost']})" if r["activate_cost"] is not None else "None"
        lines.extend(
            [
                "    TimewarpData {",
                f"        id: {r['id']},",
                f"        card_id: {rust_str(r['card_id'])},",
                f"        name: {rust_str(r['name'])},",
                f"        major: {'true' if r['major'] else 'false'},",
                f"        is_spell: {'true' if r['is_spell'] else 'false'},",
                f"        casts_when_bought: {'true' if r['casts_when_bought'] else 'false'},",
                f"        chronum_cost: {r['chronum_cost']},",
                f"        tier: {r['tier']},",
                f"        attack: {r['attack']},",
                f"        health: {r['health']},",
                f"        tribe: {r['tribe']},",
                f"        assoc_tribes: &[{assoc}],",
                f"        duos_only: {'true' if r['duos_only'] else 'false'},",
                f"        taunt: {'true' if r['taunt'] else 'false'},",
                f"        divine_shield: {'true' if r['divine_shield'] else 'false'},",
                f"        windfury: {'true' if r['windfury'] else 'false'},",
                f"        reborn: {'true' if r['reborn'] else 'false'},",
                f"        venomous: {'true' if r['venomous'] else 'false'},",
                f"        stealth: {'true' if r['stealth'] else 'false'},",
                f"        magnetic: {'true' if r['magnetic'] else 'false'},",
                f"        resilient: {'true' if r['resilient'] else 'false'},",
                f"        activate_cost: {act},",
                f"        text: {rust_str(r['text'])},",
                f"        golden_text: {rust_str(r['golden_text'])},",
                "    },",
            ]
        )
    lines.append("];")
    lines.append("")
    return "\n".join(lines)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("card_defs", type=Path, help="Path to HearthstoneJSON CardDefs.xml")
    ap.add_argument("cards_json", type=Path, help="Path to HearthstoneJSON cards.json")
    ap.add_argument(
        "-o",
        "--out",
        type=Path,
        default=Path("engine/src/timewarp/table.rs"),
        help="Output Rust file",
    )
    args = ap.parse_args()
    build, entities = parse(args.card_defs)
    hsjson = {c["id"]: c for c in json.loads(args.cards_json.read_text())}
    rows = collect(entities, hsjson)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(render(build, rows))
    print(f"wrote {args.out} ({len(rows)} Timewarped cards, build {build})")


if __name__ == "__main__":
    main()
