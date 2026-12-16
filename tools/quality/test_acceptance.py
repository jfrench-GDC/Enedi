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

    def test_removing_a_requirement_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        forged["requirements"] = [
            item for item in forged["requirements"] if item["id"] != "P1A-09"
        ]
        errors = validate(forged, locks, approvals, __import__("pathlib").Path("."))
        self.assertTrue(any("P1A-09: requirement was removed" in error for error in errors))

    def test_dropping_required_evidence_is_rejected(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-09")
        row["required_evidence"] = []
        errors = validate(forged, locks, approvals, __import__("pathlib").Path("."))
        self.assertTrue(any("required evidence" in error for error in errors))

    def test_readme_cannot_close_a_requirement(self):
        requirements, locks, approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-09")
        row["status"] = "complete"
        row["evidence"] = {
            "behavioural_test": "README.md",
            "persistence_test": "README.md",
        }
        errors = validate(forged, locks, approvals, __import__("pathlib").Path("."), run_test=lambda *_: True)
        self.assertTrue(any("test file" in error or "reuses evidence" in error for error in errors))

    def test_an_approval_needs_an_approver_and_a_reason(self):
        requirements, locks, _approvals = load()
        forged = copy.deepcopy(requirements)
        row = next(item for item in forged["requirements"] if item["id"] == "P1A-12")
        row["acceptance"] = ["A digest change is enough"]
        granted = {
            "approvals": [
                {"id": "P1A-12", "acceptance_sha256": acceptance_sha(row["acceptance"])}
            ]
        }
        errors = validate(forged, locks, granted, __import__("pathlib").Path("."))
        self.assertTrue(any("approver and a reason" in error for error in errors))
        self.assertTrue(any("does not match the lock" in error for error in errors))

    def test_the_roadmap_is_registered_and_nothing_is_complete(self):
        requirements, _, _ = load()
        ids = {item["id"] for item in requirements["requirements"]}
        for ident in ("P0-A", "01", "R1", "10", "13", "25", "32", "37", "50", "54"):
            self.assertIn(ident, ids)
        self.assertTrue(all(item["status"] != "complete" for item in requirements["requirements"]))


if __name__ == "__main__":
    unittest.main()
