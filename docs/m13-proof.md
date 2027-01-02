# M13 proof: cards and piles

What shows each part of M13 to work, and what it does not do. Every test named here
plays a book at a table with the released rules, or writes one in Studio from an empty
book. Run them with:

```
cd core && cargo test --locked --test play -- card_ tricks
cd studio && cargo test --locked -- play_rules::card_ play_rules::tricks
```

**Source revision:** not recorded yet. `cargo enedi gate` runs once all of M13 is on the main branch, and
its revision goes here.

Sign-off stays with Justin.

## The table tests

Files: `core/tests/play/`.

| Row | What the table test asks | Where it is shown |
| --- | --- | --- |
| Decks (1a, 1i, 1j) | Two printings share a limit, and a locked list stays as it was | `card_lists::equal_printings_share_a_limit_and_a_locked_list_stays` |
| | Two seats build from one collection with a scarce card. Only one can lock it | `card_lists::a_shared_collection_has_one_copy_for_whoever_takes_it_first` |
| Identity (1a, 1k) | A borrowed card goes back to its owner, and the copy made for play is gone | `card_ties::a_card_goes_back_to_its_owner_and_its_copy_is_gone` |
| | An old target does not find a card that left and came back | `card_ties::an_effect_does_not_find_a_card_that_left_and_came_back` |
| Deal, mulligan, draft (1a) | Three seats pick in secret and pass after all have picked. The direction turns | `card_drafts::three_seats_pick_in_secret_and_the_packs_go_left_and_then_right` |
| | A second mulligan is refused | `card_drafts::a_hand_is_dealt_again_once_with_one_card_less` |
| Search and order (1a, 1m) | Look at three, keep one, put two back in order, and read the next draw after a restart | `card_order::a_player_looks_at_three_keeps_one_and_puts_two_back_in_order` |
| | Discard three, turn the pile over without a shuffle and draw | `card_order::a_pile_turned_over_without_a_shuffle_keeps_its_order` |
| | A hand that keeps its order takes a card beside another | `card_order::a_card_goes_beside_another_in_a_hand_kept_in_order` |
| Attach and layers (1a, 1l) | Cards lie under others with one side showing, and part when they leave | `card_ties::cards_lie_under_others_and_part_when_they_leave` |
| Tricks (1a) | Following is compulsory, trump changes, and the winner leads | `tricks::three_seats_play_a_trick_and_a_restart_keeps_it`, `tricks::another_game_plays_low_with_a_turned_up_trump`, `tricks::the_winner_of_each_trick_leads_the_next_and_a_restart_keeps_it` |
| Climbing (1a) | Beat a pair, pass, and lead again | `card_groups::a_pair_is_beaten_and_passing_clears_the_table` |
| Sets and runs (1a) | Lay a run down, and another player adds to it | `card_groups::a_run_is_laid_down_and_another_player_adds_to_it` |
| Columns (1g) | A run moves as one, the card under it turns up, and a whole run leaves | `card_columns` |
| Offers (1h) | The place of a card sets its strength, and a covered card waits for the last one over it | `card_offers` |
| Tableau, trashing and costs (1a) | What lies in the garden makes the next card cheaper, and used cards come back or leave the deck for good | `card_game` |
| Card parts (1e) | Another card leads and the halves stay the same. Two halves that do not go together are refused | `card_parts::the_top_of_one_card_goes_with_the_bottom_of_another_in_either_order` |
| | The second part has become impossible: skipped, or another action stands in | `card_parts::a_part_that_has_become_impossible_is_left_out_or_replaced` |
| Places in a row (1e) | A card goes in first, others move on, and what falls off comes back. Edges that fit are counted | `card_parts::a_tile_pushes_the_others_on_and_what_falls_off_comes_back` |
| Mixed draws (1f) | A blank die and a blank card miss, and a blank that came as a bonus does not | `card_pulls::a_blank_that_came_as_a_bonus_is_no_miss` |
| | Two that go on, one that stops and one to compare are four cards, and the next draw is the same after a restart | `card_pulls::two_that_go_on_one_that_stops_and_one_to_compare_are_four_cards` |
| | A draw that says nothing about an empty pile is refused, and no chain is endless | `card_pulls::an_empty_deck_stops_refuses_or_is_shuffled_again` |
| Claims (1n) | Deals that look the same and differ in hidden hands get the same answer. The last card in view lets the claim through | `card_claims::a_claim_says_the_same_whoever_holds_the_card_that_beats_it` |
| | A colour and number that was said is taken. Only having no colour left ends the game | `card_claims::a_colour_that_was_said_is_taken_and_no_colour_left_ends_the_game` |

## What finishes the milestone

- **From an empty book.** `studio/src/tests/play_rules/` has `tricks`, `card_groups`, `card_deals`,
  `card_columns`, `card_lists`, `card_ties`, `card_offers` and `card_parts`. Each starts with an empty book,
  makes its cards and rules with the pointer and some with the keyboard alone, publishes it and plays it.
- **Refusals change nothing.** `Project::refuse` compares the whole table before and after each refused
  request, among them cards that are no longer there, answers from the wrong seat and answers sent twice.
- **Restart and replay.** The tests restart with a question open. `proof()` restarts once more, compares
  every view, sends every command a second time and plays the game again from its record.
- **Nothing hidden shows.** Hands, packs, picks and face-down cards are looked for in the other seats' views.
  Two tests in `core/src/card_moves.rs` read everything another player's program is sent while somebody looks at
  cards or drafts: `what_somebody_looks_at_and_keeps_is_in_nothing_another_seat_is_sent` and
  `a_pick_in_a_draft_is_in_nothing_another_seat_is_sent`.
  A claim is worked out from all unseen cards together, so its answer cannot depend on who holds which.
- **A second use with other words.** Each new step serves at least two unrelated books, such as the two trick
  games in `tricks`, and the parts, lines and draws that are in the play tests and in Studio's own.
- **A shipped game.** Underhedge is played with these steps from start to end:
  `card_game::a_game_is_played_until_a_garden_blooms`.

## Limits

- Deck changes between two games of a campaign (8k) wait for M19, which carries things between games.
- In columns every card of the book lies once. Two equal cards need two entries.
- Registering a list again replaces the one that was kept.
- Which side of an attached card shows is set in the step and is not asked.
- The number of picks and of rounds in a draft is a fixed number.
- A claim compares sets of up to five cards, and is refused when more than 60,000 sets would have to be looked
  at. It counts every card nobody can see, also one that lies in a hidden pile out of the game.
- The cards of a drawn chain lie open. A chain drawn into a hidden hand needs steps of its own.
- Cards along a line have no timers of their own. Moving the line on is what counts them down.
- Overlap is a list of layers and sides. Where a card covers another on the table is not drawn from artwork.
