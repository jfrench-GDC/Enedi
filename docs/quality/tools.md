# Engineering tools

## Already gating CI

| Tool | Where |
| --- | --- |
| rustfmt | `.github/workflows/core.yml` (`cargo fmt --check` on `core/`) |
| Clippy, warnings denied | same workflow, `--all-targets` |
| `cargo test` | `core/` on macOS and Windows; `studio/` on the Studio workflow |
| pytest | Engine suite on Studio workflow; bridge, tapes, and authority tests on Rules core |
| Golden procedure tapes | `engine/tools/record_procedure_tapes.py --check` |

## Use locally, not a required check yet

| Tool | What it is for |
| --- | --- |
| Ignored `shoot_*` tests | Look at native Studio after a UI change |
| Playwright (`e2e/`) | Light marketing page, then other web surfaces |
| axe-core | Accessibility of web flows, beside a keyboard pass |
| `cargo-mutants` | Tests that still pass when the behaviour is broken |
| `proptest` / Hypothesis | Combinations of rules state the examples miss |
| cargo-llvm-cov | Untested Rust after a mechanic lands |
| cargo-deny, cargo-machete | Dependency licence and unused crates, when you add a crate |
| Ruff, Pyright | Python style and types. The repo does not enforce them yet |

Do not add a new required workflow until it passes on a clean checkout. Mutation testing and coverage are the next Rust gates. Visual comparison and axe are the next UI gates.

Semgrep and markdownlint are optional later. They are not a reason to block a feature that already has lifecycle evidence.

## Agent tools

`.cursor/mcp.json` starts Playwright MCP and Context7 so an agent can drive a browser and read current library docs. GitHub MCP and Figma MCP stay off until this repo has credentials for them. The project does not use Figma as the design source. The marketing site is the reference.
