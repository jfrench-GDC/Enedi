# Rust core

`core/` compiles authoring documents and executes migrated gameplay. Studio, the table host and the shop service link this crate.

## Boundaries

- A successful authoring report is not permission to launch a campaign.
- The plan retains typed rules and excludes presentation. The digest is canonical UTF-8 JSON with sorted keys, over rules and the format version only.
- Semantic errors keep the index and diagnostics and suppress the plan, digest, and actions.
- `apply_command` (`core/src/executor.rs`) is the campaign mutation path for a Rust pin. Commands require schema 1. A receipt carries `schema`, `digest`, and `id`.
- The same command id and player request returns the stored success or the stored refusal. The offer view, timestamps, and other host execution context are not part of that request. An input the host refills from a resource, a profile value, or a track is not part of that request, including when this command just changed that balance. A different player payload conflicts. A refusal does not reopen because the table later changes.
- A refusal discards tentative writes. Do not expose rehearsal `attempted_trace` as a campaign endpoint.
- The host may draw the faces Rust requests. Rust names count and sides and refuses an illegal die. The host draw is not a second rules engine.
- Rehearsal (`rehearse`) and the live executor must agree on mechanical outcomes for mechanics this crate claims.
- `session_host` (`core/src/session_host.rs`) stores one saved campaign and attaches connections to it. A second connection reads that same save. A command with no attached session is refused and the save is unchanged. The table host applies an attached command through `apply_command`. A host receipt is published with the campaign commit. A retry before that commit applies again. A retry after that commit returns the stored outcome. Presence persists with the campaign file. Prompt delivery requires an attached session and hides a GM pause from a player.
- `content` (`core/src/content.rs`) reads YAML and JSON. `authoring_v2` is the only rules format it accepts. A scenario import keeps the places, people, facts, party, journal, and other sections the file already wrote. A missing title or display name stays missing. An unknown format, or a missing start is refused, and nothing is imported. A place nothing can reach is kept, and `scenario_check` warns about it. `pack` (`core/src/pack.rs`) extracts PDF text and classifies a pack path. `pack_launch` scans a local pack, writes the scenario YAML, copies accepted files, and discards a refused commit. A scenario written from a pack is accepted only when the content reader accepts it.
- `knowledge` projects scenario facts, objectives, and places for a player, a spectator, and the GM. A GM secret stays off the player and spectator views. A learned secret can still open an objective. A refused grant, including an AI grant, leaves the document unchanged. Live player facts on the session host use that same projection. `source` names a procedure by id and marks a changed setting stale. `try_it` plays an open procedure document and inserts a published template. `stats::query` reads dashboard, list, versions, and dossier from the campaign file.
- `provider`, `assist`, `voice`, and `media` own AI adapters, GM assistance gates, speech-to-text orchestration, and place loops or portraits. A provider reply is a proposal. Unknown actions and any attempt to write campaign state are dropped. A missing model, a cancelled call, or a provider failure returns no actions. Human-led play does not need a model.
- `platform` (`core/src/platform`) owns shop and social-sync service logic: accounts, permissions, catalogue publication, package checks, delivery, ownership, entitlements, duplicate callbacks, rejected requests and restoration. Compatible schemas and signed request contracts stay the ones `platform/functions/shop` and `platform/functions/socialsync` already accept. `checks` and `social` are the only copy of the package and post rules: `platform/services` wraps them with types and compiles to the wasm that the deployed functions ask. `enedi_platform_host` serves the same routes. Tests that need Postgres go through `platform/test_database.rs` and never read `DATABASE_URL`; `ENEDI_REQUIRE_POSTGRES=1` makes a missing server fail them. Secrets stay out of player payloads and logs. The inventory is `docs/m4-platform-inventory.md`.
- `table_host` (`core/src/table_host.rs`) owns join URLs, LAN addresses, the bind address, `/api/state` revision headers and `/api/stream`. `host_http` serves those routes.
- `native_host` (`core/src/native_host.rs`) is the table host. `enedi_host` starts that process with `--db`, `--campaign` and `--bind`. `--scenario` starts a shipped or edited adventure. `native_desk` serves the wasm player desk, join cookies, `/api/state`, seats, and procedure `/api/act`.
- `rule_index` (`core/src/rule_index.rs`) answers what each definition of a book reads, needs, changes, calls, unlocks and offers, and what an edit reaches or breaks. A new field that names another definition needs a link there. `core/tests/rule_index.rs` fails when a shipped ruleset holds a name the index overlooks.
- `rule_cases` (`core/src/rule_cases.rs`) plays saved tests on the trial table (`journeys/desk.rs`) and reports rules without a test, failed and outdated results, and fields nothing reads. Cases live under `cases` in the book, outside the rules document, so they change no digest. A case for a book with `turns` can start in a phase and at a seat's turn. A session that carries `watch` notes each step (`executor/watch.rs`); its result and save stay the same as without it.

## When you add a mechanic

1. Give it a structured field on the authoring model, not a string the UI will parse later.
2. Name the runtime consumer (procedure step, offer, receipt, character state).
3. Refuse unsupported shapes with a `diagnostic::Diagnostic` that names the path and what to change.
4. Cover a pass, a miss, a boundary, a refusal that leaves state unchanged, and a save/reload or replay where the mechanic persists.
5. Replay golden tapes when procedure resolution changes: `cargo test --locked --manifest-path core/Cargo.toml --test executor_tapes`.

Regenerate `core/ruleset.schema.json` with `cargo run --locked --manifest-path core/Cargo.toml --bin export_schema` when the saved shape changes, and update the fixture the coverage check walks.

## Checks

`cargo enedi gate` from the repository root is the agent gate. For this crate it runs:

```sh
cargo fmt --manifest-path core/Cargo.toml --check
cargo clippy --locked --manifest-path core/Cargo.toml --all-targets -- -D warnings
cargo clippy --locked --manifest-path core/Cargo.toml --test play --test proofs -- -D warnings
cargo test --locked --manifest-path core/Cargo.toml
```

The tests that play whole tables are in `tests/play`, and `--engine` runs them in that same script. `Cargo.toml` leaves them out of a plain `cargo test`. Mutation testing (`cargo-mutants`) is not a CI gate yet. Run it on the module you changed when the tests only assert a digest or a happy path.

## M2.0 — Mechanical neutrality

Follow the [TDD amendment](../docs/tdd-v1.3-m2-neutrality.md). Keep game names, attribute lists, costs and consequences in authored data. Never infer behaviour from a label, key, filename or family. Trace each binding from Studio through Rust validation, offers, execution and reload. Test renamed keys, unrelated reuse, changed parameters and denied access. Record legacy exceptions and their removal proof in the audit. Do not introduce a Python evaluator or mark catalogue examples as profile coverage.
