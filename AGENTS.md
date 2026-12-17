# Enedi agent standard

Enedi is a tabletop RPG studio and table. Creators author rules without code. Players play solo or together. The engine decides what changes. Narration never owns state.

> Preserve the original product requirement throughout implementation. An agent may improve the implementation, but may never silently reduce the acceptance criteria to match what it has built. Completion requires observable evidence of the intended user outcome.

> **Human-authored. System-driven. Player-shaped.**

## Creative principles

The founding statement is the opening of `README.md`. These commitments govern what a feature may do. The table matches the one there.

In practice: do not have the product write an author's narrative, dialogue, mechanics, or character sheets. AI interprets intent, facilitates interaction, and responds inside the rules, knowledge, constraints, and direction they set. A refused action leaves state unchanged. A game can still be created, run, and played with no model.

| Principle | Commitment |
| --- | --- |
| **Human authorship** | Creative expression originates with people. |
| **Creative sovereignty** | Authors retain control over their worlds, systems, mechanics and creative direction. |
| **Rules have authority** | Authored mechanics govern outcomes. AI cannot arbitrarily override them. |
| **Emergence through interaction** | Unexpected experiences arise from the interaction of authored systems, player decisions and persistent world state. |
| **Meaningful player agency** | Players can attempt actions beyond explicitly scripted choices. |
| **AI in service of play** | AI supports the experience of playing within a human-created framework. |
| **AI independence** | The fundamental ability to create, run and play a game should remain available without AI. |

## Read before you edit

| If you are touching | Read |
| --- | --- |
| Any feature | `.cursor/rules/01-definition-of-done.mdc` |
| Gameplay, compile, save, commands | `core/AGENTS.md`, `engine/AGENTS.md`, `docs/ownership.md` |
| Studio screens | `studio/AGENTS.md`, `design/DESIGN.md`, `design/system/system.json` |
| Marketing site or player web UI | `design/DESIGN.md` first. The light `body.press` page is the brand |
| A substantial change | `docs/quality/review.md` and the pull request template |

Specialist rules live in `.cursor/rules/`. Always-on rules stay short. Subsystem rules attach by path.

## What “done” means

A feature is done when the user can find it, configure it, save it, have the engine run it, and see dependent systems respond. Compiling, a passing suite, a control on screen, or a schema that accepts a field is not completion. Mark a lifecycle stage inapplicable only with a specific reason. The stages are in `.cursor/rules/01-definition-of-done.mdc`.

## Ownership

Follow [the full Rust platform plan](docs/plan.md). All first-party implementation, including the host, storage, services, application logic and tools, is moving to Rust. Use Rust for new implementation. Limit changes in legacy languages to compatibility, tests and migration work. Keep current behaviour until the replacement passes its gates.

- Rust (`core/`) owns executable gameplay semantics for migrated systems. New supported procedure campaigns pin `executor: rust`. `apply_command` is the supported mutation path.
- During migration Python (`engine/`) hosts persistence, transport, integration, and legacy execution for saves still pinned to Python. It does not decide a Rust-pinned action.
- Studio consumes authoritative engine results. Rehearsal and live play must produce the same mechanical outcome for a migrated mechanic.
- A refused action leaves gameplay state unchanged.
- Every executable field has an identifiable runtime consumer. Every supported mechanic has a structured authoring route.

The ledger is `docs/ownership.md`. Do not delete a Python caller until that row’s removal criteria are met.

## Design

Follow `design/DESIGN.md`. The marketing site’s light press (bone `#F5E8D0`, ink `#181511`, oxblood `#851F1B`, standing-stone assets in `site/assets/enedi/` and `brand/enedi/`) is the public identity. Studio chrome is the same palette on ink. The navy, brass, Fraunces, and Outfit write-up in `engine/dmcore/web/DESIGN.md` is retired. Do not extend it.

Shared patterns and the token generator live in `design/system/`. Read that catalogue before inventing a control. A check there reviews the interface. It does not change an acceptance requirement. Leave `tokens.rs` and `tokens.css` unimported until a product surface adopts them. Spacing, motion, touch size, and marketplace notes are proposals.

## Verification you already have

The agent gate is `python tools/agent_ci.py` from the repository root. `--all` is the default. Run that before you call a result green. A narrower pytest path does not count as green. An open pytest from the repository root is not the Studio suite: that suite runs with working directory `engine/`. A skipped Studio `cargo test`, and pytest against an already-installed `enedi-core` wheel, are not this gate. The script runs the commands below, with the working directories and flags in `.github/workflows/studio.yml` and `.github/workflows/core.yml`.

- Rust core: `cargo test --locked --manifest-path core/Cargo.toml`
- Golden tapes: `python engine/tools/record_procedure_tapes.py --check` and `--executor rust`
- Engine and Studio tests: see `core/README.md` and `.github/workflows/`
- Native screenshots: ignored `shoot_*` tests in `studio/src/main.rs` (see `design/baselines/README.md`)
- Acceptance register: `python -m tools.quality.acceptance`. It compares locks with `origin/main` and runs evidence for requirements marked complete. P1A-12 stays partial until behaviour, a negative control, and save/reload exist.
- Contrast: `python -m tools.quality.contrast`
- Screenshot diff: `python -m tools.quality.visual_diff before.png after.png`
- Browser journeys and axe: `e2e/`. The Quality workflow runs them.

For a UI change, capture the relevant screen, look at it, fix what you see, and capture it again. Playwright covers the browser. Rune covers native Studio.

## Quality tools, in order

Use what is already in CI before adding a new gate.

| Priority | Add when |
| --- | --- |
| Now | Definition of done, architecture rules, this design constitution, screenshot inspection, Playwright smoke |
| Next | `cargo-mutants` and property tests on `core/`, axe on the web surfaces, PR evidence filled in |
| Later | Shared native components against `design/system/`, performance budgets, design-to-implementation diff |

Rustfmt and Clippy already gate `core/` through `python tools/agent_ci.py --core` (`cargo fmt --manifest-path core/Cargo.toml --check`, `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings`). Do not turn those off to get a change through.

## Specialist review

The implementing agent is not the only judge of a substantial feature. Roles are in `docs/quality/agent-roles.md`. For a small, local fix, one pass is enough. For a new mechanic or a Studio surface, say which roles you covered and which evidence is still missing.
