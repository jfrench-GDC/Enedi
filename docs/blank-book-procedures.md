# Blank-book procedure catalogue

Part of the [blank-book build queue](blank-book-playable-games.md#build-order). **Open since 2 January 2027.** The [plan](plan.md#m9-to-m23--after-the-port) gives each section a milestone, and the [procedure audit](procedure-audit.md) says what exists today. Section numbers locate proposed work in that queue. They confer no acceptance status.

The [published-game stress test](blank-book-stress-test.md) extends this catalogue. See 0c–0d for decisions and timing, 1c–1d for private information and settlement, 4b for spatial rules, 5b for scenes and succession, and 8d–8e for persistent play and linked tables. Apply the same evidence requirements to both documents.

## Campaign-scale follow-up

[Kingdom Death: Monster and Aeon Trespass: Odyssey](blank-book-boss-campaigns.md) extend the decision tests through deck-driven boss encounters, expedition losses, settlement and voyage continuity, and a changed rematch. See build rows 6b and 8f.

The [next ten campaign tests](blank-book-campaign-tests.md) extend the queue with tactical card choices, changing maps, mid-round arrivals, base operations and private endings, including the [Nemesis escape test](blank-book-campaign-tests.md#nemesis).

[Solitaire and programmed movement](blank-book-solitaire-and-programs.md) add pile transfers and persistent command sequences in 1g and 6d.

See the [BGG Top 100 register](blank-book-bgg-top-100.md) for shared phases, changing offers, moving boards, supply routing, worker assignments and playable configurations.

The [RPGGeek register](blank-book-rpggeek-top-100.md) extends dice, conflicts, relationships, careers, powers, shared authorship, investigation and memory. Apply its composition tests alongside the earlier game briefs.

The [card game review](blank-book-card-games.md) extends responses, deck registration, card pools, identity, layering, order, public claims and upgrades. Test these together in [four playthroughs](blank-book-card-games.md#complete-playthroughs).

The [wargame review](blank-book-wargames.md) extends deployment, formations, targeting, contacts, interruptions, command, losses, retreat, damage and supply. Use [linked battles](blank-book-wargames.md#8l-linked-battles-across-scales) to test how a tactical result changes a strategic campaign.

## How to use this catalogue

For each row, a creator must be able to configure the decision from an empty Book and a player must be able to use it at the table. Examples describe test data. A creator chooses the nouns, values, order, limits, permissions and consequences. Give common patterns editable starting settings. Deleting a preset after publication must leave the game playable.

- **First look for reuse.** Trace the reader in Rust and the authoring route in Studio against [requirements 13–21](plan.md#p1c--complete-the-rules-engines-system-capabilities), the [audit](mechanics-audit.md) and [ownership ledger](ownership.md). Record whether a missing link is a control, compiler check, offer, execution step, projection, save or replay. Preserve existing pins.
- **Build one decision at a time.** Link Book text to an Engine procedure. Bind values in Engine values, objects in their owning editor and seat controls in Table Designer. Make every selector searchable, show a plain-language summary and let the author inspect the selected set from a chosen seat in Try It.
- **Prove each row.** Apply the full [seated proof](blank-book-playable-games.md#seated-proof) to every row, including every listed variant. Break a required binding, follow the diagnostic to its picker, repair, save, reopen and publish. Change one parameter and check an unrelated subject. Run Rust offers and commands with Python evaluation disabled, compare rehearsal, refuse, retry, restart and replay. A legal loss, abstention or failed challenge has its own authored outcome.
- **Prove composition.** Require the next rule to consume the result. Compare private views before and after every reveal. Save while an answer is outstanding. Recover with the same responder, inputs, commitments, random stream and remaining choices. No hidden information may escape through disabled controls, valid-target counts, costs, traces, history or spectator views.

### What makes an arbitrary procedure authorable?

In Engine let an author compose **when**, **who**, **choose**, **check**, **resolve**, **change** and **continue** steps. They can collapse a sequence into a reusable procedure with typed inputs and outputs. A condition can use a selected object's property, a collection, the current event, an earlier result or a recorded historical value. Text fields carry human-authored content. They never double as a programming language.

For example, to reward the player with the most different symbols in a region, pick the region, collect pieces inside it, group by controller, count distinct printed symbols within each group, select the highest count, then choose what to do on a tie. Preview the pieces and intermediate counts. Change the source from controller to owner and verify a borrowed piece changes the result. This same collection work supports hand ranking, area control and awards.

## 0a Setup and turn structure

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Game configuration and setup | Player-count bands, variants, component quantities, starting pools, private deals, first player and setup order. Validate shortages before dealing. | Start at two and four seats. Change the deal size. An undersupplied setup creates no partial campaign. Restart during a setup choice without dealing twice. |
| Roles, teams and control | Fixed, chosen or secret roles, asymmetric permissions, shared pieces, teams, changing alliances, multiple characters per seat and delegation. | Transfer control while ownership stays fixed. Refuse the previous controller's stale action. A team sees its shared hand without learning a hidden role. |
| Phase and turn sequences | Round, phase and step entry and exit, alternating or shared turns, initiative, ties, clockwise or reverse order, passes, extra turns, skips and round reset. | Insert an extra activation, reverse order, skip an eliminated seat and end after consecutive passes. A legal action resets the pass count. Reconnect between phases. |
| Action budgets and activation | Actions per turn, action types, once-per-window limits, free actions, mandatory steps, chained actions and end-turn conditions. | A bonus action cannot pay for a mandatory action. Exhaust one unit while another can still act. Check the exact reset boundary. |
| No legal action and seat changes | Forced pass, stalemate, surrender, elimination, succession, replacement, re-entry and ownership of unresolved choices. Separate connection loss from gameplay elimination. | Disconnect the only eligible responder. Preserve the choice until the authored takeover or expiry condition. Refuse an unauthorised replacement. Explain a phase with no legal exit in Review. |

## 0b Rule composition and resolution

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Collections and selection | Filter, group, sort, rank, count, combine, exclude, pair, allocate, choose in order or without replacement, minimum and maximum, ties and empty sets. | Split five points between two distinct eligible targets. Refuse a duplicate or overspend. Remove one target while the prompt is open and revalidate. |
| Derived values and modifiers | Formula controls, units, rounding, floors, caps, lookup, live versus snapshotted values, source order, stacking, replacement, expiry and suppression. | On base three, add two then double for ten. Reverse to get eight. Remove the source and verify recalculation. Reject a dependency cycle. |
| Costs and consequences | Alternative payment bundles, discounts, multiple payers, partial contribution, reservations, refunds, overpayment and delayed settlement. | Two contributors reserve the last units. One withdraws before lock. Release only that reservation. Refuse a double spend and settle the accepted bundle once. |
| Random instruments | Custom faces, weights, symbols, pools, bags, spinners, draws with or without replacement, keep, reroll, explode, cancel, assign and return. | Draw the final token, choose whether to return it and exercise the empty-bag policy. Change a symbol cancellation and check the next spend. Refuse an unbounded repeat. |
| Checks and contests | Fixed, opposed, group, assisted and extended tests, degrees, partial success, margins, criticals, pushes, wagers and voluntary stopping. | Keep the draws fixed and change how helpers count. Turn a tie into a partial success. Bank a result or risk it for another draw. A retry cannot grant another push. |
| Events and responses | Before, instead, during and after windows, eligible responders, priority, response order, passing, countering, prevention, redirection and protected resolution. | Redirect damage, counter that response, then prevent part of the original hit. Only actual damage triggers the aftermath. Save two responses deep and resume in order. |
| Continuous and temporary rules | Scope, source lifetime, grants, prohibitions, exceptions, precedence, simultaneous triggers, expiry and cleanup. | Two sources grant the same ability. Suppress one, then remove the other. Change which exception wins. A conflicting rule without resolution must lead to a repair. |
| Reusable sequences and memory | Typed calls, branches, bounded repetition, iteration order, return values, history queries, snapshots and reset windows. | Reward the second distinct action this round across two procedures. Retrying the first action does not count. Change to per-scene and compare after a round boundary. |

**Resolution contract.** Show the proposed event, applicable rules, source and order to the author. Let authors choose whether independent effects read the same snapshot or earlier writes. Resolve incompatible writes by an authored policy. Mark a replacement already used for an event where required. Reject unresolved conflicts and unsafe cycles. Revalidate targets on return from a response and apply the authored cancellation, retarget or refund policy. A rules-defined cancellation is a committed outcome. A refused command leaves even the pending decision intact.

## 1a Cards and hidden zones

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Deck and roster construction | Pools, quantities, copy limits, affiliations, point budgets, sideboards, locked lists and between-round changes. | Reject an over-budget list, exchange a reserve card legally and keep the opponent's unexposed list private. |
| Zones and object identity | Ordered stacks, hands, rows, slots, piles, nested contents, face, orientation, counters, owner, controller, visibility and what resets on transfer. | Steal one of two identical cards, turn it face down and return it. Track the correct counters. A shuffle removes unauthorised tracking through stable handles. |
| Deal, mulligan and draft | Deal order, redeal cost, pick count, passing direction, simultaneous locks, remaining pool and fallback when empty. | Three seats choose privately and pass left only after all lock. Reverse direction for the next pack. Refuse a late change and a second mulligan. |
| Search, inspect and reorder | Look at a subset, find by predicate, show proof where required, keep, bury, reorder, cut, shuffle, discard, recycle and exhaustion. | Inspect three, keep one, return two in chosen order. Verify the next draw after reload. An opponent sees only authorised information, including on a failed search. |
| Play and transform | Legal play zones, modes, targets, costs, attachments, exhaustion, copy, flip, split, sacrifice, destruction and destination on resolution. | Attach an effect, copy it, remove the host and resolve each dependent according to its binding. Refuse payment with a card already consumed. |
| Tricks and climbing plays | Lead, suit or class obligation, trump, rank order, legal combinations, passing, winning comparison and next leader. | Refuse an off-suit play when following is compulsory. Permit it when void. Change trump and verify the winner leads. Separately beat a pair, pass and reset the lead. |
| Sets, sequences and private layouts | Melds, runs, wild substitutions, disjoint use, shared layouts, laying off, collection scoring and concealed completion. | A wildcard can finish either of two groups. Require an explicit assignment. Reject reuse and change the minimum length to alter the winning offer. |
| Deck growth and tableau engines | Gain destination, supply, recurring production, triggered chains, row refill, cleanup and reshuffle order. | Gain directly to hand versus discard. Observe a different same-turn play. Resolve two linked producers exactly once and verify the next cycle. |

## 1b Joint decisions and negotiation

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Sealed orders and programming | Eligible participants, planning snapshot, ordered commands, edit and lock policy, reveal barrier, collision rule and invalidated steps. | Two pieces claim one space. Reverse network arrival order and preserve the authored winner. Cancel a later blocked step without exposing an unrevealed order. |
| Auctions and bids | Open, sealed, ascending or descending prices, minimum raises, passes, tie rules, payment basis, reserve and settlement. | Bid seven and five. Switch winner payment from seven to five. Reject an unaffordable bid and release losing reservations. Exercise a tied and an unsold lot. |
| Negotiation and contracts | Offers, counteroffers, multi-party exchanges, consent, expiry, escrow, delayed obligations, breach and remedies. | Counter an offer. The superseded offer cannot settle. Transfer all legs together, then test an unmet future promise and its authored remedy. |
| Votes and collective decisions | Quorum, eligibility, delegation, weights, abstention, secrecy, veto, runoff, tie-break and publication of totals. | Remove a voter before lock under the chosen policy. Distinguish no quorum from a tied vote. A spectator cannot recover a secret ballot from replay. |
| Bluff, challenge and deduction | Private assignments, allowed claims, evidence, challenge windows, verification, penalties and selective disclosure. | A legal false claim changes no underlying fact. Challenge it, expose only the required evidence and close the window. Refuse a late challenge. |

**Commitment contract.** Persist each permitted private submission independently. Lock the participant set at the authored boundary. Define what happens if someone disconnects, passes, changes teams or has no legal choice. Reveal and settle once when the barrier is met. Replaying an earlier commitment must never disclose a later reveal prematurely.

## 4a Placement and spatial consequences

Movement asks whether a piece can follow a path. Placement asks whether a configuration is legal. Spatial queries read the resulting arrangement even when nothing moves.

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Placement and construction | Available pieces, deployment zones, rotation, reflection, footprints, adjacency, edge matching, stacking, support and removal. | Rotate an irregular tile to match two edges. Refuse overlap or unsupported placement. Removing a support invokes the chosen collapse rule. |
| Worker placement and drafting spaces | Available workers, shared or exclusive slots, occupancy limits, displacement, action timing, recall and exhaustion. | Two workers contend for the final slot. Only the accepted placement earns production. Change capacity and verify both can use it. |
| Range and sight | Origin, facing, arcs, elevation, cover, opacity, line of effect, templates, area shapes and friendly fire. | A target lies in range behind a barrier. Block sight but allow an indirect area effect. Change elevation and inspect the target list without leaking a concealed piece. |
| Capture and forced movement | Jumps, pushes, pulls, swaps, collision, blocking, capture, chained moves, promotion and removal. | Make a second capture compulsory. Refuse ending early. Push into an occupied edge and apply the selected collision policy without losing either piece. |
| Regions and networks | Connectivity, enclosure, supply paths, isolated groups, majority, influence, contested areas and shared ownership. | Complete a loop, score its interior, then sever a bridge. Recompute supply and control for affected regions while a disconnected region stays fixed. |
| Patterns and marking | Rows, runs, diagonals, adjacency patterns, forbidden repetitions, private grids, marks, erasure and simultaneous completion. | One mark closes two lines. Choose once per line or once per placement. Reject a repeated board configuration where forbidden. Preserve private sheets on reload. |
| Fog, exploration and hidden movement | Per-seat sight, remembered state, concealed trails, detection, reveal cadence and retrospective verification. | Move unseen, show the last known location, then reveal a permitted segment. A search of a different section cannot expose the route through its refusal. |

## 5a Character and scene procedures

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Character and faction creation | Budgets, generated or chosen attributes, lifepaths, prerequisites, exclusions, dependants, relationships, starting kit and shared party assets. | Change a background and invalidate an unavailable talent. Repair before joining. A second character keeps its choices. Reopening a rolled choice cannot reroll it. |
| Abilities and sustained powers | Learn, prepare, choose mode, charge, channel, sustain, interrupt, cooldown, refresh and revoke. | Commit a multi-turn power and interrupt it. Apply the authored refund and cooldown. End one source without removing another character's effect. |
| Harm, recovery and succession | Damage types, resistance, vulnerability, location, severity, conditions, stacking, saves, healing, scars, defeat, death, revival and inheritance. | Apply two injuries from different sources. Cure one and repeat the same check. Defeat changes control and inheritance once. Refuse an unauthorised revival. |
| Unscripted attempts and rulings | Allowed intent, subject, approach, stakes, applicable procedure, difficulty bounds, authorised human decision, consent and consequence choices. | A player proposes a new approach. A facilitator selects an allowed test and stakes. The player can decline before payment. Refuse a ruling outside authority. Run an authored solo alternative without a model. |
| Scenes and narrative authority | Frame, spotlight, questions, scene objectives, stakes, permissions to introduce or revise a fact, objections, acceptance and closure. | Rotate the right to establish a fact. An objection suspends adoption. Only accepted content changes later offers. Revise it and invalidate dependent approvals. |
| Investigation and relationships | Clue chains, evidence combinations, secrets, faction standing, bonds, reputation thresholds and opposed social progress. | Two individually insufficient clues unlock an inference for an authorised investigator. Share one clue only. Change a faction relationship and verify a different ally responds. |
| Encounters, chases and extended conflicts | Participants, surprise, initiative, zones, ranges, progress against opposition, retreat, pursuit, surrender and transition back to a scene. | Split a party, pursue one group and escape at the threshold. Resolve simultaneous capture and escape by the chosen precedence. Restore the correct scene and participants. |
| Downtime and long projects | Activities per interval, helpers, training, research, travel parties, recovery, maintenance, interruptions and project milestones. | Assign the same helper to overlapping activities and refuse the conflict. Advance two projects, interrupt one and resume only its remaining work. |

## 6a Opposition and living systems

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Solo opponents and automated factions | Legal information, ordered priorities, target filters, tie-breakers, behaviour decks, difficulty settings and no-action fallback. | Remove the first target and select the next legal one. Vary a hidden hand and keep an uninformed opponent's choice unchanged. With no legal action, pass or end as authored. |
| Encounters and spawning | Event pool, eligibility, weights, exclusion, escalation, placement, piece limits, replacement and despawn. | Draw an encounter with no open spawn point. Exercise the chosen defer or substitute policy. Reopen without drawing again. Release the piece when removed. |
| World schedules and propagation | Calendars, concurrent timers, recurring events, dependencies, regional spread, simultaneous updates and catch-up on time skips. | Advance three intervals at once and compare with three single advances. A newly affected neighbour spreads only at the authored boundary. Refuse an unbounded feedback chain. |
| Variable scenarios and discovery | Authored scenario fragments, setup constraints, random selection, uniqueness, prerequisites, reveal order and exhaustion. | Select compatible concealed objectives, then reveal one by trigger. An impossible combination reports the conflicting constraints before play. The engine assembles only authored material. |

## 7a Production and economies

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Production, upkeep and scarcity | Producers, inputs, outputs, capacity, consumption order, spoilage, rationing, shortage priorities and unpaid upkeep. | Three consumers request a supply of two. Change priority and observe who goes without. Reverse iteration order and preserve the authored allocation. |
| Conversion, debt and investment | Exchange rates, rounding, loans, interest windows, collateral, dividends, ownership shares and default. | Split a seven-unit dividend under an authored remainder rule. Change a share before the record date. Refuse duplicate collection and settle a missed payment once. |
| Supply chains and development | Transport capacity, storage, build queues, prerequisites, research branches, mutually exclusive upgrades and decommissioning. | Deliver one of two required inputs. Block construction until the second arrives. Choose one upgrade and close its sibling. Breaking a supply link affects only dependent producers. |

## 8a Time, physical play and communication

Some games depend on what a person saw, drew, said or physically did. The author must be able to distinguish a result measured by the system from an observation attested by a person.

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Real-time windows and races | Authoritative clock, start, pause, resume, per-seat budgets, first response, ties, grace, expiry, disconnect and offline-time policy. | Submit just before, exactly at and after expiry. Race a timeout against an answer. Only one resolves. Replay recorded timing decisions without consulting the current clock. |
| Restricted communication | Who can signal, when, to whom, permitted vocabulary, clue restrictions, silence windows and disclosure cost. | Permit a signal to a teammate and reject a forbidden clue or extra signal. Charge only the accepted message. Verify spectator and replay views. |
| Human judgement and physical inputs | Authored prompt, private answer, drawing or written submission, observed measurement, units, permitted judge, challenge, correction and final lock. | Submit conflicting measurements. Keep scoring pending until an authorised ruling. Change the threshold and replay the same observation. Preserve the source and scope of the ruling. |
| Digital skill and dexterity | Timed input, traces, gesture or release, hit regions, collision and settling rules, precision and input alternatives compatible with the task. | Replay the same recorded launch and recover the same final positions and score. Refuse an impossible start. Change friction and compare. A judge entering a score cannot prove simulated physics. |

Record the play mode proven for each game. Human judgement is valid where the author requires it. If a game requires digital drawing, speech, physical simulation or a particular input device, keep that mode open until its actual interaction works. Do not imply control of conversations outside the table.

## 8b Scoring, endings and campaigns

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Scoring and objectives | Immediate, periodic and final scoring, hidden goals, sets, multipliers, penalties, best-of selection, score breakdown and disclosure. | Complete two overlapping goals. Switch from cumulative to best-only scoring. Reveal one private goal at settlement and preserve another secret. |
| End conditions | Victory, loss, draw, shared or asymmetric outcomes, exhaustion, concession, last round, sudden death, precedence, tie-break chains and terminal lock. | One action satisfies a public win and a private loss. Switch precedence. Finish equal turns when selected. Refuse further play after settlement while preserving result inspection. |
| Multi-hand games and series | Round cleanup, dealer rotation, changing roles, carryover, match points, best-of limits, sideboarding and rematch. | End a hand without ending the match. Rotate dealer, preserve the score and clear temporary effects. End the series early when no remaining result can change the winner. |
| Campaign branching and legacy changes | Scenario graph, unlocks, persistent participants, retired components, permanent board edits, rule changes, secret envelopes, reset scope and campaign ending. | Choose a branch, retire a card and unlock an authored rule. Reload the next scenario with exactly those changes. A fresh campaign and a sibling branch remain untouched. |
| Checkpoints and recovery | Authorised rewind, checkpoints, branch identity, knowledge already disclosed, random stream policy, consent and irreversible boundaries. | Refuse a rewind across a protected reveal. Fork at an allowed checkpoint and diverge without changing the original history. A retry remains bound to its own branch. |

Distinguish a rule unlocked within a pinned publication from a new publication. Carry only explicitly mapped state between scenarios. Block an incompatible transition before changing either save. Never assume a person can forget a secret they have seen.

## 8c Player and facilitator controls

| Procedure | What the creator configures | Decisive table test |
| --- | --- | --- |
| Published seat workflows | Bind visible state, choices, accessible board alternatives, hand order, candidate targets, costs, confirmation, pass and cancel to each role and window. | A keyboard-only player resolves a hidden draft and an interrupted move. Remove the only required answer control and follow the publication issue to its replacement. Respect deliberate removal of optional actions. |
| Shared devices and private views | Seat handoff, concealment, re-entry, team views, spectator delay, facilitator access and private playback. | Hand the device to the next player mid-vote. No previous hand, answer, notification or focus text remains. Reconnect and show only the returning seat's pending input. |
| Facilitation and disputes | Pause authority, bounded corrections, proposal, approval, dispute resolution, reason, visibility and audit. | Correct a recorded observation through a permitted procedure. Recompute its dependent result. An ordinary player cannot issue the correction. No direct state-edit escape hatch is needed. |

## Cross-family games

Run these additional original briefs from empty Books. Have an independent creator choose the names, components and rule values. Give the creator a desired experience and observe where they need developer help. Record those gaps even if another creator finds a workaround.

| Brief | Combination that must work | Decisive interruption |
| --- | --- | --- |
| Three-player partnership trick game | Private deal, bid, changing partners, follow obligation, trump, scoring and dealer rotation | Restart after two cards and before the third. Compare legal plays and the next leader. |
| Simultaneous logistics game | Programmed routes, collisions, worker slots, scarce production, network control and secret objectives | Reverse submission order. Restart between lock and reveal. Compare deliveries and scores. |
| Cooperative solo-capable campaign | Automated opposition, spread, limited communication, shared losses, branching missions and persistent changes | Save during an opponent choice and again between missions. Check private knowledge and the next encounter. |
| GM-less storytelling game | Rotating authority, human-authored claims, evidence, objections, consent, revision and closure without dice or combat | Reopen an objection, revise the claim and verify old approvals no longer close it. |
| Timed drawing and deduction game | Private prompt, drawing, restricted clues, guesses, contested deadline, judging and team scoring | Race an answer against expiry and reconnect during adjudication. Replay the same settlement. |
| Abstract strategy game | Placement, forced captures, promotion, repetition, stalemate and perfect information without random draws | Reload during a forced chain and verify only legal continuations remain. |

### How to keep finding gaps

For every proposed game, walk one full session from setup to settlement, then a second session if anything carries over. At each decision ask who knows what, who may act, which inputs are legal, when others can intervene, what changes together, what survives and what happens if nobody can act. Repeat with an adversarial player, a missing seat and an interrupted save.

Record the first unexpressible decision, the smallest example, the missing author control or runtime consumer, the expected offer and state change, the forbidden request, the unaffected neighbour and the restart point. Queue the smallest general operation that resolves it. Retest with a second unrelated use and keep the original game open until the full playthrough works.
