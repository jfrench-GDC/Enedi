# Acceptance register

`requirements.yaml` is the requirement. `locks.json` stores the hash of each requirement's acceptance lines and the evidence categories that have to stay with it. `approvals.yaml` is the only way to change those.

An agent may update `status` and `evidence`. An agent may not delete an id, drop an evidence category, or rewrite `acceptance` to match an implementation. A status of `complete` is rejected unless each evidence category points at its own test file, that file names the requirement id, and the behavioural test passes.

P1A-12 stays `partial`. A compiler digest, an index, or `README.md` does not close it. The rest of the roadmap is registered from `docs/plan.md`. A ticked checkbox stays `partial` until a test file names that id.

```sh
python -m tools.quality.acceptance
python -m pytest -q tools/quality
```

The checker fails if a requirement disappears, if its evidence categories change, if acceptance text drifts without an approval that names a person and a reason, or if a requirement is marked complete without its tests.
