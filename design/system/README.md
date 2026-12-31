# Enedi Brand & Design System · 1.0.0-rc.1

The approved authoring reference remains [Workbench v1.3](../references/workbench-v1.3/README.md). This release candidate packages existing identity decisions with proposed interaction contracts. It makes no changes to the running Studio, site or Rust rules engine.

## Find a decision

| Question | Read first |
| --- | --- |
| What looks like Enedi? | [Visual identity](../DESIGN.md), the light press in site/index.html and site/assets/enedi |
| Where should an author find it? | The matching workbench capture and the screens array of [system.json](system.json) |
| What should the control do? | The components array and [implementation map](../components/README.md) |
| What executes and persists? | [Acceptance requirements](../../docs/acceptance/requirements.yaml), the actual Rust implementation and product tests |
| What changed visually? | Current Studio captures against the same native fixture, plus the design target for comparison |

Start Cursor at the Enedi repository root. The scoped rule in .cursor/rules/23-design-system.mdc points UI changes here. For an explicit task, try “Read @design/system/system.json and @design/DESIGN.md. Inspect the Engine values capture. Trace one shared value from authoring to a Rust outcome after reload. Show an unchanged control, a failure case and visual evidence.”

## Rebuild

From the Enedi root run the following commands. The Rust toolchain that builds Enedi is all they need. The generator and its tests are in `tools/enedi-assets`.

```sh
cargo enedi-assets design --check
cargo test --manifest-path tools/enedi-assets/Cargo.toml
cargo enedi-assets design --check --out /tmp/enedi-guide
```

Open Enedi-Design-System.html from the output folder. It embeds local fonts, artwork, desktop and phone PNGs, contracts and a deterministic example. No network is needed. The PDF has a linked contents page and bookmarks. Use original assets under their existing terms. Review font notices in the HTML source.

## Change the system

1. Edit semantic colours in [tokens.yaml](../tokens.yaml). Edit additional values and breakpoints in foundations.json. Proposed spacing, motion and touch sizes are starting points. The half-stone clear space is a proposed default. Marketplace patterns are exploratory.
2. Edit catalogue.txt for component behaviour, screen checks and chapters. Keep component order aligned with the examples in guide.js. Edit guide.css and guide.html.in for the companion and `tools/enedi-assets/src/design/manual.rs` for print. The rule lab's answers and their tests are in `study.rs` beside it.
3. Run `cargo enedi-assets design` to regenerate system.json, tokens.css and tokens.rs. Run the checks above. The CSS uses the --en- prefix. Rust colours are 24-bit RGB, sizes are logical px, durations are ms and fluid dimensions are CSS expressions. Map the expressions to native layout math. The exports are available for adoption, with no automatic production imports.
4. Check both guides. Inspect hover, focus, disabled, active, busy, invalid, empty, retry and success where relevant. Test keyboard-only use, focus return, 200% zoom, long names and reduced motion. Compare 390×844, 768×1024, 1024×768 and 1440×900 plus either side of changed breakpoints.
5. Record evidence and limitations. A token check covers declared pairs only. Confirm actual contrast on each rendered surface. Re-run product tests and inspect native captures for any implementation change.

Use patch releases for corrections, minor for compatible additions and major for removed names or changed meanings. Include a mapping, affected consumers and migration test before retiring a token. Keep this folder in Enedi while Studio and the site ship together. If independently released consumers appear, publish versioned exports and pin them in each consumer. Keep local agent instructions with each application.
