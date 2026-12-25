# M4 platform inventory

M4 moves shop and social-sync service logic to Rust. The deployed HTTP edge is still the Node functions below. Compatible request shapes stay the ones those functions already accept. Requirement 53 stays open: packaging, listings, ownership, version updates, pinning, rollback, and upgrades are not closed by this inventory.

## Shop

| Path | Current role |
| --- | --- |
| `platform/functions/shop/index.mjs` | HTTP handler for accounts, submissions, listings, entitlements, and signed payment callbacks |
| `platform/functions/shop/checks.mjs` | Request checks the handler already runs |
| `platform/functions/shop/fingerprint-catalog.mjs` | Catalogue fingerprint helper |

Rust owner: `core/src/platform.rs`. Duplicate callbacks return the stored result. A rejected or unsigned request writes nothing. Restoration reloads the last committed catalogue, entitlements, and posts.

## Social sync

| Path | Current role |
| --- | --- |
| `platform/functions/socialsync/index.mjs` | HTTP handler for signed social sync |
| `platform/functions/socialsync/sources.mjs` | Provider post sources |

Rust owner: `core/src/platform.rs`. An unsigned sync is refused and writes nothing.

## Remaining callers

The Node functions still serve the deployed shop and social-sync endpoints. They are not deleted in this change. A Rust HTTP host for those functions is still required before the Node callers can be removed.
