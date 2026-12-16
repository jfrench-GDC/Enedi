# Acceptance register

`requirements.yaml` is the requirement. `locks.json` is the hash of each requirement's acceptance lines. `approvals.yaml` is the only way to change those lines.

Agents may update `status` and `evidence`. They may not rewrite `acceptance` to match an implementation. A status of `complete` is rejected unless every `required_evidence` entry points at a file that exists.

P1A-12 stays `partial`. A compiler digest or index change, including `engine/tests/test_field_consumers.py`, does not close it.

```sh
python -m tools.quality.acceptance
python -m pytest -q tools/quality
```

The checker fails if acceptance text drifts without an approval, and if a requirement is marked complete without its evidence files.
