# M19 proof: scoring, endings and campaigns

What shows the five rows of [8b](blank-book-procedures.md#8b-scoring-endings-and-campaigns) and the row
[8i](blank-book-bgg-top-100.md#8i-playable-configurations-and-modules) to work, and what they do not do. Every test named here plays a book at a table with the released rules, or writes one in Studio
from an empty book. Run them with:

```
cd core && cargo test --locked --test play -- scores hands campaigns going_back game_modules lamplighters
cd studio && cargo test --locked -- play_rules
```

**Source revision:** 0715d670. `cargo enedi gate` passed on it on 2 January 2027, with Studio's browser
build in place. Later commits bring in other milestones' work, which GitHub's checks cover.

Sign-off stays with Justin. The rest of M19 (rows 8f and 8g) is not part of this record.

## The table tests of 8b and 8i

Files: `scores`, `hands`, `campaigns`, `going_back`, `game_modules` and `lamplighters` in `core/tests/play/`.

| Row | What the table test asks | Where it is shown |
| --- | --- | --- |
| Scoring and objectives | Complete two overlapping goals. Switch from adding them up to only the best | `scores::goals_add_up_or_only_the_best_one_counts` |
| | Reveal one private goal at settlement and keep another secret | `scores::a_hidden_line_comes_out_at_the_end_and_a_secret_one_keeps_its_name` |
| End conditions | One action meets a win and a loss. Switch which comes first | `scores::one_action_meets_a_win_and_a_loss_and_the_list_decides` |
| | Finish equal turns when the book says so | `scores::a_tied_round_is_played_out_and_the_tie_is_broken_as_written`, `scores::everyone_else_has_one_more_turn`, `scores::a_turn_that_ends_with_its_action_counts_towards_the_last_round` |
| | Tie-breaks in order, a shared win, or no winner | `scores::a_tie_goes_by_the_next_rule_or_to_nobody` |
| | The whole table wins or loses together | `scores::a_table_that_works_together_wins_or_loses_as_one` |
| | Refuse play after the end, and still show the result | `scores::a_tied_round_is_played_out_and_the_tie_is_broken_as_written` |
| Hands and series | End a hand without ending the match, pass the start on, keep the score and clear temporary effects | `hands::a_hand_ends_without_the_match_and_the_match_ends_when_it_is_decided` |
| | End early when nobody can catch up | the same test |
| | The pieces go back to where they start on a board | `hands::the_pieces_go_back_to_where_they_start_for_the_next_hand` |
| | Matches that make a series, and players who drop out of it | `hands::matches_make_a_series_and_play_goes_on_until_one_is_left` |
| Campaigns | Choose a branch, retire a card, unlock a rule, and reload the next scenario with exactly those changes | `campaigns::chosen_things_go_on_and_the_rest_begins_again` |
| | A new campaign and the other branch stay as they were | `campaigns::another_branch_and_a_new_campaign_stay_as_they_were` |
| | A closed, missing or unfitting way changes neither save | `campaigns::a_way_that_is_closed_or_missing_changes_nothing` |
| | A character who leaves for good stays out | `campaigns::whoever_retires_stays_out_of_every_scenario_after_it` |
| Checkpoints | Refuse to go back past something that was shown | `going_back::nobody_goes_back_past_what_cannot_be_forgotten` |
| | Go back, play on differently, and keep the first play as it was | `going_back::everybody_agrees_to_go_back_and_the_old_play_is_kept` |
| | A repeated answer counts once, on its own branch | the same test |
| | A refused action keeps and closes nothing | `going_back::a_refused_action_keeps_and_closes_nothing` |
| | One player says no, or the host alone decides | `going_back::a_no_keeps_the_game_as_it_is`, `going_back::the_host_alone_can_decide_and_the_dice_fall_as_the_book_says` |
| Modules (8i) | A box without its scenario does not start, and says which piece is missing. Repair it | `game_modules::a_table_without_a_needed_piece_never_starts` |
| | Change the number of players, and check that there are cards enough | `game_modules::cards_are_counted_for_the_players_and_the_modules_chosen` |
| | Two tables with other modules each open again as they were. What a module gives is gone only where it is not played | `game_modules::what_a_module_gives_is_only_where_it_is_played` |
| | A game that no choice of modules can play is not published | `game_modules::a_game_no_choice_of_modules_can_play_is_not_published` |

## What finishes the milestone

- **From an empty book.** `studio/src/tests/play_rules/` has `scoring`, `hands`, `campaigns`, `going_back`
  and `modules`.
  Each starts with an empty book and sets its pages with the pointer, and some controls with the keyboard alone.
  Mistakes say what to mend before publishing.
- **Refusals change nothing.** `Project::refuse` compares the whole table before and after each refused action.
  The campaign and going-back tests compare the saved campaign after a closed way, a repeated answer and a
  request from the wrong person.
- **Restart and replay.** The tests restart between hands, between scenarios, and while the question whether to
  go back is open. `proof()` and `replays()` then play the game again from its record.
- **Nothing hidden shows.** Hidden and secret score lines, the next deal, what a campaign carries along and the
  kept moments are looked for in everything another player is sent.
- **A second use with other words.** Lamplighters uses scoring, nights that make a match, two scenarios,
  retirement, going back and a module with its own words: the three tests in `lamplighters`. The module
  tests play the same book with two sets of words.
- **A shipped game.** Lamplighters is in the library with two adventures, Wick Street and The Harbour Contract.

## Limits

- A score line counts one number that a player has. Scoring a pattern on a board belongs to M15, and matching
  sets of cards to M13. A step can put either into a number first.
- What goes on to the next scenario is what the book names: numbers, piles of cards, conditions, what was
  learned, equipment and who plays. The state of a board and permanent marks on one do not go along yet.
- A rule is unlocked within the book as it was published. The way on cannot bring in a changed book.
- Between hands nobody exchanges cards with a side deck, and there is no button for a rematch. A new campaign of
  the same scenario serves as one.
- The book cannot make players forget. What they learned after a moment stays known when the table goes back,
  or closes that moment, as the author chooses.
- At most ten moments are kept, and two hundred hands are played in one match.
- Modules are chosen in the adventure, or on the page that tries a game. Players do not pick them at the table.
- A module brings cards, deals and whatever a rule gives while it is played. It does not add rules, characters or
  places of its own, and there is no tutorial that unlocks one.
- An opening deal can name one module. A deal for two at once needs a third module that needs both.
