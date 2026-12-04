# Timewarped Tavern (Patch 37.2)

Specification for Hearthstone Battlegrounds Season 15's **Timewarped Tavern** system (replacing
Trinkets and Dark Gifts from Season 14).

## 1. Overview

- Enabled on a `TavernState` via `timewarp_enabled: bool` (off by default in raw unit tests so
  legacy scenarios remain deterministic; on by default in Season 15 lobbies and Python envs).
- On **Turn 6** (start of turn), the player enters the **Minor Timewarp** and receives **2 Chronum**
  (plus any bonus Chronum carried over or granted by `Timewarped Investment`).
- On **Turn 9** (start of turn), the player enters the **Major Timewarp** and receives **2 Chronum**
  (plus any unspent Chronum saved from the Minor Timewarp or bonus Chronum).
- While inside a Timewarp (`timewarp_options` is non-empty), the player chooses from **5 offered
  Timewarped cards** (minions and spells) priced in **Chronum** (`1`, `2`, or `3`), or exits early
  via `TavernAction::ExitTimewarp` (`Exit the Timewarped Tavern`), saving unspent Chronum for the
  next Timewarp.
- Once Chronum reaches `0` (or no affordable card remains, or the player exits), the Timewarped
  Tavern closes and the normal Turn 6 / Turn 9 Bob's Tavern resumes.

## 2. Card Table & Vocabulary

- Generated from HearthstoneJSON's `CardDefs.xml` + `cards.json` by `tools/gen_timewarp.py` into
  `engine/src/timewarp/table.rs`.
- Each card uses its Hearthstone `dbfId` as its engine `CardId` (no collision with engine ids `< 11000`
  or hero/trinket/gift dbfIds).
- Active Season 15 pool (`BACON_TIMEWARPED = 1` and tag `4408 = 1`): 214 cards (100 Minor, 114
  Major). Cards whose only associated tribe is `Naga` are never offered in Season 15 lobbies.
- Only cards whose behavior is implemented in `engine/src/timewarp/` are offered by `draw_offer`.

## 3. Actions

- `TavernAction::BuyTimewarp { option_index }`: spends the option's `chronum_cost`, removes it
  from `timewarp_options`, and either executes its immediate "Casts When Bought" effect or adds the
  card to the player's hand (or `waiting_for_hand` if full). Automatically exits the Timewarp when
  `chronum == 0` or no remaining option is affordable.
- `TavernAction::ExitTimewarp`: closes `timewarp_options`, keeping any remaining `chronum` saved
  for the next Timewarp.

## 4. Offer Draw Rules

- Draws 5 distinct cards from the Minor (`!major`) or Major (`major`) pool that:
  1. are implemented in the engine,
  2. match the lobby's active tribes (neutral cards and cards with at least one lobby tribe),
  3. fit the Solo/Duos mode (`!duos_only || auras.duos_game`).
- Guarantees at least one card costing `1` Chronum and at least one card matching the player's most
  common minion type (if available in the pool).

## 5. Heroes Tied to Timewarp

- **Eternus** (`BG37_HERO_301`, `Dawn of the Infinite`): skips Turn 1 and instead visits the Major
  Timewarp immediately; cards bought in that Timewarp are locked (`Unit::locked = true`) until the
  player spends 45 cumulative Gold.
- **Morchie** and **Murozond, Unbounded**: un-deferred once Timewarp is active.
