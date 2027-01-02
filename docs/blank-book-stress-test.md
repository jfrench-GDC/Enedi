# Blank-book stress test against published games

**Design review only.** The [build queue](blank-book-playable-games.md#build-order) is open, and the [plan](plan.md#m9-to-m23--after-the-port) gives each row a milestone. This review compares 32 published games or rulesets against the [procedure catalogue](blank-book-procedures.md) as proposed. It does not certify any implementation or whole game.

For each game, isolate a decision that could invalidate a playthrough. Trace who can know and choose what, which state the decision reads, what can interrupt it and what must survive. The linked rules or publisher descriptions anchor the examples. The last column gives a proposed test, sometimes with deliberately changed rules. Use original authored fixtures in Studio. Never key engine behaviour to these titles.

- **Gap** means the plan lacks a necessary authoring or execution contract. A generic condition, loop or GM override leaves the crucial decision unspecified.
- **Compose** means the proposed controls appear sufficient for this decision. Prove the combination before adding another operation.
- **Mode** means play depends on a particular interaction or human contribution. Record exactly which mode works.

## Roleplaying and story games

| Rules reference | Decision under stress | Finding and first decisive test |
| --- | --- | --- |
| [Blades in the Dark](https://bladesinthedark.com/planning-engagement) | Resolve earlier preparation during a present confrontation without erasing the confrontation. | **Gap 5b.** Suspend the scene, pay and resolve preparation, then return to the same threat with a new resource. Refuse a contradiction without rewinding the table. |
| [Fate Condensed](https://fate-srd.com/fate-condensed/aspects-and-fate-points) | Accept a complication for a point or pay to decline it. | **Compose 0b + 5a.** Declining is a successful paid choice. An unaffordable submission is a refusal. Replay each and compare balances and fiction. |
| [Pathfinder 2e, secret checks](https://conjurvtt.com/codex/rules/2139) | The player can learn an effect without learning the roll or degree. | **Gap 1c.** Hide even the existence of an unsolicited check when required. Compare public prompts, activity indications and history across two secret results. |
| [Dungeon World](https://www.dungeonworldsrd.com/moves/) | A described action can trigger a move without a player selecting its name. | **Gap 5b.** Confirm the fictional trigger, bind the actual approach and resolve once. Clarification must not roll twice. No model required. |
| [D&D 2024, Ready](https://www.dndbeyond.com/sources/dnd/br-2024/rules-glossary) | Spend to ready a spell, hold concentration and release on a later reaction. | **Gap 0d.** Save after casting. Break concentration before the trigger. No release or second charge. Distinguish the committed cost from a pending reservation. |
| [Call of Cthulhu](https://cthulhuwiki.chaosium.com/rules/skill-rolls-and-difficulty-levels.html) | Justify a second attempt after failure, facing higher stakes. | **Compose 0b + 5a.** Refuse an unapproved push, show the proposed consequence, accept a justified attempt and block a third roll. Network retry repeats no roll. |
| [Ironsworn](https://rules.moddable.games/ironsworn/rules/moves/) | A progress move compares challenge dice with accumulated progress in place of the usual action roll. | **Compose 0b + 6.** Hold both dice constant and change only progress. Verify the result band and the absence of an extra action die. |
| [Pendragon](https://www.chaosium.com/pendragon-core-rulebook-magnum-opus/) | Continue a generational campaign through a descendant. | **Gap 5b.** Advance a household across years. Select an eligible successor, retain the predecessor in history and transfer only listed holdings and obligations. |
| [Dread](https://www.tiltingatwindmills.net/wp-content/uploads/2014/10/dread_quickstart_letter.pdf) | A tower can fall during a pull or a rebuild. | **Mode 8d.** Record a witnessed collapse and rebuild. Test another collapse during setup. A remote digital tower needs actual persistent block interaction to claim equivalent play. |
| [The Quiet Year](https://buriedwithoutceremony.com/the-quiet-year) | Players collectively draw a persistent community map as time passes. | **Mode 8d.** Add and revise marks over multiple turns, reopen and continue drawing on the same map. A transient drawing prompt loses the shared record. |

## Board, miniatures and social games

| Rules reference | Decision under stress | Finding and first decisive test |
| --- | --- | --- |
| [Backgammon](https://bkgm.com/rules.html) | Whether a first step is allowed can depend on completing the best legal use of both dice. | **Gap 0c.** Exclude a locally legal step that strands a usable die. If only one die can be used, test the higher-die obligation. |
| [Chess, FIDE articles 9.2 and 9.6](https://handbook.fide.com/chapter/e012023) | Identical piece arrangements can have different move rights. Draw claims and automatic draws have distinct timing. | **Gap 0c.** Compare positions with different castling rights. Preview an intended move for a claim without playing it. Test the automatic threshold separately. |
| [Go, AGA rules](https://www.britgo.org/rules/agarules.html) | Passing can lead to disputed group status and resumed play. | **Gap 0c + 8b.** Propose removals without deleting stones. Disagree, resume with the correct player and preserve repetition history. Agree later and settle once. |
| [CATAN](https://www.catan.com/faq/catan?faq99=) | A branching network has a longest qualifying road distinct from its total size. | **Gap 4b.** Build a three-arm junction. Score a continuous route, change a blocking intersection and recompute the award without counting every branch. |
| [Diplomacy](https://www.hasbro.com/common/instruct/diplomacy.pdf) | Whether support is cut and whether a convoy succeeds can depend on other simultaneous orders. | **Gap 1d.** Resolve supported attacks, dislodgement and alternative convoy paths together. Permute submission order and compare the retreat options. |
| [Root, Eyrie](https://gamers-hq.de/media/pdf/b7/2e/da/Root_Base_Law_of_Root_June_10_2022.pdf) | A growing set of compulsory actions can fail partway through execution. | **Gap 1d.** Preserve completed actions when a later obligation is impossible. Trigger the authored breakdown once. Do not prohibit the earlier legal choice merely because breakdown is foreseeable. |
| [Spirit Island](https://querki.net/raw/darker/spirit-island-faq/Targeting) | Choose and pay for a power before choosing its target at activation. | **Gap 0d.** Move the original candidates between windows. Offer newly eligible targets only at resolution and preserve earlier payment. |
| [Pandemic](https://cdn.svc.asmodee.net/production-zman/uploads/2024/09/Pandemic_Rulebook.pdf) | Propagation can revisit a location that already had an outbreak during this infection. | **Gap 0d.** Spread through a diamond and a cycle. Count each outbreak once for that infection. Allow a fresh outbreak during a different infection in the same turn. |
| [X-Wing, Rules Reference 1.2.0](https://images-cdn.fantasyflightgames.com/filer_public/86/5c/865ccba1-afdf-4957-a01f-bad9ce31bdf6/x-wing_rules_reference_v120_92520_wq.pdf) | A ship overlap can force partial execution of a plotted manoeuvre. | **Gap 4b.** Plot a curved template. Introduce an intervening ship. Resolve the prescribed partial pose and consequences. Reject a forged endpoint. |
| [Azul Mini](https://cdn.svc.asmodee.net/production-nextmove/uploads/sites/4/2024/06/EN-Azul-Mini-Rule-Book_LOW_RES.pdf) | Tiles that cannot fit a pattern line have a second destination which can itself fill. | **Compose 1a + 4a.** Fill a line, overflow to the floor and route excess to the tray. Account for every tile after restart. |
| [Blood on the Clocktower, Drunk](https://www.wiki.bloodontheclocktower.com/Drunk) | A player may believe they hold a different role and receive misleading information. | **Gap 1c.** Present a convincing private role and prompt. Collect a choice without activating the apparent power. Only the authorised facilitator can see the distinction. |
| [Codenames](https://www.czechgames.com/for-press-games/codenames) | A clue links words for teammates while a separate key is hidden. | **Mode 1c + 8a.** Enforce role, clue format and guess budget. Let authorised humans judge disputed meanings without exposing the key. |

## Card and tile games

| Rules reference | Decision under stress | Finding and first decisive test |
| --- | --- | --- |
| [Magic, comprehensive rules 613 and 704](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.pdf) | Continuous effects can change which other effects apply. State-based actions occur before priority. | **Gap 0d.** Reverse two effect timestamps, introduce a dependency and then a dependency loop. Resolve simultaneous removals and recheck until stable before offering responses. |
| [Netrunner](https://rules.nullsignal.games/?r=chpt_access_breach) | A successful run can replace the breach while success still occurred. | **Gap 0d.** Keep the success trigger, replace only the breach and suppress access prompts. Resume during the replacement without running either step twice. |
| [Riichi mahjong, EMA rules](https://mahjong-europe.org/portal/images/docs/Riichi-rules-2025-EN.pdf) | A previous discard among possible winning tiles can forbid winning on another player's discard while self-draw remains legal. | **Gap 0c.** Enumerate the complete waiting set. Include an earlier discard claimed by another player. Compare discard, self-draw and temporary restrictions after reload. |
| [Duplicate bridge](https://cdn.acbl.org/documentLibrary/play/Laws-of-Duplicate-Bridge.pdf) and [comparison scoring](https://www.acbl.org/learn/) | Declarer controls the exposed dummy. Multiple tables compare results on the same deal. | **Gap 1c + 8e.** Transfer play authority without changing the seat that holds the cards. Reuse a deal at two isolated tables. Release comparative results only when authorised. |
| [Tournament poker, TDA rules](https://www.pokertda.com/view-poker-tda-rules/) | Several short all-ins can reopen raising for one participant while another remains restricted. Pots have separate eligibility. | **Gap 1d.** Track what each player last faced. Resolve unequal contributions, a folded contributor and a tied side pot with conserved chips. |
| [Six-card cribbage](https://www.pagat.com/adders/crib6.html) | Two distinct cards of the same rank can participate in overlapping scoring combinations. | **Gap 0c.** Enumerate distinct physical subsets, count both runs and the pair, ignore permutations and explain each award. |
| [Hanabi](https://www.rnrgames.com/Content/RRGames/images/ProductRules/hanabiRules.PDF) | A player controls a hand they cannot inspect. A clue covers every matching card. | **Gap 1c.** Apply a clue to two matching slots and exclude the other slots. Replace one card. Preserve knowledge about surviving cards without disclosing the new face. |
| [Dominion, base rules](https://www.riograndegames.com/wp-content/uploads/2020/03/Dominion-gameRules.pdf) | Buying and drawing occur in distinct parts of a turn. | **Compose 0a + 1a.** Buy with an empty draw pile. Check the gain destination, cleanup, reshuffle and next hand. A retry cannot grant a second card. |
| [Twilight Struggle](https://www.gmtgames.com/living_rules/TS_Rules_Deluxe.pdf) | Spending a card for operations can also activate the opponent's event. | **Compose 0b + 1a.** Route the decision to the proper opponent, test both permitted orders and contrast the separate space-race use. |
| [6 nimmt! / Take 5](https://www.wikiboardgames.com/wp-content/uploads/2022/08/Take-5-or-6-Nimmt-Rules.pdf) | Simultaneous selections resolve in value order against changing row ends. | **Compose 1b + 4a.** Earlier placement changes the later legal row. Pause for a low-card row choice. Reconnect and resume the remaining ordered cards. |

## Changes to the build queue

The 22 gap cases, seven composition cases and three mode cases are classifications of the sampled decisions. A row can expose several missing capabilities. The counts do not estimate coverage of a game's remaining rules.

Each section below extends the [catalogue](blank-book-procedures.md). Ship each operation with a seated consumer. Reuse the Engine inspector, typed reference pickers, ordered steps, per-seat Try It and Review repairs. The numbered sections are planning references only. Every case inherits the [blank-book seated proof](blank-book-playable-games.md#seated-proof).

### 0c Whole decisions and comparisons

- **Legal continuations.** In Engine choose the available inputs, eligible steps, when to stop and whether to require any completion, the most inputs used or an ordered tie-break. Rust tests candidate continuations against tentative state. Offer a first step only if it can start an admissible sequence. Do not optimise over future random draws, opponents' unmade choices or secret data a player cannot use. Split at those decisions. Reject an undefined search limit with a link to the bounds editor.
- **Worked test.** Give a piece steps of two and three. From zero, allow both first landings but allow reaching five only through three. Require both steps if possible. Offer three alone. Open the other crossing and both starts become legal. Close both onward crossings and prefer the larger single step. Compare with optional use, where either may be chosen. A refused sequence leaves both inputs untouched.
- **Position comparison and claims.** Pick the state fields that define equality, including turn, rights and temporary permissions. Exclude presentation and unrelated history. Choose the comparison window, prospective or committed position, repetition rule, and claim versus automatic outcome. Let a claim suspend settlement, record proposed changes and restore play on dispute. Test a repeated position after restart with different irrelevant counters and again with different legal rights.
- **Candidate sets and scoring.** Pick physical instances or printed values, subset size, order sensitivity, reuse across groups, completion predicate and aggregation. Allow a rule to ask which hypothetical additions would complete a set without actually drawing or revealing them. Show distinct scoring groups in Try It. For three distinct tokens worth two, three and three, count two unordered pairs summing to five. Switch to disjoint use and count one. Reject a scoring group containing the same instance twice unless explicitly allowed.

### 0d Timing and rule interaction

1. **Name the event and its parts.** Let the author bind a trigger to declaration, payment, acquisition of targets, execution, individual effects, completion or cleanup. Choose when each input locks and when it is checked again. Distinguish a reservation from an already paid cost. Inspect what happens if a target disappears or a release expires.
2. **Choose what changes.** Let a replacement select an event or a child step, preserve specified parent outcomes, and mark where it has already applied. A successful parent can skip a child entirely. Block dangling references to replaced results unless the author supplies an alternative.
3. **Resolve interacting effects.** Provide ordered groups, source timestamp, dependencies, explicit tie-break and cycle policy. Re-evaluate applicability where the authored rule requires it. Distinguish a finite ordering tie resolved by timestamp from an uncontrolled recursive procedure. Show the chosen order and reason in Try It.
4. **Stabilise before continuing.** Collect required consequences from the same snapshot, apply the batch, recheck, and queue responses at the selected boundary. Track once per cause, chain, target, turn or scene separately. Save the originating event, affected set, pending triggers and response cursor. For repeated states expose an authored outcome or a bounded choice to stop. An engine safety limit cannot award a winner or silently discard effects.
5. **Test the boundary.** Remove two sources together. Their removal disables a third object. No response appears between batches when the author requires stability first. Change the window and verify the other order. Replay a branching cascade that converges on one target twice, then start a new cascade. A duplicate command never starts a new cause.

### 1c Information and authority

Use a per-role preview with separate pickers for who holds, controls, inspects, selects, receives a result and knows a decision exists. Bind visibility per field and per phase. Show the author the difference between authoritative state, a reported observation, a player's current belief and a fact that player may use as a mechanical requirement.

- **Hands and clues.** Bind a clue to a permitted property and a complete matching subset. Compute the subset in Rust. Record positive and negative information against card instances privately. Preserve it through authorised reordering, remove it on replacement and apply the authored forgetting rule on shuffle. Do not expose tracking handles that reveal faces.
- **Secret tests and apparent roles.** Author who initiates a hidden check, what the facilitator may report, whether a simulated prompt is required and its permitted effects. Keep a misleading report separate from the underlying fact. Reject a fabricated report outside the authorised set. Compare two secret assignments across notifications, waiting indicators, available choices, costs, history, reconnect and replay.
- **Control on behalf of another.** Bind the decision maker separately from the hand, paying subject and beneficiary. Reveal only at the authored boundary. Take back control mid-hand and refuse a stale instruction from the former controller.
- **Repair.** If a required responder cannot select an input without seeing a secret, offer an opaque slot, an authorised intermediary or a new reveal step. Block publication while the leak remains. A player must never need a GM view to finish their turn.

### 1d Orders, obligations and settlement

- **Simultaneous adjudication.** In Engine let authors relate orders by support, opposition, transport, dependency or exclusion. Select the common snapshot, strength calculation, cancellation conditions, alternate paths, deadlock policy and follow-up phase. Resolve a connected set together. Show which dependency changed each result to an authorised reviewer. Test a broken transport route with a second surviving route, then cut both. Test circular dependencies explicitly. Unspecified contradictions must return to Review.
- **Mandatory sequences.** Let rules build an ordered list of obligations from live objects. Choose who orders siblings, when inability is tested and what failure commits, clears or carries forward. Distinguish a legal earlier choice that leads to failure from an illegal submission. Compare a compulsory list that breaks down with the whole-turn optimisation in 0c on the same tiny board.
- **Contributions and rights.** Track each participant's last decision level, full increase threshold, amount committed, eligibility and withdrawal separately. Reopen only the rights that changed. Derive settlement bands from contribution levels, return unmatched excess, exclude ineligible winners, split ties and assign remainders by an authored order.
- **Worked test.** Three participants contribute 2, 5 and 5. The first can win the shared six. Only the last two contest the remaining six. If one of those two folds, their contribution remains. Change the last contribution to seven and return the unmatched two. Verify conservation through a failed save and a duplicate settlement.

### 4b Route awards and constrained manoeuvres

- **Network scoring.** Select edges, weights, permitted revisits to vertices and edges separately, blocking occupants, branch rules and tied-holder policy. Highlight the actual scoring route. A junction with three arms of lengths two, three and four yields seven under a longest continuous trail without edge reuse. Break the four-arm at the junction and inspect all remaining components. A disconnected player's score stays fixed.
- **Rigid templates.** In Table Designer bind authored curves, pivots, facing, footprint, start and end anchors, and obstacle checks along the path versus at the final pose. Pick refusal, last valid pose or an authored collision result. Reopen at a tangent and repeat with a rotated obstacle. A partial outcome is legal only through an authored collision rule. A player cannot supply an arbitrary shortened move. Reject a missing anchor in the template inspector.

### 5b Fictional triggers, earlier scenes and succession

- **Fictional triggers.** Let a person submit intent in their own words. Bind an authorised participant's confirmation to one or more authored triggers and typed subjects. Permit clarification, no trigger and ordered resolution when several apply. Confirm the stakes before spending where required. Store the agreed ruling. Never infer authority from the wording or require a model.
- **Earlier scenes.** In Scenario link a nested scene to its current return point. Select facts already fixed, allowed additions, cost, permitted witnesses and effects that carry forward. Record the new decision now with an earlier fictional time. Keep prior rolls, reveals and committed history. Resume after saving inside the nested scene. A contradictory claim is refused with the original decision still recoverable.
- **Generations.** In Characters and World bind kinship, succession eligibility, ageing events, household ownership and transfer rules for each asset, title, debt and secret. Advance across several years including a death. Test no eligible successor, multiple candidates and obligations that survive the predecessor. Repair a circular inheritance rule before publication.

### 8d Persistent creative and physical play

- **Shared artefacts.** Bind a durable canvas to a scenario or campaign, with named layers, turn permissions, attributed strokes, objects, versions and accessible descriptions. Let the next rule refer to a selected mark through an explicit human binding. A drawn line cannot silently create a mechanical wall. Test concurrent edits, a private layer, reopening and a conflict repair without losing either person's work.
- **Physical play.** Declare required equipment, custodian, allowed observations, interruption, rebuilding and reconciliation when rejoining. Persist the agreed physical checkpoint and pending ruling. If the physical state cannot be restored, flag that session as blocked until the authored recovery procedure succeeds. A photograph alone cannot guarantee identical physical state.
- **Digital play.** For a digital stack, require selectable pieces, contact, support, friction, removal, restacking, collapse and repeatable saved poses. Test interruption during a manipulation and collapse during rebuilding. An input substitution requires its own author-approved mode and evidence. A witnessed result proves only the assisted mode.

### 8e Linked tables and comparison scoring

In Scenario create a session with a common deal or starting layout, table assignments, seat rotation, independent table histories, comparison groups, score orientation, authorised adjustments and release timing. Give each table its own mutable copy. A shared setup must never share live hands or permit viewing another result early.

Run the same deal at two tables with different decisions. Restart one table while the other finishes. Reject an early results request and a duplicate submission. Compare both from the same seat orientation. Correct one result through a permitted ruling and recompute the ranking once without changing either play log. Add a missing result and a tied score. Repair a duplicate assignment before dealing.

## Campaign-scale follow-up

[Kingdom Death: Monster and Aeon Trespass: Odyssey](blank-book-boss-campaigns.md) extend the decision tests through deck-driven boss encounters, expedition losses, settlement and voyage continuity, and a changed rematch. See build rows 6b and 8f.

The [next ten campaign tests](blank-book-campaign-tests.md) extend the queue with tactical card choices, changing maps, mid-round arrivals, base operations and private endings, including the [Nemesis escape test](blank-book-campaign-tests.md#nemesis).

## Exit evidence

For each case keep a record of the edition and rule source, supported play mode, authoring controls, first unresolved decision, linked Rust reader, expected offer, refused request, resulting state, next dependent action, unaffected neighbour and replay comparison. Use the original [cross-family games](blank-book-procedures.md#cross-family-games) as additional regressions.

A decision test closes only that decision. Before claiming end-to-end support for a game, have an independent creator build a complete original project exercising its requirements from setup to final settlement and any next session. Audit the remaining rules of the chosen edition, including exceptions, player counts and optional modes claimed. Capture every external workaround. Leave the game open if a required interaction still relies on hidden edits, an unplanned ruling, an unimplemented device or a missing rule.
