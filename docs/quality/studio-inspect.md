# Studio inspection

Playwright cannot see the native Rune tree. The headless helpers that can are still inside ignored tests in `studio/src/main.rs` (`shoot_ruleset_nav` and the other `shoot_*` tests). They are not a separate CLI yet. `verify-studio` and `capture-studio` fail for that reason. Extracting a development binary that can open a fixture, navigate, return the component tree, capture a PNG, click, type, resize, select, read diagnostics, save and reload, and run Try It is still outstanding.

The comparison half is `python -m tools.quality.visual_diff before.png after.png`. It exits non-zero when the pixel count is above the limit. `tools/quality/test_visual_diff.py` shows a one-pixel change is caught.

When the helpers are extracted, the CLI should be able to open a fixture, navigate, return the component tree, capture a PNG, click, type, resize, select, read diagnostics, save and reload, and run Try It. Those calls belong in a development binary, not in the player build.
