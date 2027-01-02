<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/assets/enedi/lockup-dark.svg">
    <img src="site/assets/enedi/lockup.svg" alt="Enedi Engine" width="540">
  </picture>
</p>

**Make your own tabletop RPG and play it with friends.**

> **Human-authored. System-driven. Player-shaped.**

## Human authorship. Emergent experiences.

Enedi is built on the belief that the imagination, creativity and intent of human authors should remain at the heart of roleplaying games.

Your worlds, stories, characters, rules and mechanics are yours to create. Enedi will not write your narrative, compose your dialogue, design your mechanics or construct your character sheets for you. These are creative decisions that belong to you.

What Enedi provides is the means to bring those decisions to life.

The systems you design, the worlds you build and the stories you write establish the boundaries within which experiences can emerge. Players are free to explore, experiment and make meaningful choices, including those you may never have anticipated.

Where appropriate, AI can support those experiences by interpreting player intent, facilitating interactions and responding to the circumstances of play, within the rules, knowledge, constraints and creative direction you have established.

The author defines what is possible. The players discover what happens.

**Human imagination is the foundation of Enedi. Technology is there to give it expression.**

### Enedi's creative principles

These commitments govern product and engineering decisions. The same table is in `AGENTS.md`.

| Principle | Commitment |
| --- | --- |
| **Human authorship** | Creative expression originates with people. |
| **Creative sovereignty** | Authors retain control over their worlds, systems, mechanics and creative direction. |
| **Rules have authority** | Authored mechanics govern outcomes. AI cannot arbitrarily override them. |
| **Emergence through interaction** | Unexpected experiences arise from the interaction of authored systems, player decisions and persistent world state. |
| **Meaningful player agency** | Players can attempt actions beyond explicitly scripted choices. |
| **AI in service of play** | AI supports the experience of playing within a human-created framework. |
| **AI independence** | The fundamental ability to create, run and play a game should remain available without AI. |

Enedi brings game design, adventure writing and play into one place. In **Enedi Studio**, you can build a ruleset without writing code, from the symbols on a die to what a character can learn on a failed roll. You can test those decisions while you write, then play solo or with friends, with a human or AI Game Master.

Write the rules once and use them across adventures. Each group gets its own campaign, so one group might earn the harbourmaster's trust while another has to sneak past him.

[**Watch the Studio walkthrough**](https://raw.githubusercontent.com/jfrench-GDC/Enedi/main/site/assets/enedi/slipway-studio-1080.mp4) · 1 min 31 sec · [Explore the example games](#five-games-five-ways-to-play) · [Project status](#project-status)

[![The Slipway in Enedi Studio. A designer connects the dock, causeway and town square on a board and edits the selected location in the inspector.](site/assets/enedi/studio-poster.jpg)](https://raw.githubusercontent.com/jfrench-GDC/Enedi/main/site/assets/enedi/slipway-studio-1080.mp4)

## What can a player do with a sealed barrel?

> “Leave the crowbar alone. I want to see what's scratched into the wax.”

In [*The Bell's Red Requiem*](engine/scenarios/nightmare_dicebound.yaml), journalist Charles Mayhew arrives on the Slipway. A lantern burns on top of a barrel. The lid is sealed with wax.

| If Charles wants to… | What happens at the table |
| --- | --- |
| Study the wax | Spend one **Vision** and check against a base difficulty of 12. Success reveals a crimson sigil. A miss still costs the Vision. |
| Recall where he saw the sigil | Once he's seen it, spend one **Insight** to connect it to an old case and add an entry to his journal. |
| Force the lid | Move the lantern, find a crowbar and spend one **Brawn** to try to open the barrel. |

Charles can walk away with a new lead in his journal and leave the barrel sealed. When the group comes back next week, both facts still matter.

The **ruleset** defines how Charles spends dice and resolves checks. The **scenario** puts the mark on the barrel and gives it a history. The **campaign** remembers what this particular Charles has done and learned.

[See the barrel in the scenario](engine/scenarios/nightmare_dicebound.yaml#L221-L257) · [Follow it through a test that plays to the ending](core/tests/play/shipped_adventures.rs)

## How a rule becomes a playable action

Suppose you're designing a game about exploring a flooded city. Searching a room costs one light. You want the search to reveal a clue on a success and advance the flood clock on a miss.

1. **Write the rule.** In the Book, explain *Search* in the words you want players to read. Link that entry to a procedure in the Engine editor. Choose who can use it, how much light they need, what they roll and what each outcome changes. The procedure gives the game the instructions it needs to resolve a search.
2. **Connect the rules.** Give *Search* and *Spot a trap* the same difficulty through a shared **Engine value**. Change that value once to tune both checks. A lock with its own difficulty stays as hard to pick as before.
3. **Test the consequences.** Use **Try It** to check a roll just below the target and one exactly on it. Did the right outcome fire? Did the player pay once? What can they do when the light runs out?
4. **Build the adventure.** Connect locations on the scenario board, place clues and decide who knows what. Lay out the character sheet and choose what belongs on each player's desk.
5. **Playtest the whole scenario.** Send automated players through it and inspect their routes. If nobody reaches the pump room, replay a run to see where they got stuck.

This is the workflow we're building towards. Studio already supports procedure editing, individual checks and automated playtests. Some built-in games still use mechanics that the editor can't yet express from scratch.

## At the table

The host runs the campaign on a computer. Players on the same network can join in a phone browser, see their own character and inventory, and keep private discoveries to themselves.

A human GM can run the session. An AI GM can also describe a scene, speak for its characters and propose actions. **The engine decides what changes.** If a player asks to take the lantern, the engine checks whether they can, updates the inventory and saves the result. The narrator gets that result to work with.

You can try scripted scenes without a model, run a local model through Ollama or connect an OpenAI-compatible provider. Voice input is optional. Speech is transcribed locally. If you choose a cloud narrator, the host sends text to that provider.

## Five games, five ways to play

| Example | What the players do | What it demonstrates |
| --- | --- | --- |
| [Dicebound · The Bell's Red Requiem](engine/scenarios/nightmare_dicebound.yaml) | Bind symbols to four dice, roll a pool each round and decide what to spend investigating the docks. | Character creation changes which actions you can afford in play. |
| [Lantern Struggle](engine/rulesets/lantern-struggle.json) | Commit a card and spend Effort to interpret a mark. Compare icons with the opposition. | The chosen play defines costs and different effects for a win, tie or loss. |
| [Gutterlight Duel](engine/rulesets/gutterlight-duel.json) | Two lamplighters throw five dice, throw some again and answer each other's blows. | An answer can stop a blow, send it back or be answered itself. |
| [Underhedge](engine/rulesets/underhedge.json) | Small folk trade nuts for plants, plant them and race to the first garden in full bloom. | A whole card game without dice: a deck that grows, a row to buy from and prices that read your garden. |
| [Quorum · Signal Accord](engine/scenarios/signal_accord.yaml) | Three agents have six pulses to reconstruct a beacon signal and agree on the same transmission before blackout. | A diceless game can turn on evidence and collective decisions. |

## Project status

Enedi is in active development. Studio targets macOS first, with Windows support in progress.

We're building a library and marketplace where creators can publish rulesets, adventures, art and audio for other groups to use. **The marketplace is not open for sales.** The plan is to keep play free and offer subscriptions for creators.

## Inside the repository

| Area | Where to look |
| --- | --- |
| Native Studio | [Rust app](studio/) · [Procedure editor](studio/src/procedure_ui.rs) · [Scenario board](studio/src/board.rs) · [Table Designer](studio/src/table_designer.rs) |
| Rules and campaign host | [Core guide](core/README.md) · [Procedures](core/src/executor.rs) · [Campaign state](core/src/host_store.rs) · [Table host](core/src/native_host.rs) |
| GM and playtesting | [GM](core/src/provider.rs) · [Automated players](core/src/book_playtest.rs) · [Playtest reports](core/src/stats.rs) |
| Content | [Rulesets](engine/rulesets/) · [Scenarios](engine/scenarios/) · [Slipway starter](site/slipway-starter.yaml) |

## Install or update on a Mac

Download `Enedi-macOS.dmg` from the [newest release](https://github.com/jfrench-GDC/Enedi/releases/latest), quit Enedi, and drag the new app into Applications. The app isn't signed with an Apple developer account, so macOS may ask you to choose Open Anyway in System Settings, Privacy & Security.

Every version of `main` that passes all its checks, on the Macs too, is published there [by itself](.github/workflows/release.yml).

<details>
<summary>Development setup for authorised builds</summary>

From the repository root, use the [Studio Rust toolchain](studio/rust-toolchain.toml). Studio fetches Rune from Git during the build. Voice input also needs FFmpeg.

```sh
cargo build --locked --manifest-path core/Cargo.toml --bin enedi_host
cd studio && cargo run --locked
```

To try the Slipway from the same computer without a model, run the following from the repository root.

```sh
DM_TABLE_MANUAL=1 cargo run --locked --manifest-path core/Cargo.toml --bin enedi_host -- \
  --db /tmp/table.sqlite --campaign the-dock \
  --scenario engine/scenarios/nightmare_dicebound.yaml --bind 127.0.0.1:8000
```

Open the join URL printed by the host. For phones on a trusted local network, use `--bind 0.0.0.0:8000` and the LAN join link. Only share join links with people you trust at the table.

</details>

<details>
<summary>Enedi brand assets</summary>

The two standing stones sit alongside the Enedi wordmark. The [light](site/assets/enedi/lockup.svg) and [dark](site/assets/enedi/lockup-dark.svg) versions share the same proportions. Studio and the site use IM Fell English for headings, IM Fell English SC for labels and Alegreya for body text.

| Ink | Bone | Red | Muted |
| --- | --- | --- | --- |
| `#181511` | `#F5E8D0` | `#851F1B` | `#5C5348` |

</details>

## Licence

Copyright © 2026 Justin French. All rights reserved.

This repository is public for inspection. Enedi is proprietary software. Publication grants no licence to reuse the code or game content. The project does not accept contributions or pull requests. See the [licence](LICENSE) and [contribution policy](CONTRIBUTING.md).
