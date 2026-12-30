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
- During migration Python (`engine/`) hosts persistence, transport and integration for the tests that compare with the Python rules. No table runs on it: a save pinned to Python is refused with a plain message, and its file is left unchanged.
- Studio consumes authoritative engine results. Rehearsal and live play must produce the same mechanical outcome for a migrated mechanic.
- A refused action leaves gameplay state unchanged.
- Every executable field has an identifiable runtime consumer. Every supported mechanic has a structured authoring route.

The ledger is `docs/ownership.md`. Do not delete a Python caller until that row’s removal criteria are met.

## Design

Follow `design/DESIGN.md`. The marketing site’s light press (bone `#F5E8D0`, ink `#181511`, oxblood `#851F1B`, standing-stone assets in `site/assets/enedi/` and `brand/enedi/`) is the public identity. Studio chrome is the same palette on ink. The navy, brass, Fraunces, and Outfit write-up in `engine/dmcore/web/DESIGN.md` is retired. Do not extend it.

Shared patterns and the token generator live in `design/system/`. Read that catalogue before inventing a control. A check there reviews the interface. It does not change an acceptance requirement. Leave `tokens.rs` and `tokens.css` unimported until a product surface adopts them. Spacing, motion, touch size, and marketplace notes are proposals.

## Verification you already have

The agent gate is `python tools/agent_ci.py` from the repository root. `--all` is the default. Run that before you call a result green. A narrower pytest path does not count as green. An open pytest from the repository root is not the Studio suite: that suite runs with working directory `engine/`. A skipped Studio `cargo test`, and pytest against an already-installed `enedi-core` wheel, are not this gate. The script runs the commands below, with the working directories and flags in `.github/workflows/tests.yml`, `.github/workflows/studio.yml` and `.github/workflows/core.yml`. With `pytest-xdist` installed it runs one test worker for each processor. Without it the same tests run one after another.

- Rust core: `cargo test --locked --manifest-path core/Cargo.toml`
- Golden tapes: `python engine/tools/record_procedure_tapes.py --check` and `--executor rust`
- Engine and Studio tests: see `core/README.md` and `.github/workflows/`
- Native screenshots: ignored `shoot_*` tests in `studio/src/main.rs` (see `design/baselines/README.md`)
- Acceptance register: `python -m tools.quality.acceptance`. It compares locks with `origin/main` and runs evidence for requirements marked complete. P1A-12 is complete only when every executable field changes play, an unrelated consumer stays put, and save/reload keeps the result.
- Contrast: `python -m tools.quality.contrast`
- Screenshot diff: `python -m tools.quality.visual_diff before.png after.png`
- Browser journeys and axe: `e2e/`. The Quality workflow runs them.

## Development quality enforcement

`enedi-check` (`tools/enedi-check`) is the fast local gate for git hooks, `just check*`, and the Linux `enedi-check` job. It does not replace milestone verification.

`python tools/agent_ci.py` remains the milestone gate until a Rust replacement of that script exists. `just verify-milestone` runs it. A green `just check` or a green hook is not that gate, and it is not `just verify`. Do not claim the milestone passed because the hook passed.

Hooks call `tools/enedi-check/run.sh`, which rebuilds `tools/enedi-check/target/debug/enedi-check` when a source file, `Cargo.toml`, or `Cargo.lock` under `tools/enedi-check/` is newer than the binary. `just setup` (`tools/enedi-check/setup.sh`) sets `core.hooksPath` to `.githooks` in a normal clone and checks that the hook scripts are executable. Run it once after a fresh clone. A linked worktree, including a Cursor worktree, shares that local config with the main checkout, so setup refuses to write it. Run setup in the main checkout; the worktree then uses the same hooks and setup only checks them.

| Recipe | What it runs |
| --- | --- |
| `just setup` | Install `.githooks` on a normal clone, then check the scripts. A linked worktree does not write shared git config. |
| `just check` | Pre-commit family on the worktree diff. |
| `just check-staged` | The same checks on the index, including rustfmt and acceptance. |
| `just check-push` | Commits HEAD is ahead of its upstream. This is not the hook's stdin, so a non-interactive run still checks those commits. |
| `just check-migration` | New Python implementation safeguard. |
| `just verify` | `python -m tools.quality.commands verify`. Acceptance, contrast, Rust core tests, and the browser suite. |
| `just verify-milestone` | `python tools/agent_ci.py`. |
| `just verify-release` | The in-tree release gate. It is not an independent macOS and Windows packaging run. |

Protected paths are the golden procedure tapes (`engine/tests/golden/`, including `procedure_tapes.json`), `docs/acceptance/locks.json`, and `docs/acceptance/requirements.yaml`. Pre-commit fails those diffs unless `ENEDI_CHANGE_REASON` is a sentence: at least two words and 12 characters. Example: `ENEDI_CHANGE_REASON="The tape records the new refusal." git commit`. The commit message also needs `Fixture-Update: The tape records the new refusal.` so the same exception is in the commit CI reads. A rename is judged on the old path and the new path. `procedure_tapes.json` may exceed the 1 MiB file limit up to the ceiling in `quality.toml` because that fixture already exists; the reason and the trailer are still required. `ENEDI_CHANGE_REASON` does not exempt other checks. Use `ENEDI_CHANGE_TESTING` with a `Testing-Change:` trailer for an assertion deletion, `ENEDI_CHANGE_MIGRATION` with `Migration-Change:` for a new Python implementation file, and `ENEDI_CHANGE_DESIGN` with `Design-Change:` for a new off-token hex. Each trailer applies only to its own commit and its own category. A merge commit does not repeat them: CI checks that commit only for a conflict resolution, and a resolution that neither parent contains still needs its own trailer. A squash merge is a new commit, so the trailer has to be in the squash message. None of those override secrets, conflict markers, parse failures, rustfmt, or acceptance integrity. `Acceptance-Change:` does not replace an approval.

Commit messages that are empty, a single word, or only `Fix tests` / `Update code` / `Address review` are rejected. `Acceptance-Change:`, `Compatibility-Change:`, `Fixture-Update:`, `Testing-Change:`, `Migration-Change:`, and `Design-Change:` need a sentence after the tag. One or two sentences on why, which is the existing log style, pass.

Pre-push reads the local and remote commit ids Git writes to the hook. It checks that commit, including a branch that is not the one checked out. It does not run `cargo clippy` (it can exceed two minutes) and does not run procedure tapes unless `core/src/executor.rs` or `engine/tests/golden/` changed. A required check that does not start, times out, or is skipped fails the process. The network vulnerability audit is advisory in the hook. The `dependency-audit` workflow runs `cargo audit` on the Rust lockfiles. Clippy, the full tape pair, and the engine suite stay on `python tools/agent_ci.py`.

The Quality workflow's `enedi-check` job runs this checker on Linux. It reads the acceptance record of every commit, and the `standards` job runs the evidence tests once. A pull request is `origin/<base>` to the pull request head, not the merge commit. A direct push is the previous tip to the pushed commit. A push to the default branch keeps that previous tip as `origin/<default>` so acceptance is not compared with the commit under test. Hooks can still be bypassed, so that job is the check a local `--no-verify` cannot skip. Never claim a required check passed when it was skipped. Say that it was not run, and why.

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

## M2.0 — Mechanical neutrality

Follow the [TDD amendment](docs/tdd-v1.3-m2-neutrality.md). Keep game names, attribute lists, costs and consequences in authored data. Never infer behaviour from a label, key, filename or family. Trace each binding from Studio through Rust validation, offers, execution and reload. Test renamed keys, unrelated reuse, changed parameters and denied access. Record legacy exceptions and their removal proof in the audit. Do not introduce a Python evaluator or mark catalogue examples as profile coverage.
