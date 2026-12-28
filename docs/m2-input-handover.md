# Explicit numeric inputs for M2

The source change is [ab61c86](https://github.com/jfrench-GDC/Enedi/commit/ab61c864ec99c0b62c5eaa3a91a43405a979f0a1). Use `git diff ab61c86^ ab61c86` to isolate it from earlier M2 and M3 work. This branch preserves the original development base. The combined branches have newer sheet handling, publication, Studio model modules and acceptance records. Keep those when porting the input changes.

## What to carry over

- In [Studio](../studio/src/main.rs), `choose_and_clear_a_numeric_input_source` selects a numeric engine value, switches to a resource, then clears the selection. Follow the controls through [procedure_author.rs](../studio/src/procedure_author.rs).
- In [migration.rs](../core/src/migration.rs), `lower_inputs` validates a version 2 player number against an explicit resource or numeric value reference. It resolves input references before execution. Missing, duplicate and invalid sources report a path. Historical documents without a binding version retain their existing contract.
- Keep the combined branch's sheet read timing and missing-value policy. The older live and required selector flags in this branch do not match the combined format.
- Review [the installed runtime tests](../engine/tests/test_m2_neutrality.py), especially `test_live_required_field_blocks_only_its_readers_and_refreshes_after_reload`. Adapt the test to the current sheet representation. A slot named after one balance must still read a different explicitly selected source. Check rename, private refusal, unrelated offers, save, retry and reload.

The original patch conflicts with the combined M5 tree at `ba36a77`. Port the behaviour selectively. This handover changes no milestone decision.
