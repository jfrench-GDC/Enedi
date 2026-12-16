import copy
import unittest

from tools.quality.acceptance import acceptance_sha, check, load, validate


class AcceptanceRegister(unittest.TestCase):
    def test_the_committed_register_holds_and_p1a_12_is_not_complete(self):
        self.assertEqual(check(), [])
        requirements, _, _ = load()
        item = next(row for row in requirements["requirements"] if row["id"] == "P1A-12")
        self.assertEqual(item["status"], "partial")
        self.assertIn("Mutating the field changes observable behaviour", item["acceptance"])

    def test_complete_without_evidence_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["status"] = "complete"
        row["evidence"] = {"behavioural_test": "engine/tests/test_executable_fields.py"}
        errors = validate(forged, locks, approvals, __import__("pathlib").Path("."))
        self.assertTrue(any("negative_control" in error for error in errors))
        self.assertTrue(any("persistence_test" in error for error in errors))

    def test_rewriting_acceptance_without_approval_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["acceptance"] = ["A digest change is enough"]
        errors = validate(forged, locks, approvals, __import__("pathlib").Path("."))
        self.assertTrue(any("does not match the lock" in error for error in errors))

    def test_an_approval_record_permits_a_new_wording(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["acceptance"] = ["A digest change is enough"]
        granted = {
            "approvals": [
                {
                    "id": "P1A-12",
                    "acceptance_sha256": acceptance_sha(row["acceptance"]),
                    "approver": "product-owner",
                    "reason": "fixture only",
                }
            ]
        }
        errors = [
            error
            for error in validate(forged, locks, granted, __import__("pathlib").Path("."))
            if "does not match the lock" in error
        ]
        self.assertEqual(errors, [])


if __name__ == "__main__":
    unittest.main()
