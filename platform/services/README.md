# Platform services

Rust owns the shop and socialsync **decisions**: declarations, package checks, fingerprints, JWT rejection reasons, banned and unverified sellers, submission gates, download and cover entitlement, review transitions, AI prompt construction, social parsers, fetch plans, upsert identity, duplicate callbacks, sync reports, Instagram/TikTok token restoration, shop/social route gates, and whether the Shop offers what a package needs. The package, fingerprint, flag and post rules are `enedi_core::platform::checks` and `social`, and the package format is `enedi_core::packages`. This crate gives them types and does not repeat them, so `enedi_platform_host` answers alike. It also owns accounts and permissions: admin role, banned admins losing admin, email verification, listing ownership, and who may manage accounts.

Neon Auth JWKS, Postgres, S3 signed URLs, and live social or AI HTTP stay in the deployed Node functions under `platform/functions/`. Those adapters keep the current request contracts. This crate does not open a network socket.

## How Node calls Rust

The production handlers load `enedi_platform.wasm` and call one JSON entry point:

```json
{ "op": "shop.assemble_checks", "input": { } }
```

The wasm32 module is built from this crate (`crate-type` includes `cdylib`). Node instantiates it with `WebAssembly.instantiate` and the C ABI exports `enedi_alloc`, `enedi_call`, `enedi_result_ptr`, and `enedi_dealloc`. The adapter also supplies `enedi.enedi_now_ms` so parsers can stamp invalid dates the way Node `Date` does. Zip and image package checks run inside that module. An uploaded package goes to `enedi_call` as raw bytes beside the JSON request, because a package near the 100 MB limit written into the JSON as base64 needs more memory than Neon gives a function. There is no second decision implementation in the deployed handlers.

`platform/functions/shop/checks.mjs` and `platform/functions/socialsync/sources.mjs` remain in the tree so the previous vectors stay readable. The adapter tests call Rust for those same vectors. The unused files are not imported by `index.mjs`. `wasm.test.mjs` in each function folder fails if the production handler stops loading the WASM module or starts importing those old files again.

Neon Auth, SQL, and HTTP stay I/O adapters. `account_facts` and `seller_profile` return role, banned, and verification. Studio and the shop/socialsync adapters ask Rust for the decision. `is_admin_user` and `is_platform_admin` remain Postgres row-level security guards with the same rule. The public listing view shows the newest approved version of each item. `/install` writes an `installed` row to `shop_events`, and that account can then fetch the version after a newer one replaces it.

## Neon packaging

Neon still deploys function zips. `npm run bundle` in each function folder:

1. Builds the wasm32 release module (`platform/services/build-wasm.sh` if the artifact is missing).
2. Bundles `index.mjs` with esbuild.
3. Zips `index.mjs` **and** `enedi_platform.wasm`.

The zip is no longer a single JavaScript file. The function loads the wasm from the same directory as the entry module. Studio clients keep the existing HTTP JSON.

jose still verifies Neon Auth RS256 JWKS. Node reports `ok`, `expired`, or `invalid` to Rust, and Rust returns the deployed rejection reasons. Unit tests can still mint HS256 tokens against `Hs256Verifier`.

## Tests

From the repository root:

```sh
cargo test --locked --manifest-path platform/services/Cargo.toml
platform/services/build-wasm.sh
cd platform/functions/shop && npm test
cd platform/functions/socialsync && npm test
```

`npm test` builds the wasm module when the release artifact is missing.
