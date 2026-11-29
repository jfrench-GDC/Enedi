# Experiment A — Listen and Adapt (Hybrid Capture)

> **Status:** proposed plan. Metrics and thresholds are **pre-registered** — agreed *before* the first in-room
> run and not changed after results are seen. This is a discovery test, not a launch.
>
> **What this answers:** Can the system take a player's *committed action* reliably, and can it adapt the
> scenario from what the table *says*, in a way players find appropriate and enjoyable?
>
> **Sequencing:** This is the **gate**. Experiment B (the 30–45 min adventure) and Experiment C (text-emotion
> adaptation) depend on this passing. See `docs/decision-log.md` D-003.
>
> **Capture model (decided, D-010 / O-015): HYBRID.** Two data paths, deliberately separated:
> - **A1 — Actions (authoritative):** a **commit button** on each phone. Free table talk (planning, describing
>   intent, banter) is **not** captured. When a player *commits* an in-game action, they press the button; a
>   **trailing window** of what they just said is transcribed **on-device**, and only **text + timestamp +
>   player-id** is sent to the host. The button-holder *is* the speaker.
> - **A2 — Adaptation signals (tentative, opt-in):** ambient chat is captured **on-device** and analysed
>   **on-device** for *tentative* adaptation signals (e.g. "they keep negotiating"). It is **aggregated, never
>   raw audio to the host**, and is **opt-in** (O-016). This is the GameDataCore "adapt from words" path.

---

## 1. Objective and hypothesis

- **Objective:** In an in-person session, (A1) reliably capture and resolve each player's *committed action*
  through the engine; (A2) use *optional, on-device* ambient signals to offer at most a small number of
  scenario adaptations — then check whether they fit the conversation and the players found them appropriate.
- **Primary hypothesis (H1 — A1):** *A commit-button session is reliable and enjoyable: the DM reads committed
  actions correctly, resolves them through the engine, and participants would play again.* This is the
  make-or-break and is expected to be achievable.
- **Secondary hypothesis (H2 — A2):** *Tentative ambient adaptation signals, used additionally and
  inspectably, do not materially improve on choice-based adaptation in the first test.* We expect this to be
  weak or null early — that is a valid, useful result, per D-004.
- **Why this design (D-010):** separating *actions* (authoritative, need attribution) from *ambient words*
  (tentative, privacy-sensitive) structurally solves the three hardest open-mic problems — attribution
  (button-holder is the speaker), read-aloud separation (the narrator never presses), and consent ("minimise
  collected data": only a committed action's trailing window is captured, and can stay on-device). The hard
  open-mic research moves from *the gate* into an **optional comparison**, not a blocker.
- **Non-goals:** generated voices, remote play, commercial demand, open-mic fusion as the *primary* mechanism.

## 2. In scope / out of scope

**In:**
- 2–3 phones as input devices in one room; one host (computer, D-005).
- **A1:** commit-button capture → on-device transcription → text to host → engine resolves.
- **A2 (opt-in, on-device):** ambient capture → on-device adaptation signal → offered to the DM.
- Text-out AI DM, **read aloud by a participant** (D-008).
- Recording of what was committed/inferred/applied/corrected, under consent (O-009, O-016).

**Out (deferred or optional):** generated voices, vocal-expression model, full scenario editor, marketplace,
licensed multi-system rules, remote play, phone-hosted DM. **Open-mic multi-phone fusion is demoted to an
optional comparison arm, not the primary design.**

## 3. Participants and consent

- **2–3 participants**, ideally *outside the team* ("observe people outside the team without coaching"). One
  may be a friend/family member (as in the originating holiday session) to keep it natural.
- **One participant reads the AI DM's text aloud.** This role never presses the action button, so it cannot
  enter the player-action stream (D-010).
- **Consent (O-009 / O-016), agreed *before* the session, with *separate* opt-ins:**
  1. **Participation** in the session — does **not** grant any other permission.
  2. **Recording / retention** of committed actions — separate opt-in.
  3. **Ambient adaptation (A2)** — separate opt-in: "May we analyse your group's off-table chat *on your
     phone* for suggestions?" **Default OFF (opt-in), decided (D-011 / O-016):** A2 does not run unless a
      participant explicitly enables it, with its own revocable consent distinct from participation and from
      recording. Default-off because analysing the group's private chat is invasive; the signal is tentative, so
      the cost of a low default is low. Re-scope risk: too-low adoption implies A2 yields no signal to learn from.
  4. **Model-training use** — separate opt-in; off by default.
  - Any participant can mute, decline A2, or stop; **deletion on request**; a stated retention window.
  - A short written consent form + a verbal heads-up at the table.

## 4. Devices and room setup

| Role | Device | Notes |
| --- | --- | --- |
| Host | A representative home computer (D-005) | Runs DM + engine + state + session coordination. Record its specs (O-010). |
| Player 1..N | One phone each, local Wi-Fi | The commit button + on-device capture/transcription. Record make/model/OS (O-008). |
| Narrator | A host loudspeaker or one player's phone speaker | The DM's read-aloud source — structurally excluded from the action stream. |

- **Room:** a normal, moderately noisy living-room (not a studio). Note background sources. This stays a hard
  case for the *optional* open-mic arm; for A1 the button makes room noise far less relevant.
- **Setup steps are timed** — setup friction is a measured outcome (§10).

## 5. Capture and attribution (the make-or-break — O-011)

5.1 **A1 — Committed actions.** Each phone has a **commit button**. Free chat is **not** captured. On press,
capture a **trailing window** (~last 10 s — decide the window length) of the button-holder's speech,
**transcribe on-device** (candidate: Parakeet / alternative, O-013), and send only `{ts, text, player_id,
device_id}` to the host. **The button-holder is the speaker** — no proximity/VAD/mic-level heuristics.
5.2 **Turn-taking.** The button *is* the turn structure: whoever is acting presses; in combat, each player
commits an action in turn. This is the cleanest model and is a feature, not a compromise.
5.3 **Read-aloud separation.** Structural, not heuristic: the narrator does **not** have an action button, so
the GM's read-aloud cannot enter the player stream. (In the optional open-mic arm, this remains the hardest
sub-problem — see §12.)
5.4 **A2 — Ambient adaptation signals (opt-in, on-device).** If opted in, ambient chat is captured **on-device**
and reduced to a **tentative signal** (e.g. a count of negotiation vs combat intent, an "interest in X"
signal). **Only the aggregated signal leaves the device; never raw ambient audio.** It is surfaced to the DM as
a *suggestion*, is inspectable, and is **never authoritative**. Explicit player preferences always take
precedence. There is an **opt-out** for A2 and for adaptation in general.
5.5 **Player control.** Any participant can mute, decline A2, or correct a mis-attributed/mis-heard action
("that wasn't me" / "I meant X"); corrections are captured and counted.

## 6. The adaptation under test

- **Baseline (choice-based, from A1):** from observable *committed* choices (e.g. repeatedly negotiating vs
  fighting, repeatedly investigating), the GM offers a fitting possibility — e.g. a meaningful diplomatic option
  after a run of negotiation, without eliminating combat. Start with **simple counts + time decay**; one choice
  must not permanently label a person.
- **Add-on (ambient, H2, from A2):** the existing GameDataCore-style text-emotion/interest signal, surfaced as
  a *tentative, inspectable* suggestion that *may* nudge pacing or NPC response. **On-device, aggregated,
  opt-in.** Explicit player preferences take precedence.
- **Quiet-player invitation (optional):** if a character has had few opportunities to act, the GM may offer a
  non-judgemental invitation ("The symbol on the door resembles something from your past. What do you make of
  it?"). Declinable. Test whether it feels welcome or intrusive — do **not** judge whether someone is "creative
  enough."
- **Constrain the set:** at most ~2–3 distinct adaptation types in this test, each from a small permitted list,
  so results are interpretable. (A contextual bandit is explicitly out — too early, per the concept.)

## 7. Procedure / session script

1. **Pre-session (timed):** consent forms (with the separate opt-ins), device setup, button + mic check,
   2-min warm-up. Record setup friction.
2. **Session (30–45 min, refine after):** a short original scenario with a clear situation, a few NPCs, and
   meaningful choices — the prototype's `scenarios/ember_hollow.yaml` is the draft. The DM (AI, read aloud)
   runs it; participants talk freely, and press the commit button when they take an in-game action.
3. **During:** log every committed action, its on-device transcription, any correction; log each adaptation
   proposed (A1-choice and/or A2-ambient) and applied; note player reactions (live note-taker or post-hoc
   debrief).
4. **Debrief (5 min, in room):** immediate, uncoached — "did that fit?", "would you play again?", "what would
   you expect to pay?", "was the A2 suggestion useful or did you find it intrusive?".
5. **Cleanup:** honour retention/deletion per the separate opt-ins; export the per-event log (§9).

## 8. Metrics — **pre-registered, with thresholds**

Agree these *before* the run. A "pass" is a *learning* signal, not proof of a market.

### A1 — Committed actions (the make-or-break)

| Metric | How measured | Proposed pass threshold (to agree) |
| --- | --- | --- |
| **Action capture success** | Committed actions transcribed correctly enough to resolve | ≥ ~90% |
| **Mis-attribution** | Action assigned to the wrong player | < ~10% (should be near 0 — button-holder is speaker) |
| **Read-aloud leak** | Any read-aloud entering the action stream | **0** (structural; any hit is a bug) |
| **End-to-end latency** | End of action → *readable* GM response | Target ≤ ~8 s; record distribution, not just mean |
| **Button friction** | Does pressing feel natural / interrupt the flow? (rater + self-report) | No participant reports it "felt like a form" |
| **Engine/rule fidelity** | Rolls/combat/state resolved correctly | No uncaught rule errors |

### A2 — Ambient adaptation (opt-in, judged separately)

| Metric | How measured | Proposed threshold |
| --- | --- | --- |
| **Adaptation appropriateness** | Rater + player rating (1–5) that an adaptation "fit the conversation and state" | Median ≥ 3.5; none "intrusive" without opt-out |
| **Intrusiveness of A2** | Did on-device analysis of off-table chat feel like a breach? | Any "breach" ⇒ A2 re-scoped / defaulted off |
| **H2 effect** | A2-signal adaptations vs choice-only, by appropriateness | Expect null/weak early; report honestly |
| **Player corrections** | Count of "that wasn't me / I meant X" per session | Trend; high rate ⇒ capture/turn-taking problem |

### Whole session

| Metric | How measured | Proposed threshold |
| --- | --- | --- |
| **Willingness to continue / pay** | Debrief: play again? what would they pay? | Qualitative; a "no" is a result, not a failure |
| **Setup friction** | Minutes start → first usable turn; setup drop-out | Record; flag if anyone bails at setup |
| **Battery / thermal** | Phone temp / drain over the session | Record per device (O-008) |
| **Host load** | Host CPU/RAM/thermal; response quality | Record (feeds O-010) |

> Define "acceptable" *before* testing. A handful of positive tests is a reason to keep learning, **not proof
> of a market.**

## 9. Per-event data schema (record under consent)

For every session, append a structured log. One record per event:

```jsonc
{
  "session_id": "…", "ts": "2026-11-29T20:15:03Z",
  "event_type": "action" | "correction" | "adaptation" | "reaction" | "system",
  "action": { "player_id": "player_2", "device_id": "phone_2", "text": "I give the guard the ring and ask for passage",
              "captured_via": "commit_button", "trailing_window_s": 10 },
  "ambient_signal": { "enabled": true, "on_device_only": true, "signal": "negotiation_intent↑", "confidence": "low" },
  "correction": { "for_event": "…", "from": "player_2", "text": "I meant to trade, not give away" },
  "adaptation": { "source": "choice" | "ambient" | "invitation",
                  "input": "negotiation_count=3", "offered": "diplomatic option",
                  "applied": true, "player_response": "pursued" },
  "reaction": { "rating": 4, "free_text": "…", "player": "player_1",
                "intrusiveness": "n/a" | "ok" | "too much" }
}
```

Store what was **committed, inferred, applied, and corrected** under the agreed retention/deletion policy. Mark
model version, evidence, and uncertainty alongside interpretations. **Raw ambient audio never leaves the
device.**

## 10. Debrief template

- Did the system get *what you committed*? (one example of a miss)
- Did the button feel natural, or like a form? (1–5 + one reason)
- For each adaptation you noticed: did it fit? did the ambient suggestion help or feel intrusive? (rate)
- Would you play another session? What would you expect to pay?
- One thing that helped; one thing that got in the way.
- **Privacy:** any discomfort with how ambient chat was handled on-device? Would you re-consent to A2?

## 11. Decision gate (defined before the run)

After 3–5 sessions (a handful is enough to *learn*, not to *prove* a market):

- **CONTINUE to Experiment B (stateful adventure)** if: **A1** capture ≥ ~90%, mis-attribution < ~10%,
  read-aloud leak = 0, end-to-end latency within range for most turns, button doesn't feel like a form, and
  ≥ half of participants would play again.
- **STOP / re-scope** if: A1 capture is unreliable, latency is too high for a conversational session, or setup
  friction drives drop-out.
- **A2 (ambient adaptation)** is judged **separately** and may be deferred or defaulted-off even if A1 passes —
  especially if *any* participant reports the on-device analysis as intrusive.
- An **optional open-mic comparison arm** may run in parallel to ask "is the passive magic worth the
  attribution cost?", but it does **not** gate the programme.
- Record device specs, costs, and the cloud-vs-local comparison if a cloud fallback was used (D-007).

## 12. Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Button feels form-like, breaks flow | Trailing-window capture ("say it, then tap commit"); time a quick press; measure self-report. If it fails, reconsider open-mic arm. |
| Trailing window cuts off / grabs too much | Tune window length; let the player extend "keep listening"; confirm before commit. |
| On-device ambient analysis feels like a privacy breach | Default to off / opt-in (O-016); raw audio never leaves device; inspectable + revocable; any "breach" ⇒ re-scope. |
| In-character words misread as real emotion (H2) | Ambient signal is tentative + inspectable; explicit prefs take precedence; opt-out. |
| Open-mic arm (if run) mis-attributes distant/overlapping speech | It's a *comparison*, not the gate; flag overlap; `unknown` speaker; CHiME-8 reference. |
| Setup friction | Time it; one-fail-drop-out is a real result. |
| Local host can't keep up | Pre-set a cloud fallback for *this* question only ("is it fun"), with cost/consent tracked separately (D-007). |

## 13. Link to the prototype

The prototype (`../prototype`) provides the **engine, state, scenario, and a text-out DM** so §6's adaptations
and §7's session can actually run. The prototype's **typed input is the stand-in for the commit button** — the
same "commit an action" gesture, which the phone UI realises as the button. The on-device ambient-capture path
(A2) is a phone/ML concern tracked in O-013/O-016; the prototype models the *action* path and the *adaptation
interface* (an inspectable signal the DM may or may not use), not the on-device capture itself.
