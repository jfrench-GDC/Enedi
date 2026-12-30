# The games as the Python rules played them

The shipped games are data: `engine/rulesets/<game>.json` holds their rules and
`engine/scenarios/` the adventures written for them, and the Rust table plays both.

These are the files from before that change. People may still have their own copies of
such rulebooks, and `core/src/catalogue_play` plays them, so its tests read this folder:
`core/tests/recorded_play.rs`, `core/tests/recorded_tables.rs`,
`engine/tests/test_older_rulebooks.py` and a few of Studio's.

`answers.json` holds what the Python rules answered before they were removed. The tests
of the shipped rulebooks compare with it.
