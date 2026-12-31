# The old and the new tools, compared

M7 replaces the Python and Node tools with Rust. Before a tool is deleted, both versions read the same inputs, the good ones and the ones that must fail. This page keeps the last comparison of each. The Python versions are in the history before the commit that adds their row.

## Quality tools, 31 December 2026

Compared on `4163038`, on Linux with Python 3.13.

| Old | New | Compared on | Result |
| --- | --- | --- | --- |
| `python -m tools.quality.acceptance` | `cargo enedi acceptance` | 37 registers: 5 that hold and 32 that must be refused | The same verdict and the same lines on every one. For the register that is not YAML, both refuse it and word the parse error differently |
| `python -m tools.quality.contrast` | `cargo enedi contrast` | The committed colour pairs | Both hold |
| `python -m tools.quality.visual_diff` | `cargo enedi visual-diff` | Two captures of `design/references/workbench-v1.3/` | 435,000 pixels from both |
| `python tools/agent_ci.py --list` | `cargo enedi gate --list` | The whole gate | The same commands in the same order, with the same folders and settings |
| `.github/scripts/rules_core_artifact.py` | `cargo enedi review-note` | A log of 50 lines | The same note |

The 32 refused registers are: text rewritten alone, and with its lock; an unsigned approval, one without a hash, one edited and one deleted; an id removed alone, and with its lock; an id given twice; no acceptance text; a stale lock and a missing one; an evidence category dropped, and all of them dropped; evidence that is missing, used twice, a README, an absent file, a file outside the repository, or a file that does not name the requirement; a pytest that fails, is skipped, is absent, does not parse, or was already counted, and a file with no tests; a Rust test that fails, is ignored, is absent, was already counted, or is not named; and a file that is not YAML.

## Design guide, website and packaging tools, 31 December 2026

Compared on `4163038`, on Linux with Python 3.13.

| Old | New | Compared on | Result |
| --- | --- | --- | --- |
| `design/system/build.py` | `cargo enedi-assets design` | The committed sources | `tokens.rs` and `system.json` are the same bytes. `tokens.css` differs only in the line that names its generator |
| The same, `--out` | The same, `--out` | The guide as a web page | The seven pages hold the same words, apart from the command they name. The rule lab gives the same answer to all 180 settings |
| `design/system/manual.py` | `cargo enedi-assets design --out` | The guide in print | 37 pages in both, with the same words, bookmarks and links. Page 37 names the new command |
| `design/system/lab.js` and its Node test | `study.rs` and its tests | The seven fixtures of the old test | The same answers and refusals |
| `site/check_assets.py` | `cargo enedi-assets site` | The website, and four broken copies: a picture removed, a cover removed, a reference out of `site/`, and an edited copy | The same verdict and the same lines |
| `site/sync_vendor.py --check` | `cargo enedi-assets vendor --check` | The website, and three broken copies: an edited copy, a changed source, and a cover removed | The same verdict and the same lines |
| `site/sync_vendor.py` | `cargo enedi-assets vendor` | A cover made again | The same pixels as the committed one |
| `site/make_assets.py` | `cargo enedi-assets play-art` | A made-up bundle, because the design bundle is not in the repository | The SVG files are the same bytes. Pictures that keep their size have the same pixels, and resized ones differ by 1 to 3 levels of 255 on average, on noise |
| `site/make_studio_poster.py` | `cargo enedi-assets poster` | The Studio film | The same crop, 0.05 of 255 apart on average |
| `packaging/macos/rasterize-app-icon.sh` | `cargo enedi-assets icon` | The app icon at 1024 pixels | 9 of 1,048,576 pixels differ by more than 32 levels. Both refuse a missing source |
| The Python inside `build-app.sh` | `cargo enedi-assets content` | The shipped list, and a list that names a missing file | The same 149 files with the same bytes, dates and modes. Both refuse the bad list |

## Browser tests, 31 December 2026

Compared on `6d4d62f`, on Linux. The old tests ran in Playwright with Node, and the new ones are the Rust crate in `e2e/`. All 22 tests are there under the same promise. Each now runs in Chromium, Firefox and WebKit, where the six of the website and the two of axe had run in Chromium alone.

| Compared on | Old | New |
| --- | --- | --- |
| The website, Studio's pages and the live tables as committed | Pass | Pass |
| A homepage without the light press | The same two of six fail | The same two of six fail |
| Studio with a browser store that keeps nothing | The test of requirement 22 fails, because no command id is kept | The same |
| `site/check_banner_focus.py` and `e2e/tests/banner.rs`, on the homepage of 24 December | Pass, 39 pictures at three sizes. The first action ends at 874, 704 and 801 pixels | Pass, the same pictures. 875, 704 and 801 pixels |
| The same two, on the homepage as committed | Fail at the two desktop sizes: 1148 and 954 pixels | Fail at the same two, with the same numbers |
| `site/check_demo_drift.py` and `e2e/tests/drift.rs`, on the homepage of 24 December | Pass, 29 presses on a desktop and on a phone | Pass, 29 presses on both |
| The same two, on the homepage as committed | Passes after 60 presses of one button that does nothing | Fails, because the game never ends |

The last four rows show a fault in the homepage, not in the tests. Its demo has been cut down and hidden since `be03828` of 25 December. On the homepage as repaired in `a4345f2`, both new tests pass at every size, route and start, and they run in CI.

The repair brought four more Playwright tests of the demo and the waitlist. They are in `e2e/tests/site.rs` too, and all ten pass in the three browsers. One of them failed whenever the demo's hero died, because the button then says "Try again". The Rust version plays both endings.

## Table tests, 31 December 2026

Compared on `c81b302`, on Linux with Python 3.13. The old tests were the pytest files in `engine/tests`. The new ones are `core/tests/play`. Both play on the same Rust table, so a fault put into the core has to show in both.

Ten builds of the core were made, one as committed and nine with one fault each. Both suites then played every test that finishes quickly: 362 in Rust, and 395 in Python, where some files ran another file's tests a second time.

| Fault | Old | New |
| --- | --- | --- |
| None | All pass | All pass |
| A price may be paid with one too little | Fails | Fails, in the same tests |
| A seat hears what only another seat may know | Two tests fail | The same two fail |
| A retried command may change its content | Fails | Fails, in the same tests |
| "Keep the highest die" keeps the lowest | Fails | Fails, in the same tests |
| A track moves twice as far | Fails | Fails, in the same tests |
| A roll that counts its highest die counts the lowest | All pass | `limits.rs` fails |
| A track goes past its top | All pass | `limits.rs` fails |
| An effect never runs out | All pass | `limits.rs` fails |
| An effect that ran out is not marked so | All pass | All pass. The effect is dropped in the same step, so nobody can see the mark |

The three tests in `limits.rs` are new. They were written because this comparison showed that no test noticed those three faults.

One test, `nobody_talks_or_studies_with_a_foe_on_them`, fights with the table's own dice. With the first fault in place it passes on some runs and fails on others, in both languages.

## Shop and social functions, 31 December 2026

Compared on `88a6328`, on Linux with Node 22. The functions that Neon hosts are still JavaScript around the Rust module. What tested them and prepared their data is Rust now.

| Old | New | Compared on | Result |
| --- | --- | --- | --- |
| The 27 Node tests in `platform/functions` | `platform/services/tests`, which had the cases of the package, flag and post rules, with `module.rs` for the built module, and two new tests in `core/tests/check_shop.rs` | The built module | All pass in both |
| The same | The same | The module with four of its answers changed | Four Node tests fail, on sessions, planned prices, the sync's sign-in and its fault text. The three Rust tests of those answers fail |
| `fingerprint-catalog.mjs` | `fingerprint_catalog` | The shipped scenarios, rulebooks and art | The same 38 fingerprints |
| The Python inside `tools/check-shop.sh` | `check_shop` | Neon's answers for a new branch and its databases | The same id and owner. An answer without them is refused with a reason |

The Node tests called the module with a session already judged, and a made-up network. The two in `check_shop.rs` start each function as Neon does, with its own sign-in check, a real Postgres, and stand-ins for the bucket and the networks.
