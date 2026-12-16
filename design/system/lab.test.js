const test = require("node:test");
const assert = require("node:assert/strict");
const study = require("./lab");
for (const [difficulty, vision, outcome, remaining, clues, recall] of [
  [12, 2, "Success", 1, 2, true],
  [13, 1, "Partial", 0, 1, true],
  [15, 1, "Partial", 0, 1, true],
  [16, 1, "Miss", 0, 0, false],
  [12, 0, "Refused", 0, 0, false],
])
  test(outcome + " at " + difficulty, () =>
    assert.deepEqual(study(difficulty, vision), {
      outcome,
      remaining,
      clues,
      recall,
      sealed: true,
      control: 9,
    }),
  );
test("reject invalid inputs", () => {
  for (const v of [
    [0, 1],
    [31, 1],
    [12, -1],
    [12, 1.5],
  ])
    assert.throws(() => study(...v), RangeError);
});
