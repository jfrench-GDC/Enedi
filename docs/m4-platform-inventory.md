# M4 platform inventory

M4 moves accounts, permissions, catalogue publication, package delivery, ownership, entitlement checks, shop and social-sync service logic to Rust. The deployed HTTP edge is still the Node functions below. Compatible request shapes and signed request contracts stay the ones those functions already accept. Requirement 53 stays open: packaging, listings, ownership, version updates, pinning, rollback and upgrades are not closed by this inventory.

Join links, LAN play, streaming, and the deployed Node shop and social-sync HTTP functions are not replaced.

## Shop

| Path | Current role |
| --- | --- |
| `platform/functions/shop/index.mjs` | Deployed HTTP handler. POST routes: `/submit/start`, `/submit/finish`, `/submit/withdraw`, `/download`, `/covers`, `/admin/review`, `/admin/recheck`. Caller is a Neon Auth JWT. Banned accounts are refused. |
| `platform/functions/shop/checks.mjs` | Declarations, credits, zip reading, fingerprints, duplicate detection, seller flags, AI flags and risk. |
| `platform/functions/shop/checks.test.mjs` | Node tests for those checks. |
| `platform/functions/shop/fingerprint-catalog.mjs` | Loads built-in catalogue fingerprints into `catalog_fingerprints`. |
| `platform/functions/shop/package.json` | Node dependencies and `npm test` / bundle scripts. |
| `platform/functions/shop/package-lock.json` | Locked Node dependency tree. |
| `platform/functions/shop/.gitignore` | Ignores the function bundle output. |
| `platform/accounts_store.sql` | `shop_submissions`, `shop_checks`, `shop_events`, `shop_reports`, `catalog_fingerprints`, `shop_listings`, `seller_profile`, admin user functions. |
| `platform/schema.sql` | Shared platform tables, including `shop_releases`. |

Rust owner: `core/src/platform`. Routes keep the Node bodies and status meanings. Download and cover links stay time-limited signed URLs. A duplicate `/submit/finish` returns the stored pending result and does not write a second submitted event. A rejected or unsigned request writes nothing. A failed install leaves the previous edition in place. Restoration reloads the last committed catalogue, entitlements and installs.

Signed request contract: `Authorization: Bearer <jwt>` with `sub`, `exp` and `iss`. Object URLs carry `expires` and `sig`.

## Social sync

| Path | Current role |
| --- | --- |
| `platform/functions/socialsync/index.mjs` | Deployed HTTP handler. POST only. Authorises a Neon schedule trigger header or an admin JWT, then upserts `social_posts`. |
| `platform/functions/socialsync/sources.mjs` | Per-platform fetch and parse for X, Bluesky, Discord, YouTube, Instagram and TikTok. Token refresh writes `platform_secrets`. |
| `platform/functions/socialsync/sources.test.mjs` | Node parser and skip tests. |
| `platform/functions/socialsync/package.json` | Node dependencies and scripts. |
| `platform/functions/socialsync/package-lock.json` | Locked Node dependency tree. |
| `platform/functions/socialsync/.gitignore` | Ignores the function bundle output. |
| `platform/schema.sql` | `social_accounts`, `social_posts`, `platform_secrets`, and the `socialsync` role. |

Rust owner: `core/src/platform`. An unsigned sync is refused and writes nothing. A duplicate trigger id returns the stored report. Provider tokens and signing secrets stay out of player payloads and logs.

Signed request contract: `x-neon-trigger-invocation-id`, or `Authorization: Bearer <jwt>` for a platform admin.

## Remaining callers

The Node functions still serve the deployed shop and social-sync endpoints. Studio still posts to those URLs. They are not deleted in this change. A Rust HTTP host for those functions is still required before the Node callers can be removed. Production Neon JWKS verification stays on that Node edge until then; Rust tests use HMAC tokens with the same claims.
