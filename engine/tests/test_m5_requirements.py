"""The Rust proofs behind requirements 21, 23, 27 and 28.

Each requirement has several clauses, and the tests for them sit beside the
code in core and Studio. One test here runs all of a requirement's proofs, so
the register can name them together. A proof that is ignored, renamed away or
failing fails the requirement.
"""
from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def run(*argv: str, cwd: Path = ROOT) -> str:
    env = {**os.environ, "DM_PYTHON": sys.executable, "RUNE_PERF_WARN": "0"}
    done = subprocess.run(
        argv, cwd=cwd, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
    assert done.returncode == 0, f"{' '.join(argv)}\n{done.stdout[-3000:]}\n{done.stderr[-3000:]}"
    return done.stdout


def proofs(crate: str, *arguments: str) -> set[str]:
    """Run one crate's tests that match, and name the ones that passed."""
    said = run("cargo", "test", "--locked", *arguments, cwd=ROOT / crate)
    results = dict(re.findall(r"^test (\S+) \.\.\. (\w+)", said, re.M))
    assert set(results.values()) == {"ok"}, results
    return {name.rsplit("::", 1)[-1] for name in results}


def studio(requirement: str) -> set[str]:
    run("cargo", "build", "--locked", "--bin", "enedi_host", cwd=ROOT / "core")
    return proofs("studio", "--bin", "studio", "--", requirement)


def test_requirement_21_the_scenario_is_played_by_every_seat() -> None:
    held = proofs("core", "--test", "scenario_play", "requirement_21")
    assert held >= {
        "requirement_21_a_rule_teaches_one_seat_and_opens_its_door_journal_and_links",
        "requirement_21_each_seat_and_a_spectator_see_only_what_they_may",
        "requirement_21_the_human_gm_reveals_to_one_seat_and_players_cannot",
        "requirement_21_an_ai_gm_has_only_the_permissions_the_gm_gave",
        "requirement_21_a_retry_changes_nothing_twice_and_a_failed_save_changes_nothing",
        "requirement_21_the_desk_paths_play_the_scenario_for_their_own_seat",
        "requirement_21_a_person_runs_the_whole_game_to_its_ending_without_a_model",
        "requirement_21_a_rule_that_ends_the_game_ends_it_for_the_table",
    }


def test_requirement_23_the_book_reads_the_rule_the_engine_runs() -> None:
    held = proofs("core", "--lib", "requirement_23") | studio("requirement_23")
    assert held >= {
        "requirement_23_an_entry_moves_into_the_engine_and_is_written_once",
        "requirement_23_a_book_with_no_document_becomes_one",
        "requirement_23_a_procedure_reads_as_a_sentence",
        "requirement_23_a_rule_rests_on_what_it_reads_and_nothing_else",
        "requirement_23_no_field_changes_without_changing_the_words",
        "requirement_23_one_edit_reaches_its_words_its_play_and_only_its_evidence",
        "requirement_23_an_entry_moves_to_the_engine_and_undo_puts_it_back",
        "requirement_23_a_rule_written_in_the_book_opens_in_the_engine",
        "requirement_23_a_moved_table_clock_or_track_is_written_once",
        "requirement_23_a_travel_talk_or_clock_rule_is_read_and_goes_stale",
        "requirement_23_a_topic_and_an_alarm_are_read_in_the_book",
    }


def test_requirement_27_the_studio_model_works_across_its_parts() -> None:
    held = studio("requirement_27")
    assert held >= {"requirement_27_a_scenario_is_written_saved_reopened_and_played"}
    parts = {path.stem for path in (ROOT / "studio/src/model").glob("*.rs")}
    shared = (ROOT / "studio/src/model/mod.rs").read_text(encoding="utf-8")
    named = set(re.findall(r"^mod (\w+);", shared, re.M))
    # Each part is compiled into the model. `rulebook` lives beside the folder.
    assert parts - {"mod"} <= named, parts - named


def test_requirement_28_one_way_to_save_load_import_and_version() -> None:
    # A bare filter runs the library, the terminal program and every test file.
    held = proofs("core", "requirement_28") | studio("requirement_28")
    assert held >= {
        "requirement_28_a_save_changes_both_files_or_neither",
        "requirement_28_a_stale_draft_is_refused_when_either_file_moved",
        "requirement_28_a_copy_keeps_every_field_the_journal_and_the_files",
        "requirement_28_an_export_comes_back_the_same_in_yaml_and_json",
        "requirement_28_a_failed_kit_leaves_no_scenario_and_no_one_elses_files",
        "requirement_28_a_ruleset_is_saved_once_and_a_stale_page_is_refused",
        "requirement_28_a_scenario_goes_through_the_terminal_and_keeps_every_field",
        "requirement_28_the_terminal_gives_the_reasons_studio_gives_and_writes_nothing",
        "requirement_28_a_scenario_keeps_itself_from_import_to_a_reopened_table",
        "requirement_28_a_design_edit_saves_the_file_and_the_game_goes_on_with_it",
        "requirement_28_a_scenario_goes_in_and_out_and_plays_the_same",
        "requirement_28_the_design_sheet_saves_on_a_table_with_attached_rules",
        "requirement_28_an_added_chapter_keeps_its_words_place_and_reader",
        "requirement_28_an_import_names_the_pdf_text_it_left_out",
        "requirement_28_a_json_scenario_with_escaped_letters_is_imported",
    }
    # Saved games, their migration and their recovery.
    saves = ("old_saves", "save_versions", "campaign_backup")
    kept = proofs("core", *(word for name in saves for word in ("--test", name)))
    assert kept >= {
        "requirement_r6_each_save_form_opens_or_is_refused_by_the_executor_it_names",
        "a_save_from_a_newer_enedi_is_refused_in_plain_words",
        "a_backup_brings_the_campaign_back_and_keeps_the_one_it_replaces",
        "a_file_that_cannot_be_restored_changes_nothing",
    }
