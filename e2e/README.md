# Browser tests

Rust tests that drive Chromium, Firefox and WebKit through their own WebDriver programs. The crate, `enedi-browser`, has no browser library: `src/driver.rs` speaks WebDriver, and `src/relay.rs` stands between a page and its table, so a test can read each request or lose one.

```sh
bash web/build.sh                                                            # the website
cargo build --locked --manifest-path core/Cargo.toml --bin enedi_host        # the tables' host
bash studio/web/build.sh                                                     # Studio for browsers
cargo test --locked --manifest-path e2e/Cargo.toml
cargo test --locked --manifest-path e2e/Cargo.toml --test tables chromium::  # one browser
```

| Test | What it opens |
| --- | --- |
| `site.rs` | The website's homepage, which is the light-mode reference for the brand |
| `axe.rs` | axe-core, the accessibility checker in `vendor/`, on a button with a name and one without |
| `desks_axe.rs` | axe-core on a player's desk, a phone, the GM's desk and Studio. Chromium only |
| `banner.rs`, `drift.rs` | What each cropped picture on the homepage shows, and whether the demo holds still while it is played. Chromium only. `ENEDI_ALL_SIZES=1` checks every window size |
| `studio_pages.rs` | Studio's library, board and rules in a browser |
| `tables/` | Live tables with players and a GM. `ids.rs` loses requests on the way and checks that each command keeps its id |

## Browsers

| Browser | Driver | Notes |
| --- | --- | --- |
| Chromium | `chromedriver` | `CHROME` names another browser, `CHROMEDRIVER` another driver |
| Firefox | `geckodriver` | `FIREFOX` and `GECKODRIVER` do the same |
| WebKit on Linux | `WebKitWebDriver` and `Xvfb` | Ubuntu's own WebKitGTK cannot run Studio. `.github/actions/setup-acceptance/webkit.sh` installs one that can, and `WEBKIT` names it |
| WebKit on a Mac | `safaridriver` | Run `safaridriver --enable` once |

`ENEDI_BROWSER_LOG=1` shows what the drivers print.

Native Studio screenshots stay on the Rune tests described in `design/baselines/README.md`. Compare two PNGs with `cargo enedi visual-diff`.
