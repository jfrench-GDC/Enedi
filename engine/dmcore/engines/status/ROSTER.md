# Engine agent roster (running)

Contract: `docs/engine-completeness.md`

| Family | Agent | Role |
|--------|-------|------|
| ore | [ORE](cd868130-4283-4f1c-80cf-d13e1946cba3) | worker |
| fitd | [FitD](059b77e2-07f1-4f5b-9691-6f6be18717b1) | worker |
| gumshoe | [Gumshoe](21bb0b73-d2d7-4493-805f-617e65d3a8ed) | worker |
| osr | [OSR](0b8af919-f417-420b-8a71-16188aa16024) | worker |
| tiny | [TinyD6](4cddd2d4-d31b-4475-b034-c934199d3718) | worker |
| icrpg | [ICRPG](344a7e49-3bee-4c3d-9247-4cb5b29a03b4) | worker |
| gurps | [GURPS](91309f9d-821d-4ccf-acfd-91c7c8254bc4) | worker |
| d20 | [d20 System](be45a55d-081e-4b9d-8a3c-9e574f0cfbcc) | worker |
| fourth | [4e line](59599313-00a3-42cb-a185-a93b8935ba53) | worker |
| fifth | [5e](6a3d7058-f84c-4889-8fe0-3705320aba74) | worker |
| fate | [Fate](e2740605-72db-496e-8608-4baaa7c94fe4) | worker |
| storyteller | [Storyteller](97b31be2-73b5-4245-bd0f-cf2c12cfad9c) | worker |
| amber | [Amber](acbebbaf-86c6-472d-9f07-281ad3645937) | worker |
| brp | [BRP/CoC](ca47ca7a-51ed-4bdc-a596-4193f29bf1af) | worker |
| — | [Checker](67e82be2-01f0-4121-a118-731713a4b4a4) | verifies all; writes CHECKER.md |

Each worker writes `status/<id>.md` + `tests/test_engine_<id>.py` + `scenarios/fixtures/<id>_minimal.yaml`.
Checker polls until complete, fixes integration gaps, runs the full suite.
