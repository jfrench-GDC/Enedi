# Solitaire and programmed movement

Add these five decision tests to the [blank-book queue](blank-book-playable-games.md#build-order). The queue is open, and the [plan](plan.md#m9-to-m23--after-the-port) gives each row a milestone. This is a design review of selected rules, with original tests to build in Studio.

## 1g Piles and legal transfers

Use [Bicycle's Klondike](https://bicyclecards.com/how-to-play/klondike/) as the first small solo benchmark. It exercises dealing, partial visibility, selection, transfers, automatic reveals and an ending without a GM, opponent, campaign narrative or combat. The [existing zone and card procedures](blank-book-procedures.md#1a-cards-and-hidden-zones) already give cards identity and ordering. They need separate rules for **what can be placed**, **what can be picked up together** and **what must happen after a move**.

| Studio route | Author controls | Evidence |
| --- | --- | --- |
| Kit and Engine values | Choose ordered ranks, groups, suit and colour relationships, duplicate copies and low or high endpoints. | Rename every rank and replace colours with two symbols. Moves follow the bindings. Preserve distinct copies with the same face. |
| Table Designer | Create repeated piles. Pick deal order, starting count, increment, exposed end, face-up depth, overlap direction and stock destination. | Deal 52 cards into seven piles of one through seven with only the exposed card face up. Account for 28 in play and 24 in stock. Repair an oversubscribed deal before starting. |
| Engine, source | Choose exposed card, entire visible run or a valid exposed segment. Select adjacent-pair tests and whether a block moves directly or via legal single steps. | Refuse a buried card, a broken sequence and an illegal partial lift. A rejected drop neither flips nor reorders anything. |
| Engine, destination | Choose empty-pile rule, comparison against the contact card, capacity, foundation direction, suit restrictions and whether cards can return. | Allow a descending alternating placement and reject a same-colour one. Start an empty column with the permitted rank. Advance only the matching foundation. |
| Engine, stock | Pick packet size, partial final packet, playable waste depth, recycling order, pass limit and reset conditions. | With five cards in draw order A through E, draw three and play C. B becomes accessible. Draw D and E. Recycle without shuffling so the next draw order is A, B, D, E. A duplicate recycle cannot consume a pass. |
| Engine, after transfer | Order reveal, compulsory placement, complete-run removal and win checks. Set optional automation and undo boundaries explicitly. | Move a run, reveal exactly one newly exposed card and recompute choices. Reopen after a forced chain. A repeated request cannot reveal another card. |
| Published table | Support pointer and keyboard selection of a card or run, destination preview, cancel, deal again and restart the same deal. Bind hints to visible information. | Complete a deal using the keyboard. An oversize column remains navigable. A hidden face cannot be inferred through hints, accessible labels or an invalid drop. |

### Three deliberately different rulesets

- **Klondike.** Start with the cited whole-visible-run and draw-three rules. Finish a known winnable deal with four complete foundations. In separate publications enable partial runs and draw-one. Compare the first changed offers and preserve the old save. Choose recycling and undo policies explicitly where variants differ.
- **[FreeCell](https://freecell.com/guides/freecell-moving-multiple-cards).** A multi-card shortcut must correspond to a legal sequence of single-card moves. With one empty cell and one empty auxiliary column, transfer four correctly ordered cards to a compatible occupied column. When that empty column is itself the destination, only two can move under the same standard shortcut policy. Show the intermediate moves in Try It. Refuse a stale shortcut atomically if a required space is no longer free. If an intermediate step triggers a decision, stop at that decision.
- **[Spider](https://www.solitairebliss.com/spider-solitaire).** In a multi-suit game allow descending mixed-suit placement while permitting only same-suit descending runs to move together. Require a filled tableau before a stock row when configured. Complete a suited run, clear it as one unit, expose its successor and win on the final run. Verify all copies survive a restart.

**Avoid false losses.** A player with no tableau transfer may still draw, recycle or move to a foundation. Distinguish no legal action, a repeated arrangement, a player choosing to give up and a proven unwinnable deal. Do not promise a solver or declare defeat because a hint search stopped. Bind the terminal condition to the authored rule. Prove a blocked deal and a playable deal with no immediate tableau transfer.

## 6d Persistent command sequences

[Mechs vs. Minions](https://www.ultraboardgames.com/mechs-vs-minions/game-rules.php) combines drafting with a command line that survives across rounds. [Slot damage](https://www.rulespal.com/rulebooks/mechs-vs-minions.pdf#page=7) and [scrapping](https://www.rulespal.com/rulebooks/mechs-vs-minions.pdf#page=14) change what the player can edit. The existing sealed-order procedure covers committing choices. It needs a way to keep, edit and execute the same ordered slots repeatedly.

| Decision | Studio controls | Decisive test |
| --- | --- | --- |
| Program or scrap | Bind a shared draft, selection order, timer or untimed option, unclaimed cards, eligible slots and immediate alternatives for newly drafted cards. | Spend a fresh card to swap two eligible slots. Refuse scrapping a card already in the line. Retry cannot swap twice. |
| Stack or replace | Choose compatibility property, depth limit, overflow end, active instruction and power source. | Add a compatible fourth card to a three-card stack. Remove only the bottom card. Add an incompatible card and replace the entire stack. Show which action and strength will execute. |
| Damage and repair | Distinguish an immediate effect from a persistent overlay. Bind affected slot, edit lock, replacement instruction, repeat behaviour, repair cost and what is uncovered. | Cover a powered slot, refuse editing, execute its damage and continue to the next slot. Repair and recover the original cards in order. Resume after saving while covered. |
| Execute in order | Choose actor-first or slot-first scheduling, empty-slot behaviour, current facing, targeting time, optional choices and blocked instructions. Show the current position in the sequence. | Turn before moving. Swap the order and compare endpoints. A blocked legal instruction consumes only what the author specified. A forged edit advances nothing. |
| Resolve the board | Bind collision actions by mover and occupant, pushes, elimination, forced terrain movement, walls, spawn rules and shared objective damage. | Move into a smaller enemy, then test an ally and a movable objective against the same destination. A blocked push cannot overlap pieces. A forced slide stops at its boundary without triggering an infinite loop. |
| Advance the mission | Bind opposition and danger windows, recurring spawns, objective thresholds, loss priority and which slots persist. | Resume before enemy movement. Finish a round, retain the line and edit one slot next round. Test a successful objective and a loss before the next program runs. |

**Second benchmark.** In [RoboRally](https://retailers.renegadegamestudios.com/content/File%20Storage%20for%20site/Rulebooks/Robo%20Rally/RoboRally_Rulebook_WEB.pdf), resolve a register across robots and then activate board elements. Configure per-register priority, conveyor passes and round cleanup. Make a conveyor change the next movement and a robot's relative priority. Compare against completing one actor's entire line first. Persist the exact actor, register, board step and completed effects across a restart.

### Full seated run

Build a two-player escort mission from an empty Book. Draft, stack, turn, push the objective, take slot damage and pause after a mandatory displacement. Reload, finish the remaining commands, resolve the enemy wave, repair and complete the mission. Repeat with a changed collision rule and confirm an unrelated piece stays put. Then change the scheduler and verify the board acts between registers. Use keyboard alternatives to drag, stack and reorder.

Apply the [full seated proof](blank-book-playable-games.md#seated-proof) to both rows and all five variants. Save a broken draft, repair an invalid rank or missing slot target, reopen, publish and play from the installed copy. Compare Rust rehearsal, offers and commands with Python gameplay disabled. Check refusals, duplicate requests, failed saves, reload and replay. These tests establish individual capabilities only. Keep whole-game support open until independent blank-book playthroughs exist.
