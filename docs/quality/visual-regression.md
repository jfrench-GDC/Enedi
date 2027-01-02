# Visual regression

Two surfaces, two harnesses.

## Native Studio

Headless Rune rendering is already in `studio/src/main.rs`. The screenshot tests are ignored, so a normal `cargo test` does not paint them.

```sh
cd studio
cargo test shoot_ruleset_nav -- --ignored
cargo test shoot_builder_screens -- --ignored
cargo test shoot_engine_values -- --ignored
cargo test shoot_every_rules_page -- --ignored
```

PNGs land in `/tmp/nav`, `/tmp/shots`, `/tmp/engine`, and `/tmp/rules`. Open the ones for the screen you changed. `shoot_ruleset_nav` is the closest to a desktop workspace (1280×800 view, 2560×1600 image).

Approved pictures of the Studio application are not stored yet. When you have a before and after PNG, `cargo enedi visual-diff before.png after.png --report diff.json` exits non-zero if any pixel differs and writes the count. Its test in `tools/enedi-check/src/quality/visual_diff.rs` proves a one-pixel change is caught. The v1.3 files under `design/references/workbench-v1.3/` are captures of the approved mockup, not of Studio. `cargo enedi quality verify-visual` compares Studio with the pictures in `design/baselines/studio`, and fails until somebody approves some. Viewports and states still to automate are listed in `design/baselines/README.md`.

## Browser

The browser tests are the Rust crate in `e2e/`. `site.rs` checks the light press homepage. `e2e/README.md` has the commands and the drivers.

Add an axe pass when you change a web flow. `axe.rs` shows how to run it on a page. Keyboard the same flow even after axe is clean.

The player and GM desks in a browser are Studio itself. `e2e/tables` plays live tables there. A marketing screenshot does not cover them.
