# Browser tests

Playwright checks the marketing site, which is the light-mode brand reference (`body.press`).

This suite is not on the GitHub workflows yet. Install once, then run from `e2e/`:

```sh
npm install
npx playwright install chromium
npx playwright test
```

The config serves `site/` on port 4173 and `engine/dmcore/web/` on port 4174. The marketing smoke checks the bone page. The desk smoke checks that the player page has Send and the GM page has Advance. Those pages are the static desks, not a live campaign. `axe.spec.ts` fails a button with no name and passes a button named Save.

Native Studio screenshots stay on the Rune tests described in `design/baselines/README.md`. Compare two PNGs with `python -m tools.quality.visual_diff`.
