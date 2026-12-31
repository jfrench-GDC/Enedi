# Shipped games

The games that come with Enedi. The rules, the table host, the saves and the tests that play these games are in [`core/`](../core/README.md), in Rust.

| Folder | What it holds |
| --- | --- |
| `rulesets/` | The shipped rulebooks, each written in the same editable steps as a book made in Studio |
| `scenarios/` | The shipped adventures, with their art, sound and maps |
| `data/` | Sample shop data, and where a run from the checkout keeps its saves |
| `tests/` | What the retired Python rules answered, kept as fixed values that the tests read |

## Play a shipped adventure from the checkout

```sh
cargo run --manifest-path core/Cargo.toml --bin enedi_host -- \
  --db /tmp/table.sqlite --campaign the-dock \
  --scenario engine/scenarios/nightmare_dicebound.yaml --bind 127.0.0.1:8000
```

Studio starts the same host when you press Play.

## Run the tests

```sh
cargo enedi gate --engine
```

The tests are in [`core/tests/play`](../core/tests/play). [What replaced each older Python test](../docs/python-test-retirement.md) lists where every earlier test went.
