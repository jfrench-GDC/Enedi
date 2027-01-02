# M12 proof: rule composition and timing

What shows each part of M12 to work, and what it does not do. Every test named here plays a book at a
table with the released rules, or writes one in Studio from an empty book. Run them with:

```
cd core && cargo test --locked --test play -- picked_things contested_checks changed_numbers paid_ways answered_events what_was_done whole_moves dice_duel
cd studio && cargo test --locked -- play_rules
```

**Source revision:** 3586efc9. `cargo enedi gate` passed on it on 2 January 2027, with Studio's browser
build in place. Later commits bring in other milestones' work, which GitHub's checks cover.

Sign-off stays with Justin.

## The table tests of 0b, 0c, 0d, 0f and 0h

Files: the eight named above, in `core/tests/play/`.

| Row | What the table test asks | Where it is shown |
| --- | --- | --- |
| Collections (0b) | Split five points between two targets. Refuse a duplicate or too many. Remove a target while the question is open | `picked_things::five_points_are_split_between_two_and_asked_again_when_one_is_gone` |
| | Filter, rank, ties and nothing to choose from | `picked_things::the_rules_find_who_has_the_most_and_settle_a_tie`, `picked_things::too_little_to_choose_from_goes_as_the_author_says` |
| Modifiers (0b) | Add then double, and the reverse. Remove the source | `changed_numbers::what_changes_a_number_counts_in_the_authors_order_while_its_source_is_there` |
| | A number written down stays as it was | `changed_numbers::a_stored_number_stays_as_it_was_when_the_source_goes` |
| | A cycle is refused before publishing | `changed_numbers::changes_that_cannot_be_settled_are_not_published` |
| Payments (0b) | Alternative prices, a discount, another player who pays or declines | `paid_ways::a_price_is_paid_one_way_out_of_those_the_player_can_afford`, `paid_ways::another_player_is_asked_to_pay_a_price_with_a_discount_or_may_decline` |
| | Two contributors, one withdraws, no double spend, settled once, the rest given back | `paid_ways::a_pot_gives_back_only_one_share_and_settles_once` |
| Chance (0b) | Draw the last token, return it or not, and what an empty bag does | `what_was_done::an_empty_bag_does_what_its_author_wrote` |
| | A spinner whose parts grow and close | `what_was_done::a_part_of_a_spinner_can_close_and_another_open` |
| | Throw chosen dice again, a limited number of times | `picked_things::the_dice_a_player_picks_are_thrown_again` |
| Checks (0b) | The same dice with help counted differently, and a group | `contested_checks::the_same_dice_go_differently_when_help_counts_differently`, `contested_checks::a_group_passes_when_enough_of_it_reaches_the_number` |
| | Opposed, with a tie that is a result of its own | `contested_checks::two_roll_against_each_other_and_a_tie_goes_as_the_author_says`, `contested_checks::a_tie_can_be_a_result_of_its_own` |
| | Bank a result or risk it, and a wager | `contested_checks::a_player_banks_what_they_won_or_risks_it`, `contested_checks::a_wager_is_held_to_what_the_player_has` |
| Responses (0b, 0h) | Redirect, counter that answer, prevent part of the blow, with a restart two answers deep | `answered_events::a_blow_is_turned_back_that_is_denied_and_then_part_of_it_is_stopped` |
| | Only harm that was done has an aftermath | `answered_events::what_is_stopped_altogether_has_no_aftermath` |
| | Passing, priority, and forced changes before anyone is asked (0d) | `answered_events::a_blow_goes_where_it_was_turned_and_everyone_may_pass`, `answered_events::a_forced_answer_comes_first_and_priority_decides_who_is_asked` |
| | Being asked tells nobody who could answer | `answered_events::asking_everyone_tells_nobody_who_could_answer` |
| Grants and bans (0b) | Two sources allow one thing, one is switched off, the other removed, and which exception wins | `changed_numbers::two_sources_allow_the_same_thing_and_the_author_says_which_exception_wins` |
| Memory (0b) | Reward the second different action of a round, then of a scene | `what_was_done::the_second_different_thing_done_in_a_round_is_rewarded`, `what_was_done::a_scene_lasts_until_somebody_starts_the_next` |
| Whole decisions (0c) | Steps of two and three, with only one way on to five. Open the other way, then close both | `whole_moves::a_first_step_is_offered_only_when_the_rest_can_follow` |
| | Optional use, and a refused choice that uses nothing | `whole_moves::a_free_choice_keeps_every_way_that_can_be_finished`, `whole_moves::an_answer_that_leads_nowhere_is_refused_and_uses_nothing` |
| Pay now, choose later (0d) | Look at a target again after another player's answer | `picked_things::what_was_picked_is_checked_again_after_an_answer` |
| Dice with jobs (0f) | Two dice make the total and the third gives the effect by its size. One die cannot do both. Restart while choosing | `picked_things::each_die_gets_one_job` |

## What finishes the milestone

- **From an empty book.** `studio/src/tests/play_rules/` has `what_is_picked`, `what_changes`,
  `what_it_costs`, `what_is_answered` and `what_was_done`. Each sets its steps with the pointer and some with the
  keyboard alone, saves the book, opens it again and plays it.
- **Refusals change nothing.** `Project::refuse` in the play tests compares the whole table before and after
  each refused request.
- **Restart and replay.** The tests restart with questions open. `proof()` restarts once more, compares every
  view, sends every command a second time, and plays the game again from its record.
- **Nothing hidden shows.** `changed_numbers::a_shown_value_cannot_give_away_what_only_the_gm_sees`,
  `whole_moves::a_rule_that_would_give_a_secret_away_is_not_published` and
  `whole_moves::looking_ahead_stops_at_the_dice`.
- **A second use with other words.** A piece's two steps and a fee asked for after the goods are chosen use the
  same look ahead: `whole_moves::an_action_that_cannot_be_finished_is_not_begun`. A blow in `answered_events` and
  the lanterns of `dice_duel` use the same answers.
- **A shipped game.** Gutterlight Duel uses answers to answers, dice thrown again, a spinner, counted actions, a
  changed number and an offer that can be finished. `dice_duel` plays it from a copy of its own file until a light
  goes out.

## Limits

- After each answer everybody may answer again. An author cannot yet choose to settle a whole chain first.
- An answer is asked of one seat at a time. Secret answers given together belong to M14.
- Looking ahead tries 300 answers and then leaves the rest on offer. It never looks past dice, hidden cards or
  another player's choice.
- Comparing whole positions, such as a repeated position in chess, and claims about them are not built.
- A spinner is at most 1,000 wide.
- Gutterlight Duel has no cover picture, so its card shows initials.
