# Browser tests

Playwright checks the marketing site, which is the light-mode brand reference (`body.press`).

This suite is not on the GitHub workflows yet. Install once, then run from `e2e/`:

```sh
npm install
npx playwright install chromium
npx playwright test
```

The config serves `site/` with Python’s `http.server` on port 4173. The smoke test checks the bone page, the drawn wordmark, the standing-stone hero, and the primary action.

Player and GM pages in `engine/dmcore/web/` need a running table host. Add those journeys beside this smoke test when you change them. Accessibility scans with axe-core belong in the same place once `@axe-core/playwright` is added.

Native Studio screenshots stay on the Rune tests described in `design/baselines/README.md`.
