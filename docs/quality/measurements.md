# Problems and measurements

## A problem

Every check of a rulebook or a scenario answers with `enedi_core::diagnostic::Diagnostic`:

| Field | What it holds |
| --- | --- |
| `path` | The field to change, such as `/zones/0/owner` or `procedures.brace.steps.0.op`. Empty when the whole document is at fault |
| `code` | A stable word in capitals, such as `UNKNOWN_REFERENCE`. Most checks of a procedure give `INVALID` |
| `severity` | `error` when the document cannot be played or published, `warning` when it can |
| `message` | Words for the author. They may be reworded, so nothing should look them up |
| `repair` | Left out unless the check knows what to do about it |

A new check returns this type. It does not make one of its own. The two ways of writing a path are older than the type, and Studio's links rely on both.

## Times

`enedi_core::measure` times seven kinds of work, where the work is done:

| Name | From and to |
| --- | --- |
| `compile` | What the author wrote, to what a table can play |
| `preview` | The press in Try It, to its result |
| `load.file` | A scenario file, read from disk |
| `load.campaign` | A saved game, read from its database |
| `save.file` | A scenario or rulebook file, checked and written |
| `save.campaign` | A game, written to its database |
| `play` | One request at a table, without a model's reply |

Work inside work of the same kind counts once. The median and the 95th percentile come from the last 1,024 times. The report has counts and times, the version and the kind of computer. It has no title, name or path. Studio's drawing is not timed, and a browser build times nothing.

To see the times of Studio or a table as you use it, name a folder:

```sh
ENEDI_MEASURE=/tmp/enedi-times studio/target/debug/studio
```

Each program writes one file there, about once a second and when it ends. Without the variable nothing is written.

## Limits

```sh
cargo run --locked --manifest-path core/Cargo.toml --bin enedi_measure
```

This does each kind of work on the shipped games, prints the report and exits with 1 when a time passes its limit in `core/data/performance-limits.json`. `--limits` names another file and `--rounds` repeats the work. `core/tests/measurements.rs` runs it, so `cargo test` on `core/` fails too.

The limits are far above what a quiet computer takes, because the tests share a machine with others. They catch work that became many times slower. They do not catch a small loss: compare two reports from the same computer for that.
