# Visual baselines

Screenshot comparison is not wired into CI yet. Agents still capture and look.

Native Studio already renders headless PNGs from ignored tests in `studio/src/main.rs`. They write to `/tmp`, not into this folder.

```sh
cd studio
cargo test shoot_ruleset_nav -- --ignored
cargo test shoot_builder_screens -- --ignored
cargo test shoot_engine_values -- --ignored
cargo test shoot_every_rules_page -- --ignored
```

`shoot_ruleset_nav` frames a 1280×800 view and writes a 2560×1600 PNG (`scale: 2`). The other shoots use a 1400×2200 or 1400×1000 view. Treat those files as evidence for the change you just made. Compare them with the light marketing page when the screen is public, and with the previous PNG when the screen is Studio.

Viewports still owed once comparison is automated:

| Viewport | Purpose |
| --- | --- |
| 1280×720 | Constrained desktop |
| 1440×900 | Typical laptop |
| 1920×1080 | Standard desktop |
| 2560×1440 | Large workspace |
| 390×844 | Phone player desk |
| 768×1024 | Tablet |

States owed for a UI change that can reach them: empty document, first entry, populated document, long names, invalid configuration, disabled controls, loading and saving, selected nested procedure, several validation errors, read-only catalogue content, narrow inspector, keyboard focus, larger text.

Browser captures belong in Playwright (`e2e/`). Native captures stay on the Rune path. A green headless test is not a substitute for looking at the PNG.
