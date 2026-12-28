# Native CLI

`enedi` and `enedi-cli` are the same binary. They host a rust-pinned procedure campaign without Python.

From the repository root:

```sh
cargo run --manifest-path cli/Cargo.toml --bin enedi -- --scenario cli/fixtures/kindle.json --validate
cargo run --manifest-path cli/Cargo.toml --bin enedi -- --scenario cli/fixtures/kindle.json --manual --db :memory: --campaign kindle
```

Implemented flags: `--scenario` (required), `--db`, `--campaign`, `--resume`, `--seed`, `--force`, `--validate`, `--rust-import`, `--print-state`, `--manual`, `--demo`.

`--manual` attaches the CLI connection, refuses a command with no session, and applies `play`, `answer`, `cancel`, and `end_turn` through `apply_command`. Saves go through the Rust `Store`.

`--demo` plays the Kindle fixture: one `kindle`, then `end_turn`.

Not in this binary:

- AI providers (`--provider ollama`, `openai`, or `auto`) fail with a message that a human-led `--manual` game does not need a model. M5 owns providers.
- Catalog and builtin scenarios start a Python gameplay worker. That worker does not listen for HTTP.
- Content import is not a public `enedi-core` API, so this crate parses authoring YAML and JSON itself and compiles through `host_plan`.
