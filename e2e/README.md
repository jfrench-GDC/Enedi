# Browser tests

Playwright checks the marketing site, which is the light-mode brand reference (`body.press`).

The Quality workflow runs this suite. Install once, then run from `e2e/`:

```sh
npm install
npx playwright install chromium
npx playwright test
npx playwright test --config tables.config.ts
npx playwright test --config playwright.studio.config.ts
```

The first configuration serves `site/` on port 4173. The marketing smoke checks the bone page. `axe.spec.ts` fails a button with no name and passes a button named Save.

`tables.config.ts` plays live tables: each test starts its own `enedi_host` and opens the browser build of Studio. Build both first, with `cargo build --locked --manifest-path core/Cargo.toml --bin enedi_host` and `bash studio/web/build.sh`. `ids.spec.ts` loses requests on the way and checks that each command keeps its id. `playwright.studio.config.ts` checks Studio's library, board and rules.

Native Studio screenshots stay on the Rune tests described in `design/baselines/README.md`. Compare two PNGs with `python -m tools.quality.visual_diff`.
