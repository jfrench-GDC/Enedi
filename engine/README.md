# Shipped games and table tests

The games that come with Enedi, and the tests that play them. The rules, the table host and the saves are in [`core/`](../core/README.md), in Rust.

| Folder | What it holds |
| --- | --- |
| `rulesets/` | The shipped rulebooks, each written in the same editable steps as a book made in Studio |
| `scenarios/` | The shipped adventures, with their art, sound and maps |
| `data/` | Sample shop data, and where a run from the checkout keeps its saves |
| `tests/` | Python tests that play tables on the Rust rules |

## Play a shipped adventure from the checkout

```sh
cargo run --manifest-path core/Cargo.toml --bin enedi_host -- \
  --db /tmp/table.sqlite --campaign the-dock \
  --scenario engine/scenarios/nightmare_dicebound.yaml --bind 127.0.0.1:8000
```

Studio starts the same host when you press Play.

## Run the tests

```sh
cd engine
python -m pytest -q
```

The tests need `pytest` and `PyYAML`, and Cargo to build the two programs that they start. [What replaced each older Python test](../docs/python-test-retirement.md) lists the tests that left with the Python rules.
