# Acceptance register

`requirements.yaml` is the requirement. `locks.json` stores the hash of each requirement's acceptance lines and the evidence categories that have to stay with it. `approvals.yaml` is the only way to change those.

An agent may update `status` and `evidence`. An agent may not delete an id, drop an evidence category, or rewrite `acceptance` to match an implementation. A status of `complete` is allowed. It is rejected unless each evidence category collects its own test, that test names the requirement id, and the runner passes it. A file and a test inside that file are the same evidence. A skip, a file with no tests, or a missing test id does not count. Rust evidence names one integration-test target and one exact test. The browser tests are Rust tests of the crate `e2e`.

Evidence identities:

| Identity | Example |
| --- | --- |
| Rust test | `cargo:core/tests/file.rs::test_name` |
| Rust test of a table | `cargo:core/tests/play/nothing_left_over.rs::requirement_30_nothing_is_kept_that_nobody_uses` |
| Browser test | `cargo:e2e/tests/tables/main.rs::chromium::test_name` |

The checker compares the worktree with the trusted base: `origin/main`, or the pull-request base on GitHub. Rewriting a requirement and updating `locks.json` in the same change is rejected. Deleting a requirement and its lock together is rejected. A new entry in `approvals.yaml` can name the new hash, the approver, and the reason, and the lock has to match that text. An approval that is already on the base does not cover a later rewrite. `ACCEPTANCE_BASE` cannot point the checker at another commit while `origin/main` exists.

That approval file is not an independent review. `.github/CODEOWNERS` asks the product owner to review these paths. Branch protection on `main` is not enabled, so GitHub does not require that review yet. The settings are in `docs/quality/tools.md`.

P1A-12 is complete when every executable field changes play, an unrelated consumer stays put, and save/reload keeps the result. A compiler digest, an index, or `README.md` does not close it. The rest of the roadmap is registered from `docs/plan.md`. A ticked checkbox stays `partial` until a test file names that id.

```sh
cargo enedi acceptance
cargo test --locked --manifest-path tools/enedi-check/Cargo.toml
```

The checker fails if a requirement disappears, if its evidence categories change, if acceptance text or a lock drifts from the trusted base without a new approval, or if a completed requirement's tests are skipped, empty, missing, or failing.
