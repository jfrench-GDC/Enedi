# The old and the new tools, compared

M7 replaces the Python and Node tools with Rust. Before a tool is deleted, both versions read the same inputs, the good ones and the ones that must fail. This page keeps the last comparison of each. The Python versions are in the history before the commit that adds their row.

## Quality tools, 31 December 2026

Compared on `4163038`, on Linux with Python 3.13.

| Old | New | Compared on | Result |
| --- | --- | --- | --- |
| `python -m tools.quality.acceptance` | `cargo enedi acceptance` | 37 registers: 5 that hold and 32 that must be refused | The same verdict and the same lines on every one. For the register that is not YAML, both refuse it and word the parse error differently |
| `python -m tools.quality.contrast` | `cargo enedi contrast` | The committed colour pairs | Both hold |
| `python -m tools.quality.visual_diff` | `cargo enedi visual-diff` | Two captures of `design/references/workbench-v1.3/` | 435,000 pixels from both |
| `python tools/agent_ci.py --list` | `cargo enedi gate --list` | The whole gate | The same commands in the same order, with the same folders and settings |
| `.github/scripts/rules_core_artifact.py` | `cargo enedi review-note` | A log of 50 lines | The same note |

The 32 refused registers are: text rewritten alone, and with its lock; an unsigned approval, one without a hash, one edited and one deleted; an id removed alone, and with its lock; an id given twice; no acceptance text; a stale lock and a missing one; an evidence category dropped, and all of them dropped; evidence that is missing, used twice, a README, an absent file, a file outside the repository, or a file that does not name the requirement; a pytest that fails, is skipped, is absent, does not parse, or was already counted, and a file with no tests; a Rust test that fails, is ignored, is absent, was already counted, or is not named; and a file that is not YAML.
