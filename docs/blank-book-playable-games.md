# Blank-book playable games

**Planning only. Blocked until all current [M2 routes](plan.md#m2--port-real-systems-through-the-seated-route) land.** Before starting implementation, record the landed revisions and route evidence against the M2 checklist, including neutrality, installed play and the no-fallback checks. An open route keeps this queue closed. M2.1 combat already has a place in the queue. Keep its detailed combat brief intact.

A creator must be able to start with an empty Studio Book, build any tabletop RPG, board game or card game they can imagine, publish it and play it through to its authored ending. Every creative decision belongs to the author. No code, JSON, internal identifiers, hand-written expressions, catalogue starter or model is required. A player can attempt an action, see what happened and continue after a restart. A refusal changes no gameplay state.

The families below are the next work towards that bar. A finite checklist cannot establish that every game is expressible. Record any rule that still needs an external edit, an untracked table convention or a GM correction as an open design gap, even if every example here passes.

## What was missing

A creator could specify a movement allowance and still have no way to decide who moves first, whether two players can claim the same space, or when the last move ends the game. The same problem appears when a card changes an existing rule, a player proposes an unscripted action, or a campaign carries a secret into the next session.

The [procedure catalogue](blank-book-procedures.md) gives these decisions their own Studio controls, repair cases and seated tests. These are gaps in the blank-book plan. Some have partial implementations, catalogue examples or earlier roadmap requirements. Check those paths before adding anything. Reuse an existing path when it passes the same blank-book proof.

The [published-game stress test](blank-book-stress-test.md) examines 32 decisions. It identifies 22 gaps in the proposed contracts, seven combinations to test with existing proposals and three cases requiring explicit play-mode evidence. The eight new rows below address these findings. They do not certify any complete game.

A [follow-up on Kingdom Death: Monster and Aeon Trespass: Odyssey](blank-book-boss-campaigns.md) adds two campaign-scale proofs in 6b and 8f. Keep both alongside the original 32 decision tests.

The [ten further campaign tests](blank-book-campaign-tests.md) add five full-session briefs for Gloomhaven, Frosthaven, Oathsworn, Tainted Grail and Nemesis, plus five narrower comparisons. Rows 1e, 1f, 4c, 6c, 8g and 8h cover the new decisions.

The [BGG Top 100 review](blank-book-bgg-top-100.md) maps the 26 December 2026 snapshot to 100 decision tests. The six additions are 0e, 1h, 4d, 7b, 7c and 8i. Keep the earlier unranked examples as independent tests.

The [RPGGeek Top 100 review](blank-book-rpggeek-top-100.md) maps the live 28 December 2026 RPG ranking to 100 decision tests and three original playthroughs. Rows 0f, 0g, 5c–5g and 8j add the missing authoring details.

The [BGG Card Game review](blank-book-card-games.md) maps 100 category positions and separately tests eight trading and seven living card games. Rows 0h, 1i–1n and 8k cover the gaps. Run the four playthroughs across these rows.

The [wargame and miniature review](blank-book-wargames.md) adds 100 War Game Rank decisions, three miniature playthroughs and a combined campaign. Rows 1o, 4e–4h, 6e–6h, 7d and 8l extend the queue from muster through return to the strategic map.

## Build order

The order after combat is proposed. Each row delivers playable decisions. Ship the smallest shared capability with its first consumer, then reuse it. The references point to [existing requirements](plan.md), without assigning new acceptance IDs.

| Order | Work to queue | Depends on | First decision to demonstrate | Requirements |
| --- | --- | --- | --- | --- |
| M2.1 | Already queued combat | Current M2 routes | Choose a weapon, spend a combat token and a resource, select a limb, let another seat defend, resolve status on that seat and draw from a shuffled enemy deck. Resume during defence and verify the next draw. | 13–19 |
| 0a | [Setup and turn structure](blank-book-procedures.md#0a-setup-and-turn-structure) | Authored actors, zones and permissions | Configure a three-seat game, take a turn and skip an ineligible seat. | 13–16, 19, 21 |
| 0b | [Rule composition and resolution](blank-book-procedures.md#0b-rule-composition-and-resolution) | Typed values, events and decisions | Resolve a contest, interrupt a result and recompute its consequences. | 13–18 |
| 0c | [Whole decisions and comparisons](blank-book-stress-test.md#0c-whole-decisions-and-comparisons) | Bounded choices and history | Offer only first steps that allow a required completion. | 13–15, 18–20 |
| 0d | [Timing and rule interaction](blank-book-stress-test.md#0d-timing-and-rule-interaction) | Ordered effects and responses | Pay now, choose a target later and resolve forced changes before responses. | 13–15, 17, 19 |
| 0e | [Shared phases and individual timing](blank-book-bgg-top-100.md#0e-shared-phases-and-individual-timing) | Phase selection and responses | Run a shared phase once with two chooser bonuses. | 13–15 |
| 0f | [Dice roles and independent outcomes](blank-book-rpggeek-top-100.md#0f-dice-roles-and-independent-outcomes) | Typed dice and result selection | Keep success fixed and change the consequence by changing which die supplied it. | 13–15, 18 |
| 0g | [Exchanges and negotiated outcomes](blank-book-rpggeek-top-100.md#0g-exchanges-and-negotiated-outcomes) | Opposed checks and interruptions | Escalate a challenge, then settle a compromise after reload. | 13–15, 18, 21 |
| 0h | [Response priority and resolution order](blank-book-card-games.md#0h-response-priority-and-resolution-order) | Triggers, interruptions and pending choices | Restart after one pass. Compare resolving one effect with finishing a chain. | 13–15, 19 |
| 1 | Knowledge pickers and named travel | Authored guards, costs, scoped grants | Learn a fact, see a new route, take it and see arrival change the next choice. | 13–15, 20–21 |
| 1a | [Cards and hidden zones](blank-book-procedures.md#1a-cards-and-hidden-zones) | Setup, ordering, knowledge and costs | Draft, play a trick and determine who leads next. | 13–15, 19, 21 |
| 1b | [Joint decisions and negotiation](blank-book-procedures.md#1b-joint-decisions-and-negotiation) | Private commitments and timing | Resolve simultaneous orders, an auction and a conditional trade. | 13–15, 19, 21 |
| 1c | [Information and authority](blank-book-stress-test.md#1c-information-and-authority) | Role permissions and private views | Control an unseen hand and learn only what a clue reveals. | 13–15, 19, 21 |
| 1d | [Orders, obligations and settlement](blank-book-stress-test.md#1d-orders-obligations-and-settlement) | Commitments, timing and private views | Resolve dependent orders and settle unequal contributions. | 13–15, 19–21 |
| 1e | [Card parts and spatial sequences](blank-book-campaign-tests.md#1e-card-parts-and-spatial-sequences) | Commitments, zones and timing | Choose complementary actions after reveal and resolve slot movement. | 13–15, 19 |
| 1f | [Mixed draws and result origins](blank-book-campaign-tests.md#1f-mixed-draws-and-result-origins) | Dice, stacks and ordered effects | Resolve a mixed attack and distinguish original from bonus results. | 13–15, 18–19 |
| 1g | [Piles and legal transfers](blank-book-solitaire-and-programs.md#1g-piles-and-legal-transfers) | Ordered zones, visible choices and legal continuations | Finish a solo deal, then change which runs can move together. | 13–15, 19, 40 |
| 1h | [Changing offers and action strength](blank-book-bgg-top-100.md#1h-changing-offers-and-action-strength) | Ordered and overlapping slots | Take an action and recompute the remaining offers. | 13–15, 18–19 |
| 1i | [Printings and format legality](blank-book-card-games.md#1i-printings-and-format-legality) | Card definitions and setup | Count equivalent printings across reserves and preserve the registered format. | 13–15, 18 |
| 1j | [Card pools and linked decks](blank-book-card-games.md#1j-card-pools-and-linked-decks) | Format checks, setup and drafting | Lock a scarce copy once and deal a complete linked package. | 13–15, 18–19 |
| 1k | [Card identity across zones](blank-book-card-games.md#1k-card-identity-across-zones) | Pile transfers and targets | Remove and return a borrowed card. Refuse an expired target. | 13–15, 18–19 |
| 1l | [Layered cards and exposed symbols](blank-book-card-games.md#1l-layered-cards-and-exposed-symbols) | Card identity and layout | Expose one symbol and recompute abilities after removing its layer. | 13–15, 18–19 |
| 1m | [Ordered hands and deck cycles](blank-book-card-games.md#1m-ordered-hands-and-deck-cycles) | Pile transfers and private views | Reverse a discard pile and resume a partial draw in order. | 13–15, 18–19 |
| 1n | [Declarations and public evidence](blank-book-card-games.md#1n-declarations-and-public-evidence) | Hidden information and settlement | Vary a private hand without changing a public claim ruling. | 13–15, 19 |
| 1o | [Force lists and deployment](blank-book-wargames.md#1o-force-lists-and-deployment) | Setup and versioned profiles | Lock a legal force and delay one reserve arrival. | 13–15, 19–20 |
| 2 | Node, square and hex movement | Piece control, typed costs and effects | Choose a route to a reachable stop. Change one crossing and review the changed destinations. | 13–15, 19–20 |
| 3 | Sections, tracks and lanes | Explicit crossings and route history | Cross a door or complete a lap under the author's rules. | 15, 19–20 |
| 4 | Measured, modular and layered boards | Measured paths need their own geometry. Modules need instance placement. Layers need typed endpoints. | Move around an obstacle, reveal a connection, enter another layout and return. Prove each separately. | 19–21 |
| 4a | [Placement and spatial consequences](blank-book-procedures.md#4a-placement-and-spatial-consequences) | Board instances, position and control | Place a tile, complete a region and recompute control. | 13–15, 19–20 |
| 4b | [Route awards and constrained manoeuvres](blank-book-stress-test.md#4b-route-awards-and-constrained-manoeuvres) | Board queries and measured movement | Score a branching route and resolve a partial plotted move. | 13–15, 19–20 |
| 4c | [Changing layout and spatial queries](blank-book-campaign-tests.md#4c-changing-layout-and-spatial-queries) | Layout instances, paths and visibility | Withdraw coverage, recompute attack positions and reconnect local grids. | 13–15, 19–21 |
| 4d | [Moving boards and carried pieces](blank-book-bgg-top-100.md#4d-moving-boards-and-carried-pieces) | Layouts and route validation | Rotate a board beneath occupied spaces. | 13–15, 19–20 |
| 4e | [Formations and engagement](blank-book-wargames.md#4e-formations-and-engagement) | Measured paths and spatial checks | Reject disconnected groups and repair coherency after losses. | 13–15, 19–20 |
| 4f | [Model geometry and targeting](blank-book-wargames.md#4f-model-geometry-and-targeting) | Sight, arcs and profiles | Turn a mount and compare individual lines of sight. | 13–15, 19–20 |
| 4g | [Contacts and uncertain positions](blank-book-wargames.md#4g-contacts-and-uncertain-positions) | Seat knowledge and board queries | Narrow a trajectory without revealing a hidden force. | 13–15, 19–20 |
| 4h | [Interrupted movement](blank-book-wargames.md#4h-interrupted-movement) | Paths and reaction windows | Stop in a visible gap and resume only the unused path. | 13–15, 19–20 |
| 5 | Advancement and dialogue | Thresholds, checks, knowledge and choices | Choose a grant. Use it in a conversation that changes a later offer. | 13–16, 18, 21 |
| 5a | [Character and scene procedures](blank-book-procedures.md#5a-character-and-scene-procedures) | Character bindings, outcomes, facts and timing | Create a character, resolve an improvised attempt and carry an injury into another scene. | 13–18, 20–21 |
| 5b | [Fictional triggers, earlier scenes and succession](blank-book-stress-test.md#5b-fictional-triggers-earlier-scenes-and-succession) | Rulings, scenes and character relationships | Resolve preparation in an earlier scene without erasing a present threat. | 13–16, 20–21 |
| 5c | [Relationships and obligations](blank-book-rpggeek-top-100.md#5c-relationships-and-obligations) | Scoped facts, responses and party membership | Spend leverage over one subject and preserve a separate relationship. | 13–16, 21 |
| 5d | [Career paths and advancement records](blank-book-rpggeek-top-100.md#5d-career-paths-and-advancement-records) | Character creation and advancement | Count a difficult failure towards advancement without double-counting a retry. | 13–16, 18 |
| 5e | [Power design and preparation](blank-book-rpggeek-top-100.md#5e-power-design-and-preparation) | Ability definitions and bounded inputs | Prepare two instances, spend one and test a new effect against its limits. | 13–18, 20 |
| 5f | [Shared authorship and scene authority](blank-book-rpggeek-top-100.md#5f-shared-authorship-and-scene-authority) | Authored scenes and seat authority | Insert an earlier event and settle its outcome through the designated participant. | 13–15, 20–21, 23 |
| 5g | [Investigations and oracles](blank-book-rpggeek-top-100.md#5g-investigations-and-oracles) | Knowledge, agreed contributions and checks | Resolve a player theory and use the conclusion in a later offer. | 13–15, 18, 20–21 |
| 6 | Clocks, lookup tables and climate | Timing, draws and scoped modifiers | Advance a clock, resolve weather and see a later crossing change price. | 15, 18, 20 |
| 6a | [Opposition and living systems](blank-book-procedures.md#6a-opposition-and-living-systems) | Triggers, clocks, selectors and uncertainty | Resolve an opponent turn without a model or a human opponent. | 13–15, 18–21 |
| 6b | [Boss encounters](blank-book-boss-campaigns.md#6b-boss-encounters) | M2.1, timing, board movement and automated opposition | Change a wound from removing a behaviour to escalating two decks. Resume mid-attack. | 13–20 |
| 6c | [Live initiative and encounter transitions](blank-book-campaign-tests.md#6c-live-initiative-and-encounter-transitions) | Timing, movement and boss instructions | Reveal figures mid-round and resolve simultaneous breaks once. | 13–15, 19–21 |
| 6d | [Persistent command sequences](blank-book-solitaire-and-programs.md#6d-persistent-command-sequences) | Drafts, ordered slots, collisions and initiative | Damage a programmed slot, execute it, repair it and resume next round. | 13–15, 19–20, 40 |
| 6e | [Command and activation](blank-book-wargames.md#6e-command-and-activation) | Turn order, costs and spatial queries | Cut a command link and recompute eligible activations. | 13–15, 19–20 |
| 6f | [Attack groups and loss allocation](blank-book-wargames.md#6f-attack-groups-and-loss-allocation) | M2.1, timing and group targets | Compare discarded excess with pooled damage. | 13–15, 19–20 |
| 6g | [Combat results and retreat](blank-book-wargames.md#6g-combat-results-and-retreat) | Tables, control and movement | Block the retreat after a loss and resolve the fallback. | 13–15, 19–20 |
| 6h | [Component damage and heat](blank-book-wargames.md#6h-component-damage-and-heat) | M2.1, clocks and location tables | Transfer damage and check next-turn heat penalties. | 13–15, 19–20 |
| 7 | Equip, stow, markets and in-game shops | Instance ownership, zones and transfers | Buy the last item, ready it and lose its action on stowing it. | 14, 16–17, 19–21 |
| 7a | [Production and economies](blank-book-procedures.md#7a-production-and-economies) | Zones, transfers, timing and control | Run production and upkeep when supply cannot meet demand. | 13–15, 17, 19–20 |
| 7b | [Resource routing and settlement](blank-book-bgg-top-100.md#7b-resource-routing-and-settlement) | Transfers and spatial queries | Exhaust a supplier and reprice the next unit. | 13–15, 19–20 |
| 7c | [Worker assignments and availability](blank-book-bgg-top-100.md#7c-worker-assignments-and-availability) | Assignments, capacity and timing | Displace a qualified worker and resolve the owner’s response. | 13–17, 19 |
| 7d | [Supply and mobilisation](blank-book-wargames.md#7d-supply-and-mobilisation) | Routing, control and scheduled arrivals | Cut supply and rebuild from the correct pool. | 13–15, 19–20 |
| 8 | Rest, stealth and crafting | Timing, visibility, checks, inventory and transfers | Choose between spending time, risking discovery or consuming scarce supplies. | 13–21 |
| 8a | [Time, physical play and communication](blank-book-procedures.md#8a-time-physical-play-and-communication) | Input authority, visibility and timing | Resolve a timed challenge and a disputed observation. | 13–15, 21 |
| 8b | [Scoring, endings and campaigns](blank-book-procedures.md#8b-scoring-endings-and-campaigns) | Events, history, knowledge and grants | Finish a tied round, settle a match and carry selected state into a new scenario. | 13–16, 19–21 |
| 8c | [Player and facilitator controls](blank-book-procedures.md#8c-player-and-facilitator-controls) | All decisions as they land | Finish every required prompt using only the published seat controls. | 23, 40, 42, 48–49 |
| 8d | [Persistent creative and physical play](blank-book-stress-test.md#8d-persistent-creative-and-physical-play) | Seat controls and physical inputs | Resume a shared map or a suspended physical challenge. | 15, 19–21, 40, 42 |
| 8e | [Linked tables and comparison scoring](blank-book-stress-test.md#8e-linked-tables-and-comparison-scoring) | Isolated campaigns and settlement | Compare two tables playing one deal without leaking results. | 14–15, 19, 21, 40, 42 |
| 8f | [Expedition and campaign continuity](blank-book-boss-campaigns.md#8f-expedition-and-campaign-continuity) | Boss encounters, base development and campaign carryover | Return from a failed expedition, replace a participant and face a changed opponent. | 13–21, 40, 42 |
| 8g | [Campaign operations and discovery](blank-book-campaign-tests.md#8g-campaign-operations-and-discovery) | Base development, supplies and calendars | Skip a return, repair a facility and discover a concealed recipe. | 13–15, 17, 19–21 |
| 8h | [Hidden hazards and individual endings](blank-book-campaign-tests.md#8h-hidden-hazards-and-individual-endings) | Seat knowledge, encounters and settlement | Evacuate before the ending and resolve private survival checks later. | 13–15, 19–21 |
| 8i | [Playable configurations and modules](blank-book-bgg-top-100.md#8i-playable-configurations-and-modules) | Setup, campaigns and publication | Repair an incomplete module selection before dealing. | 13, 19–21, 23, 42 |
| 8j | [Identity and memory across sessions](blank-book-rpggeek-top-100.md#8j-identity-and-memory-across-sessions) | Identity, knowledge, equipment and campaign carryover | Restore an earlier identity without granting later knowledge. | 16–17, 20–21, 42 |
| 8k | [Deck changes between games](blank-book-card-games.md#8k-deck-changes-between-games) | Registered lists and campaign carryover | Upgrade one copy, settle once and inspect the following setup. | 18–21, 42 |
| 8l | [Linked battles across scales](blank-book-wargames.md#8l-linked-battles-across-scales) | Campaign transitions and force lists | Return survivors once to the originating operation. | 16–17, 20–21, 42 |
| 9 | Complete original games | All relevant decisions above | Finish an RPG, a board game and a card game created from three empty Books. | 13–21, 23, 24, 50 |

Lettered rows are additional work in the proposed sequence. M2.1 remains first. Ship each necessary player control with its procedure. Row 8c checks the assembled surfaces. Bring forward a dependency with its first consumer if needed.

Every row also needs Book integration (23), the [neutrality contract](tdd-v1.3-m2-neutrality.md) and the [seated proof](#seated-proof). Each individual family and board form has its own evidence, even when shipped together. A later dependency in a combined example can be replaced for the first proof by a simpler authored consumer. Keep the combined example open until it runs.

## What the author does

1. **Book** — Write a rule and link it to a new or existing procedure. Keep guidance distinct from executable links. Show where the link leads and return to the same paragraph after editing.
2. **World, Scenario, Characters, Kit or Table Designer** — Define the things in play, who controls them, starting state and visibility. Choose them by readable name and context. Two objects with the same name must be distinguishable without exposing keys.
3. **Engine values** — Choose a subject, type, initial value or sheet source, bounds and access. Distinguish zero, missing, seed once and read at use. Show the actual rules that read or change each value.
4. **Engine** — Build an ordered procedure from pickers. Choose who may act, when, on what, under which conditions, what to pay, what to resolve and who receives each outcome. Group conditions with All, Any and None. Select typed operands, comparisons, arithmetic, rounding and limits from controls. Show units and the evaluated example alongside the rule. Offer only compatible bindings.
5. **Overview and Review** — Follow a dependency in either direction. Rename without breaking a link. Copy with an explicit choice of shared or independent references. Delete a dependency, follow the issue to its field, replace it or undo. Save drafts including the focused edit. Reopen with unresolved issues intact. Block publication until repaired.
6. **Try It** — Pick a starting state and seat, inspect legal choices, run a success and a refusal, rewind the rehearsal and change one rule. Compare the affected offers and outcomes. Keep private diagnostics in author tools. Rehearsal never writes to the campaign or back into the template.
7. **Publish and play** — Save, close, reopen, publish, install and start from the installed copy. The player sees the choices appropriate to their seat, commits one and sees the resulting cost, effect and next decision. Preserve existing campaign pins when publishing edits.

Use the [Studio layouts](../design/DESIGN.md) and [shared controls](../design/system/system.json). Keep the selected object in the inspector. Provide searchable reference pickers, ordered steps, visible save status, a keyboard route and a list or coordinate editor for every canvas operation. For an empty collection offer creation in context and return with the new object selected.

### Shared execution boundary

- Studio saves typed references and authored order. Rust validates type, scope, permissions, units, bounds, missing consumers, incompatible targets and unbounded trigger cycles. A bad link keeps the editing index and issue path, suppresses the executable plan and offers a repair. Changing executable data invalidates affected proof and produces a new versioned plan. Presentation edits preserve mechanical identity.
- Rust offers and `apply_command` use the same predicates. Recheck the seat, current phase, source, target, availability and costs on submission and resume. Never trust client prices, coordinates claimed as reachable, grant recipients, route totals or roll outcomes. Use the same resolution in rehearsal and live play.
- Resolve linked writes in authored order or in declared simultaneous batches in a tentative state. Publish the complete change atomically. A legal failed check can spend resources and cause authored consequences. A refusal cannot. A legal decision to pay for declining an offer is a committed action. Refusing a later command cannot undo earlier committed actions. A pending choice records the exact continuation, authorised responder and resolved draws. Reopening cannot reroll, charge again or skip the response.
- Persist command identity, receipt, replay entry, randomness and campaign together. Duplicate requests return the stored outcome, including a refusal. A changed payload with the same identity conflicts. A new attempt after repair uses a new identity. Separate audit records from gameplay state.
- Keep the host to transport and persistence. Follow the [ownership ledger](ownership.md) for existing callers and legacy pins. Record each transfer and removal proof when implemented. No Python gameplay fallback, name matching or template dependency.

## Knowledge and named travel

**First blank-book walkthrough.** In World create three places, a fact and an entry in the journal. In Scenario give one seat a way to learn the fact and bind an aim to it. In Engine give that traveller three points. Connect the first place to the second by two named routes and the second to the third by a one-way passage. Choose direction, requirement, payer, price and arrival effects separately for each connection.

| Author edit | Seated observation |
| --- | --- |
| Pick the fact, recipient and disclosure on a grant. Pick On learning a fact and that fact for the journal. Pick the same fact for the aim requirement. | Before learning, neither entry nor aim is visible. Learning reveals both to the recipient. Another seat and a spectator learn nothing. A second fact can change aim wording independently. |
| Set the public route to cost three and the restricted route to cost one and require the fact. Pick an arrival effect that enables the passage. | Before learning, only the public route is usable. After learning, both reach the same place at distinct prices. Take the cheaper route. Two points remain and the passage opens once. |
| Charge two for the onward passage. Remove the reverse connection. | Arrive at the third place with zero. Refuse reverse travel and a forged direct trip from the first place. A retry cannot repeat arrival. |
| Change the cheaper route price to four in a new publication. Retarget the journal to another fact in a separate run. | At the original starting balance only the public route is affordable after learning. In the separate run the aim still appears while the journal stays locked. The existing save keeps its earlier rules. |

Use trigger-specific pickers for people, places, items, features, enemies and facts wherever supported. Test each trigger against the matching event and a different event. A dangling destination must lead back to the connection's destination picker. A missing fact must identify every affected grant, journal entry, aim and guard. Moving place cards around the Scenario canvas changes no travel rule.

## Board movement

A place answers where a traveller is in the world. A board position answers where a particular piece stands on a particular layout instance. Moving a piece between sections need not move its owner between places. Bind the two explicitly when a transition should do both. Setting a starting position or moving a token as GM cannot satisfy a seated movement test.

### Author and play a move

1. In Table Designer create a layout, label its locations and crossings, set scale where needed and inspect neighbours. In Scenario place instances and pieces, assign control and choose what each seat can see. Camera position, decoration and zoom have no mechanical effect.
2. In Engine bind a movement procedure to eligible pieces. Choose allowance source and refresh timing, distance and price, legal entry, passage and stopping, occupancy, footprint, direction, boundary rules and ordered crossing, arrival and stop effects. Allow a piece to pass through a location where it cannot stop when authored. Show which rule blocks a test route.
3. At the table select a controlled piece. Show legal destinations with cost and remaining allowance in a list and on the board. For continuous movement show a range guide and validate the precise candidate path. Let the player add, inspect, reorder and remove waypoints before committing. Preview spends nothing.
4. Preserve different routes to the same destination when cost, risk, reveals or effects differ. Show the chosen crossings and visible consequences. On submit Rust validates the entire selected path in order against the current board, including effects of earlier steps. Never silently substitute a cheaper route. A late illegal step rolls back the whole submitted move. An authored collision that resolves a legal manoeuvre at a partial pose is a distinct successful outcome.
5. When an authored reveal or reaction stops movement, show that boundary before committing any further choice. Persist the permitted pending state and recheck on resume. An unexplored continuation must not disclose a hidden tile. Use an explicit explore action at a visible frontier when the rules allow it.

### Eight independent proofs

All numbers below are values entered by the test author. Repeat each row from a blank Book, including repair, changed rule, unrelated piece and the full seated proof.

| Layout | What to author and repair | Decisive play test |
| --- | --- | --- |
| Node | Add points and explicit links. Repair a link with a missing endpoint. | Put B next to A on screen and C far away. Link only A to C. With one step only C is reachable. Add A to B and B appears. Reverse that link and refuse A to B. Moving the drawing alone does nothing. |
| Square | Paint cells, cost, walls and occupancy. Choose diagonals and whether either or both adjacent orthogonal passages must be clear. Repair a wall pointing outside its cell edge. | From the centre of an empty three-by-three grid with one step and unit prices, count four destinations, then eight with diagonals. Require both passages clear. A north wall removes north and both northern diagonals. Replace the wall with a blocking occupant and repeat. Refuse a corner cut even when its destination is empty. |
| Hex | Define six shared sides, terrain entry prices and directional or shared edge rules. Repair contradictory prices for the same undirected edge. | On a straight three-hex strip with two points, reach the far end at unit cost. Raise the first crossing to two and only the middle remains. Block it and neither remains. Check the reverse side and repeat with a terrain surcharge. |
| Sectional | Draw irregular sections inside rooms. Assign a piece to a section. Add explicit crossings and per-section permissions. Repair an entrance left on a removed section. | Two sections share a room. Touching outlines grant no passage. Add a door, allow passing through the second section but forbid stopping there. Reach a third through it. Change the stop rule and the second becomes selectable. Close the door and both disappear. |
| Track and lane | Offer editable ordered, branching and looping presets. Pick forward links, permitted lane changes, finish boundary and counting direction. Repair a deleted branch destination. | Choose a fork, change lane at the permitted junction and cross the designated boundary. Count one lap. Stopping on the line, retry and reload add none. Refuse reverse and off-junction changes. Move the junction and compare offers. Test a second legitimate circuit. |
| Freeform measured | Set physical units, scale, precision, footprint, obstacles, contact policy and path measure. Repair zero scale or an invalid outline. | With six units, move from (0, 0) to (3, 4) for five. Reload at exactly (3, 4) with one left. Compare an exact-range move and one precision step beyond. Block a path whose endpoints are clear but swept footprint clips an obstacle. Narrow the footprint and retest. Charge the full detour via waypoints. |
| Modular | Define tile faces, ports, allowed orientations, placement, reveal and activation conditions. Repair mismatched ports. | Place two copies of one tile. Rotate one so a port pairs. Keep it concealed. Compare with a different hidden face before reveal. Reveal activates only the matching crossing. Reload preserves instances, orientation, visibility and offers. Change the activation condition and test placement alone. |
| Mixed or layered | Bind named endpoints across layout instances, entry conditions, cost, return policy and allowance conversion. Repair a portal with a missing landing. | Enter a sectional dungeon from a hex through stairs. Save inside, reopen, return to the correct hex. Repeat through a second entrance into an identical dungeon copy. Change one exit to one-way and refuse the return there alone. Test an occupied landing and a portal between levels. |

### Rust movement design decisions to settle in the first consuming change

- **Discrete routes.** Compile cells, sections, points and track stops to locations with traversals. Keep square corner checks, hex sides and authored connectors explicit. Generate active neighbours from the current instance and reveal state. For simple non-negative prices use bounded cost search. For path-dependent rules retain distinct states for affected balances, triggers, direction, lap progress and visited crossings. A cheapest arrival alone can discard a legal continuation. Test against exhaustive small boards.
- **Termination.** Require a finite authored bound for repeatable free or rewarding cycles. Detect equivalent revisits. If an independent safety budget is reached, report that evaluation could not complete, suppress partial results and refuse without spending. Never present a truncated destination list as complete.
- **Measurement.** Pin world units, fixed precision, distance metric, rounding point and contact policy. Store exact accepted world coordinates, orientation and remaining allowance. Test swept geometry along every segment and turn, including tangency, narrow gaps and rotated footprints. Pin deterministic arithmetic across platforms. Reject unsupported shapes with a repair before publishing.
- **Privacy.** Compare two boards differing only in concealed information. Before authorised discovery, the seat must see equivalent offers, prices, highlights, counts, reasons, history and reconnect views. Avoid hidden blockers becoming a probe. Require an authored discovery boundary or another safe resolution where exact previews would reveal secrets. Explain the conflict in Review.
- **Persistence.** Pin static definitions. Save instance identities, transforms, active links or their deterministic inputs, per-seat reveals, piece position and facing, remaining budgets, lap and trigger progress, return bindings and pending decisions. Rebuild derived reachability after loading. Test an intervening occupant, a changed controller and a closed portal between preview and commit.

## Remaining procedure families

Each row is an independently playable change. In each case break the indicated binding, repair it with a picker, then prove both a changed parameter and an unaffected neighbour. The examples are author choices. Studio must also support different values, names, recipients and consequences.

| Family | Structured authoring and repair | Play, refusal and downstream proof |
| --- | --- | --- |
| Levelling | In Characters bind a progress source, ordered thresholds, crossing direction, repeat policy and automatic or chosen grants. Resolve ambiguous threshold order and missing grant targets. | Move from two to seven across thresholds three and six. Grant an action and choose a capacity increase. Reload during the choice. Refuse a second claim. Move six to eight and only the first grant fires. Test a fall and recross under each authored repeat policy. |
| Dialogue | In World choose speaker, eligible listeners, topics, prerequisites, authored lines, check, outcome links, facts and end or return points. Repair a broken reply link. | A pass opens a follow-up for the listener. A miss plays the authored alternative. Refuse an unavailable topic or absent speaker. Change the difficulty with the same draw and observe the changed branch. Keep another listener's knowledge private. |
| Clocks | In Engine values choose scope, segments, increment source, threshold effects, overflow and reset. Repair a self-trigger without a bound. | Advance from three to five across four. Fire the linked effect once and observe the chosen carry or cap. Refuse an unauthorised tick. Change the threshold to six and the dependent action stays closed. |
| Lookup tables | Pick an input or instrument, typed ranges or weighted rows, tie and uncovered-value handling, result type and consumer. Resolve accidental overlap or a missing result. | Test both ends of a range and the next row. Feed the result into a later price. Change one row and only matching requests change. Refuse an invalid input without consuming a draw. Retry a random lookup and compare the next draw. |
| Climate | In World bind a region, source, duration, stacking order, affected checks or costs and expiry event. Repair incompatible units. | Apply a local surcharge of two to a one-point route. With two points refuse travel. Expiry restores the offer. Change duration by one turn and verify timing in both regions. |
| Equip | In Kit choose instance, allowed slots, capacity, requirements, swap policy and granted actions. Repair a removed slot. | Ready one of two identical instances. Only that instance grants its action. Refuse a conflicting equip. Change capacity and retry as a fresh request. |
| Stow | Pick source slot, destination zone, capacity and revocation timing. Repair an incompatible destination. | A full pack refuses stowing and keeps the ability. Free space, stow and lose that grant. A second independent source of the ability still works. Change the destination and inspect both zones. |
| Markets | Choose supply, visible lots, pricing source, currency, refresh event and purchase or sale rules. Repair a price in the wrong unit. | Two seats request the last lot. Only one pays and receives it. Refuse the stale purchase. Alter the refresh event and verify when the next lot appears. |
| In-game shops | In Scenario bind a vendor, place, access window, stock source and allowed transactions. Repair a missing vendor. Keep game balances separate from platform commerce. | Shop while present, then leave and refuse a stale sale. Reopen after a restart with the same stock and proceeds. Change access for one vendor without changing another using the same market. |
| Rest | Pick duration, eligible location, payment, interruption windows, recovery targets and limits. Repair a missing time source. | Recover only the selected track up to its cap. Refuse rest without supplies. Resume an interruption and apply the authored partial or cancelled outcome. Change duration and inspect the next timed event. |
| Stealth | Choose acting piece, observers, detection check, concealment scope, expiry and reveal events. Repair an observer rule with no permitted subject. | One observer detects the piece and another cannot target it. Refuse a fabricated target without disclosing the piece. Change the reveal event and compare the two seats after reconnect. |
| Crafting | Bind recipe inputs, alternatives, tools, station, duration, check, consumption timing and outputs. Repair a removed ingredient or invalid quantity. | Reserve distinct eligible instances, refuse double use or missing tools, then complete once. A legal miss follows its authored loss rule. Change yield and verify inventory and a downstream recipe. Test a full output zone without partial loss. |

### Composition tests

Run these after the individual proofs. Use the same saved projects through linked decisions so reinitialising a fixture cannot hide a broken dependency.

- **RPG.** A conversation grants a private fact. A journal entry and aim appear. Travel becomes available. Arrival advances a clock that selects climate from a table. Rest changes time, equipment changes a check, and progression opens a new topic. Finish an authored objective and verify what each seat remembers.
- **Board game.** Start with setup and turn order. Spend movement, expose a module, enter a second layout and resolve an arrival reaction. Reload during the response. Return, score and finish under an authored end condition. Verify a stale move cannot alter the score.
- **Card game.** Build decks and private hands, shuffle, draw, buy, play, respond, discard, recycle and score. Protect simultaneous hidden choices through reconnect until the authored reveal. Resolve an empty supply, a tie and the final legal action. Compare the next draw and every seat's visible history on replay.

For each game create the setup, seat limits, turn or simultaneous decision windows, legal actions, passing, end conditions, tie handling and final presentation in Studio. Test solo and shared play where the authored game permits them. Play with no model. Remove the authoring template if any was saved and repeat from the installed publication. Record any missing building block against its own consumer. Never close a whole game on the strength of an isolated procedure.

Run the [additional cross-family games](blank-book-procedures.md#cross-family-games) alongside these three. Keep a separate result for every procedure they exercise. A complete game demonstrates composition while individual tests isolate the rule that caused each outcome.

## Seated proof

Keep one evidence record per family, layout and composition. Include the source revision, blank project recording, saved Book, published version, installed runtime, seat setup, deterministic inputs, expected and observed changes, command receipts, reload and replay comparisons, captures and remaining gaps. Protect private evidence. Use the [review checklist](quality/review.md) and [PR template](../.github/PULL_REQUEST_TEMPLATE.md).

1. **Discover and author.** From a blank Book find the controls, build the rule, inspect its readers and change, remove and restore a binding. Exercise keyboard and pointer paths. No fixture injection or file edits to complete setup.
2. **Validate and recover.** Save a broken draft, reopen, confirm publication is blocked, follow the diagnostic and repair it. Undo and redo. Save with focus still in the last edit. Reopen and compare values, order and links. Compile, publish and install.
3. **Establish authority.** Disable Python gameplay evaluation before the first seated offer. Assert the Rust pin, compare Try It and live outcomes before redaction, then compare each authorised view. With the Rust executor unavailable require an explicit failure. See the [existing independent tests](ownership.md#what-the-independent-test-proves).
4. **Play and connect.** Capture the exact offered choices, play at a boundary, inspect payment and effects and exercise the next dependent rule. Compare an unrelated piece, seat or value. For chance or checks record success and miss separately.
5. **Refuse and retry.** Submit blocked, unaffordable, stale, fabricated and wrong-seat requests directly as well as through the UI where reachable. Compare positions, balances, facts, inventory, triggers, pending choices, random stream and gameplay history before and after. Only refusal bookkeeping may differ. Retry success and refusal, conflict on changed payload, then repair the cause and make a fresh attempt.
6. **Restart and replay.** Inject a failed save and recover the last commit. Restart mid-choice where supported and after resolution. Compare offers, visible and hidden state, effects, history and the next random result with uninterrupted play and replay from the same pin.
7. **Prove neutrality.** Republish after changing one executable parameter at a time. Show its reader, changed decision and unchanged neighbour. Rename labels, remap keys, reuse labels and keys in an unrelated project and remove a required binding. Compare behaviour under the mapping and show the repair. Reopen the old campaign against its original pin.
8. **Review and record.** Capture and inspect Rune screens at normal and narrow widths, including empty and invalid states. Check browser journeys, keyboard access and axe where visible. Document the author and player paths. Record automated results, independent review and limitations against the [definition of done](../.cursor/rules/01-definition-of-done.mdc). Run the repository milestone gate before claiming green. This plan supplies no implementation evidence.
