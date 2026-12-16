<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/enedi/lockup-balanced.png">
    <img src="brand/enedi/lockup.svg" alt="Enedi Engine" width="360">
  </picture>
</p>

Enedi is a no-code engine for tabletop play. An author builds the rules and the scenario in Studio, playtests them automatically, and then runs the same work with an AI dungeon master or a human GM. Creators sell rules, scenarios, and assets on the marketplace. Players add that work to a library and play it.

Nothing in authoring asks for code, JSON, or a terminal. Rules, characters, the kit, the world, and the scenario are edited with the controls in Studio. The engine keeps the campaign: rolls, costs, damage, inventory, and every other change go through it. An AI may ask for an action and narrate what happened. It does not change the table on its own.

## This repository is not open

Copyright (c) 2026 Justin French. All rights reserved.

The source is public so it can be read. It is not open source. Do not copy it, fork it, or build on it. Do not open a pull request or send a contribution. [CONTRIBUTING.md](CONTRIBUTING.md) says the same thing. The terms are in [LICENSE](LICENSE).

## Brand

The mark is three wedges, a four-sided die. The word people read is **Enedi**. **ENGINE** sits under it, smaller and right-aligned. The cuneiform 𒂊𒉈𒁲 is the name's origin (play, game, dance). It is not used as chrome.

| | | |
| --- | --- | --- |
| Ink | `#1B2838` | Field, chrome, the mark on a light ground |
| Ink deep | `#121A24` | Raised panels |
| Ink raise | `#243447` | Borders, selected plates |
| Bone | `#E8DCC8` | Type and the mark on a dark ground |
| Bone 2 | `#F4EBDD` | Soft bone |
| Brass | `#C6A15A` | Accent |
| Muted | `#C4B7A4` | Secondary type |

Display type is Fraunces. Interface type is Outfit. The kit, the spacing, and the lockup files are in [brand/enedi](brand/enedi).

## Author

Write a ruleset and a scenario in the same place.

- **Rules.** Dice, checks, resources, conditions, clocks, procedures, and the character sheet, without leaving Studio.
- **Scenario.** Places, people, items, facts, and the beats of a session, bound to that ruleset.
- **Playtest.** Run the authored rules and the scenario through the engine before anyone sits down. A check can be forced to a face, a scene can be rehearsed, and a campaign can be replayed from its log.
- **Play.** The same scenario runs with an AI GM or a human GM, solo or with other people at the table. Phones on the same network can join as seats.

## Marketplace

The marketplace lists rules, scenarios, and assets. A creator submits work for review and sells it from there. A player adds a ruleset, a scenario, or an asset to the library and plays it. Catalog work that ships with Enedi stays read-only. A copy is how that work becomes editable.

## Repository

| Path | What it is |
| --- | --- |
| `studio/` | The app: authoring, playtesting, the player desk, the GM desk, and the marketplace. |
| `core/` | The Rust rules core. It compiles an `authoring_v2` document and runs a procedure campaign. |
| `engine/` | The host: saved campaigns, accounts, the table server, voice, and catalog rulesets that still play in Python. |
| `docs/` | The concept, the decisions, and the ownership ledger. |

A new procedure campaign requires the Rust core. A save already pinned to Python stays on Python. Dicebound, Ember-Lite, and the other catalog families in [docs/native-dependencies.md](docs/native-dependencies.md) still decide play in Python. Who owns each decision is [docs/ownership.md](docs/ownership.md).

## Run Studio

```bash
cargo run --manifest-path studio/Cargo.toml
```

Studio needs a current Rust toolchain. The interface crate is fetched from Git during the build.

## Run a table from the terminal

The host targets Python 3.13.

```bash
cd engine
python3 -m pip install -r requirements.txt
python3 -m pip install "maturin>=1.7,<2"
maturin build --manifest-path ../core/Cargo.toml --features python -o ../wheels
python3 -m pip install --no-index --find-links=../wheels enedi-core
PYTHONPATH=. python3 -m dmcore.serve --scenario scenarios/nightmare_dicebound.yaml
```

`serve` prints a tokenised URL on the local network. Open it on a phone on the same Wi-Fi. `--provider scripted` runs that table with no model.

## Read next

- [docs/concept.md](docs/concept.md) — the product concept.
- [docs/ownership.md](docs/ownership.md) — who decides each part of a campaign.
- [engine/README.md](engine/README.md) — the host and the phone table.
- [core/README.md](core/README.md) — the authoring compiler and rehearsal.
