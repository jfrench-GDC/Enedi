# Platform services

Rust owns the shop and socialsync **decisions**: declarations, package checks, fingerprints, JWT rejection reasons, banned and unverified sellers, submission gates, download and cover entitlement, review transitions, AI prompt construction, social parsers, fetch plans, upsert identity, duplicate callbacks, sync reports, Instagram/TikTok token restoration, shop/social route gates, and whether the Shop offers what a package needs. The package, fingerprint, flag and post rules are `enedi_core::platform::checks` and `social`, and the package format is `enedi_core::packages`. This crate gives them types and does not repeat them, so `enedi_platform_host` answers alike. It also owns accounts and permissions: admin role, banned admins losing admin, email verification, listing ownership, and who may manage accounts.

Neon Auth JWKS, Postgres, S3 signed URLs, and live social or AI HTTP stay in the deployed Node functions under `platform/functions/`. Those adapters keep the current request contracts. This crate does not open a network socket.

## How Node calls Rust

The production handlers load `enedi_platform.wasm` and call one JSON entry point:

```json
{ "op": "shop.assemble_checks", "input": { } }
```

The wasm32 module is built from this crate (`crate-type` includes `cdylib`). Node instantiates it with `WebAssembly.instantiate` and the C ABI exports `enedi_alloc`, `enedi_call`, `enedi_result_ptr`, and `enedi_dealloc`. The adapter also supplies `enedi.enedi_now_ms` so parsers can stamp invalid dates the way Node `Date` does. Zip and image package checks run inside that module. An uploaded package goes to `enedi_call` as raw bytes beside the JSON request, because a package near the 100 MB limit written into the JSON as base64 needs more memory than Neon gives a function. There is no second decision implementation in the deployed handlers.

The first Node rules (`checks.mjs` and `sources.mjs`) are gone, and their cases are in this crate's tests. `tests/module.rs` runs the built module as the functions do, holds its answers against the same Rust outside it, and fails if a handler stops loading the module.

Neon Auth, SQL, and HTTP stay I/O adapters. `account_facts` and `seller_profile` return role, banned, and verification. Studio and the shop/socialsync adapters ask Rust for the decision. `is_admin_user` and `is_platform_admin` remain Postgres row-level security guards with the same rule. The public listing view shows the newest approved version of each item. `/install` writes an `installed` row to `shop_events`, and that account can then fetch the version after a newer one replaces it.

## Neon packaging

Neon still deploys function zips. `npm run bundle` in each function folder:

1. Builds the wasm32 release module (`platform/services/build-wasm.sh`).
2. Bundles `index.mjs` with esbuild.
3. Zips `index.mjs` **and** `enedi_platform.wasm`.

The zip is no longer a single JavaScript file. The function loads the wasm from the same directory as the entry module. Studio clients keep the existing HTTP JSON.

jose still verifies Neon Auth RS256 JWKS. Node reports `ok`, `expired`, or `invalid` to Rust, and Rust returns the deployed rejection reasons. Unit tests can still mint HS256 tokens against `Hs256Verifier`.

## Tests

From the repository root:

```sh
sh platform/services/build-wasm.sh
cargo test --locked --manifest-path platform/services/Cargo.toml
```

`core/tests/check_shop.rs` starts both functions through `platform/functions/serve.mjs`, the way Neon calls them, against stand-ins for the sign-in service, the bucket and the social networks. It needs a Postgres, Node, and `npm ci` in each function folder, and GitHub's `shop-database` job has them.
