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

Pixel baselines of the Studio application are not stored yet. When you have a before and after PNG, `python -m tools.quality.visual_diff before.png after.png --report diff.json` exits non-zero if any pixel differs and writes the count. `tools/quality/test_visual_diff.py` proves a one-pixel change is caught. The v1.3 files under `design/references/workbench-v1.3/` are captures of the approved mockup, not of Studio. `verify-visual` stays unbuilt until application baselines exist. Viewports and states still to automate are listed in `design/baselines/README.md`.

## Browser

Playwright lives in `e2e/`. It serves `site/` and checks the light press homepage. It is not on the Studio or Rules core workflows yet.

```sh
cd e2e
npm install
npx playwright install chromium
npx playwright test
```

Add an axe pass (`@axe-core/playwright`) when you change a web flow. That package is not installed yet. Keyboard the same flow even after axe is clean.

Player and GM pages under `engine/dmcore/web/` need their own Playwright projects when those screens change. A marketing screenshot does not cover them, and a Studio PNG does not cover either.
