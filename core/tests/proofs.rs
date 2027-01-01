//! The proofs behind requirements 21, 23, 27 and 28.
//!
//! Each requirement has several clauses, and the tests for them sit beside the code in
//! core and Studio. One test here runs all of a requirement's proofs, so the register can
//! name them together. A proof that is ignored, renamed away or failing fails the
//! requirement.
//!
//! They start Cargo again and build Studio, so `Cargo.toml` leaves this file out of an
//! ordinary run of core's tests. The acceptance register and the gate name it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn cargo(part: &str, args: &[&str]) -> String {
    let mut command = Command::new(env!("CARGO"));
    // Cargo sets these for the test that is running. They name the wrong package, and
    // a crate that reads them would be built again each time they come and go.
    for (name, _) in std::env::vars_os() {
        let known = name.to_string_lossy();
        if ["CARGO_PKG_", "CARGO_MANIFEST_", "CARGO_BIN_"]
            .iter()
            .any(|start| known.starts_with(start))
        {
            command.env_remove(&name);
        }
    }
    let done = command
        .args(args)
        .current_dir(repository().join(part))
        .env("RUNE_PERF_WARN", "0")
        .output()
        .expect("cargo");
    let (out, err) = (
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr),
    );
    let end = |text: &str| -> String {
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(40)..].join("\n")
    };
    assert!(
        done.status.success(),
        "cargo {}\n{}\n{}",
        args.join(" "),
        end(&out),
        end(&err)
    );
    out.into_owned()
}

/// Run one crate's tests that match, and name the ones that passed.
fn proofs(part: &str, args: &[&str]) -> BTreeSet<String> {
    let said = cargo(part, &[&["test", "--locked"], args].concat());
    let line = Regex::new(r"(?m)^test (\S+)(?: - should panic)? \.\.\. (\w+)").expect("a pattern");
    let mut held = BTreeSet::new();
    for found in line.captures_iter(&said) {
        assert_eq!(&found[2], "ok", "{}", &found[1]);
        held.insert(found[1].rsplit("::").next().expect("a name").to_string());
    }
    held
}

fn studio(requirement: &str) -> BTreeSet<String> {
    cargo("core", &["build", "--locked", "--bin", "enedi_host"]);
    proofs("studio", &["--bin", "studio", "--", requirement])
}

fn holds(held: &BTreeSet<String>, wanted: &[&str]) {
    let missing: Vec<&&str> = wanted
        .iter()
        .filter(|name| !held.contains(**name))
        .collect();
    assert!(missing.is_empty(), "did not run: {missing:?}");
}

#[test]
fn requirement_21_the_scenario_is_played_by_every_seat() {
    let held = proofs("core", &["--test", "scenario_play", "requirement_21"]);
    holds(
        &held,
        &[
            "requirement_21_a_rule_teaches_one_seat_and_opens_its_door_journal_and_links",
            "requirement_21_each_seat_and_a_spectator_see_only_what_they_may",
            "requirement_21_the_human_gm_reveals_to_one_seat_and_players_cannot",
            "requirement_21_an_ai_gm_has_only_the_permissions_the_gm_gave",
            "requirement_21_a_retry_changes_nothing_twice_and_a_failed_save_changes_nothing",
            "requirement_21_the_desk_paths_play_the_scenario_for_their_own_seat",
            "requirement_21_a_person_runs_the_whole_game_to_its_ending_without_a_model",
            "requirement_21_a_rule_that_ends_the_game_ends_it_for_the_table",
        ],
    );
}

#[test]
fn requirement_23_the_book_reads_the_rule_the_engine_runs() {
    let mut held = proofs("core", &["--lib", "requirement_23"]);
    held.extend(studio("requirement_23"));
    holds(
        &held,
        &[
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
        ],
    );
}

#[test]
fn requirement_27_the_studio_model_works_across_its_parts() {
    let held = studio("requirement_27");
    holds(
        &held,
        &["requirement_27_a_scenario_is_written_saved_reopened_and_played"],
    );
    // Each part is compiled into the model. `rulebook` lives beside the folder.
    let folder = repository().join("studio/src/model");
    let shared = std::fs::read_to_string(folder.join("mod.rs")).expect("the model");
    let mut parts = 0;
    for file in std::fs::read_dir(&folder).expect("the model") {
        let path = file.expect("a part").path();
        let name = path
            .file_stem()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        if path.extension().is_some_and(|kind| kind == "rs") && name != "mod" {
            let line = format!("mod {name};");
            assert!(
                shared.lines().any(|held| held == line),
                "{name} is in no build"
            );
            parts += 1;
        }
    }
    assert!(parts > 5, "{parts}");
}

#[test]
fn requirement_28_one_way_to_save_load_import_and_version() {
    // A bare filter runs the library, the terminal program and every test file.
    let mut held = proofs("core", &["requirement_28"]);
    held.extend(studio("requirement_28"));
    holds(
        &held,
        &[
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
        ],
    );
    // Saved games, their migration and their recovery.
    let kept = proofs(
        "core",
        &[
            "--test",
            "old_saves",
            "--test",
            "save_versions",
            "--test",
            "campaign_backup",
        ],
    );
    holds(
        &kept,
        &[
            "requirement_r6_each_save_form_opens_or_is_refused_by_the_executor_it_names",
            "a_save_from_a_newer_enedi_is_refused_in_plain_words",
            "a_backup_brings_the_campaign_back_and_keeps_the_one_it_replaces",
            "a_file_that_cannot_be_restored_changes_nothing",
        ],
    );
}
