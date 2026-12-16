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

`just verify` runs the acceptance register, the contrast pairs, and `tools/quality`. `just review` prints every requirement that is not complete and exits non-zero while any remain. `just verify-studio`, `just verify-visual`, `just verify-accessibility`, and `just capture-studio` fail on purpose: the Studio inspection CLI, application baselines, and axe scans of the real desks are not in place. The same names run as `python -m tools.quality.commands <name>`.

## Agent tools

`.cursor/mcp.json` starts Playwright MCP and Context7 at pinned versions so an agent can drive a browser and read current library docs. GitHub MCP stays off because this environment already has `gh`. Figma stays off. The marketing site is the public visual identity. `design/references/workbench-v1.3/index.html` is the authoring workflow.
