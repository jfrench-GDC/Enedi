# M20 proof: real time, communication and seat controls

What shows each part of M20 to work, and what it does not do. Every test named here plays a book at a
table with the released rules, or writes one in Studio from an empty book. Run them with:

```
cd core && cargo test --locked --test play -- timed_answers people_judge quiet_words pushed_pieces kept_drawings things_that_stand linked_tables parlour
cd studio && cargo test --locked -- play_rules live_tests
```

**Source revision:** not recorded yet. `cargo enedi gate` has still to run on the merged commit.

Sign-off stays with Justin.

## The table tests of 8a, 8c, 8d and 8e

Files: the eight named above, in `core/tests/play/`.

| Row | What the table test asks | Where it is shown |
| --- | --- | --- |
| Real time (8a) | An answer just before, exactly at and after the end | `timed_answers::an_answer_counts_up_to_the_last_moment_and_not_after_it` |
| | A timeout against an answer, and the first of several answers | `timed_answers::a_press_that_reached_the_host_in_time_beats_the_clock`, `timed_answers::the_first_answer_ends_a_race` |
| | A lost connection, a pause, and time that runs down over a game | `timed_answers::a_lost_connection_is_not_a_forfeit`, `timed_answers::only_who_may_stops_the_clock`, `timed_answers::time_can_come_from_a_balance_that_runs_down` |
| Communication (8a) | One player gets the signal. A forbidden or longer one is refused, and only a sent one is paid for | `quiet_words::a_message_reaches_only_who_it_is_for` |
| | Whether the others notice | `quiet_words::a_signal_from_a_list_can_stay_unnoticed` |
| Judgement (8a) | Measurements that differ, scoring that waits for the judge, and the same throw under another threshold | `people_judge::two_witnesses_who_differ_look_again`, `people_judge::a_disputed_measurement_waits_for_the_judge_and_then_counts` |
| Skill (8a) | The same push gives the same board and score, and less friction changes it | `pushed_pieces::the_same_push_goes_as_far_on_every_table_and_less_far_on_a_rough_one` |
| | An impossible start is refused | `pushed_pieces::a_piece_scores_where_it_stops_and_stays_for_the_others` |
| | Two ways of pushing that count the same | Studio: `pushed::a_blank_book_makes_a_board_and_both_ways_of_pushing_count_the_same` |
| Seats (8c) | By keyboard alone: a hidden draft, and a move the rules interrupt, each with the table closed half way | Studio: `a_keyboard_alone_finishes_a_hidden_draft_and_an_interrupted_move` |
| | A book whose only answer control was removed, and its repair | `pushed_pieces::a_question_without_a_control_on_any_page_is_not_published` |
| Shared device (8c) | Hand the screen on with an answer half made. Nothing of the last player stays | Studio: `a_shared_screen_is_covered_until_the_next_player_has_it` |
| Rulings (8c) | Correct a result and recount what came of it. Others must agree, and a ruling can be taken back | `people_judge::a_correction_needs_the_others_and_its_results_follow`, `people_judge::a_ruling_is_taken_back_and_what_it_changed_follows` |
| Drawings (8d) | Draw at once, a private layer, opening it again, and nobody's work lost | `kept_drawings::everybody_draws_at_once_and_no_work_is_lost`, `kept_drawings::a_layer_of_ones_own_stays_there` |
| | A person points at a mark, and the next rule goes on from it | `kept_drawings::a_map_grows_over_several_turns_and_a_mark_leads_the_next_rule` |
| Real things (8d) | Put a tower aside, and play waits until it stands again | `things_that_stand::a_tower_is_put_aside_and_play_waits_until_it_stands_again` |
| | It falls while it is set up again | `things_that_stand::a_tower_that_falls_stops_only_what_needs_it` |
| Linked tables (8e) | One deal, different decisions, an early look refused, each result taken once, a correction that changes no play record | `linked_tables::two_tables_play_one_deal_and_compare_when_both_are_done` |
| | A table that never finishes | `linked_tables::a_table_that_never_finishes_does_not_hold_up_the_rest` |
| | Level scores, and somebody seated twice | The unit tests in `core/src/linked_tables.rs` |

## What finishes the milestone

- **From an empty book.** `studio/src/tests/play_rules/` has `timed`, `measured`, `pushed`, `drawn` and `linked`.
  Each sets its steps with the pointer and some with the keyboard alone, and saves the book. All but `linked`
  play it in Try It too, which seats one table only.
- **Refusals change nothing.** `Project::refuse` in the play tests compares the whole table before and after
  each refused request.
- **Restart and replay.** The tests restart with questions open. `proof()` restarts once more, compares every
  view, sends every command a second time, and plays the game again from its record. Times are in the record,
  so a replay never looks at a clock.
- **Nothing hidden shows.** `timed_answers::sealed_answers_run_out_one_by_one_without_telling_who_is_late`,
  `people_judge::a_result_for_those_who_were_asked_stays_with_them` and the linked tables test, which reads
  every screen of one table for the other's score.
- **A shipped game.** Saltglass Parlour uses a secret question against the clock, a judge, a correction, a
  drawing, a push along a table and a whisper. `parlour` plays it from a copy of its own file to its last round.
- **Saves.** Only a book with linked tables adds anything to a save: a table named `linked_tables`, made when
  the tables are dealt. Older saves open as before.

## Limits

- Only a question to players can have a clock, not one to the GM.
- A drawing stays with its game. It does not go on to the next session of a campaign.
- The rules never check a real tower. What people say about it is kept as what they said, with who said it.
- All linked tables run on one computer, in one program. Players can join from elsewhere on the network, and
  the GM of the second table opens its desk from a link.
- Linked tables share the deal. Dice and shuffles after it are each table's own.
- Names at linked tables are labels to read, not accounts.
- Studio's pages for these steps were looked at 1280 wide, and the linked tables page also at 760.
