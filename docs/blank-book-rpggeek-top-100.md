# Blank-book review of the RPGGeek Top 100

**28 December 2026.** The [live Browse RPGs table](https://rpggeek.com/browse/rpg) supplied ranks 1–100, displayed game names and RPG record links. RPGGeek [distinguishes games from individual books](https://rpggeek.com/wiki/page/RPG_Geek_Ranking_Project). Keep the site's grouped editions together and its separately ranked editions apart. Rank 71 is a site-wide adventure. Its test concerns running an event. The date records retrieval. The live ranking can change.

**Planning only.** Each entry contributes one proposed decision test in an original blank Book. Of these, 45 can plausibly combine procedures already in the [build queue](blank-book-playable-games.md#build-order). The other 55 expose missing detail across eight extensions. One row counts once, even when several procedures interact. These are coverage hypotheses. No game, edition, milestone or acceptance requirement is signed off. The queue is open, and the [plan](plan.md#m9-to-m23--after-the-port) gives each row a milestone.

## What the board-game tests missed

A player may earn a future improvement by attempting a difficult action even when it fails. A relationship may belong to a particular pair of people and work in only one direction. A mystery can start without a settled solution. The author needs to specify who can establish a fact, on what evidence, and what decisions become possible once it is accepted. The player supplies their own contributions. The engine records and enforces the authored terms. No model is required.

| Queue | Additional authoring route | Ranks testing it |
| --- | --- | --- |
| 0f | [Dice roles and independent outcomes](#0f-dice-roles-and-independent-outcomes) | 7, 14, 27, 29, 35, 42, 65, 67, 68, 75, 85, 96 |
| 0g | [Exchanges and negotiated outcomes](#0g-exchanges-and-negotiated-outcomes) | 20, 31, 37, 57, 99 |
| 5c | [Relationships and obligations](#5c-relationships-and-obligations) | 5, 8, 15, 17, 43, 46, 50, 61, 83 |
| 5d | [Career paths and advancement records](#5d-career-paths-and-advancement-records) | 19, 30, 32, 44, 53, 58, 86 |
| 5e | [Power design and preparation](#5e-power-design-and-preparation) | 21, 22, 60, 66, 69, 88, 94 |
| 5f | [Shared authorship and scene authority](#5f-shared-authorship-and-scene-authority) | 3, 16, 26, 40, 78, 81, 91, 100 |
| 5g | [Investigations and oracles](#5g-investigations-and-oracles) | 9, 41, 82, 97 |
| 8j | [Identity and memory across sessions](#8j-identity-and-memory-across-sessions) | 47, 62, 84 |

## 0f Dice roles and independent outcomes

The existing pool editor can roll and keep dice. Extend Engine so authors can assign different jobs to results from the same roll. Pick origin, die size, face, symbol, eligibility and whether the same result may contribute to more than one reading. Bind face changes, rerolls, cancellation, ties, success, effect, complication and who controls each spend. Show which dice were consumed and which remain available. Preserve an original result alongside its transformed value.

**First test.** Roll a six-sided die showing five, an eight-sided die showing five and a ten-sided die showing two. Allocate the two fives to a total of ten. Read effect from the remaining die's size, ten. Reassign one five to effect and check both outputs. Refuse using one die twice. Restart during allocation with the same individual results. Then change one die's origin while holding its face constant and trigger a different complication without changing success. Compare [effect dice](https://critical-hits.com/blog/2012/03/05/review-marvel-heroic-roleplaying/) with [pool dominance](https://www.rpg.net/reviews/view-printable.phtml?reviewNumber=13391).

**Repair.** Flag an empty mandatory allocation or an ambiguous tie. Offer the source filter, a fallback reading or a legal stopping branch. Exercise both a zero pool and a pool emptied by cancellation.

## 0g Exchanges and negotiated outcomes

Extend opposed checks into an exchange that can continue across several commands. Set stakes, sides, retained dice or scripted actions, allowed answers, escalation, response cost, independent loss records and when a participant may concede. Bind the result of an action pair to an opposed roll, independent rolls, cancellation or a specific follow-up. Define which terms must be agreed before closing.

**First test.** Answer a challenge from an existing pool. Escalate once and add only newly eligible dice. Keep fallout incurred before escalation. Reopen before the next reply and decline a late concession after the published deadline. In a second fixture win narrowly, owe a compromise and require both participants to approve the revised terms. Reject approval of an older draft. An agreed concession is a committed outcome. A refused answer cannot spend dice or close the exchange. See [Fate's concession window](https://fate-srd.com/fate-core/conceding-conflict) and [Mouse Guard's compromise reference](https://net-clan.com/PDFS/MouseGuard2ndE/Mouse%20Guard-GMsheet.pdf#page=2).

**Repair.** Show uncovered action pairs and branches with no eligible responder. Choose a draw, withdrawal or authorised ruling. Require finite resolution for automatic chains while allowing human exchanges to resume across sessions.

## 5c Relationships and obligations

In Characters and World let an author define a directed relationship with two subjects, its own typed fields, who can read or change it, expiry and a response procedure. Bind a party total or ordered ranges to eligible individual records. Preserve the difference between knowing a relationship exists and having permission to use it. See [Monsterhearts reference sheets](https://buriedwithoutceremony.com/wp-content/uploads/2017/01/monsterhearts-reference-sheets.pdf) and [Masks play example](https://magpiegames.com/pages/long-example).

**First test.** A holds two favours over B and one over C. B holds none over A. Spend one towards a request to B and pause for B's reply. Refuse a reverse claim, a substituted target and an unauthorised observer. Revoke the relationship before resumption and apply the authored policy for a prior reservation. A duplicate reply cannot affect C. Bind a second procedure to the same relationship so its changed value affects the next scene.

**Repair.** If a subject leaves, choose to retire, transfer or keep the historical relationship. Preview both directions and every seat's knowledge. Changing a party total must not rewrite a previously settled draw.

## 5d Career paths and advancement records

Extend Characters beyond a single progression threshold. In a career editor select entry, service terms, survival, interruptions, alternatives, retained benefits and exit requirements. Let authors define which attempts count for improvement, how to classify them against the ability at the time, what can count only once, who confirms a fictional milestone and which records clear after an award.

**First test.** Require two routine tests and one difficult attempt. Record a failed difficult attempt, a qualifying success and a retry of that success. The retry adds no mark. A second distinct success unlocks the improvement. Changing the ability later must not reclassify old tests. Compare two careers sharing an advance and refuse a duplicate purchase. In creation, reopen a failed service term before selecting an exit. Do not reroll a mishap or grant the abandoned term's benefits.

**Repair.** Show unreachable paths, empty compulsory choices and awards with no consumer. Permit an authored terminal outcome during creation. Keep abandoned candidates separate from the eventual party.

## 5e Power design and preparation

In Kit and Engine build an effect from allowed operations. Pick domains, prerequisites, scale, range, duration, cost, risk, required materials, preparation, source and who may approve an unusual application. Let a rule use fixed effects, bounded combinations or a human classification of declared intent. Store the agreed parameters. The system must never invent a power from free text.

**First test.** Learn a power, prepare two instances and expend one. Lose access to the source before the next preparation. Check remaining prepared uses separately from future study. Then build an effect from two disciplines. Increase duration by one band and inspect the changed cost and risk before commitment. Refuse an unsupported combination without paying. Compare an immediate attempt with a season of research that creates a reusable definition. See the [Ars Magica character sheet](https://www.atlas-games.com/pdf_storage/arm5charsheet.pdf) and [Pathfinder preparation rules](https://rules.moddable.games/pathfinder-1e/rules/magic/).

**Repair.** Locate a missing parameter band, incompatible target or impossible study source. Show the selected operation, modifier order, computed requirements and who can approve it. Save and reload the resulting definition independently of the draft that produced it.

## 5f Shared authorship and scene authority

Extend Scenario and Book with a participant-authored timeline. Let the creator specify allowed contribution types, parent periods or scenes, insertion points, boundaries, roles relative to the current subject, who may propose, who may answer and who can settle a question. Record the participant's wording and structural choices separately. A proposal does not change world facts until accepted through its authorised procedure.

**First test.** Insert a scene between two established events and change the player who may resolve it. Preserve chronological order separately from the order of contributions. Interrupt a proposal with a condition, then reopen while waiting for acceptance. Refuse the wrong speaker. In a second project let a failed choice return authority to the reader and retain the abandoned branch as history without carrying its consequences into the accepted branch. Compare [collaborative city creation](https://fate-srd.com/downloads/fate-3/material-genericized-from-dresden-files-rpg/citycreation) and [Cheat Your Own Adventure](https://www.cheatyourownadventure.co.uk/CYOA.pdf).

**Repair.** Preview the rotation at each supported player count. Detect missing responders, incompatible roles and an insertion that contradicts a protected fact. Offer a revised placement or a permitted clarification. Never generate the missing prose.

## 5g Investigations and oracles

Make the author choose how a conclusion becomes established. Use distinct controls for a fixed answer with evidence gates, a participant theory resolved under rules, and an open question answered by an authored oracle. Define core and optional clues, disclosure, eligible references, agreement, complexity, exceptional outcomes and when a result becomes a new fact. Compare the [GUMSHOE SRD](https://pelgranepress.com/gumshoe/files/GUMSHOE%20SRD%20CC%20version.pdf), [Brindlewood Bay play sheets](https://www.gauntlet-rpg.com/uploads/7/7/8/1/77811662/brindlewood_bay_play_sheets_1.pdf) and [Mythic Role Playing](https://www.wordmillgames.com/mythic-rpg.html).

**First test.** Use the same three clues in two mysteries. In one, uncover a protected answer without spending for the core lead. In the other, start without an answer, explain two distinct clues, obtain agreement and resolve the theory. Counting the same clue twice is refused. A changed proposal invalidates earlier approvals. A confirmed solution opens a later offer. In solo play, store the question, odds, draw, event and player's interpretation separately. Reopening an unanswered interpretation never redraws.

**Repair.** Flag an unreachable required clue, a private clue that would be disclosed by a public tally and a conclusion without a consumer. The facilitator chooses whether a human explanation qualifies where the author requires judgement.

## 8j Identity and memory across sessions

Extend roster and knowledge bindings to distinguish the participant, continuing identity, current body, recorded snapshot and external memory source. Define what is copied, what moves, what is inaccessible and which record a later action reads. Allow a memory to contain several experiences with limits, replacement choices and access through a particular object. See [Thousand Year Old Vampire](https://timhutchings.itch.io/tyov).

**First test.** Save a character snapshot, learn a secret afterwards, then restore the earlier identity into a replacement body. The character cannot use the later secret. A teammate who independently learned it retains it. In another fixture move a memory into a journal, lose the journal, then regain it. Recheck the ability offered at each step. Preserve authorised historical evidence while keeping forgotten content out of the character's current offers and search results. Never assume a human player has forgotten what they saw.

**Repair.** Identify ambiguous owners, impossible restoration targets and exceeded capacity. Offer a permitted transfer, archive or replacement. Retry after failed persistence must not duplicate equipment, memories or characters.

## Ranked test register

The game links identify the exact RPGGeek entry. Additional references are starting points for the selected mechanics, including summaries and play aids. Each row is an original proposed test, not a transcription of a rulebook. For grouped entries choose and record the printing being tested. Do not infer every edition shares its behaviour. **Extend** requires a section above. **Combine** still needs proof through the existing queue.

| RPG Rank | Game | Queue | Proposed decision test |
| ---: | --- | --- | --- |
| 1 | [Call of Cthulhu (7th Edition)](https://rpggeek.com/rpg/23113) · [Reference](https://callofcthulhuwiki.chaosium.com/rules/skill-rolls-and-difficulty-levels.html) | 0b Combine | After a failed check accept a changed approach and higher stakes. Retry the same push without rolling again. |
| 2 | [Call of Cthulhu (2nd - 6th Edition)](https://rpggeek.com/rpg/310) · [Reference](https://www.chaosium.com/content/FreePDFs/CoC/CHA23106%20-%20Call%20of%20Cthulhu%20-%206th%20Edition/CHA23106%20-%20Call%20of%20Cthulhu%20Character%20Sheets%20and%20Utilities%20-%206th%20Edition.pdf#page=14) | 6 Combine | Swap active and resisting values in a percentile lookup. Change one cell and check the opposed result at its boundary. |
| 3 | [Fiasco Classic](https://rpggeek.com/rpg/4279) · [Reference](https://cannibalhalflinggaming.com/2017/01/11/level-one-wonk-fiasco/) | 5f Extend | Choose who frames the scene and who resolves it. Transfer the outcome die to an eligible participant and change its destination in the second act. |
| 4 | [Pendragon (1st–6th Editions)](https://rpggeek.com/rpg/317) · [Reference](https://www.chaosium.com/pendragon-core-rulebook-magnum-opus/) | 5b Combine | Run winter ageing, retire a character and continue with a successor. Retain family history without inheriting every personal value. |
| 5 | [Apocalypse World](https://rpggeek.com/rpg/5891) · [Reference](https://apocalypse-world.com/AW-limitedrefbook-letter.pdf#page=18) | 5c Extend | Choose who highlights a stat using directional history. Award experience for a qualifying roll, then change the relationship and the next selector. |
| 6 | [Blades in the Dark](https://rpggeek.com/rpg/26952) · [Reference](https://bladesinthedark.com/index.php/resistance-armor) | 0d Combine | Resist one consequence, pay stress once and preserve the original action’s other effects. |
| 7 | [The One Ring (2nd Edition)](https://rpggeek.com/rpg/72513) · [Reference](https://notes.nicolevanderhoeven.com/The%20One%20Ring%202e%20Cheat%20Sheet) | 0f Extend | Keep the feat die and success dice distinct. Apply weariness only to eligible faces and count special successes independently. |
| 8 | [Delta Green: The Role-Playing Game](https://rpggeek.com/rpg/27917) | 5c Extend | Project a loss onto one bond. Reduce the loss and damage that specific relationship without spending another character’s bond. |
| 9 | [Trail of Cthulhu](https://rpggeek.com/rpg/452) · [Reference](https://pelgranepress.com/trail/files/Trail_of_Cthulhu_Condensed_Rules.pdf#page=24) | 5g Extend | Grant the core clue for a qualifying investigation even with no spend remaining. Charge only for an optional benefit. |
| 10 | [The One Ring (1st Edition)](https://rpggeek.com/rpg/4395) | 8f Combine | Assign journey roles and resolve a hazard against the responsible traveller. Change the role and compare fatigue and exposure. |
| 11 | [Legend of the Five Rings (4th Edition)](https://rpggeek.com/rpg/4996) | 0b Combine | Declare a raise before rolling. Increase the target, keep the chosen dice and grant the manoeuvre only on success. |
| 12 | [RuneQuest: Roleplaying in Glorantha](https://rpggeek.com/rpg/42185) | 0d Combine | Attempt a passion or rune augment. Apply its result to the linked test and enforce the next permitted attempt. |
| 13 | [Old-School Essentials Retro Adventure Game](https://rpggeek.com/rpg/58009) · [Reference](https://osesrd.opengamingnetwork.com/) | 6 Combine | Spend exploration turns searching. Advance light and encounter checks on different intervals and reload just before they coincide. |
| 14 | [Forbidden Lands](https://rpggeek.com/rpg/43641) · [Reference](https://freeleaguepublishing.com/wp-content/uploads/2023/09/FBL-ENG_errata-1.pdf#page=1) | 0f Extend | Push a mixed pool. Keep locked dice and distinguish damage to equipment from damage to an attribute on identical faces. |
| 15 | [Dungeon World](https://rpggeek.com/rpg/11105) · [Reference](https://www.dungeonworldsrd.com/moves/) | 5c Extend | Resolve a named bond at session end with the other participant’s agreement. Replace it without awarding the same resolution twice. |
| 16 | [Microscope](https://rpggeek.com/rpg/9789) · [Reference](https://blog.brentnewhall.com/2012/09/50-games-in-50-weeks-microscope/) | 5f Extend | Insert an event between two existing events. Resolve a scene question under the current focus and preserve the later history. |
| 17 | [Star Wars: Edge of the Empire](https://rpggeek.com/rpg/19360) · [Reference](https://www.fantasyflightgames.com/ffg_content/StarWarsRPG/edge-of-the-empire/core-book/obligation/table-2-1-obligation.pdf#page=1) | 5c Extend | Assemble a party obligation range from individual contributions. Change membership and verify the next triggered subject and group effect. |
| 18 | [Dungeons & Dragons (5th Edition)](https://rpggeek.com/rpg/17181) · [Reference](https://www.dndbeyond.com/sources/dnd/basic-rules-2014/spellcasting) | 0d Combine | Take two distinct hits while concentrating. Resolve the checks in order and stop testing once concentration ends. |
| 19 | [Warhammer Fantasy Roleplay (2nd Edition)](https://rpggeek.com/rpg/276) | 5d Extend | Complete a career’s required advances, pay for a permitted exit and preserve acquired skills on entry to the next career. |
| 20 | [Dogs in the Vineyard](https://rpggeek.com/rpg/596) · [Reference](https://legendaryquest.com/books/RPG_Design_Patterns_03_04_2024.pdf#page=24) | 0g Extend | Answer a raise using retained dice, escalate for additional dice and carry the cost of taking the blow into fallout. |
| 21 | [Dungeon Crawl Classics Role Playing Game](https://rpggeek.com/rpg/10737) · [Reference](https://marketplace.roll20.net/compendium/dcc/Rules%3AMagic) | 5e Extend | Commit attribute points to a spell check. Resolve the resulting table band and retain the cost through recovery. |
| 22 | [Ars Magica (5th Edition)](https://rpggeek.com/rpg/1044) · [Reference](https://www.atlas-games.com/pdf_storage/arm5charsheet.pdf) | 5e Extend | Combine two magical arts and a lab project. Carry partial progress into a second season and re-evaluate after an assistant leaves. |
| 23 | [Night's Black Agents](https://rpggeek.com/rpg/11202) | 5a Combine | Change pursuit lead during a chase. End pursuit at the authored boundary and retain the separate attention drawn by the operation. |
| 24 | [Dread](https://rpggeek.com/rpg/670) · [Reference](https://www.tiltingatwindmills.net/wp-content/uploads/2014/10/dread_quickstart_letter.pdf#page=2) | 8d Combine | Record an attested tower collapse and resolve removal before rebuilding. Keep assisted physical and digital play evidence separate. |
| 25 | [Savage Worlds Deluxe Edition (SWD)](https://rpggeek.com/rpg/286) · [Reference](https://harrowhawk-neptuna.com/%21savage-worlds-deluxe/doku.php?id=rules%3Athe-wild-die) | 0b Combine | Let trait and wild dice explode separately, then choose the better total. Test a subject without a wild die. |
| 26 | [The Dresden Files Roleplaying Game](https://rpggeek.com/rpg/3717) · [Reference](https://fate-srd.com/downloads/fate-3/material-genericized-from-dresden-files-rpg/citycreation) | 5f Extend | Co-author a city issue with a named person attached. Bring that issue into a scene and follow the live link after renaming the person. |
| 27 | [Unknown Armies (2nd Edition)](https://rpggeek.com/rpg/1011) | 0f Extend | Reverse the two percentile digits only with the relevant permission. Check matching digits and preserve a leading zero. |
| 28 | [Mutant: Year Zero](https://rpggeek.com/rpg/24631) · [Reference](https://www.strangeassembly.com/2019/review-mutant-year-zero) | 8g Combine | Contribute labour to a shared project. On completion, update the settlement’s development and its newly available projects once. |
| 29 | [Star Wars: Force and Destiny](https://rpggeek.com/rpg/25705) | 0f Extend | Convert a selected die result at an additional cost. Update the shared resource and personal consequences together or refuse the conversion. |
| 30 | [Traveller (Mongoose 2nd Edition)](https://rpggeek.com/rpg/39931) | 5d Extend | Fail a career survival check, resolve a mishap and determine whether service continues. Preserve earned history through the next term. |
| 31 | [Mouse Guard](https://rpggeek.com/rpg/799) · [Reference](https://net-clan.com/PDFS/MouseGuard2ndE/Mouse%20Guard-GMsheet.pdf#page=2) | 0g Extend | Script opposing actions in private. Resolve their interaction, track both dispositions and require a compromise proportional to the loss. |
| 32 | [Warhammer Fantasy Roleplay (1st Edition)](https://rpggeek.com/rpg/275) | 5d Extend | Check a first-edition career’s available exits. Republish changed exits without altering the second-edition book. |
| 33 | [Paranoia (Mongoose Edition)](https://rpggeek.com/rpg/1851) | 1c Combine | Keep private directives separate from clearance. An accusation can be public while its supporting instruction remains secret. |
| 34 | [Call of Cthulhu (1st Edition)](https://rpggeek.com/rpg/347) | 0b Combine | Check sanity against an encounter and apply the appropriate loss expression. Keep this publication independent of later push rules. |
| 35 | [Star Wars (WEG 2nd Edition)](https://rpggeek.com/rpg/938) | 0f Extend | Isolate one wild die. Offer a complication on its qualifying face even when the other dice achieve the difficulty. |
| 36 | [Star Wars (WEG Original Edition)](https://rpggeek.com/rpg/251) | 0b Combine | Declare several actions and adjust the available dice for each. Do not inherit the later edition’s wild die by name. |
| 37 | [Fate Core](https://rpggeek.com/rpg/203) · [Reference](https://fate-srd.com/fate-core/conceding-conflict) | 0g Extend | Concede before an incoming roll. Agree terms, preserve consequences and pay the concession reward once. Refuse a late concession. |
| 38 | [Deadlands: Reloaded](https://rpggeek.com/rpg/518) | 1f Combine | Risk a card hand to fuel a power. Resolve the hand, shortfall and backlash from the same committed draw. |
| 39 | [Deadlands (2nd Revised Edition)](https://rpggeek.com/rpg/508) | 1f Combine | Draw a chip privately, spend by colour and apply any linked draw for the opposition. Preserve the remaining supply. |
| 40 | [Diaspora](https://rpggeek.com/rpg/2676) · [Reference](https://evilhat.com/product/diaspora/) | 5f Extend | Build a cluster together. Bind a travel connection to its selected systems and demonstrate that editing the link changes journeys. |
| 41 | [Vaesen](https://rpggeek.com/rpg/59583) · [Reference](https://www.tabletopgaming.co.uk/Features/how-to-play-vaesen/) | 5g Extend | Discover a creature’s weakness. Defeating it requires the bound ritual, even after a successful physical confrontation. |
| 42 | [ALIEN: The Roleplaying Game](https://rpggeek.com/rpg/56423) · [Reference](https://www.robf.com.au/wp-content/uploads/2020/05/ALIEN-RPG-System-Two-Sheet-v1.1.pdf#page=1) | 0f Extend | Add stress dice to a check. Resolve panic separately from successes and apply the authored precedence when both occur. |
| 43 | [Masks: A New Generation](https://rpggeek.com/rpg/28640) · [Reference](https://magpiegames.com/pages/long-example) | 5c Extend | Accept a shift proposed by someone with influence or reject it through the proper response. Revoke influence before a stale reply. |
| 44 | [Lady Blackbird](https://rpggeek.com/rpg/1869) · [Reference](https://ladyblackbird.org/downloads/lady_blackbird.pdf#page=5) | 5d Extend | Trigger a motivation for experience, buy it off by acting against it and verify later attempts no longer award it. |
| 45 | [Spirit of the Century](https://rpggeek.com/rpg/576) | 5a Combine | Create a temporary aspect in play, consume a permitted free use and retain any later paid use until expiry. |
| 46 | [Monsterhearts (1st & 2nd Eds.)](https://rpggeek.com/rpg/17173) · [Reference](https://buriedwithoutceremony.com/wp-content/uploads/2017/01/monsterhearts-reference-sheets.pdf#page=2) | 5c Extend | Spend leverage held over one subject. Let that player respond and refuse substituting another subject with the same label. |
| 47 | [Paranoia (2nd Edition)](https://rpggeek.com/rpg/375) | 8j Extend | Activate a replacement clone. Retain the player’s seat but distinguish inherited assignments from equipment lost with the predecessor. |
| 48 | [The Quiet Year](https://rpggeek.com/rpg/20744) · [Reference](https://buriedwithoutceremony.com/the-quiet-year) | 8d Combine | Advance a shared project and edit a community map. Resume the next person’s turn with earlier marks intact. |
| 49 | [Monster of the Week](https://rpggeek.com/rpg/17708) | 6 Combine | Advance the threat countdown while the hunters investigate. Resolve a prevented event without also firing its obsolete consequence. |
| 50 | [Star Wars: Age of Rebellion](https://rpggeek.com/rpg/23396) | 5c Extend | Aggregate individual duty toward a group milestone. Resolve the contribution change once and preserve each contributor’s record. |
| 51 | [Star Trek Adventures](https://rpggeek.com/rpg/37049) · [Reference](https://modiphius.net/blogs/news/sta-dev-blog-003-a-guide-to-star-trek-adventures) | 0b Combine | Purchase an extra die from a shared pool or accept an opposing resource increase. Prevent paying through both routes. |
| 52 | [Savage Worlds Adventure Edition (SWADE)](https://rpggeek.com/rpg/78185) | 0d Combine | Spend a limited resource to soak incoming wounds. Resolve it before injury effects and refuse reuse of the same spend. |
| 53 | [Traveller (Classic)](https://rpggeek.com/rpg/491) · [Reference](https://armchairdragoons.com/hes-dead-jim/) | 5d Extend | Resolve survival during character creation. End a failed candidate’s service without granting another term or contaminating the next candidate. |
| 54 | [Dark Heresy (1st Edition)](https://rpggeek.com/rpg/545) | 0b Combine | Spend a point temporarily, then permanently reduce the maximum through a separate emergency decision. Refresh only to the reduced cap. |
| 55 | [RuneQuest (1st & 2nd Editions)](https://rpggeek.com/rpg/277) · [Reference](https://www.chaosium.com/runequest-classic/) | 5a Combine | Resolve a local injury and total harm on the same hit. Test the disabling threshold independently from overall survival. |
| 56 | [Paranoia (1st Edition)](https://rpggeek.com/rpg/374) | 1c Combine | Distribute private affiliations beneath public roles. A clearance change must not reveal another character’s secret membership. |
| 57 | [Mythras](https://rpggeek.com/rpg/11259) | 0g Extend | Compare attack and defence grades, assign the resulting special-effect choices and reject an effect unavailable with this weapon. |
| 58 | [The Burning Wheel Gold](https://rpggeek.com/rpg/11163) | 5d Extend | Classify tests by obstacle relative to ability. Accumulate the required mixture of test categories before increasing that ability. |
| 59 | [Castle Falkenstein](https://rpggeek.com/rpg/806) · [Reference](https://rtalsoriangames.com/2020/07/24/falkenstein-friday-the-fortune-deck/) | 1a Combine | Play a card from a retained hand against a feat. Compare matching and unrelated suits and redraw at the correct boundary. |
| 60 | [Ars Magica (4th Edition)](https://rpggeek.com/rpg/1043) | 5e Extend | Allocate a season to study from a specific source. Refuse incompatible concurrent use and recalculate after the source reaches its limit. |
| 61 | [Tales from the Loop](https://rpggeek.com/rpg/40891) | 5c Extend | Resolve a recovery scene with the bound anchor. A different contact must not grant the same recovery merely by sharing a name. |
| 62 | [Eclipse Phase (First Edition)](https://rpggeek.com/rpg/2677) | 8j Extend | Transfer an identity into a new body. Carry learned abilities, replace physical limits and respect the saved backup’s knowledge cutoff. |
| 63 | [Legend of the Five Rings (1st Edition)](https://rpggeek.com/rpg/963) | 0b Combine | Change the number rolled without changing the number kept. Verify the selected result against the first-edition publication. |
| 64 | [Legend of the Five Rings (3rd Edition)](https://rpggeek.com/rpg/2435) | 0b Combine | Spend to adjust the roll and keep counts. Check the cap and the next available spend independently of other editions. |
| 65 | [Marvel Heroic Roleplaying](https://rpggeek.com/rpg/16869) · [Reference](https://critical-hits.com/blog/2012/03/05/review-marvel-heroic-roleplaying/) | 0f Extend | Allocate two individual dice to a total and another to effect. Use the effect die’s size and reject reuse of a scoring die. |
| 66 | [Nobilis](https://rpggeek.com/rpg/786) | 5e Extend | Declare a diceless effect within a chosen domain. Compare its level to ability and require only the authorised shortfall payment. |
| 67 | [Ironsworn](https://rpggeek.com/rpg/46662) · [Reference](https://tedtschopp.github.io/Ironsworn-SRD/Ironsworn%20SRD.html) | 0f Extend | Burn momentum to cancel qualifying challenge dice and recalculate the result. Reset the track once and disallow the spend on a progress move. |
| 68 | [Don't Rest Your Head](https://rpggeek.com/rpg/561) · [Reference](https://www.rpg.net/reviews/view-printable.phtml?reviewNumber=13391) | 0f Extend | Resolve the winner and dominant pool separately. Hold success constant and change which pool supplies the consequence. |
| 69 | [Pathfinder Roleplaying Game (1st Edition)](https://rpggeek.com/rpg/1627) · [Reference](https://rules.moddable.games/pathfinder-1e/rules/magic/) | 5e Extend | Prepare two copies of one spell. Expend one, reopen and verify only the second copy remains available. |
| 70 | [Mothership](https://rpggeek.com/rpg/48770) | 6 Combine | Raise stress and recheck the same panic result. Resolve the correct table entry and preserve stress after reconnect. |
| 71 | [RPG Geek - Mountains of Madness](https://rpggeek.com/rpg/16918) | 8e Combine | Run a shared event with several facilitators. Scope their permissions to assigned tables and record separate outcomes under one event. |
| 72 | [Deadlands (Original Edition)](https://rpggeek.com/rpg/505) | 0a Combine | Deal action cards and resolve initiative by rank and suit. Carry a held action only through its authorised window. |
| 73 | [Pathfinder Roleplaying Game (2nd Edition)](https://rpggeek.com/rpg/56388) | 0a Combine | Repeat attacks within a turn. Apply escalating penalties only to qualifying actions and reset at the correct turn boundary. |
| 74 | [Traveller (Mongoose)](https://rpggeek.com/rpg/499) | 7b Combine | Advance a ship’s repayment schedule. Settle one instalment from shared funds and preserve the next due date across a time skip. |
| 75 | [Warhammer Fantasy Roleplay (3rd Edition)](https://rpggeek.com/rpg/2775) | 0f Extend | Replace eligible characteristic dice according to stance. Keep delay and exertion outcomes distinct from the pass result. |
| 76 | [Basic Fantasy Role-Playing Game](https://rpggeek.com/rpg/2147) · [Reference](https://rules.moddable.games/basic-fantasy/rules/part-5-the-encounter/) | 6 Combine | Use a reaction table for an initial encounter and morale for a later withdrawal. Change only the former and repeat both checks. |
| 77 | [Rogue Trader](https://rpggeek.com/rpg/547) | 0b Combine | Use shared wealth as an acquisition threshold modified by rarity and scale. A successful check need not debit the rating as currency. |
| 78 | [Primetime Adventures (1st, 2nd & 3rd Editions)](https://rpggeek.com/rpg/840) · [Reference](https://www2.tgd-inc.com/kcw/R2/Entries/2010/5/18_RPG___Primetime_Adventures%2C_2E_%282005%29_%5B____%5D.html) | 5f Extend | Schedule a spotlight episode. Change who has greater presence and transfer audience rewards to the intended player. |
| 79 | [Vampire: The Masquerade](https://rpggeek.com/rpg/421) | 0b Combine | Bind per-turn expenditure and maximum reserve to generation. Change one limit and verify the other still constrains play. |
| 80 | [7th Sea](https://rpggeek.com/rpg/199) | 0b Combine | Spend a drama die on a permitted check and prevent that spent die from also counting at settlement. |
| 81 | [Polaris: Chivalric Tragedy at Utmost North](https://rpggeek.com/rpg/602) | 5f Extend | Rotate protagonist and opposition duties. Limit each response to the current speaker’s authority and resume an unfinished negotiation. |
| 82 | [Brindlewood Bay](https://rpggeek.com/rpg/63139) · [Reference](https://www.gauntlet-rpg.com/uploads/7/7/8/1/77811662/brindlewood_bay_play_sheets_1.pdf#page=1) | 5g Extend | Form a theory from distinct clues and obtain agreement. Resolve whether the proposal becomes true without requiring a preselected culprit. |
| 83 | [Changeling: The Lost](https://rpggeek.com/rpg/3211) | 5c Extend | Bind participants to a pledge with obligations, duration and sanctions. Apply a breach once and refuse a claim after expiry. |
| 84 | [Thousand Year Old Vampire](https://rpggeek.com/rpg/51034) · [Reference](https://timhutchings.itch.io/tyov) | 8j Extend | Fill memory capacity, move one memory to a diary and lose access to the diary. Compare active knowledge with recorded history. |
| 85 | [Vampire: The Masquerade (5th Edition)](https://rpggeek.com/rpg/48533) | 0f Extend | Substitute hunger dice into a fixed-size pool. Keep the total constant and change which die produced a critical result. |
| 86 | [Vampire: The Dark Ages](https://rpggeek.com/rpg/386) | 5d Extend | Judge an act against a chosen moral code. Change the code and compare the next test without changing the recorded act. |
| 87 | [Symbaroum](https://rpggeek.com/rpg/28932) | 6 Combine | Cross a corruption threshold, clear temporary marks and preserve permanent marks. Check the remaining threshold consequences. |
| 88 | [Mage: The Ascension](https://rpggeek.com/rpg/424) | 5e Extend | Propose an improvised effect. Check the required domains and witness context before resolving risk and recording any backlash. |
| 89 | [Doctor Who Roleplaying Game](https://rpggeek.com/rpg/4241) · [Reference](https://cubicle7games.com/media/pdf/Doctor-Who-Print-friendly-Character-Sheet.pdf#page=2) | 0a Combine | Order participants by declared action category. Change a declaration and re-evaluate priority before anyone acts. |
| 90 | [Kult (1st Edition)](https://rpggeek.com/rpg/971) | 0b Combine | Track a signed balance. Crossing the positive and negative thresholds must unlock distinct effects, including on return through zero. |
| 91 | [Ars Magica (3rd Edition)](https://rpggeek.com/rpg/1031) · [Reference](https://www.atlas-games.com/ars-magica/ars-magica-legacy-line-page/product_tables/AG0203) | 5f Extend | Switch from a personal specialist to a shared supporting character between scenes. Keep the group’s resources separate from either sheet. |
| 92 | [Basic Dungeons & Dragons](https://rpggeek.com/rpg/389) | 6 Combine | Bind an encounter reaction to the selected spokesperson. A changed modifier alters the first response without changing the opposition roster. |
| 93 | [MÖRK BORG](https://rpggeek.com/rpg/56344) | 8b Combine | Trigger a calendar omen and record the selected event. Apply the terminal rule at the configured count and block later turns. |
| 94 | [Advanced Dungeons & Dragons (1st Edition)](https://rpggeek.com/rpg/191) | 5e Extend | Choose a known spell for memorisation, cast it and require the correct study opportunity before it returns. |
| 95 | [Shadow of the Demon Lord](https://rpggeek.com/rpg/27061) · [Reference](https://www.kickstarter.com/projects/432417423/shadow-of-the-demon-lord/faqs) | 0b Combine | Cancel opposing bonus and penalty dice before rolling. Apply only the largest remaining adjustment and compare an exact cancellation. |
| 96 | [The World of Darkness](https://rpggeek.com/rpg/408) | 0f Extend | Reduce a pool to zero. Switch to a chance die with its own exceptional result rules and check the subsequent normal test. |
| 97 | [Mythic Role Playing](https://rpggeek.com/rpg/1510) · [Reference](https://www.wordmillgames.com/mythic-rpg.html) | 5g Extend | Ask an oracle question with chosen odds and current chaos. Preserve the answer, an event trigger and the player’s interpretation separately. |
| 98 | [RuneQuest (3rd Edition)](https://rpggeek.com/rpg/762) | 6c Combine | Schedule attacks by strike rank. Delay one participant and resume at the right point without repeating an earlier action. |
| 99 | [The Burning Wheel (Revised Edition)](https://rpggeek.com/rpg/798) | 0g Extend | Resolve a scripted argument and negotiate the required compromise. Persist the accepted terms separately from the winning side. |
| 100 | [Cheat Your Own Adventure](https://rpggeek.com/rpg/26495) · [Reference](https://www.cheatyourownadventure.co.uk/CYOA.pdf#page=1) | 5f Extend | Collect proposed paths from other players. After a failed path, return control to the reader and resolve a different choice without rerolling. |

## Composition and evidence

Require three additional original projects from blank Studio Books. Every project must reach its authored conclusion without a model, hidden edits or unrecorded bookkeeping.

1. **A disputed investigation.** Use relationship permissions to obtain a clue, hear two competing theories, revise one after a challenge, agree terms and resolve it. Check a third seat's private view and carry the accepted fact into another session.
2. **A career across seasons.** Create a candidate, interrupt one career, earn advancement through attempts, research an effect and use it in an opposed exchange. Restart during a compromise, then transfer the agreed obligations to the next season.
3. **A solo history.** Answer an oracle question, insert a scene in the past, record an experience and place a memory in an object. Lose access, continue with a different body and finish using only current knowledge. Compare with the archived chronology.

For every rank, record the exact edition, source section, first uncovered decision, authoring control, Rust reader, expected and observed offer, downstream change and unaffected neighbour. Apply the [seated proof](blank-book-playable-games.md#seated-proof) including broken binding, repair, save, reopen, publish, install, no Python evaluation, refusal, retry, restart and replay. Inspect keyboard and seat-specific controls. Keep unverified rulings and physical dependencies visible. No one test certifies a whole game.

On a later ranking refresh match RPGGeek record links before comparing positions. Preserve useful tests for departing games and check returning entries for changed edition groupings.
