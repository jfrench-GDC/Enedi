# Native catalogue and terminal handover

This directory preserves two independent prototypes. The surrounding product tree is the combined M5 revision `ba36a77`. No production module imports this directory.

Both prototypes used `26b91b5b605de43e12bfc1fafb1dc31eee4cee72` as their base. The gameplay folder contains the complete core source modules and desk build. The terminal folder contains the CLI for the original core. Keep the copies separate because their dependencies differ.

## Gameplay

Start with [table_host.rs](gameplay/core/src/table_host.rs), [stats_replay.rs](gameplay/core/src/stats_replay.rs), [stats_seated.rs](gameplay/core/src/stats_seated.rs) and [stats_batch.rs](gameplay/core/src/stats_batch.rs). The accompanying core modules and desk sources reproduce the older build.

The table can inspect the dock and take an item without a Python process. The replay code handles a subset of catalogue actions and has a separate seated path. The tests include a campaign saved by Python. Some rules in this prototype select behaviour by family or hardcode costs, attack dice and damage. Keep the combined host, existing save compatibility and authored rules in charge. Use the tests as examples when moving individual decisions through the current executor. Compare successful and refused play, privacy, seeded draws, retries, replay and reload before retiring any worker path.

To reproduce the focused tests, run the following from this branch's root with the engine dependencies, Rust Wasm target and matching wasm-bindgen CLI available. The speech dependency also needs the matching Sherpa ONNX native library.

```sh
base=26b91b5b605de43e12bfc1fafb1dc31eee4cee72
game=$(mktemp -d)
git archive "$base" core engine LICENSE rust-toolchain.toml | tar -xf - -C "$game"
cp -R reference/native-catalogue/gameplay/. "$game/"
(cd "$game" && bash desk/build.sh && cargo test --locked --manifest-path core/Cargo.toml --lib -- stats_replay:: stats_batch:: stats_seated:: table_host::)
```

## Terminal

[cli/src/play.rs](terminal/cli/src/play.rs) contains the interactive procedure loop. [cli/src/catalog.rs](terminal/cli/src/catalog.rs) uses the reconnect checkout's historical Python worker protocol. The worker is outside this snapshot. Use the current host protocol for any port.

```sh
terminal=$(mktemp -d)
git archive 26b91b5b605de43e12bfc1fafb1dc31eee4cee72 core engine LICENSE rust-toolchain.toml | tar -xf - -C "$terminal"
cp -R reference/native-catalogue/terminal/. "$terminal/"
(cd "$terminal" && cargo test --locked --manifest-path cli/Cargo.toml --test cli -- --skip catalog_print_state_runs_on_the_native_cli)
```

The gameplay selection passed 12 tests. The independent terminal selection passed nine. The tenth terminal test passed separately using the local reconnect worker and its installed extension. No compiled Wasm, wheels, credentials or local campaign data are needed in this handover.
