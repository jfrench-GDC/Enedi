# Engineering tools

## Already gating CI

| Tool | Where |
| --- | --- |
| rustfmt | `.github/workflows/core.yml` (`cargo fmt --check` on `core/`) |
| Clippy, warnings denied | same workflow, `--all-targets` |
| `cargo test` | `core/` on macOS and Windows; `studio/` on the Studio workflow |
| pytest | Engine suite on Studio workflow; bridge, tapes, and authority tests on Rules core |
| Golden procedure tapes | `engine/tools/record_procedure_tapes.py --check` |
| Acceptance, contrast, screenshot diff, Playwright, axe fixture | `.github/workflows/quality.yml` |

## Use locally, not a required check yet

| Tool | What it is for |
| --- | --- |
| Ignored `shoot_*` tests | Look at native Studio after a UI change |
| Playwright (`e2e/`) | Light marketing page, player and GM desk smoke, axe fixture. The Quality workflow runs them |
| axe-core | `e2e/tests/axe.spec.ts` fails a nameless button. Full desk pages are not gated yet |
| `cargo-mutants` | Tests that still pass when the behaviour is broken |
| `proptest` / Hypothesis | Combinations of rules state the examples miss |
| cargo-llvm-cov | Untested Rust after a mechanic lands |
| cargo-deny, cargo-machete | Dependency licence and unused crates, when you add a crate |
| Ruff, Pyright | Python style and types. The repo does not enforce them yet |

Do not add a new required workflow until it passes on a clean checkout. Mutation testing and coverage are the next Rust gates. Visual comparison and axe are the next UI gates.

Semgrep and markdownlint are optional later. They are not a reason to block a feature that already has lifecycle evidence.

## Commands

`python -m tools.quality.commands <name>` writes `build/quality/<name>.json`. `just` is a thin wrapper around those names. `just` itself is not required.

| Command | What a passing run means |
| --- | --- |
| `verify` | Acceptance, contrast, `tools/quality`, `cargo test` for `core/`, and the Playwright suite passed. Six commands below are listed as `unbuilt` and do not turn this green |
| `verify-acceptance` | The quality unit tests, the acceptance register, and the contrast pairs |
| `verify-engine` | `cargo test --locked` for `core/` |
| `verify-browser` | The Playwright suite in `e2e/` |
| `review` | Prints every requirement that is not `complete`, and exits non-zero while any remain. A real completion is allowed |

`verify-studio`, `verify-visual`, `verify-accessibility`, `verify-architecture`, `capture-studio`, and `compare-reference` exit 1. The Studio inspection CLI, approved application screenshots, axe scans of the player and GM desks, and an architecture gate are not built. Their JSON status is `unbuilt`, not `passed`.

`just verify` does not run on the Quality workflow. That workflow runs `verify-acceptance` and `verify-browser` and uploads the JSON. The Rules core workflow runs the Rust tests on macOS and Windows.

## Enforcement

The acceptance checker reads `origin/main` (the pull-request base on GitHub). A local `ACCEPTANCE_BASE` value is ignored while that ref exists. Moving `origin/main` in a local clone is still possible. GitHub is what stops that ref from moving on the real repository.

`.github/CODEOWNERS` names `@jfrench-GDC` for `docs/acceptance/`, `tools/quality/`, the Quality workflow, `justfile`, and the acceptance rule. **Branch protection on `main` is not enabled.** Until it is, a direct push can still change those files without a second person. Turn it on after this file is on `main`:

- Require a pull request before merging.
- Require a review from code owners.
- Require the Quality workflow's `standards` job to pass.
- Do not allow force pushes, and apply the rule to administrators.

`python -m tools.quality.visual_diff before.png after.png --report diff.json` writes a pixel count. It does not compare the Studio application with `design/references/workbench-v1.3/`. Those captures are the approved mockup. Application baselines are not stored, and `verify-visual` stays unbuilt until they are.

## Agent tools

`.cursor/mcp.json` starts Playwright MCP and Context7 at pinned versions so an agent can drive a browser and read current library docs. GitHub MCP stays off because this environment already has `gh`. Figma stays off. The marketing site is the public visual identity. `design/references/workbench-v1.3/index.html` is the authoring workflow.
