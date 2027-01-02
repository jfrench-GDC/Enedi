# Save forms and the rules that can play them

Enedi has one set of rules, written in Rust. Older versions also had a set in
Python. A save that needs the Python rules is refused, and its file stays as it
was. No save is ever moved from one set of rules to the other.

`core/tests/save_versions.rs` tries each line of the first two tables.
`core/tests/old_saves.rs` tries the third.

## The form of the file

SQLite keeps the number in `user_version`. The file is only brought up to the
newest form once it is known that this version can play it.

| Form | What it added | What happens |
| --- | --- | --- |
| 0 and 1 | Campaigns, with no word on rules, dice or scenario revision | Refused as an older game. Only the Python rules were there to play it. |
| 2 | `procedure_state`, `roller_state` and `runtime` on each campaign | Decided by the executor it names |
| 3 | Indexes for Stats | Decided by the executor it names |
| 4 | `session_host`, the live table | Decided by the executor it names |
| Newer than 4 | Not known here | Refused as a game from a version that this one does not know |

## The executor that a campaign names

The name is in `procedure_state.executor`.

| Name | What happens |
| --- | --- |
| `rust` | Opens |
| None, and nothing was played | Opens |
| None, but something was played | Refused as an older game. Python played every game before the name was saved. |
| `python` | Refused as an older game |
| Anything else | Refused as a game from a version that this one does not know |

A save of form 2 or 3 has no live table to go on with. When it is opened with its
scenario, the game begins again where the scenario does.

`procedure_sessions.executor` repeats the name for tables that the Python host
ran. An empty value there means `python`. The campaign's own name decides.

## Games that were part of the app

The shipped games once had their rules in code. They kept their saves in
`<save>.catalog.sqlite`, and the campaign's `runtime` says which rules it began
with. Every shipped game is now a rulebook, so these saves are refused:

| Save | What happens |
| --- | --- |
| A shipped game begun before it had a rulebook | Refused as an older game until a new one is started |
| No `runtime` | Refused as an older game |
| `runtime` whose checks do not name `rust` | Refused as an older game |
| A decision or a half-thrown roll that the Python table left open | Refused as an older game |

## What the person reads

An older game: "This game was made with an older version of Enedi and can no
longer be played. Its save was left as it is. You can start a new game."

An unknown version: "This game was made with a version of Enedi that this one
does not know. Its save was left as it was. You can start a new game."

## Games kept from earlier releases

`core/tests/kept` holds games that a release's own table host played, each with its
save, the scenario and rulebook of that release, and what every person at the table saw.
`core/tests/kept_games.rs` opens each one with today's host. Nothing that somebody saw
may be missing, the next steps must work, and the game must open a second time. A page
may gain things. What it shows differently on purpose is listed in `CHANGED`, with why.

| Release | Games |
| --- | --- |
| build 374 | A game of two seats and a GM, which stops while the GM is asked something |
| build 395 | The same, a shipped game that stops at a player's choice, and a shipped card game for three seats |
| build 446 | The same three |

**Keep a release's games** when the form of the file changes, and for a release that went
to people outside. The test fails while no kept save has the newest form. Build
`enedi_host` from the release's tag, unpack that tag's `engine` folder, and run:

```sh
cargo run --manifest-path core/Cargo.toml --example keep_game -- HOST ENGINE build-446
```

Never make a kept save again with a newer version: a save that today's code wrote says
nothing about an older one. The steps of each game are in `core/tests/kept/games`.

`cargo enedi quality verify-older` opens the books themselves. It reads every release's
tag, and today's host has to find each game and rulebook that it shipped ready to play.
Death to Dice is left out, because it ships as a title and no release could play it.

## What the Python rules answered

Those results are kept as fixed values: `core/tests/recorded` and
`core/tests/recorded_tables` for whole games, and
`engine/tests/python_games/answers.json` for the rebuilt ones. Nothing runs
Python to read them.
