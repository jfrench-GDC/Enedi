# Review evidence

Use this on a new mechanic, a Studio surface, or a change that crosses the Rust and Python boundary. A one-line fix can say which items do not apply.

## Requirement

- The user problem and the original acceptance criteria are still the ones being met.
- Nothing was dropped because it was awkward to author, persist, or test. Deferred work is named under limitations.

## Implementation

- Authoring control exists and is structured.
- A runtime consumer reads the field.
- Save and reopen preserve it.
- Dependents that should move did move. At least one neighbour was checked and left unchanged.
- Invalid input explains itself and does not write a partial campaign.
- Older saves still open. A Rust pin is not forced onto an unpinned played campaign.

## Verification

- Positive, negative, and boundary cases.
- Refusal or failure leaves the previous state in place, and retry works.
- Relevant CI: Rules core (`cargo fmt`, Clippy, Rust tests, bridge tests, golden tapes) and Studio tests when the app changes.
- UI: a screenshot you looked at, or a browser pass. Native Studio and the browser are separate. See [visual-regression.md](./visual-regression.md).

## Limitations

List anything incomplete or unverified. Silence reads as a claim that the lifecycle is done.
