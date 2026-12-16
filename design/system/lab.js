// A deterministic teaching fixture. No engine, user data or save calls.
function study(difficulty, vision) {
  if (
    !Number.isInteger(difficulty) ||
    difficulty < 1 ||
    difficulty > 30 ||
    !Number.isInteger(vision) ||
    vision < 0 ||
    vision > 5
  )
    throw RangeError("Check the input range.");
  const total = 10 + 2,
    paid = vision > 0,
    margin = total - difficulty;
  const clues = !paid || margin < -3 ? 0 : margin < 0 ? 1 : 2;
  return {
    outcome: !paid
      ? "Refused"
      : margin >= 0
        ? "Success"
        : margin >= -3
          ? "Partial"
          : "Miss",
    remaining: vision - Number(paid),
    clues,
    recall: clues > 0,
    sealed: true,
    control: 9,
  };
}
if (typeof module !== "undefined") module.exports = study;
