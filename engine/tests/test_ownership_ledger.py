"""R1. The ownership ledger names a Python caller, a Rust owner, a regression, and a removal condition."""

import unittest
from pathlib import Path

LEDGER = Path(__file__).resolve().parents[2] / "docs" / "ownership.md"
COLUMNS = ("Python today", "Rust today", "Regression", "Removal criteria")


def _rows(text):
    lines = [line for line in text.splitlines() if line.startswith("|")]
    header = [cell.strip() for cell in lines[0].strip("|").split("|")]
    rows = []
    for line in lines[2:]:
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        rows.append(dict(zip(header, cells, strict=True)))
    return header, rows


class OwnershipLedger(unittest.TestCase):
    def test_each_row_names_the_caller_the_owner_the_regression_and_the_removal(self):
        """R1. Each ownership row names the Python caller, the Rust owner, the regression, and the removal condition."""
        text = LEDGER.read_text(encoding="utf-8")
        self.assertEqual(LEDGER.parts[-2:], ("docs", "ownership.md"))
        self.assertIn("Python to Rust ownership ledger", text)
        header, rows = _rows(text)
        for column in COLUMNS:
            self.assertIn(column, header)
        self.assertGreaterEqual(len(rows), 1)
        for row in rows:
            responsibility = row["Responsibility"]
            for column in COLUMNS:
                self.assertTrue(row[column], f"{responsibility} is missing {column}")
