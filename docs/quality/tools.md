# Engineering tools

## Already gating CI

| Tool | Where |
| --- | --- |
| rustfmt | `cargo enedi gate --core` (`cargo fmt --check` on `core/`); `cargo fmt --check` on `studio/` in the Tests and Studio workflows |
| Clippy, warnings denied | same script, `--all-targets`, then `--test play --test proofs`, which the first leaves out |
| `cargo test` | `core/` on macOS and Windows; `studio/` and `web/` on the Tests workflow (Linux) and the Studio workflow (macOS), all via `cargo enedi gate` |
| Table tests | `core/tests/play`, in the `engine` job of the Tests and Studio workflows (`cargo enedi gate --engine`), and on Windows (`--rules`). They play tables in their own process and through `enedi_host` |
| Golden procedure tapes | `cargo test --locked --manifest-path core/Cargo.toml --test executor_tapes`, which `--core` runs with the rest |
| Time limits on compiling, loading, saving, previewing and playing | `core/tests/measurements.rs`, which `--core` runs with the rest. See [measurements.md](./measurements.md) |
| Acceptance, contrast, screenshot diff, browser tests, axe fixture | `.github/workflows/quality.yml` |
| Shop and social-sync tests | Quality workflow `platform-functions` (`platform/services`: the decisions, and the module that the functions load) and `shop-database` (`core/tests/check_shop.rs`: both functions as Neon runs them, on a real Postgres). Native join, LAN and stream are `cargo test --locked --manifest-path core/Cargo.toml --lib table_host` and `--lib host_http` |
| Design-system token check and lab fixtures | Quality workflow `design-system` (`cargo enedi-assets design --check`, `cargo test` in `tools/enedi-assets`) |

## Use locally, not a required check yet

| Tool | What it is for |
| --- | --- |
| Ignored `shoot_*` tests | Look at native Studio after a UI change |
| Browser tests (`e2e/`) | Light marketing page, the site demo, Studio's pages and live tables in three browsers, axe fixture. The Quality workflow runs them. |
| axe-core | `e2e/tests/axe.rs` fails a nameless button. `desks_axe.rs` reads the desks and Studio, and the `live-tables` job runs it |
| `cargo-mutants` | Tests that still pass when the behaviour is broken |
| `proptest` | Combinations of rules state the examples miss |
| cargo-llvm-cov | Untested Rust after a mechanic lands |
| cargo-deny, cargo-machete | Dependency licence and unused crates, when you add a crate |

Do not add a new required workflow until it passes on a clean checkout. Mutation testing and coverage are the next Rust gates. Visual comparison and axe are the next UI gates.

Semgrep and markdownlint are optional later. They are not a reason to block a feature that already has lifecycle evidence.

## Commands

`cargo enedi quality <name>` writes `build/quality/<name>.json`. `just` is a thin wrapper around those names. `just` itself is not required.

| Command | What a passing run means |
| --- | --- |
| `verify` | Acceptance, contrast, architecture, the tests of `tools/enedi-check`, `cargo test` for `core/`, and the website's browser tests passed. `just verify` is this bundle. `just check` is the fast `enedi-check` pass and is not this bundle. |
| `verify-release` | Every stage that one computer can run passed: the three builds the browsers need, the books of every release, acceptance, contrast, architecture, the whole milestone gate (requirement 50's nine cases are in it), all browser tests, accessibility, and Studio's pictures. It takes about an hour. The Studio workflow builds and plays the packages on macOS and Windows, and the Quality workflow does not run this. |
| `verify-acceptance` | The quality unit tests, the acceptance register, and the contrast pairs |
| `verify-engine` | `cargo test --locked` for `core/` |
| `verify-browser` | `site.rs`, `axe.rs`, `banner.rs` and `drift.rs` in `e2e/`. The `live-tables` job runs `studio_pages.rs`, `desks_axe.rs` and `tables/` |
| `verify-studio` | Studio's tests (`cargo enedi gate --studio`) |
| `verify-older` | Every game and rulebook that a release shipped is ready to play on today's table host. It reads the release tags, so it needs a full clone. The `standards` job runs it. Saved games are `core/tests/kept_games.rs`; see [save-versions.md](../save-versions.md) |
| `verify-regression` | Requirement 50's nine cases, CP-01 to CP-09, each ran at least one test and none failed. Run it on a milestone and copy the result into [release readiness](../release-readiness.md). The Tests workflow plays the same tests for every pull request |
| `verify-architecture` | Studio and the website change no game and open no save, the core depends on no screen or sound crate, only the store's files write a campaign, and no crate that the port removed is back |
| `verify-accessibility` | axe-core found no new fault on the player's desk, the same desk on a phone, the GM's desk and Studio. It reads what Studio mirrors for screen readers. Colours are on the canvas, where `contrast` checks the design's pairs |
| `capture-studio` | Studio drew its 26 pages into `build/quality/studio` |
| `verify-visual` | Those pages look as they do in `design/baselines/studio`. It fails while nobody has approved any |
| `approve-studio` | Takes the last pictures as the approved ones, at a quarter of their size. Look at them first |
| `compare-reference` | Each page's ground is a colour of the design, and every screen of the [v1.3 reference](../../design/references/README.md) lies beside Studio's page in `build/quality/reference`, for a person to judge |
| `review` | Prints every requirement that is not `complete`, and exits non-zero while any remain. A real completion is allowed |

**Known faults that these checks pass over.** `desks_axe.rs` names them in `KNOWN`. There is one: Studio's web page stops a phone from zooming.

`cargo enedi diff BASE HEAD` runs the same fast checks on the commits between two revisions, as the `enedi-check` job does for a pull request.

`just verify` is `cargo enedi quality verify`. `just check` is the fast `enedi-check` pass. The Quality workflow runs `verify-acceptance`, `verify-browser`, a Linux `enedi-check` job, the shop and social-sync function tests, and the design-system token and lab checks. The `enedi-check` job checks a pull request from its base to its head, and a direct push from the previous tip to the pushed commit. It reads the acceptance record of each commit without running the evidence tests (`cargo enedi acceptance --record-only`). The `standards` job runs those once for the change. A separate `dependency-audit` job runs `cargo audit` on the Rust lockfiles. The Rules core workflow runs the Rust tests on macOS and Windows. The Tests workflow runs the engine and Studio tests on Linux for every pull request, with the engine suite shared between four machines (`--engine --part 1/4`), and checks `cargo fmt` on `studio/`. The Studio workflow runs the same tests on macOS and packages the app (`engine`, `studio` and `package`), and the Rules core workflow runs the Rust tests on macOS. Those Mac jobs run once a change is in `main`, because GitHub lends five Macs at a time. Start the Studio workflow by hand to try a branch on a Mac or to get its app. Campaign SQLite stays native. Studio Clippy is not a required check: `cargo clippy --locked --all-targets -- -D warnings` currently reports existing Studio warnings. Milestone verification is `just verify-milestone` (`cargo enedi gate`). `just verify-release` runs `cargo enedi quality verify-release`. It does not by itself install on macOS and Windows.

`just setup` points a normal clone at `.githooks` and checks that the hook scripts are executable. Run it after a fresh clone. A Cursor linked worktree shares local git config with the main checkout, so setup there does not write `core.hooksPath`. Run setup once in the main checkout; the worktree then uses those hooks.

A completed requirement's evidence categories have to collect different tests. `tests/test_behavior.py` and `tests/test_behavior.py::test_math` are one test. Rust evidence runs `cargo test --test <file> <name> -- --exact`, and that named test has to be the one that passed.

## Enforcement

The acceptance checker reads `origin/main` (the pull-request base on GitHub). A local `ACCEPTANCE_BASE` value is ignored while that ref exists. Moving `origin/main` in a local clone is still possible. GitHub is what stops that ref from moving on the real repository.

`.github/CODEOWNERS` names `@jfrench-GDC` for `docs/acceptance/`, `tools/enedi-check/`, the Quality workflow, `justfile`, and the acceptance rule. **Branch protection on `main` is not enabled, and the repository has no rulesets.** A direct push can still change those files. A ruleset for `main` should:

- Require a pull request before merging.
- Require the Quality `standards`, `enedi-check`, `platform-functions`, and `design-system` jobs, the Rules core tests, and the Studio build to pass.
- Dismiss stale approvals when new commits are pushed.
- Block force pushes and branch deletion, including for administrators.

Code-owner review is named in CODEOWNERS. With one human maintainer, requiring that review either blocks their own pull requests or accepts their own approval. Leave it off until a second person can approve.

`cargo enedi visual-diff before.png after.png --report diff.json` writes a pixel count. It does not compare the Studio application with `design/references/workbench-v1.3/`. Those captures are the approved mockup. Approved pictures of the application belong in `design/baselines/studio`. None are stored while Studio is being redesigned, so `verify-visual` fails until then.

## Agent tools

`.cursor/mcp.json` starts Playwright MCP and Context7 at pinned versions so an agent can drive a browser and read current library docs. GitHub MCP stays off because this environment already has `gh`. Figma stays off. The marketing site is the public visual identity. `design/references/workbench-v1.3/index.html` is the authoring workflow.

### Merge checks

For a two-parent merge, the checker uses Git’s `--remerge-diff` to compare the recorded result with Git’s automatic merge. Independent changes to the same fixture keep their original trailers. A manual edit to a protected fixture during the merge needs a `Fixture-Update` trailer on the merge commit. Squashes need their own trailers because they replace the original commits. Merges with more than two parents use Git’s combined diff and can require a new trailer when multiple branches edit one protected file.
