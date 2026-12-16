# Enedi agent standard

Enedi is a tabletop RPG studio and table. Creators author rules without code. Players play solo or together. The engine decides what changes. Narration never owns state.

> Preserve the original product requirement throughout implementation. An agent may improve the implementation, but may never silently reduce the acceptance criteria to match what it has built. Completion requires observable evidence of the intended user outcome.

## Read before you edit

| If you are touching | Read |
| --- | --- |
| Any feature | `.cursor/rules/01-definition-of-done.mdc` |
| Gameplay, compile, save, commands | `core/AGENTS.md`, `engine/AGENTS.md`, `docs/ownership.md` |
| Studio screens | `studio/AGENTS.md`, `design/DESIGN.md` |
| Marketing site or player web UI | `design/DESIGN.md` first. The light `body.press` page is the brand |
| A substantial change | `docs/quality/review.md` and the pull request template |

Specialist rules live in `.cursor/rules/`. Always-on rules stay short. Subsystem rules attach by path.

## What “done” means

A feature is done when the user can find it, configure it, save it, have the engine run it, and see dependent systems respond. Compiling, a passing suite, a control on screen, or a schema that accepts a field is not completion. Mark a lifecycle stage inapplicable only with a specific reason. The stages are in `.cursor/rules/01-definition-of-done.mdc`.

## Ownership

- Rust (`core/`) owns executable gameplay semantics for migrated systems. New campaigns pin `executor: rust`. `apply_command` is the supported mutation path.
- Python (`engine/`) hosts persistence, transport, integration, and legacy execution for saves still pinned to Python. It does not decide a Rust-pinned action.
- Studio consumes authoritative engine results. Rehearsal and live play must produce the same mechanical outcome for a migrated mechanic.
- A refused action leaves gameplay state unchanged.
- Every executable field has an identifiable runtime consumer. Every supported mechanic has a structured authoring route.

The ledger is `docs/ownership.md`. Do not delete a Python caller until that row’s removal criteria are met.

## Design

Follow `design/DESIGN.md`. The marketing site’s light press (bone `#F5E8D0`, ink `#181511`, oxblood `#851F1B`, standing-stone assets in `site/assets/enedi/`) is the public identity. Studio chrome is the same palette on ink. The navy, brass, Fraunces, and Outfit kit in `brand/enedi/` and `engine/dmcore/web/DESIGN.md` is retired.

## Verification you already have

- Rust core: `cargo test --locked --manifest-path core/Cargo.toml`
- Golden tapes: `python engine/tools/record_procedure_tapes.py --check` and `--executor rust`
- Engine and Studio tests: see `core/README.md` and `.github/workflows/`
- Native screenshots: ignored `shoot_*` tests in `studio/src/main.rs` (see `design/baselines/README.md`)
- Acceptance register: `python -m tools.quality.acceptance`. It compares locks with `origin/main` and runs every evidence test. P1A-12 stays partial until behaviour, a negative control, and save/reload exist.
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
| Later | Component gallery, performance budgets, design-to-implementation diff |

Rustfmt and Clippy already gate `core/` (`cargo fmt --check`, `cargo clippy -- -D warnings` in `.github/workflows/core.yml`). Do not turn those off to get a change through.

## Specialist review

The implementing agent is not the only judge of a substantial feature. Roles are in `docs/quality/agent-roles.md`. For a small, local fix, one pass is enough. For a new mechanic or a Studio surface, say which roles you covered and which evidence is still missing.
