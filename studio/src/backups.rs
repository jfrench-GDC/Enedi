//! Back up the saved campaign of a scenario, and bring one back.
//!
//! The core reads and writes the file. This sheet, opened from the Play page, lists
//! what was kept, and asks before a restore.

use std::path::{Path, PathBuf};

use enedi_core::campaign_backup::{self, Backup, Reason};
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::community::{note, sheet, sheet_body};
use crate::model::{Company, Studio};
use crate::shell;

/// The open sheet: one scenario's campaign and its backups.
pub struct Open {
    database: String,
    folder: PathBuf,
    campaign: String,
    title: String,
    /// There is a campaign now, so it can be backed up, and a restore replaces it.
    saved: bool,
    rows: Vec<Backup>,
    /// The backup that waits for a yes.
    asking: Option<Backup>,
    said: String,
}

impl Open {
    fn read(&mut self) {
        self.saved = campaign_backup::has_campaign(&self.database, &self.campaign);
        self.rows = campaign_backup::list(&self.folder, &self.campaign);
    }
}

impl Studio {
    pub fn open_backups(&mut self) {
        let database = crate::table::campaign_database();
        let folder = campaign_backup::folder_beside(&database);
        self.open_backups_in(database, folder);
    }

    fn open_backups_in(&mut self, database: String, folder: PathBuf) {
        let picked = self.table.scenario.clone();
        let Some(scene) = self
            .scenarios
            .iter()
            .find(|scene| Some(&scene.id) == picked.as_ref())
        else {
            self.status = "Pick a scenario for the table.".into();
            return;
        };
        let mut open = Open {
            database,
            folder,
            campaign: scene.id.clone(),
            title: scene.title.clone(),
            saved: false,
            rows: Vec::new(),
            asking: None,
            said: String::new(),
        };
        open.read();
        self.backups = Some(open);
    }

    pub fn close_backups(&mut self) {
        self.backups = None;
    }

    fn back_up_campaign(&mut self) {
        let Some(open) = self.backups.as_mut() else {
            return;
        };
        let made = campaign_backup::back_up(
            &open.database,
            &open.campaign,
            &open.title,
            Reason::Asked,
            &open.folder,
        );
        open.said = match made {
            Ok(_) => "Backed up.".into(),
            Err(err) => format!("Could not back up. {err}"),
        };
        open.read();
    }

    fn copy_backup(&mut self, file: PathBuf, tx: &mut rune::Tx) {
        let options = rune::FileDialogOptions {
            title: "Choose where to keep the copy".into(),
            ..Default::default()
        };
        tx.open_folder(
            options,
            move |s: &mut Studio, result: rune::FileDialogResult, _: &mut rune::Tx| match result {
                Ok(Some(folder)) => s.copy_backup_to(&file, &folder),
                Ok(None) => {}
                Err(err) => s.say_of_backups(format!("Could not open a folder. {err}")),
            },
        );
    }

    fn copy_backup_to(&mut self, file: &Path, folder: &Path) {
        self.say_of_backups(match campaign_backup::copy_to(file, folder) {
            Ok(copy) => format!("Copied to {}", copy.display()),
            Err(err) => format!("Could not copy it. {err}"),
        });
    }

    fn choose_backup(&mut self, tx: &mut rune::Tx) {
        let options = rune::FileDialogOptions {
            title: "Choose an Enedi backup".into(),
            ..Default::default()
        };
        tx.open_file(
            options.filter("Enedi backup", &[campaign_backup::EXTENSION]),
            |s: &mut Studio, result: rune::FileDialogResult, _: &mut rune::Tx| match result {
                Ok(Some(file)) => s.ask_for_file(&file),
                Ok(None) => {}
                Err(err) => s.say_of_backups(format!("Could not open a file. {err}")),
            },
        );
    }

    /// Ask about a backup from outside the list. It may be of another scenario here.
    fn ask_for_file(&mut self, file: &Path) {
        let backup = match campaign_backup::read(file) {
            Ok(backup) => backup,
            Err(err) => return self.say_of_backups(format!("Could not restore. {err}")),
        };
        let Some(open) = self.backups.as_ref() else {
            return;
        };
        if open.campaign != backup.campaign {
            if !self
                .scenarios
                .iter()
                .any(|scene| scene.id == backup.campaign)
            {
                return self.say_of_backups(format!(
                    "Could not restore. This backup is of {}, which is not in your scenarios. Add that scenario first.",
                    backup.title
                ));
            }
            let (database, folder) = (open.database.clone(), open.folder.clone());
            self.pick_table_scenario(&backup.campaign);
            self.open_backups_in(database, folder);
        }
        self.ask_to_restore(Some(backup));
    }

    fn ask_to_restore(&mut self, backup: Option<Backup>) {
        if let Some(open) = self.backups.as_mut() {
            open.said.clear();
            open.asking = backup;
        }
    }

    fn say_of_backups(&mut self, words: String) {
        if let Some(open) = self.backups.as_mut() {
            open.said = words;
        }
    }

    /// Whether the campaign in the sheet is on this computer's table now.
    fn hosts_backed_up_table(&self) -> bool {
        let campaign = self.backups.as_ref().map(|open| &open.campaign);
        self.desk
            .as_ref()
            .is_some_and(|desk| !desk.is_guest() && Some(&desk.scenario_id) == campaign)
    }

    fn restore_backup(&mut self) {
        // A running table writes what it holds over the save, so it has to close first.
        let hosting = self.hosts_backed_up_table();
        let wait = if self.starting_table.is_some() || crate::table::launching() {
            "Wait for the table to start, then restore."
        } else if hosting && crate::table::busy() {
            "Wait for the current table action, then restore."
        } else if hosting && self.editor_dirty {
            "Save or discard the live editor draft before you restore. It cannot be kept."
        } else {
            ""
        };
        if !wait.is_empty() {
            return self.say_of_backups(wait.into());
        }
        let Some(backup) = self.backups.as_mut().and_then(|open| open.asking.take()) else {
            return;
        };
        if hosting {
            self.desk = None;
            self.table_state = None;
            crate::table::clear_seat();
        }
        let Some(open) = self.backups.as_mut() else {
            return;
        };
        let done =
            campaign_backup::restore(&open.database, &open.campaign, &backup.file, &open.folder);
        open.said = match done {
            Ok(done) if done.replaced.is_some() => {
                "Restored. The campaign you had is first in the list. Press Play to go on.".into()
            }
            Ok(_) => "Restored. Press Play to go on.".into(),
            Err(err) => format!("Could not restore. {err}"),
        };
        open.read();
    }
}

/// The button on the Play page.
pub fn button(s: &Studio, k: &Kit) -> El {
    Button::new("Backups")
        .variant(ButtonVariant::Outline)
        .disabled(s.table.scenario.is_none())
        .help("Back up this campaign, or restore one")
        .on_press(|s: &mut Studio| s.open_backups())
        .build(k)
        .key("campaign-backups")
}

fn when(backup: &Backup) -> String {
    let ago = crate::platform::ago(&backup.made_at, crate::platform::now());
    ago.replace("just now", "Just now")
}

fn described(backup: &Backup) -> String {
    if backup.place.is_empty() {
        when(backup)
    } else {
        format!("{} · {}", when(backup), backup.place)
    }
}

pub fn panel(s: &Studio, k: &Kit, window: (f32, f32)) -> Option<El> {
    let open = s.backups.as_ref()?;
    let mut body = col().w_full().min_w(0.0).gap(14.0).key("backups-body");
    if let Some(backup) = &open.asking {
        body = body.child(asking(s, k, open, backup));
    } else {
        body = body
            .child(shell::kicker(k, &open.title))
            .child(shell::prose(
                k,
                "A backup keeps the whole campaign: the story, the party, the dice and the GM's \
                 notes. It does not keep the scenario or its rules, or who was at the table.",
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        Button::new("Back up now")
                            .variant(ButtonVariant::Submit)
                            .disabled(!open.saved)
                            .help(if open.saved {
                                "Keep the campaign as it is now"
                            } else {
                                "Play this scenario first"
                            })
                            .on_press(|s: &mut Studio| s.back_up_campaign())
                            .build(k)
                            .key("backup-now"),
                    )
                    .child(
                        Button::new("Restore from a file…")
                            .variant(ButtonVariant::Outline)
                            .on_press_tx(|s: &mut Studio, tx| s.choose_backup(tx))
                            .build(k)
                            .key("backup-choose"),
                    ),
            );
        if open.rows.is_empty() {
            body = body.child(shell::prose(
                k,
                if open.saved {
                    "No backups yet."
                } else {
                    "No backups yet, and no campaign to back up. Play this scenario first."
                },
            ));
        }
        for (n, backup) in open.rows.iter().enumerate() {
            body = body.child(line(k, n, backup));
        }
    }
    let mut footer = col().w_full().key("backups-footer");
    if !open.said.is_empty() {
        footer = footer.child(note(k, &open.said, "backups-said"));
    }
    Some(sheet(
        window,
        "backups-sheet",
        |s| s.close_backups(),
        sheet_body(k, "Backups", "backups", |s| s.close_backups(), body, footer),
    ))
}

fn line(k: &Kit, n: usize, backup: &Backup) -> El {
    let (restored, copied) = (backup.clone(), backup.file.clone());
    let why = match backup.reason {
        Reason::Asked => "Backed up by you",
        Reason::Replaced => "Kept when you restored another backup",
        Reason::NewCampaign => "Kept when you started a new campaign",
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(shell::stack_title(k, &described(backup)))
        .child(shell::prose(k, why));
    row()
        .key(format!("backup-{n}"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(words)
        .child(
            Button::new("Save a copy…")
                .variant(ButtonVariant::Ghost)
                .on_press_tx(move |s: &mut Studio, tx| s.copy_backup(copied.clone(), tx))
                .build(k)
                .key(format!("backup-copy-{n}")),
        )
        .child(
            Button::new("Restore")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.ask_to_restore(Some(restored.clone())))
                .build(k)
                .key(format!("backup-restore-{n}")),
        )
}

fn asking(s: &Studio, k: &Kit, open: &Open, backup: &Backup) -> El {
    let mut says = String::new();
    if open.saved {
        says.push_str(
            "This takes the place of the campaign you have now. That one is backed up first, so you can go back to it.",
        );
    }
    if s.hosts_backed_up_table() {
        says.push_str(" The table closes.");
    }
    if s.table.company == Some(Company::Group) {
        says.push_str(" Players need a new invite to join again.");
    }
    col()
        .key("backup-asking")
        .w_full()
        .gap(14.0)
        .child(shell::kicker(k, &open.title))
        .child(shell::stack_title(k, "Restore this backup?"))
        .child(shell::prose(k, &described(backup)))
        .child(shell::prose(k, says.trim()))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Restore")
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut Studio| s.restore_backup())
                        .build(k)
                        .key("backup-confirm"),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut Studio| s.ask_to_restore(None))
                        .build(k)
                        .key("backup-cancel"),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_table::desk_http;
    use crate::native_table::tests::{host_bin, launch, temp_root, write_dock};
    use crate::table::Desk;
    use rune::Runtime;
    use serde_json::{Value, json};

    const SIZE: (f32, f32) = (1280.0, 900.0);

    fn frames(rt: &mut Runtime<Studio>) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut Runtime<Studio>, key: &str) {
        frames(rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(x < SIZE.0 && y < SIZE.1, "{key} is off the window");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frames(rt);
    }

    fn said(rt: &Runtime<Studio>) -> String {
        rt.state.backups.as_ref().unwrap().said.clone()
    }

    fn ask(desk: &Desk, method: &str, path: &str, body: Value) -> Value {
        let body = (method == "POST").then_some(body);
        desk_http(desk.port, desk.token(), true, method, path, body.as_ref())
            .unwrap_or_else(|err| panic!("{path}: {err}"))
    }

    /// The same, from the player's screen.
    fn press_as_player(desk: &Desk, path: &str, body: Value) -> Value {
        desk_http(desk.port, desk.token(), false, "POST", path, Some(&body))
            .unwrap_or_else(|err| panic!("{path}: {err}"))
    }

    fn player_sees(desk: &Desk) -> Value {
        desk_http(desk.port, desk.token(), false, "GET", "/api/state", None).unwrap()
    }

    fn holds_the_board(state: &Value) -> bool {
        let held = state["pc"]["inventory"].as_array().unwrap();
        held.iter().any(|item| item["id"] == "nail-board")
    }

    /// The Play page with `campaign` picked and `desk` on its table.
    fn at_play(campaign: &str, desk: Desk) -> Runtime<Studio> {
        let mut studio = Studio::sample();
        if !studio.scenarios.iter().any(|scene| scene.id == campaign) {
            let mut scene = studio.scenarios[0].clone();
            (scene.id, scene.title) = (campaign.into(), "The Dock".into());
            studio.scenarios.push(scene);
        }
        studio.enter_surface(crate::model::Surface::Play);
        studio.pick_table_scenario(campaign);
        studio.desk = Some(desk);
        let mut rt = Runtime::new(studio, crate::view, SIZE, rune::Env::default());
        frames(&mut rt);
        assert!(rt.find("campaign-backups").is_some());
        rt
    }

    fn open_sheet(rt: &mut Runtime<Studio>, root: &Path) {
        let database = root.join("table.sqlite").to_string_lossy().into_owned();
        rt.state.open_backups_in(database, root.join("backups"));
        rt.invalidate();
        frames(rt);
    }

    #[test]
    fn a_built_in_game_goes_back_to_its_backup_and_forward_again() {
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-backup-game");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let file = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        let open = |fresh: bool| {
            crate::native_table::start(
                file.to_str().unwrap(),
                "minster-requiem",
                &launch(),
                fresh,
                db.to_str().unwrap(),
            )
            .expect("the table starts")
        };
        let desk = open(true);
        press_as_player(&desk, "/api/seats/claim", json!({"seat": "pc"}));
        let written = json!({"mode": "written"});
        press_as_player(&desk, "/api/character/choose", written);
        let before = player_sees(&desk);
        assert!(!holds_the_board(&before));

        // The backup is made while the game is on the table.
        let mut rt = at_play("minster-requiem", desk);
        open_sheet(&mut rt, &root);
        press(&mut rt, "backup-now");
        assert_eq!(said(&rt), "Backed up.");
        let desk = rt.state.desk.as_ref().unwrap();
        let taken = press_as_player(desk, "/api/take", json!({"item": "nail-board"}));
        assert!(holds_the_board(&taken));

        // Nothing happens before a yes.
        press(&mut rt, "backup-restore-0");
        press(&mut rt, "backup-cancel");
        assert!(rt.state.desk.is_some());
        press(&mut rt, "backup-restore-0");
        press(&mut rt, "backup-confirm");
        assert!(said(&rt).starts_with("Restored."), "{}", said(&rt));
        assert!(rt.state.desk.is_none(), "the table closed");
        let rows = &rt.state.backups.as_ref().unwrap().rows;
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].place.is_empty());
        let desk = open(false);
        let back = player_sees(&desk);
        assert!(!holds_the_board(&back), "{back}");
        assert_eq!(back["transcript"], before["transcript"]);
        assert_eq!(
            back["authored"]["resources"],
            before["authored"]["resources"]
        );
        press_as_player(&desk, "/api/seats/claim", json!({"seat": "pc"}));
        press_as_player(&desk, "/api/take", json!({"item": "nail-board"}));
        drop(desk);

        // New game on the desk keeps the one it ends, or leaves it on the table.
        let desk = open(false);
        std::fs::rename(root.join("backups"), root.join("aside")).unwrap();
        std::fs::write(root.join("backups"), "a file").unwrap();
        let refused = desk_http(
            desk.port,
            desk.token(),
            true,
            "POST",
            "/api/reset",
            Some(&json!({})),
        );
        let refused = refused.expect_err("it is refused");
        assert!(refused.contains("could not be backed up"), "{refused}");
        assert!(holds_the_board(&player_sees(&desk)));
        std::fs::remove_file(root.join("backups")).unwrap();
        std::fs::rename(root.join("aside"), root.join("backups")).unwrap();
        ask(&desk, "POST", "/api/reset", json!({}));
        assert!(!holds_the_board(&player_sees(&desk)));
        drop(desk);
        open_sheet(&mut rt, &root);
        let rows = &rt.state.backups.as_ref().unwrap().rows;
        let kept = rows
            .iter()
            .position(|row| row.reason == Reason::NewCampaign);
        press(&mut rt, &format!("backup-restore-{}", kept.unwrap()));
        press(&mut rt, "backup-confirm");
        assert!(said(&rt).starts_with("Restored."), "{}", said(&rt));
        let desk = open(false);
        assert!(holds_the_board(&player_sees(&desk)));
        drop(desk);
        let rows = &rt.state.backups.as_ref().unwrap().rows;

        // The game that was replaced first comes back from the list.
        let kept = rows.iter().rposition(|row| row.reason == Reason::Replaced);
        press(&mut rt, &format!("backup-restore-{}", kept.unwrap()));
        press(&mut rt, "backup-confirm");
        assert!(said(&rt).starts_with("Restored."), "{}", said(&rt));
        let desk = open(false);
        assert!(holds_the_board(&player_sees(&desk)));
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_written_game_goes_back_to_its_backup_and_a_bad_file_says_why() {
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-backup-written");
        let (scenario, db) = write_dock(&root);
        let open = |fresh: bool| {
            crate::native_table::start(
                scenario.to_str().unwrap(),
                "dock",
                &launch(),
                fresh,
                db.to_str().unwrap(),
            )
            .expect("the table starts")
        };
        let note = |desk: &Desk, text: &str| {
            let fact = json!({"op": "add_fact", "text": text, "secret": true, "reveal": false});
            ask(desk, "POST", "/api/gm/act", fact);
        };
        let desk = open(true);
        note(&desk, "the first note");
        let invite = desk.token().to_string();
        let mut rt = at_play("dock", desk);
        open_sheet(&mut rt, &root);
        press(&mut rt, "backup-now");
        note(rt.state.desk.as_ref().unwrap(), "the second note");
        let file = rt.state.backups.as_ref().unwrap().rows[0].file.clone();

        let bad = root.join("bad.enedi-backup");
        std::fs::write(&bad, "not a backup").unwrap();
        rt.state.ask_for_file(&bad);
        assert!(said(&rt).contains("not an Enedi backup"), "{}", said(&rt));
        assert!(rt.state.desk.is_some(), "the table goes on");
        rt.state.copy_backup_to(&file, &root.join("elsewhere"));
        assert!(said(&rt).starts_with("Copied to "), "{}", said(&rt));

        // A file finds its own scenario when another one is picked.
        let other = rt.state.scenarios[0].id.clone();
        rt.state.pick_table_scenario(&other);
        open_sheet(&mut rt, &root);
        rt.state.ask_for_file(&file);
        assert_eq!(rt.state.table.scenario.as_deref(), Some("dock"));
        rt.invalidate();
        press(&mut rt, "backup-confirm");
        assert!(said(&rt).starts_with("Restored."), "{}", said(&rt));
        let desk = open(false);
        let state = ask(&desk, "GET", "/api/state", Value::Null).to_string();
        assert!(state.contains("the first note"), "{state}");
        assert!(!state.contains("the second note"), "{state}");
        assert_ne!(desk.token(), invite, "an old invite does not open it");
        drop(desk);

        rt.state.scenarios.retain(|scene| scene.id != "dock");
        rt.state.pick_table_scenario(&other);
        open_sheet(&mut rt, &root);
        rt.state.ask_for_file(&file);
        assert!(said(&rt).contains("not in your scenarios"), "{}", said(&rt));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_new_campaign_keeps_the_old_one_in_the_list() {
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-backup-new");
        let (scenario, db) = write_dock(&root);
        let open = |fresh: bool| {
            crate::native_table::start(
                scenario.to_str().unwrap(),
                "dock",
                &launch(),
                fresh,
                db.to_str().unwrap(),
            )
        };
        let state = |desk: &Desk| ask(desk, "GET", "/api/state", Value::Null).to_string();
        let desk = open(true).unwrap();
        assert!(!root.join("backups").exists(), "nothing to keep yet");
        let fact =
            json!({"op": "add_fact", "text": "the old note", "secret": true, "reveal": false});
        ask(&desk, "POST", "/api/gm/act", fact);
        drop(desk);

        // Without room for the backup, the new campaign does not start.
        std::fs::write(root.join("backups"), "a file").unwrap();
        let err = open(true).err().expect("it is refused");
        assert!(err.contains("could not be backed up"), "{err}");
        std::fs::remove_file(root.join("backups")).unwrap();
        let desk = open(false).unwrap();
        assert!(state(&desk).contains("the old note"));
        drop(desk);

        // New game on the desk keeps it too, and so does New campaign.
        let desk = open(false).unwrap();
        ask(&desk, "POST", "/api/reset", json!({}));
        assert!(!state(&desk).contains("the old note"));
        let kept = campaign_backup::list(&root.join("backups"), "dock");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].reason, Reason::NewCampaign);
        assert_eq!(kept[0].title, "Dock");
        drop(desk);
        campaign_backup::restore(
            db.to_str().unwrap(),
            "dock",
            &kept[0].file,
            &root.join("elsewhere"),
        )
        .unwrap();
        std::fs::remove_dir_all(root.join("backups")).unwrap();

        let desk = open(true).unwrap();
        assert!(!state(&desk).contains("the old note"));
        let mut rt = at_play("dock", desk);
        open_sheet(&mut rt, &root);
        let rows = &rt.state.backups.as_ref().unwrap().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].reason, Reason::NewCampaign);
        press(&mut rt, "backup-restore-0");
        press(&mut rt, "backup-confirm");
        assert!(said(&rt).starts_with("Restored."), "{}", said(&rt));
        assert!(state(&open(false).unwrap()).contains("the old note"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `cargo test shoot_backups -- --ignored` writes the sheet to /tmp/shots.
    #[test]
    #[ignore]
    fn shoot_backups() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let root = temp_root("studio-backup-shots");
        let (scenario, db) = write_dock(&root);
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let desk = crate::native_table::start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .unwrap();
        let mut rt = at_play("dock", desk);
        let gpu = Gpu::headless();
        let (w, h) = (SIZE.0 as u32, SIZE.1 as u32);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        let mut shoot = |rt: &mut Runtime<Studio>, name: &str| {
            frames(rt);
            frames(rt);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            let path = format!("/tmp/shots/backups-{name}.png");
            rune::render::write_png(Path::new(&path), w, h, &target.read(&gpu.device)).unwrap();
        };
        std::fs::create_dir_all("/tmp/shots").unwrap();
        shoot(&mut rt, "play");
        open_sheet(&mut rt, &root);
        shoot(&mut rt, "empty");
        press(&mut rt, "backup-now");
        press(&mut rt, "backup-restore-0");
        shoot(&mut rt, "asking");
        press(&mut rt, "backup-confirm");
        shoot(&mut rt, "restored");
        let _ = std::fs::remove_dir_all(&root);
    }
}
