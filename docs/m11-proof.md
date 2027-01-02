# M11 proof: turns, phases and who answers

What shows each part of M11 to work, and what it does not do. Every test named here
plays a book at a table with the released rules, or writes one in Studio from an empty
book. Run them with:

```
cd core && cargo test --locked --test play -- whose_turn set_up teams_and_roles who_answers struggle
cd studio && cargo test --locked -- play_rules
```

**Source revision:** f2b3a0cf. `cargo enedi gate` passed on it on 2 January 2027, with Studio's browser
build in place. Later commits bring in other milestones' work, which GitHub's checks cover.

Sign-off stays with Justin.

## The table tests of 0a and 0e

Files: `whose_turn`, `set_up`, `teams_and_roles` and `who_answers` in `core/tests/play/`.

| Row | What the table test asks | Where it is shown |
| --- | --- | --- |
| Setup | Start at two and four seats, and change the deal size | `set_up::the_deal_follows_the_number_of_players_and_the_variant` |
| | A game with too few cards makes no campaign | `set_up::a_table_the_rules_cannot_serve_never_starts`, `set_up::a_game_with_too_few_cards_is_not_published` |
| | Restart during a setup choice without dealing twice | `whose_turn::what_players_settle_first_survives_a_restart_and_is_asked_once` |
| | The first player is drawn once | `set_up::chance_chooses_who_starts_and_keeps_to_it` |
| Roles, teams, control | Control moves and the character stays its owner's. The earlier player is refused | `teams_and_roles::a_character_in_another_hand_refuses_its_own_player` |
| | A team sees its shared hand and learns no hidden role | `teams_and_roles::a_team_shares_its_pile_and_learns_no_secret_role` |
| | Several characters for one player | `teams_and_roles::each_character_of_one_player_has_a_move_of_its_own` |
| Phases and turns | Extra turn, skipped turn, end of a phase or round | `whose_turn::a_rule_gives_a_turn_takes_one_away_and_ends_a_phase_or_a_round` |
| | Reverse order, an end after passes in a row, an action that resets the count | `whose_turn::a_bid_after_a_pass_starts_the_count_again` |
| | Initiative by a number, restart between phases | `whose_turn::the_fastest_acts_first_and_a_phase_runs_until_all_have_passed` |
| | A player who is out is passed over | `teams_and_roles::whoever_is_out_takes_no_turn_and_the_round_goes_on` |
| Budgets | A small action does not pay for one that has to be taken, and each limit starts again at its own time | `whose_turn::each_kind_of_action_runs_out_and_a_must_is_not_paid_by_another` |
| | One unit is spent while another can still act | `teams_and_roles::each_character_of_one_player_has_a_move_of_its_own` |
| | An action that ends the turn, a roll in it included | `whose_turn::the_winner_of_a_trick_goes_first_and_a_rule_ends_the_hand` |
| Seat changes | The only player who can answer is away: the question waits, and the one the book allows takes over | `teams_and_roles::a_character_in_another_hand_refuses_its_own_player` |
| | Somebody the book does not allow is refused | the same test, and `teams::tests::nobody_stands_in_for_a_character_a_rule_gave_to_somebody` |
| | No player receives what the deals and secret roles were drawn from, and the next game draws again | `native_host::tests::a_game_draws_its_own_chance_and_tells_no_player_what_it_was` |
| | Giving up, and being put out of the game | `teams_and_roles::whoever_is_out_takes_no_turn_and_the_round_goes_on` |
| | A phase that can never end is explained before publishing | `whose_turn::the_winner_of_a_trick_goes_first_and_a_rule_ends_the_hand`, `whose_turn::a_phase_nobody_can_choose_is_not_published` |
| Shared phases (0e) | Two players choose one phase. It is played once and both get the bonus | `whose_turn::a_phase_two_players_chose_is_played_once_and_rewards_both` |
| | One player enters the next season while another stays in the last | `whose_turn::one_player_moves_on_while_another_is_still_in_the_last_season` |
| | A player who passed can still take a permitted second action | the same two tests |

## What finishes the milestone

- **From an empty book.** `studio/src/tests/play_rules/` has `whose_turn`, `teams_and_roles` and
  `who_answers`. Each starts with an empty book, sets every part of it with the pointer and sets some with
  the keyboard alone, publishes it and plays it.
- **Refusals change nothing.** `Project::refuse` in the play tests compares the whole table before and
  after each refused request. `who_answers::a_seat_cannot_answer_in_the_name_of_another` and
  `who_answers::only_the_seat_that_was_asked_can_answer` send them as the wrong seat.
- **Restart and replay.** The tests restart with a question open, and `proof()` restarts once
  more, compares every view, and sends every command a second time, which changes nothing. It then plays the game again from its record.
- **Nothing hidden shows.** Secret roles and a team's cards are looked for in every other seat's whole view.
  A player who leaves the game keeps a secret role secret.
- **A second use with other words.** `whose_turn::a_game_with_other_words_plays_by_its_own_order`,
  `who_answers::the_same_step_serves_a_game_with_other_words`, and the two sets of words in
  `a_team_shares_its_pile_and_learns_no_secret_role`.
- **A shipped game.** Lantern Struggle has one phase in which everyone acts, and a new turn begins when all
  of them are done: `rebuilt_others::a_new_turn_waits_for_everyone_in_the_struggle`.

## Limits

- A limit on a kind of action counts for a character. A card or a piece has no budget of its own yet: the
  step that exhausts a card marks it, and no rule reads the mark. Cards belong to M13 and pieces to M15.
- A turn ends when its player or a rule ends it. It does not end by itself when nothing is left to do.
- The check that a deal has enough cards gives teams out in turn. A random team order that hands cards back
  to a pile the next team draws from can come out differently at the table.
- What a character begins with does not vary with the number of players. The deals do.
- Which phases were chosen, and by whom, is shown to everyone. A hidden choice belongs to M14.
- A season or an age of one player's own is a number that the author gives each character. The round counts
  for the whole table.
- Where a book lets anyone stand in, two players can both act for the same absent character. Each action
  is still checked as usual.
- The Actions page sets one requirement for an action, so "only for this team" takes the place of another.
