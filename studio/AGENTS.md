# Studio

Native authoring application (Rune). `cargo run` opens the window. `cargo test` drives it headless.

## Product bar

A creator finishes a supported workflow inside Studio. They do not type internal ids, JSON, database columns, or implementation enum names to complete it. Prefer a bound control (catalog select, asset picker, typed params) over a free-text stand-in.

Studio is where a person authors. It does not generate their narrative, dialogue, mechanics, or character sheets. The creative principles in the repository `AGENTS.md` govern that boundary.

The screen answers five questions: where am I, what am I editing, what can I do next, what will this change affect, and has my work been saved and verified. Unsaved work is labelled (`Unsaved copy` / `Saved` in the document actions).

Selection drives the inspector. Value chips hug their text. Shop attribution keeps the role label and the value chip separate.

## Visual

Follow `design/DESIGN.md`. Before painting a new shared control, match it to a pattern in `design/system/system.json` and implement it in `shell.rs` or `paper.rs`. Leave `design/system/tokens.rs` unimported until that adoption.

- Chrome tokens come from `shell::ink`, `bone`, `brass` (oxblood `#851F1B`), `muted`.
- The Book column comes from `paper.rs`: bone page, reading ink `#2B2119`, shared hero.
- Headlines are IM Fell English. Labels are IM Fell English SC. Body and dense UI text are Alegreya.
- Do not paint new chrome with `#1B2838` or `#C6A15A`. Old call sites are remapped by `folk_hex`; new call sites use the folk hex.
- Marks for new surfaces come from `brand/enedi/` and `site/assets/enedi/`. The sidebar stone is `studio/assets/icons/compact/enedi-mark.svg`.

## Evidence

Headless interaction tests live in `studio/src/main.rs`. Screenshot tests are ignored and write PNGs under `/tmp`:

```sh
cargo test --locked --manifest-path studio/Cargo.toml shoot_ruleset_nav -- --ignored
```

Look at the PNG. A test that only asserts a widget key exists has not checked the layout. For a UI change, capture the screen you touched, including the narrow inspector and an invalid or empty state when those exist.

`DM_ENGINE_DIR` and `DM_CONTENT` must point at this checkout when a test reads engine content. See `core/README.md` for `native_bound_check`.

## M2.0 authoring boundary

Follow the [neutrality amendment](../docs/tdd-v1.3-m2-neutrality.md). Keep presets editable. Offer controls from declared types, source fields and permitted targets. Show actual readers in Overview, Book and Engine values. Preserve references through rename, copy, save and reload. Use the compiled plan for preview and odds. Verify a blank project without catalogue names.
