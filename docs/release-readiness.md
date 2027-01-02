# Release readiness: first external users

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

**Status:** working list, updated 2027-01-02 for M23 part A. Opened 2026-12-10 from a code audit and a fresh-profile visual pass of the native Studio.
**Goal:** a signed build a cold creator can install, open, edit Dicebound, Check, Save, play, quit, and resume — the U5/U6 gates in [roadmap-platform.md](./roadmap-platform.md) — without a facilitator, a terminal, or YAML.

Status values: **open**, **done**, **needs decision** (blocked on an owner call, not engineering).

## P0 — blocks distribution

| # | Item | Status |
|---|---|---|
| P0-1 | **Packaging.** No `.app`, DMG, signing, notarization, icon, version, or CI. `Info.plist` is only linked into the raw binary. | done — `packaging/macos/build-app.sh` builds a signed `.app` + DMG (icon, version, hardened runtime, notarization via `NOTARY_PROFILE`); `.github/workflows/studio.yml` runs both suites and packages. Needs a Developer ID certificate and notary secrets to ship outside ad-hoc signing. |
| P0-2 | **User content lives inside the bundle.** `scenarios_dir()` / `rulesets_dir()` resolve under `engine_root()`; a packaged build would write authored work into `Resources/` (breaks the signature; updates wipe it). Bundled content must be read-only and user work must live under Application Support. | done — packaged builds read and write `~/Library/Application Support/DungeonMaster/content`, seeded from the read-only bundle; untouched catalog files refresh on update, user edits are never overwritten (`hold::seed_content`). Python follows `DM_CONTENT` / `DM_DATA` (`dmcore/paths.py`). |
| P0-3 | **Runtime source-tree paths.** `catalog.rs` runs `build_catalog.py` through `env!("CARGO_MANIFEST_DIR")`; `hold.rs` falls back to it. Breaks Kit saves and catalog rebuilds on any other machine. | done — the packaged app starts no Python and reads its content from its own Resources folder; the source-tree path remains only as the `cargo run` fallback and in tests. |
| P0-4 | **Python is the user's problem.** Finder launches don't inherit the shell `PATH`, so `python3` resolves to the Xcode stub. PyYAML, mnestic, sherpa-onnx must be installed by hand; Pack Import also needs `pypdf`/PyMuPDF (missing from `requirements.txt`); dictation needs `ffmpeg`. Bundle a pinned runtime or freeze the host. | done — the app needs no Python and carries none. The table, Stats, Studio and Pack Import run in Rust. Dictation still needs `ffmpeg` for non-WAV input. |
| P0-5 | **First launch fails without Ollama.** Default GM is Local (routed `qwen3:8b` + a Hugging Face decider). Without both, the host dies with `routed provider needs a reachable decider and narrator`. No first-run setup exists; Studio opens on Shop › Scenarios. | done — first-run sheet (name, who runs the game) detects Ollama and the narrator model, falls back to Offline, drops a missing decider, and opens Dicebound on Play. Start failures point to Offline. |
| P0-6 | **Board Check is broken.** Check on a scenario shows "Check complete" and `Check cannot unpack non-iterable NoneType object` together. First step of U5. | done |
| P0-7 | **Board ignores the catalog lock.** `built_in: true` scenarios show full editors and an active Save; no credit pills or Make a copy (see `.cursor/rules/shop-metadata-ui.mdc`). | done — lock banner on every inspector page, Save swapped for Make a copy; the real app no longer unlocks the catalog at startup. |
| P0-8 | **Custom Scenarios lists catalog work as the user's,** with delete buttons; no visible New scenario. Built-in rulesets also show delete. | done — catalog entries show Make a copy instead of delete; New scenario on Custom Scenarios. |
| P0-9 | **Uncleared third-party IP in shipped content.** Army of the Damned bundles Magic: The Gathering card art and Innistrad maps; The Haunting is Chaosium's CoC quick-start; Vampire/World of Darkness rulesets credit White Wolf. `KEYART_Temp_01.jpg` is placeholder art. O-006 (rights) and the mnestic MPL-2.0 review are open. The distribution build must ship only cleared content. | needs decision (which titles ship) — build allowlist done: `packaging/content-allowlist.txt` ships Dicebound, Ember Hollow, Signal Accord, Lattice Handshake, 22 rulesets, and authored starter parties under `rulesets/starters/`; holds back Army of the Damned, The Haunting, Vampire/World of Darkness, Year Zero, smoke content and the placeholder library images. Every shipped ruleset, CoC 7e included, is now a data file on that list. |

## P1 — fix before first users

| # | Item | Status |
|---|---|---|
| P1-1 | **Test regressions.** Python 12 failed / 871 (Dicebound lantern gate drift, missing `panels/pool.js`, Studio author fixture uses a catalog scenario). Studio 5 failed / 154. | done — Python 873 passed, Studio 159 passed |
| P1-2 | **Table launch freezes the UI** up to 40 s (`table::start` on the main thread). | done — the server starts on a worker thread; Play shows Starting… |
| P1-3 | **Account page spawns Python every render** (`voice_detail()` inside `page()`). | done — checked once in the background |
| P1-4 | **Unsaved edits lost silently** — no quit guard; switching scenarios ignores `dirty`. No undo on Board/inspector. | done — quit/close asks once when anything is unsaved; switching Board scenarios asks first and a second open discards. Undo still P2-8. |
| P1-5 | **API key not persisted.** | done — stored in the system keychain |
| P1-6 | **Host supervision.** stderr only read at exit; no restart on crash; solo tables bind `0.0.0.0`; table token visible in `ps`. | done — solo tables bind 127.0.0.1 (Group binds the LAN); token passed in `DM_TABLE_TOKEN`; a host that exits is noticed and reported with its last error line. No automatic restart. |
| P1-7 | **Pack Import staging never cleaned** (1.6 GB observed). | done — committed sessions are pruned on the next scan, abandoned ones after two days |
| P1-8 | **Play fails silently.** Solo/Group has no default and sits under Play; the only feedback is small green text at the bottom. Errors are styled green app-wide. | done — Solo by default, Play sits under its options with status right below it; errors red, warnings gold, success green |
| P1-9 | **Catalog shown as "Personal"** while "Purchased" says nothing from the shop yet. | done — Your scenarios / Included / Shop previews |
| P1-10 | **GM tab spoils solo AI-GM play** (hidden exits, unguarded New game). | done — hidden for solo AI-GM tables; Group brings it back |
| P1-11 | **Running table is hard to find** — no live indicator; only Activity › Open. | done — Live beside Play in the sidebar; News › Your activity opens the table |
| P1-12 | **Status leaks across pages** (Board errors appear on Pack Import and Account). | done — a status shows only on the page that raised it |
| P1-13 | **Developer jargon in UI** — place slugs, system ids on tiles, Advanced JSON, raw model ids, `pip install` voice copy. | done — names instead of ids on Board outline and Shop tiles, Raw data instead of Advanced JSON, no pip copy. Model names remain in Account (they are what Ollama calls them). |
| P1-14 | **Mechanics not explained** — `Needs ???`, no die-face legend, no face-point help in Bind, Take the example dice skips review, empty composer placeholder, unlabelled desk rail. | partial — composer placeholder, Needs ??? reads "Needs a tool you haven't found", rail icons have hover labels. Die-face legend, Bind face-point help and the example-dice review remain. |
| P1-15 | **Pack Import** — no file picker, ruleset chips overflow, Commit enabled before Scan, defaults to 4th edition. | done — Choose PDF… / Choose folder…, chips wrap, Commit waits for a clean scan, Dicebound by default |
| P1-16 | **Asset Library** grid overflows; clips show 0:00; filenames truncate. | partial — shelves size to the card width (no overflow), idle clips show their length. Long filenames still truncate. |
| P1-17 | **Placeholder art** — catalog tiles show monograms (Dicebound has key art); ruleset cards are blank. | needs art — catalog YAML points at `cover.png` / `cover.jpg` files that are not in the `.art` folders; Dicebound only has `KEYART_Temp_01.jpg`. |
| P1-18 | **Default window** 2160×1280 is larger than a MacBook Air screen. | done — 1440×900, and the low-DPI auto-grow is 1600×1000 |

## P2 — after first users

| # | Item | Status |
|---|---|---|
| P2-1 | Board: palette/library drag, section-wide ports, default zoom readability. | open |
| P2-2 | Rules: family picker as a select; page-level Check/Save with nothing selected. | open |
| P2-3 | Studio sidebar stays during play; narrow narrative column. | open |
| P2-4 | `poll` redraws with no change (battery); duplicate `cover-shelf` key; main-thread stalls on Check. | partial — duplicate `cover-shelf` key removed (it made the shelf width flap and redraw); Check still runs on the main thread. |
| P2-5 | Activity Open button stretches full width; Play panel layout shift. | partial — Activity button hugs its label; Play panel order fixed. |
| P2-6 | Content versioning (O-024), crash reporting, log location, report-a-problem. | done — see [Logs, crashes and problem reports](#logs-crashes-and-problem-reports). Scenarios and rule sets keep their versions, and a campaign stays on the one it began with. |
| P2-7 | Windows/Linux packaging; Linux `user_data_dir` points at a macOS path. | partial — Linux data goes to `$XDG_DATA_HOME/DungeonMaster`; Windows has an installer (`packaging/windows/`). There is no Linux package. |
| P2-8 | Undo/redo on Board and inspector. | open |

## Building a release

Nobody builds a release by hand. Each push to `main` that changes more than documents starts the Studio workflow, which builds both packages from that one commit with locked dependencies, and plays them. When all of it passes, the Release workflow publishes:

| File | What it is |
|---|---|
| `Enedi-macOS.dmg` | The Mac app |
| `Enedi-Windows-Setup.exe` | The Windows installer, for one person and without administrator rights |
| `SHA256SUMS.txt` | The checksums of both |

Both are **unsigned for now**, by Justin's choice. macOS asks the person to approve the app in System Settings, and Windows shows "unknown publisher". Signing needs a Developer ID certificate and a Windows certificate. For the Mac the workflow already reads `MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`, `CODESIGN_IDENTITY`, `NOTARY_APPLE_ID`, `NOTARY_TEAM_ID` and `NOTARY_PASSWORD`. `RUNE_TOKEN` is needed if Rune is private.

To try a branch, start the Studio workflow by hand on it. It keeps the packages and a list of each package's files with their checksums (`contents-macOS`, `contents-Windows`), so two builds of one commit can be compared. `engine/build.json` inside a package names its version, build and commit.

On one machine:

```sh
packaging/macos/build-app.sh                 # a Mac: dist/Enedi-<version>.dmg
bash packaging/windows/build-installer.sh    # Windows, after the workflow's Package step
```

`packaging/content-allowlist.txt` decides which games and rulebooks ship.

## Before a release goes to people

| Check | How |
|---|---|
| Everything one computer can check | `just verify-release`, about an hour. It fails until somebody has looked at Studio's pictures and run `just approve-studio`, which waits for the end of the redesign |
| The two packages | The Studio workflow, green on the commit |
| Older games and books | `just verify-older`, and `core/tests/kept_games.rs`. Keep this release's own games too: see [save-versions.md](./save-versions.md) |
| Requirement 50 | `just verify-regression`, recorded below |

**Known fault:** Studio's web page stops a phone from zooming (`studio/web/index.html`), which the accessibility check passes over by name.

## Requirement 50, milestone by milestone

The Tests workflow plays CP-01 to CP-09 for every pull request. When a milestone is finished, run `just verify-regression` on it and add a line.

| Milestone | Commit | CP-01 to CP-09 |
|---|---|---|
| M23 part A | `b96112f1`, 2 January 2027 | All nine passed, 19 of 19 tests |

## Logs, crashes and problem reports

Studio writes what it starts, what fails and what a table's program said to `logs/enedi.log` in the person's Enedi folder: `~/Library/Application Support/DungeonMaster` on a Mac, `%APPDATA%\DungeonMaster` on Windows. At one megabyte it becomes `enedi-older.log`, and the one before that is deleted.

After a crash, the next start asks whether the person wants to report it. **Account › Help** opens the same report at any time, and shows the log's folder. The report names the version and the system and holds the end of the log, without the person's home folder, email addresses, keys or what follows a `?` in an address. The person reads and edits it first. Enedi sends nothing by itself: it opens a new issue on the public GitHub repository for the person to post, or copies the text. A private route needs an address to send to, which is open.

## Browser build (wasm)

The table serves `studio/target/web` (or `engine/studio-web` inside the packaged app) at `/`, `/play`, `/join`, and `/gm`. Build from `studio/`:

```sh
./web/build.sh            # release; add --opt when wasm-opt is on PATH (binaryen)
./web/build.sh --dev      # faster local iteration
```

Measured on 2026-12-10 with `wasm-opt` 134: **`app_bg.wasm` 15,676,330 bytes raw, 6,040,941 bytes gzip** (~6 MB over the wire with server gzip). Without `wasm-opt`, raw wasm was ~17.2 MB. Phones use one pane at a time below 720px width (**Details** / **Story** in the desk toolbar). A real-device pass on cellular/Wi‑Fi is still open.

## Platform News (Neon)

The Activity page is now **News**: platform posts, featured scenarios, new Shop releases and a feed from our social channels, with Your activity below. Studio opens on a sign-in screen and lands on News after sign-in; platform admins get **Edit News** in place.

| Piece | Where |
|---|---|
| Neon project | "Enedi Platform" `muddy-mud-27124262` (aws-eu-central-1), database `enedi` |
| Schema, row security, socialsync role | `platform/schema.sql` |
| Social sync function | `platform/functions/socialsync/` — deployed as `socialsync`, hourly trigger `socialsync-hourly` (`7 * * * *`) |
| Studio client and admin editor | `studio/src/platform.rs`, `studio/src/news.rs` |
| Endpoint overrides (staging) | `DM_PLATFORM_AUTH`, `DM_PLATFORM_REST`, `DM_PLATFORM_SYNC` |

**Make someone a platform admin.** An existing admin opens **Admin › Users**, picks the account and presses **Make admin**. For the very first admin, on the `enedi` database:

```sql
update neon_auth."user" set role = 'admin' where email = '<their email>';
```

Admin rights come from the account's `role` (checked by `public.is_admin_user`), and a banned admin loses them. They take effect on next sign-in.

**Social channels.** Turn a channel on and set its handle in Edit News › Channels. Bluesky and YouTube need nothing else. The others read secrets from the function's `environment` (set them with a redeploy; never in `config`):

| Channel | Secrets |
|---|---|
| X | `X_BEARER_TOKEN` |
| Discord | `DISCORD_BOT_TOKEN`; the channel id goes in the channel's Source field; set a profile link (invite) so Follow appears |
| Instagram | `INSTAGRAM_TOKEN` (long-lived; refreshed weekly into `platform_secrets`) |
| TikTok | `TIKTOK_CLIENT_KEY`, `TIKTOK_CLIENT_SECRET`, `TIKTOK_REFRESH_TOKEN` (rotated into `platform_secrets`) |

A channel missing its secret shows the exact fix under Channels and in the Sync now summary. Redeploy after code or secret changes: `npm run bundle` in the function folder, then `deploy_function` with the zip, keeping `AUTH_BASE_URL` and `DATABASE_URL` (the restricted `socialsync` role) in `environment`.

## Check the shop against the real services

```sh
tools/check-shop.sh
```

This makes a temporary Neon branch of the "Enedi Platform" project, applies `platform/accounts_store.sql` to it, first naming anything that SQL needs and the copy lacks, and takes a test item through selling, review, download, install, an update and withdrawal, with a restart between. It does that twice: on `enedi_platform_host`, and on the code of the `shop` function served from this computer. It connects as the database owner, so it does not test the narrower rights of the deployed `shopsvc` role. Then it deletes the branch, which also expires after two hours. It needs Rust, Node, and a Neon account that can open the project; the first run opens a browser to sign in. It stops before writing anything if an address is the live store's. `core/tests/check_shop.rs` runs the same check against stand-ins where a local Postgres is listening.

## Accounts and sign-in

Studio requires an Enedi account. The sign-in screen offers email and password (with a mandatory emailed 6-digit confirmation code), a one-time email code instead of a password, password reset by code, and Google. Sessions live in the OS keychain.

| Piece | Where |
|---|---|
| Neon Auth settings | Email verification required (code), verification sent on sign-up and sign-in, sessions revoked on password reset, app name "Enedi" |
| Sign-in screen | `studio/src/login.rs`; auth calls in `studio/src/platform.rs` |
| Google | `studio/src/google.rs` — browser sign-in with a loopback redirect, then Neon Auth `sign-in/social` with the ID token |
| Admin › Users | `studio/src/users.rs`, RPCs `admin_stats` / `admin_users` in `platform/accounts_store.sql`; actions use the Neon Auth admin API |

**Before launch:**

- **Google:** create a *Desktop app* OAuth client in Google Cloud, add the same client to Neon Auth's Google provider, and build Studio with `ENEDI_GOOGLE_CLIENT_ID` and `ENEDI_GOOGLE_CLIENT_SECRET` (env vars at build or run time). Until then the Google button is disabled with an explanation.
- **Email:** Neon Auth's shared sender works for testing; set a custom SMTP sender (Neon Auth › email provider) so codes come from an Enedi address and aren't rate-limited.

## Community store

"List in Shop" is now **Submit to the Shop** (the crest on Your Stuff cards). A submission packages the scenario YAML with its art/audio/portrait folders (borrowed library art is copied in), or a rule set's JSON with its pictures. The seller adds title, description, an optional planned price in their own currency, credits and declarations: rights, AI use (none / assisted / generated, with details), and sources. Nothing appears in the Shop until an admin approves it in **Admin › Store review**. Approved work shows under **Community** on Shop › Scenarios and Shop › Rule Sets (free for now: a planned price is shown as one for later, and nothing is charged or paid out); players can add it to their library, get updates, and report it.

**Releasing planned prices:** apply `platform/accounts_store.sql` first, because it adds `price_minor` and `price_currency`, and deploy the `shop` function after it. The new function cannot store a submission without those columns. Until both are live, Studio refuses a submission that has a price and says why, so a price is never lost.

| Piece | Where |
|---|---|
| Schema, row security, listings view, admin RPCs | `platform/accounts_store.sql` |
| Store function | `platform/functions/shop/` — deployed as `shop`; `core/tests/check_shop.rs` tests it |
| Package storage | Neon storage bucket `shop-packages` (private; signed links only) |
| Catalog fingerprints | `cargo run --locked --manifest-path core/Cargo.toml --bin fingerprint_catalog` with the owner `DATABASE_URL`, rerun when catalog content changes |
| Studio | `studio/src/store.rs` (packaging, install, requests), `community.rs` (shelf, sheets), `review.rs` (admin queue) |
| Endpoint override | `DM_PLATFORM_SHOP` |

**Automatic checks** (they inform the reviewer; nothing is auto-approved): identical files, look-alike images and overlapping text against the built-in catalog and other sellers; byte-identical packages; declarations required; new-seller, past-rejection and report history; thin content; and AI review notes. Each submission gets a high / medium / low risk and the queue sorts riskiest first.

**AI review notes need a model.** The Neon AI Gateway is not on the current plan, so reviews say "review by hand". Either upgrade the plan, or redeploy `shop` with `SHOP_AI_KEY` (and optionally `SHOP_AI_BASE_URL`, `SHOP_AI_MODEL`) in `environment`, never `config`.

**Live test.** `cargo test live_submit_review_and_install -- --ignored` runs a real submit → checks → approve → download → install → remove round trip. It needs a verified admin test account (`DM_LIVE_EMAIL`, `DM_LIVE_PASSWORD_FILE`) and scratch content (`DM_CONTENT=/tmp/...`).

## Human gates (unchanged)

U5 (author cold) and U6 (player cold) on the packaged build, per [dicebound-cold-briefs.md](./dicebound-cold-briefs.md).
