# Content compatibility contract (O-024)

**Status:** specified; implementation **gated** until D-028 proving ground exits (cold U5 + U6).  
**Blocks:** marketplace / paid pack distribution (D-027).

Revision fingerprints already stop edit races. They are **not** this contract.

## Goals

- Explicit **schema versions** on scenarios and rulesets.
- Declared **engine / API compatibility ranges** (engine N loads content authored on N−k within the window).
- Version-pinned dependencies (scenario → ruleset id + range).
- Defined **migration** behaviour (auto-migrate, or refuse with a clear reason).
- Refuse or identify incompatible packs **before** load.
- Automated tests: older packs against current engine within the declared window.

## Proposed document fields

```yaml
# scenario or ruleset head
schema_version: 1
engine_compat: ">=0.1 <0.3"   # or { min: "0.1.0", max: "0.2.99" }
depends:
  ruleset: dicebound
  ruleset_compat: ">=1 <2"
```

## Load behaviour

1. Read `schema_version` / `engine_compat` before applying the pack.
2. If outside the window and no migration: **refuse** with a single actionable message.
3. If a migration exists: apply, bump stored schema, keep a backup.
4. Never silently run unknown verbs or mark book-only overlays `engine: true`.

## Test plan (when unblocked)

- Fixture packs pinned at schema N−1 and N−k for Dicebound Dock.
- CI job: current engine loads each fixture or fails with the refuse path.
- Studio Check surfaces the same refuse strings as the host.

## Exit to implement

D-028 cold author (U5) and cold player (U6) both green. Then land schema fields, loaders, migrations, and the CI job before any marketplace path.
