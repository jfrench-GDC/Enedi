# M4 platform inventory

M4 moves accounts, permissions, catalogue publication, package delivery, ownership, entitlement checks, shop and social-sync service logic to Rust. Compatible request shapes and signed request contracts stay the ones the Node functions already accept. Requirement 53 stays open: packaging, listings, ownership, version updates, pinning, rollback and upgrades are not closed by this inventory.

Join links, LAN play and streaming now have a native owner in `core/src/table_host.rs` and `core/src/host_http.rs`. The Python table still applies gameplay. Studio posts shop and social-sync calls to the in-process Rust path unless `DM_PLATFORM_SHOP` or `DM_PLATFORM_SYNC` names an HTTP host. Browser Studio relays those calls through the table to the same Rust owner. The Node HTTP handlers return 410. M4 is not signed off.

## Shop

| Path | Current role |
| --- | --- |
| `platform/functions/shop/index.mjs` | Retired HTTP handler. It returns 410. The Rust host keeps the POST routes, Neon Auth JWT caller, banned-account refusal, and `/submit/start` owner check. |
| `platform/functions/shop/checks.mjs` | Declarations, credits, zip reading, fingerprints, duplicate detection, seller flags, AI flags and risk. |
| `platform/functions/shop/checks.test.mjs` | Node tests for those checks. |
| `platform/functions/shop/fingerprint-catalog.mjs` | Loads built-in catalogue fingerprints into `catalog_fingerprints`. |
| `platform/functions/shop/package.json` | Node dependencies and `npm test` / bundle scripts. |
| `platform/functions/shop/package-lock.json` | Locked Node dependency tree. |
| `platform/functions/shop/.gitignore` | Ignores the function bundle output. |
| `platform/accounts_store.sql` | `shop_submissions`, `shop_checks`, `shop_events`, `shop_reports`, `catalog_fingerprints`, `shop_listings`, `seller_profile`, admin user functions. |
| `platform/schema.sql` | Shared platform tables, including `shop_releases`. |

Rust owner: `core/src/platform`. Routes keep the Node bodies and status meanings. Download and cover links stay time-limited signed URLs. A duplicate `/submit/finish` returns the stored pending result and does not write a second submitted event. A rejected or unsigned request writes nothing. A seller cannot take over another seller's submission or obtain a write URL for that package. A failed install leaves the previous edition in place. Restoration reloads the last committed catalogue, entitlements and installs.

Signed request contract: `Authorization: Bearer <jwt>` with `sub`, `exp` and `iss`. Object URLs carry `expires` and `sig`.

Studio default path: `studio/src/native_platform.rs` calls `platform_service` in process, stores package bytes beside Studio data, and uploads or downloads through the signed object URL. Set `DM_PLATFORM_SHOP` to post to an HTTP host instead.

`enedi_platform_host` serves the same shop routes, signed PUT/GET object URLs, and social-sync POST.

## Social sync

| Path | Current role |
| --- | --- |
| `platform/functions/socialsync/index.mjs` | Retired HTTP handler. It returns 410. The Rust host keeps the schedule header, admin JWT, and `social_posts` upsert. |
| `platform/functions/socialsync/sources.mjs` | Per-platform fetch and parse for X, Bluesky, Discord, YouTube, Instagram and TikTok. Token refresh writes `platform_secrets`. |
| `platform/functions/socialsync/sources.test.mjs` | Node parser and skip tests. |
| `platform/functions/socialsync/package.json` | Node dependencies and scripts. |
| `platform/functions/socialsync/package-lock.json` | Locked Node dependency tree. |
| `platform/functions/socialsync/.gitignore` | Ignores the function bundle output. |
| `platform/schema.sql` | `social_accounts`, `social_posts`, `platform_secrets`, and the `socialsync` role. |

Rust owner: `core/src/platform`. An unsigned sync is refused and writes nothing. A duplicate trigger id returns the stored report. Provider tokens and signing secrets stay out of player payloads and logs. Save and reload keep the stored tokens.

Signed request contract: `x-neon-trigger-invocation-id`, or `Authorization: Bearer <jwt>` for a platform admin.

Studio default path: `studio/src/native_platform.rs` runs the same sync op. Set `DM_PLATFORM_SYNC` to post to an HTTP host instead.

## Join links, LAN play and streaming

| Path | Current role |
| --- | --- |
| `core/src/table_host.rs` | Join URL, LAN addresses, bind address, `/api/state` revision headers, `/api/stream` event. |
| `core/src/host_http.rs` | Native HTTP host for `/join`, `/api/state`, `/api/stream`, shop routes, signed objects and social sync. |
| `core/src/bin/enedi_platform_host.rs` | Prints join links and serves that host. |
| `core/src/bin/enedi_host.rs` | Native table host. `--db`, `--campaign` and `--bind` stay the session-host CLI. `--scenario` starts the catalogue worker. The host serves the wasm desk, join cookies, `/api/state`, seats, and procedure `/api/act`. |
| `engine/dmcore/table_host.py` | Python adapter. The live table asks Rust for join, LAN and stream contracts. |
| `engine/dmcore/serve.py` | Still applies gameplay. Join URLs, LAN bind advertisement, revision headers and `/api/stream` come from the Rust host. The table fails closed if that export is missing. |

## Remaining callers

Studio starts `enedi_host` for a procedure table and for a catalogue table. The native host serves the desk, lobby, reconnect and shutdown. A catalogue command still asks a Python worker to apply the builtins. The game master's desk (notes, calendar, weather, roll tables, initiative, battle map, player screen and sound) runs in Rust for both kinds of table, and a table with its own attached rules never starts Python. Two browser pages claim seats, play, and reconnect across a native-host restart. The macOS pack copies `enedi_host` beside Studio. A live Neon deploy of `enedi_platform_host` with `DATABASE_URL`, object-storage keys and the production JWKS is still an operator step. M4 is not signed off. Requirements 26 and 53 stay partial and open.
