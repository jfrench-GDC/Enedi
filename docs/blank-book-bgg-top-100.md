# Blank-book review of the BGG Top 100

**26 December 2026, 09:00 UTC.** This is the overall [BoardGameGeek rank](https://boardgamegeek.com/browse/boardgame) as recorded in the [weekly snapshot](https://t.me/bggtop100/408) on the [BGG Top 100 archive](https://t.me/s/bggtop100). The live BGG table was inaccessible during review. Rank here measures overall standing, distinct from most plays, most ratings or the Hotness list. Preserve the date, rank and edition when comparing future snapshots.

**Scope.** One proposed Studio-to-table test per ranked entry. The 100 entries overlap the earlier 49 comparisons. Keep separate editions and products even where a rule can be shared. These tests are design probes, not evidence that the games run. The title links point to rules, publisher material or reference aids for the mechanic. Some cover a related printing. Confirm the exact edition and its exceptions before signing off a game.

**Finding.** 57 tests have a plausible route in the [existing build queue](blank-book-playable-games.md#build-order). The other 43 depend on the six extensions below. Assigning each case one primary row keeps the count reproducible. A case can still depend on other rows. No completion status changes. The queue is open, and the [plan](plan.md#m9-to-m23--after-the-port) gives each row a milestone.

## Build extensions

| Queue | Scope | Ranks to rerun |
| --- | --- | --- |
| 0e | [Shared phases and individual timing](#0e-shared-phases-and-individual-timing) | 7, 40, 41, 48, 58, 71, 92, 94 |
| 1h | [Changing offers and action strength](#1h-changing-offers-and-action-strength) | 2, 24, 64, 67, 72, 84 |
| 4d | [Moving boards and carried pieces](#4d-moving-boards-and-carried-pieces) | 14, 77, 99 |
| 7b | [Resource routing and settlement](#7b-resource-routing-and-settlement) | 1, 19, 21, 23, 36, 39, 51, 54, 62, 75, 76, 78 |
| 7c | [Worker assignments and availability](#7c-worker-assignments-and-availability) | 35, 42, 68, 79, 83, 86, 87, 90, 96 |
| 8i | [Playable configurations and modules](#8i-playable-configurations-and-modules) | 12, 80, 89, 93, 100 |

### 0e Shared phases and individual timing

In Engine let a phase be selected by one or more seats, initiated by a role or triggered by an event. Set its participant list, order, duplicate policy, chooser benefits and which responses survive a pass. Store each seat's phase separately from the table clock. Show the next actor and why in Try It.

Two seats choose production and one chooses trade. Run production once with two chooser bonuses. Resume trade after reloading mid-response. In a second project advance one player to the next season while another continues. Reject an ambiguous phase with no advancement rule. Check an already passed seat can still take a permitted secondary action.

### 1h Changing offers and action strength

In Table Designer define ordered slots, overlapping covers, linked offers, grouped dice and accumulated supplies. Pick what the player can take, the moment to measure strength, which exceptions break a pair and how gaps refill. Bind a slot benefit separately from its occupant. Show the before and after order.

Take the fourth action from five positions, read strength four and shift it to the first position. The old third becomes fourth. Contrast a die group measured after removal. A card under two covers stays blocked when only one leaves. Repair a circular cover relation. A stale slot selection cannot silently select the next occupant.

### 4d Moving boards and carried pieces

Author local anchors and occupied spaces in Table Designer. Choose which parts rotate together, which stay fixed, when to recompute legal connections and which events fire on realignment. For distribution along a route bind the carried group, choice of drop, revisit rules and final matching condition. Allow keyboard selection of the entire path.

Rotate a worker under a new action without changing its local position. Rotate an adjacent layer and compare reachable neighbours. In a separate distribution test refuse an invalid last drop with no pieces left behind. Repair missing anchors and replay with identical alignment. Existing pawn movement alone cannot prove a moving board.

### 7b Resource routing and settlement

In Engine values bind the source, destination, eligible owners, network requirement, distance metric and tie policy per resource. Pick exhaustion, fallback, transfers to third parties, replenishment and the exact point to update price. Support both finite circulating stock and external supply. Inspect the actual payment route and balances.

**First build.** Put one unit at the nearest supplier, two farther away and a separate resource next door. Buy two over a connected network. Deplete the first, take one from the second and leave the unrelated resource untouched. Block a link before submission. Refuse without partial payment when no fallback exists. Then enable a priced fallback and compare the next offer.

Next send a unit through another seat's conduit, pay the toll once, produce and deliver the same unit downstream. Check conservation across a restart. Separately resolve demand in authored order, recomputing competing offers as stock depletes. Reject an unspecified supply tie or an unbounded routing cycle.

### 7c Worker assignments and availability

In Characters, Kit and Table Designer bind a named worker or interchangeable pool to qualifications, job slots, service queues, supervision, fatigue and return timing. Allow a displaced owner's response at a chosen boundary. Distinguish the worker, its owner, its controller and the job's beneficiary.

Train one of two identical workers, commit that worker to a specialist job, then displace them. Reconnect during the owner's response. Refuse a second assignment until release. Move the recovery boundary and compare the next round. Review must expose an unreachable qualification or a missing return destination.

### 8i Playable configurations and modules

In Scenario declare required component groups, compatible alternatives, quantities, supported seat counts, tutorial unlocks and rule variants. Show editors which missing piece blocks a playable setup. Validate the chosen combination before dealing. Bind each external facilitator step to an authored prompt, scenario operation or supported interaction. Leave a missing puzzle or app-dependent decision open.

Try a core-only setup missing its scenario. Repair with a compatible module. Switch player count and check supply. Publish two configurations and reopen both pins without silently substituting a new edition. Remove an optional module and verify its extra grants disappear only from the new configuration.

## Ranked test register

Read each row as a test to author in an original blank Book. The linked title identifies the reference. The queue column names the primary procedure. The six new sections above apply to rows marked **Extend**. **Combine** requires an actual test of the existing proposals.

| Rank | Game and year | Queue | Proposed decisive test |
| ---: | --- | --- | --- |
| 1 | [Brass: Birmingham](https://www.boardgamesbot.com/assets/games-library/brass-birmingham/manual_eng.pdf) (2018) | 7b Extend | Exhaust the closest eligible coal source mid-build. Recompute the next supplier. Iron follows a different sourcing rule. |
| 2 | [Ark Nova](https://capstone-games.com/wp-content/uploads/2021/10/Ark-Nova-Rulebook.pdf) (2021) | 1h Extend | Use a strong action, slide it back to the weakest slot and verify the displaced choices become stronger. |
| 3 | [Pandemic Legacy: Season 1](https://cdn.1j1ju.com/medias/e6/fc/aa-pandemic-legacy-season-1-rulebook.pdf) (2015) | 8f Combine | Change the funding allowance after a result and rebuild the next setup with the right number of event cards. |
| 4 | [Dune: Imperium – Uprising](https://www.orderofgamers.com/downloads/DuneImperiumUprising_v1.1.pdf) (2023) | 0b Combine | Award a doubled conflict reward once with two qualifying allies present. Keep an unrelated reward unchanged. |
| 5 | [Gloomhaven](https://centexboardgameminiatures.org/wp-content/uploads/2021/07/gloomhaven-rulebook.pdf) (2017) | 6c Combine | Reveal a room mid-move. Insert overdue enemies without activating their existing allies twice. |
| 6 | [Dune: Imperium](https://www.direwolfdigital.com/assets/dune/DUNE_IMPERIUM_Rules_2020_10_26.pdf) (2020) | 1e Combine | Commit a card to an agent. Its reveal benefit cannot also be counted from hand. |
| 7 | [Twilight Imperium: Fourth Edition](https://www.orderofgamers.com/downloads/TwilightImperium4thEd_v1.pdf) (2017) | 0e Extend | Pass on further turns and still receive an eligible secondary response when another player acts. |
| 8 | [War of the Ring: Second Edition](https://rules.dized.com/game/QyWMz3nySiqXu-1OHZ9PIg/mfWxqqYQQnCrTBmqIZ7AFQ/hunting-the-fellowship) (2011) | 1d Combine | Reserve dice for a hunt. Add eligible rolled results and check the resulting pursuit without spending a die twice. |
| 9 | [Terraforming Mars](https://board-game-rules.com/wp-content/uploads/2025/01/terraforming-mars_Official-Rules.pdf) (2016) | 8b Combine | Cap a global parameter. Reaching the final threshold starts the correct end window without scoring excess steps. |
| 10 | [Star Wars: Rebellion](https://www.fgbradleys.com/wp-content/uploads/rules/StarWarsRebellionrules.pdf) (2016) | 1c Combine | Deduce hidden base candidates from probes. Moving the base must update the eligible pool without exposing the choice. |
| 11 | [Spirit Island](https://querki.net/raw/darker/spirit-island-faq/Targeting) (2017) | 0d Combine | Pay for a slow effect now. Select its target only at activation after the board has changed. |
| 12 | [Gloomhaven: Jaws of the Lion](https://cdn.1j1ju.com/medias/c1/6f/d7-gloomhaven-jaws-of-the-lion-rulebook.pdf) (2020) | 8i Extend | Introduce an action in a later tutorial scenario. Keep earlier introductory choices valid when reopened. |
| 13 | [Gaia Project](https://www.feuerland-spiele.de/fileadmin/game/Gaia_Project/GAIA_PROJECT_EN_rules_Web.pdf) (2017) | 4a Combine | Build a federation from eligible structures and connectors. Refuse counting the same contribution twice. |
| 14 | [SETI: Search for Extraterrestrial Intelligence](https://meepletron-storage.s3.us-east-2.amazonaws.com/resources/seti-search-for-extraterrestrial-intelligence-rulebook.pdf) (2024) | 4d Extend | Rotate a solar-system layer. Recompute adjacency for objects on different layers while keeping attached pieces aligned. |
| 15 | [Slay the Spire: The Board Game](https://board-game-rules.com/wp-content/uploads/2025/01/slay-the-spire-the-board-game_Official-Rules.pdf) (2024) | 1a Combine | Upgrade one physical card. The next shuffle must retain its upgraded face without upgrading a duplicate. |
| 16 | [The Castles of Burgundy](https://alwaysboardgames.com/wp-content/uploads/2026/11/TheCastlesofBurgundySE-Rulebook-Eng-1.pdf) (2011) | 0b Combine | Spend workers to adjust a die across its wrap boundary. Preview the cost and reject insufficient payment. |
| 17 | [Twilight Struggle](https://www.gmtgames.com/living_rules/TS_Rules_Deluxe.pdf) (2005) | 0d Combine | Play for operations and give the opponent their triggered event in the chosen permitted order. |
| 18 | [The Lord of the Rings: Duel for Middle-earth](https://nastol.io/storage/games/files/the_lord_of_the_rings_duel_for_middle_earth/933225/7DUME_EN01_Rules.pdf) (2024) | 1a Combine | Use an earlier chain symbol to waive a later card cost. Remove the symbol and compare the price. |
| 19 | [Through the Ages: A New Story of Civilization](https://board-game-rules.com/wp-content/uploads/2025/01/through-the-ages-a-new-story-of-civilization_Official-Rules.pdf) (2015) | 7b Extend | Compute corruption after production-state changes. Exhaust the first payment pool and apply the specified fallback. |
| 20 | [Frosthaven](https://board-game-rules.com/wp-content/uploads/2025/01/frosthaven_Official-Rules.pdf) (2022) | 8g Combine | Bypass an outpost visit on a forced link. Resolve the calendar only on the actual return. |
| 21 | [Brass: Lancashire](https://cdn.1j1ju.com/medias/0d/25/6d-brass-lancashire-rulebook.pdf) (2007) | 7b Extend | Replace an eligible industry. Retire the replaced supply and recompute availability under this edition’s restrictions. |
| 22 | [Great Western Trail](https://www.fgbradleys.com/wp-content/uploads/rules/Great%20Western%20Trail%20-%20rules.pdf) (2016) | 4b Combine | Choose a path past a toll or hazard. Charge only crossed spaces and update the next stopping options. |
| 23 | [Eclipse: Second Dawn for the Galaxy](https://rules.dized.com/game/dS7ANw3JR-O-HIg-7k5qVA/jCnroVTdSvSW_Gdg9VB8GA/influence-discs) (2020) | 7b Extend | Commit an influence disc. Its newly exposed upkeep cost changes the next settlement. |
| 24 | [7 Wonders Duel](https://media.play-in.com/pdf/rules_games/7_wonders_duel_rules_en.pdf) (2015) | 1h Extend | Take one covering card. A card still covered by a second remains unavailable until the last cover leaves. |
| 25 | [Nemesis](https://cdn.svc.asmodee.net/production-asmodeeca/uploads/2025/10/Nemesis_rulebook_en.pdf) (2018) | 8h Combine | Evacuate, then resolve contamination and the private objective before declaring victory. |
| 26 | [A Feast for Odin](https://cdn.1j1ju.com/medias/75/75/1a-a-feast-for-odin-rulebook.pdf) (2016) | 4a Combine | Fit irregular goods around income and penalty spaces. Change one adjacency and rescore the uncovered spaces. |
| 27 | [Scythe](https://rules.dized.com/game/qjEyV--bTu-DXKGZWToM1A/pfsih0IRTyCVJUoCIt6hJg/gameplay-overview) (2016) | 1e Combine | Choose an action section. Resolve its upper benefit before checking the lower payment. |
| 28 | [Clank! Legacy: Acquisitions Incorporated](https://d19y2ttatozxjp.cloudfront.net/pdfs/EN_CLANK_Legacy_Acq_Inc_Rulebook.pdf) (2019) | 8f Combine | Apply a permanent map edit and reopen the next game. A separate campaign keeps the original board. |
| 29 | [Lost Ruins of Arnak](https://filemanager.czechgames.com/storage/files/lost-ruins-of-arnak/rules/lost-ruins-of-arnak-rules-en.pdf) (2020) | 4a Combine | Advance one research marker. Enforce the other marker’s relative limit and distinct reward. |
| 30 | [Concordia](https://www.riograndegames.com/wp-content/uploads/2013/10/Concordia_rules_eng_1_1.pdf) (2013) | 1a Combine | Replay a recovery action that returns used cards to hand. Prevent a duplicate recovery reward. |
| 31 | [Great Western Trail: Second Edition](https://board-game-rules.com/wp-content/uploads/2025/01/great-western-trail-second-edition_Official-Rules.pdf) (2021) | 4b Combine | Insert a building along a trail and verify which spaces now consume movement. Preserve the first edition’s separate pin. |
| 32 | [Sky Team](https://board-game-rules.com/wp-content/uploads/2025/01/sky-team_Official-Rules.pdf) (2023) | 8a Combine | Allow discussion before rolling, then restrict communication during placement. Preserve a partner’s hidden dice. |
| 33 | [Arkham Horror: The Card Game](https://ahc.rulepop.com/) (2016) | 1f Combine | Reveal a symbol from the chaos bag. Resolve the current scenario reference and any additional draw before returning tokens. |
| 34 | [Root](https://board-game-rules.com/wp-content/uploads/2025/01/root_Official-Rules.pdf) (2018) | 1d Combine | Break a mandatory sequence late. Keep its earlier legal results and apply the breakdown once. |
| 35 | [Orléans](https://www.boardgamesbot.com/assets/games-library/orleans/manual_eng.pdf) (2014) | 7c Extend | Draw followers, commit them to job slots, then return only those released by the resolved job. |
| 36 | [Terra Mystica](https://images-cdn.zmangames.com/us-east-1/filer_public/3c/b1/3cb1119d-85cb-4905-bfe6-d428a3024e1b/zm7240_terra_mystica_rules.pdf) (2012) | 7b Extend | Charge power through ordered bowls. Spending returns tokens to the first bowl. Check conservation. |
| 37 | [Too Many Bones](https://cdn.1j1ju.com/medias/aa/d9/a3-too-many-bones-rulebook.pdf) (2017) | 1f Combine | Route eligible die results to a backup plan. Spend them on one ability and enforce its turn limit. |
| 38 | [Mage Knight Board Game](https://cdn.1j1ju.com/medias/1f/7b/38-mage-knight-board-game-rulebook.pdf) (2011) | 0b Combine | Change day to night. Verify the same mana source now has different eligibility. |
| 39 | [Barrage](https://www.ultraboardgames.com/barrage/game-rules.php) (2019) | 7b Extend | Pay another player for conduit use, produce power and continue the same water downstream. |
| 40 | [Wingspan](https://media.play-in.com/pdf/rules_games/wingspan_rules_en.pdf) (2019) | 0e Extend | Activate a habitat. Resolve occupied positions in sequence with optional effects and a shrinking action budget. |
| 41 | [Hegemony: Lead Your Class to Victory](https://bghub.org/r/hegemonyleadyourclasstovictory.pdf) (2023) | 0e Extend | Pass a policy in an election. Recalculate affected classes’ later offers while retaining different victory criteria. |
| 42 | [Kanban EV](https://www.boardgamesbot.com/assets/games-library/kanban-ev/manual_eng.pdf) (2020) | 7c Extend | Schedule the evaluator in the same departments as players. Check which employee is evaluated on arrival. |
| 43 | [The Lord of the Rings: Fate of the Fellowship](https://board-game-rules.com/wp-content/uploads/2026/10/the-lord-of-the-rings-fate-of-the-fellowship_Official-Rules.pdf) (2025) | 0b Combine | Resolve a search, spend a permitted reroll resource and resume the interrupted journey without a second search. |
| 44 | [Clank!: Catacombs](https://d19y2ttatozxjp.cloudfront.net/pdfs/CLANK_CATACOMBS_Rulebook_and_Token_Reference_Guide.pdf) (2022) | 4c Combine | Cross a frontier, place a newly drawn tile and retain the explorer’s remaining movement. |
| 45 | [Ticket to Ride Legacy: Legends of the West](https://board-game-rules.com/wp-content/uploads/2025/01/ticket-to-ride-legacy-legends-of-the-west_Official-Rules.pdf) (2023) | 8f Combine | Extend the map after a session. Continue on the changed network without altering another campaign. |
| 46 | [Crokinole](https://nationalcrokinoleassociation.com/resources/NCA%20Rules%20Feb%209%2C%202011.pdf) (1876) | 8d Combine | With an opponent disc present, require contact. Restore the prescribed state after an invalid shot and compare with an empty board. |
| 47 | [Viticulture Essential Edition](https://cdn.1j1ju.com/medias/9f/c0/a5-viticulture-essential-edition-rulebook.pdf) (2015) | 0a Combine | Choose an earlier wake-up position or a later benefit. Apply the resulting order across the season. |
| 48 | [Everdell](https://rules.dized.com/game/0GI6_zUiQh2U27DV_13LJw/P9-frRKwTrejBIYD47xIVQ/prepare-for-season) (2018) | 0e Extend | One player prepares for the next season while another continues in the previous one. Refresh only the advancing player. |
| 49 | [The Crew: Mission Deep Sea](https://cdn.meepletron.com/rulebooks/the-crew-mission-deep-sea/the-crew-mission-deep-sea-rulebook.pdf) (2021) | 0c Combine | Compose tasks to the mission difficulty for this player count. Reject an invalid total before private allocation. |
| 50 | [Harmonies](https://cdn.svc.asmodee.net/production-libellud/uploads/2024/12/HARMONIES_Rules_EN.pdf) (2024) | 4a Combine | Complete a habitat with the required heights and pattern. Check the designated animal space separately. |
| 51 | [Heat: Pedal to the Metal](https://meepletron-storage.s3.us-east-2.amazonaws.com/resources/heat-pedal-to-the-metal-rulebook.pdf) (2022) | 7b Extend | Pay for excess speed from the engine into discard. Later draw the spent cards and cool them back into the engine. |
| 52 | [Marvel Champions: The Card Game](https://www.boardgamesbot.com/assets/games-library/marvel-champions-the-card-game/manual_eng.pdf) (2019) | 0d Combine | Change form before the villain activates. Switch the appropriate attack to a scheme without changing a teammate’s response. |
| 53 | [Underwater Cities](https://www.riograndegames.com/wp-content/uploads/2018/12/Underwater-Cities-Rules.pdf) (2018) | 1e Combine | Pair an action space with a card. Resolve the extra benefit only for a colour match. |
| 54 | [Food Chain Magnate](https://www.boardgamesbot.com/assets/games-library/food-chain-magnate/manual_eng.pdf) (2015) | 7b Extend | Compare competing sellers by price and road distance. Fulfil the first house before computing the next house’s available suppliers. |
| 55 | [Cthulhu: Death May Die](https://rules.dized.com/game/kp6yXekcT6agDFGangIB1Q/XXNB96tBSqWBcLGQXdDfYA/sanity) (2019) | 0d Combine | Cross an insanity threshold. Resolve the triggered disorder and improvement before returning to the current action. |
| 56 | [Pax Pamir: Second Edition](https://meepletron-storage.s3.us-east-2.amazonaws.com/resources/pax-pamir-second-edition-rulebook.pdf) (2019) | 8b Combine | Compare dominance and non-dominance scoring on the same personal holdings. Apply the correct cleanup. |
| 57 | [Age of Innovation](https://www.feuerland-spiele.de/fileadmin/game/Age_of_Innovation/Age_of_Innovation_rules_EN_V1-1_low.pdf) (2023) | 7a Combine | Spend a chosen set of books on an available innovation. Check that another player cannot take the same depleted tile. |
| 58 | [Puerto Rico](https://www.boardgamesbot.com/assets/games-library/puerto-rico/manual_eng.pdf) (2002) | 0e Extend | Choose a role. Each eligible player performs its phase while the chooser alone receives the privilege. |
| 59 | [On Mars](https://cdn.1j1ju.com/medias/7c/17/e8-on-mars-rulebook.pdf) (2020) | 0a Combine | Move the shuttle between sides. Test who can travel and which actions are available after arrival. |
| 60 | [Endeavor: Deep Sea](https://kapiteinspel.nl/wp-content/uploads/2025/03/Endeavor-Deep-Sea-rulebook-EN.pdf) (2024) | 4c Combine | Discover a zone at an eligible depth. Refuse an otherwise fitting board outside that depth. |
| 61 | [Pandemic Legacy: Season 0](https://cdn.1j1ju.com/medias/d3/af/a2-pandemic-legacy-saison-0-rulebook.pdf) (2020) | 1c Combine | Change active alias. Apply only the selected identity’s permissions while keeping the agent’s other records. |
| 62 | [Anachrony](https://cdn.1j1ju.com/medias/24/b0/bb-anachrony-rulebook.pdf) (2017) | 7b Extend | Receive a resource now and record a dated obligation. Revisit a tied maximum of outstanding markers at the paradox check. |
| 63 | [Caverna: The Cave Farmers](https://geekach.com.ua/content/files/pravila-nastlno-gri-caverna-the-cave-farmers-kaverna-pechern-fermeri-anglyskou-movou-74038533.pdf) (2013) | 0c Combine | Rehouse animals before checking capacity. Reject counting one animal in two enclosures. |
| 64 | [Cascadia](https://www.alderac.com/wp-content/uploads/2025/02/Cascadia-Rulebook.pdf) (2021) | 1h Extend | Choose a tile and wildlife pair. Spend an exception to split the pair and refill only the taken positions. |
| 65 | [Agricola](https://www.orderofgamers.com/downloads/Agricola_v1.5.pdf) (2007) | 0a Combine | Process field harvest, feeding and breeding in sequence. A newborn animal cannot pay the preceding feeding cost. |
| 66 | [Oathsworn: Into the Deepwood](https://www.orderofgamers.com/downloads/Oathsworn_v1.3.pdf) (2022) | 1e Combine | Insert a card into a cooldown slot. Move its previous occupants without recursively firing another play. |
| 67 | [Grand Austria Hotel](https://www.boardgamehelpers.com/GrandAustriaHotel/Images/RevisedDeluxeRules.pdf) (2015) | 1h Extend | Take a die from a group. Compute the action strength at the specified moment and weaken the next selection. |
| 68 | [Obsession](https://www.rulespal.com/rulebooks/obsession.pdf) (2018) | 7c Extend | Exhaust household staff, rotate service at the normal boundary and skip that rotation during an exceptional event. |
| 69 | [Blood on the Clocktower](https://www.wiki.bloodontheclocktower.com/Drunk) (2022) | 1c Combine | View an apparent role while its actual ability is suppressed. Compare private reports and public activity. |
| 70 | [Blood Rage](https://www.tojeto.info/wp-content/uploads/blood-rage-navodila.pdf) (2015) | 8b Combine | Destroy a region at the age boundary. Award loss-related points before clearing the affected pieces. |
| 71 | [Lisboa](https://www.tlamagames.com/user/documents/upload/Lisboa/Lisboa%20rulebook%20v3.pdf) (2017) | 0e Extend | Allow another player to follow a visit. Return to the original active player after the response. |
| 72 | [The White Castle](https://alwaysboardgames.com/wp-content/uploads/2026/07/TheWhiteCastle-Rulebook-ENG.pdf) (2023) | 1h Extend | Take a legal end die from a bridge. Resolve the chosen side’s benefit and retain the new end positions. |
| 73 | [Great Western Trail: New Zealand](https://meepletron-storage.s3.us-east-2.amazonaws.com/resources/great-western-trail-new-zealand-rulebook.pdf) (2023) | 7a Combine | Make a wool delivery. Resolve a mandatory card gain and keep it separate from the ordinary delivery valuation. |
| 74 | [Voidfall](https://nastol.io/storage/games/files/voidfall/849571/VOIDFALL_Rulebook.pdf) (2023) | 1e Combine | Select one available focus and resolve permitted parts in order. Test the same card when no longer available. |
| 75 | [Pandemic Legacy: Season 2](https://cdn.svc.asmodee.net/production-zman/uploads/2024/09/pandemic_legacy_season_2_rules.pdf) (2017) | 7b Extend | Consume local supply on infection. Run the shortage consequence only when that location lacks supply. |
| 76 | [Power Grid](https://bghub.org/r/powergrid.pdf) (2004) | 7b Extend | Reverse purchasing priority and buy from a shared price ladder. Check the price paid by the next buyer. |
| 77 | [Tzolk'in: The Mayan Calendar](https://cdn.1j1ju.com/medias/3a/5b/8e-tzolkin-the-mayan-calendar-rulebook.pdf) (2012) | 4d Extend | Rotate occupied gears while workers stay on their teeth. Withdraw one later and offer the newly aligned action. |
| 78 | [Clans of Caledonia](https://www.fgbradleys.com/wp-content/uploads/rules/Clans%20of%20Caledonia%20-%20rules.pdf) (2017) | 7b Extend | Trade a batch, then move the price marker. Reprice the next transaction without repricing the completed batch. |
| 79 | [Sleeping Gods](https://sleeping-gods.rulepop.com/) (2021) | 7c Extend | Assign a crew member to a challenge. Carry fatigue into a different player’s turn and test the cost of reuse. |
| 80 | [Mansions of Madness: Second Edition](https://cdn.svc.asmodee.net/production-fantasyflightgames/uploads/2026/09/mansions_of_madness_second_editon_rules_reference.pdf) (2016) | 8i Extend | Trigger a concealed scenario event from exploration and return from a puzzle. Require a native authored resolution path for both. |
| 81 | [Bomb Busters](https://www.cocktailgames.com/wp-content/uploads/2023/10/BombBusters_rules_EN.pdf) (2024) | 1c Combine | Select a concealed wire based on ordered clues. Compare a mismatch with a fatal cut without revealing the rest of the rack. |
| 82 | [Quacks](https://www.buffalolib.org/sites/default/files/gaming-unplugged/pdf/Quacks%20Instructions.pdf) (2018) | 0b Combine | Stop voluntarily or draw past the explosion limit. Check which rewards remain selectable on each branch. |
| 83 | [Paladins of the West Kingdom](https://www.rulespal.com/rulebooks/paladins-of-the-west-kingdom.pdf) (2019) | 7c Extend | Allocate distinct workers to a multi-colour task. Reject reusing one worker for two required positions. |
| 84 | [Le Havre](https://boardgame.bg/Le%20Havre_RULES_EN.pdf) (2008) | 1h Extend | Add supplies, then take an accumulated offer. Empty that offer without disturbing adjacent supplies. |
| 85 | [Android: Netrunner](https://images-cdn.fantasyflightgames.com/ffg_content/android-netrunner/support/ADN01_Rules_ENG_Lo-Res.pdf) (2012) | 0d Combine | Resolve an encounter during a run and check which cards are accessible afterward under the original edition. |
| 86 | [Agricola (Revised Edition)](https://www.lookout-spiele.de/upload/en_agricola.html_Rules_Agricola_EN.pdf) (2016) | 7c Extend | Grow the household. The new member cannot place a worker before the authorised round. |
| 87 | [The Gallerist](https://gamers-hq.de/media/pdf/a0/c8/31/The_Gallerist_rulebook_2022_v1_Public.pdf) (2015) | 7c Extend | Displace another player. Give the displaced party its optional action after the active turn, including after reconnect. |
| 88 | [Star Wars: Imperial Assault](https://www.orderofgamers.com/downloads/StarWarsImperialAssault_v2.pdf) (2014) | 6c Combine | Alternate hero and deployment-group activations. A spent figure cannot reactivate when another group enters. |
| 89 | [Wingspan Asia](https://games-for-you.oozmi-cdn.com/products/d32ba3a2-5928-4b1a-be57-195d7c549a16/pdfs/wingspan_asia_rulebook_english.pdf) (2022) | 8i Extend | Select two-player duet mode, place its extra marker and verify the ordinary shared bird deck remains usable separately. |
| 90 | [Darwin's Journey](https://thundergryph.com/wp-content/uploads/2023/02/darwins_journey_rulebook_Guido-NV-15-9.pdf) (2023) | 7c Extend | Train a specific worker with a seal. Only that worker qualifies for the upgraded action. |
| 91 | [Revive](https://board-game-rules.com/wp-content/uploads/2025/01/revive_Official-Rules.pdf) (2022) | 0a Combine | Hibernate to restore exhausted controls. Switch to solo mode and verify the appropriate time counter. |
| 92 | [Maracaibo](https://cdn.1j1ju.com/medias/d7/d7/d9-maracaibo-rulebook.pdf) (2019) | 0e Extend | One ship reaches the end first. Resolve the round boundary for ships still behind it. |
| 93 | [Final Girl Core Box](https://vanrydergames.com/collections/final-girl-series-1/products/final-girl-core-box) (2021) | 8i Extend | Attempt setup with only the core components. Explain the missing scenario content and validate an eligible combination before dealing. |
| 94 | [Race for the Galaxy](https://www.riograndegames.com/wp-content/uploads/2013/02/RFTG_2e_rules.pdf) (2007) | 0e Extend | Two players select the same phase. Run it once and grant both selectors their bonus. Skip an unchosen phase. |
| 95 | [Mechs vs. Minions](https://www.ultraboardgames.com/mechs-vs-minions/game-rules.php) (2016) | 6d Combine | Damage a stacked command slot. Resume in sequence and restore the underlying commands after repair. |
| 96 | [Galactic Cruise](https://nastol.io/storage/games/files/galactic_cruise/941253/Galactic_Cruise_Training_Manual_%28Rulebook%29.pdf) (2025) | 7c Extend | Schedule a voyage, sell capacity and launch an eligible ship. Refuse reuse of a ship still away. |
| 97 | [Kingdom Death: Monster](https://shop.kingdomdeath.com/collections/core-collection/products/kingdom-death-monster-1-5) (2015) | 6b Combine | Wound a behaviour card out of the deck. Verify the next shuffle excludes it and another monster remains intact. |
| 98 | [The Crew: The Quest for Planet Nine](https://www.sutherlandshire.nsw.gov.au/__data/assets/pdf_file/0026/78803/The-Crew-Quest-for-Planet-nine-rulebook.pdf) (2019) | 1d Combine | Win assigned tricks in a required relative order. Fail a mission when those wins occur in reverse. |
| 99 | [Five Tribes: The Djinns of Naqala](https://cdn.svc.asmodee.net/staging-daysofwonder/uploads/2024/07/8401-FT-Rules-EN.pdf) (2014) | 4d Extend | Pick up a mixed group and drop one piece per step. Require a matching final colour and preserve the chosen drop order. |
| 100 | [Arkham Horror: The Card Game (Revised Core Set)](https://www.fantasyflightgames.com/en/news/2021/10/1/available-now-october-1/) (2021) | 8i Extend | Set up from the revised core inventory. Verify concurrent deck requirements and pin the selected edition on reload. |

## Evidence and maintenance

For each rank record the source edition, specific rule, project, participating seats, saved starting state, eligible offer and changed next action. Use the [seated proof](blank-book-playable-games.md#seated-proof). Break and repair a binding in Review, save, reopen, publish and play with Python gameplay evaluation disabled. Include a refusal, duplicate command, interrupted save, restart, replay, changed parameter and unaffected neighbour. Check private views and keyboard operation. A passing microtest never closes a whole game.

When the ranking changes, preserve this dated run. Match by game and edition before comparing ranks. Keep useful tests even after a title leaves the top 100. Add a new decision for each entrant. Keep implementation evidence separate from these planning labels.
