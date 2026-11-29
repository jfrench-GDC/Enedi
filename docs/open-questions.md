# Open Questions

Decisions that are **not yet made**. Tracked so the live choices stay visible and owned.
`Status`: `open` | `in-progress` | `deciding` | `resolved`. "Answer needed by" is the decision gate.
Staffing (O-007) is the master blocker: most "owner" fields below resolve once capacity is confirmed.

The first decision gate (after the ~6–8 week discovery sprint, see `experiment-a.md`) needs at least
**O-007, O-008, O-009, O-010** resolved before the in-room test is scheduled.

| ID | Question | Status | Owner | Answer needed by | Notes / links |
| --- | --- | --- | --- | --- | --- |
| **O-007** | Available **game-engineering, mobile, and ML capacity**? Who owns scenario, speech-capture, and adaptation work? | open | *(team lead)* | **Before sprint** | Master blocker. Most owner fields below are TBD until this resolves. |
| **O-008** | Which **representative host computer + phone** models, for iOS and Android? | open | *(TBD, mobile)* | **Before sprint** | Drives feasibility budget. See O-010, O-013. |
| **O-009** | Are **consent and measurement practices** agreed (retention, deletion, opt-out, training-use consent)? | open | *(TBD, privacy/lead)* | **Before sprint** | Experiment A cannot be scheduled without this. Separate recording vs training consent. |
| **O-010** | **Minimum supported hardware** + the on-device feasibility threshold: can a consumer host run DM + emotion + state (+later voice) at acceptable latency? | open | *(TBD, ML)* | Before sprint | The single biggest existential unknown. See D-007, D-005. |
| **O-011** | **Speaker attribution / read-aloud separation**: how do we attribute in-room speech to the right person and keep the GM's read-aloud out of player input? | deciding | *(TBD, ML)* | Experiment A | A **commit button** (D-010) may largely retire this: the button-holder *is* the speaker, and the narrator never presses. Reframe to "is open-mic attribution even needed?" if the button is primary. Open-mic / CHiME-8 remain the *comparison* case. |
| **O-001** | For the **adventure slice**: solo first, in-person first, or both in parallel? | open | *(TBD, lead)* | After Exp A | D-001 settled *listening* as in-person; the adventure's sequencing is separate. |
| **O-002** | Do **players roll on their phones, auto-roll, or both**? | open | *(TBD, eng)* | Adventure slice | Affects UI and the "conversation first" principle. |
| **O-003** | Is a **shared display / speaker** needed, or is each phone enough? | open | *(TBD, design)* | Adventure slice | "Optional design to test, not a settled requirement." |
| **O-004** | **Who pays, for what, how often** — individual / household / group? Subscription vs one-off vs both? | open | *(lead)* | Commercial eval | Willingness-to-pay and repeat-use are *not yet established*. |
| **O-005** | **Scenario sharing / sales / creator rights** — can creators share or sell scenarios, on what terms? | open | *(TBD, legal/lead)* | Deferred | Part of D-009 deferral. |
| **O-006** | **Ruleset & setting rights** for the first test and beyond (original-lite now; licensed systems later — BItD, MÖRK BORG)? | deciding | *(TBD, legal)* | Before commercial | D-006 uses original-lite for the prototype. Confirm editions, rights holders, licence terms before any partner approach. |
| **O-012** | **Mnestic**: mobile-binding matrix, persistent storage / background-resume, version upgrades / backups, and MPL-2.0 + dependency review. | deferred | *(TBD, eng)* | Post-workload spike | D-002. Test on real devices, not upstream claims. |
| **O-013** | **Parakeet Unified English** iOS/Android runtime, streaming conversion, latency/accuracy/battery/heat. | deferred | *(TBD, mobile)* | After Exp A | sherpa-onnx unified conversion is documented *non-streaming only*. Commercial terms under NVIDIA Open Model License. |
| **O-014** | **Future remote play**: auth, synchronisation, and privacy when players are not on the same local network. | open | *(TBD, eng)* | Deferred | Not initial focus. |
| **O-015** | **Input mechanism / capture scope**: pure commit-button vs **hybrid** vs keep open-mic as a comparison. | **decided: hybrid** | lead | — | **Resolved 2026-11-29**: commit button for actions + on-device ambient capture for adaptation signals only. See D-010. |
| **O-016** | **Ambient-capture consent**: do participants opt in to having their group's *private off-table chat* analysed on-device for adaptation signals? Default opt-in or opt-out? Retention of the *derived* signal vs raw audio? | **resolved (opt-in)** | **privacy / lead** | **Resolved this session** | **Resolved: opt-in.** A2 is OFF unless each participant explicitly enables it, with a **separate, revocable consent** distinct from session participation and from recording (O-009) — because "analyse your group's private chat" is invasive enough that a default-on posture could read as a breach and undermine the trust the concept rests on. The signal is already tentative (not authoritative), so a default-off is acceptable; re-scope risk if adoption is too low to yield signal. Recorded as D-011. |

---

## Immediate team decisions (must be settled to start the sprint)

From the concept's closing section, restated as the go/no-go checklist:

1. **Capacity** — confirm game-engineering, mobile, and ML availability and assign owners. → **O-007**
2. **Devices** — select representative host and phone devices. → **O-008**
3. **Consent & measurement** — agree the consent and measurement practices. → **O-009**
4. **Feasibility threshold** — set the on-device hardware/latency bar we will judge against. → **O-010**
5. **Scenario + test criteria** — agree the small scenario and Experiment A's success criteria.
   The scenario is drafted in `prototype/scenarios/ember_hollow.yaml`; criteria in `docs/experiment-a.md`.
6. **Schedule** the first in-person listening-and-adaptation test.

> **Reminder:** a handful of positive tests is a reason to keep learning, not proof of a market.
