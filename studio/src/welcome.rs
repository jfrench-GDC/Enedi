//! First run: a name, who runs the game, then straight to Dicebound on the Play page.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use enedi_core::local_model;
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl};

use crate::account::{ModelHome, ollama_models};
use crate::model::Studio;
use crate::shell;

/// What the first-run sheet knows about Ollama on this computer.
pub enum Local {
    Checking(Receiver<Result<Vec<String>, String>>),
    /// The model that will narrate.
    Ready(String),
    Missing,
}

pub struct Welcome {
    pub local: Local,
    /// The player chose a GM, so the Ollama result no longer picks one for them.
    pub chosen: bool,
}

impl Studio {
    /// Open the first-run sheet and start looking for Ollama in the background.
    pub fn begin_welcome(&mut self) {
        let url = self.account.ollama_url.clone();
        let (send, result) = mpsc::channel();
        crate::net::background(move || {
            let _ = send.send(ollama_models(&url));
        });
        self.welcome = Some(Welcome {
            local: Local::Checking(result),
            chosen: false,
        });
    }

    /// Collect the Ollama check. Without the narrator model, Offline is the starting choice;
    /// without the small decider model, the narrator plays alone.
    pub fn take_welcome_check(&mut self) -> bool {
        let Some(welcome) = self.welcome.as_mut() else {
            return false;
        };
        let Local::Checking(result) = &welcome.local else {
            return false;
        };
        let found = match result.try_recv() {
            Ok(found) => found.ok(),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => None,
        };
        let picked = self.narrator.text.trim().to_string();
        let decider = self.decider.text.trim().to_string();
        let memory = local_model::memory_at(self.ollama_url.text.trim());
        let names = found.unwrap_or_default();
        let narrator = if picked.is_empty() {
            local_model::usual(&names, memory).map(String::from)
        } else {
            Some(picked).filter(|name| local_model::has(&names, name))
        };
        let ready = narrator.is_some();
        welcome.local = match narrator {
            Some(narrator) => {
                if !decider.is_empty() && !names.iter().any(|name| *name == decider) {
                    self.decider = rune::TextEdit::new("");
                }
                Local::Ready(narrator)
            }
            None => Local::Missing,
        };
        if !welcome.chosen {
            let home = if ready {
                ModelHome::Local
            } else {
                ModelHome::Offline
            };
            self.pull_account();
            self.account.home = home;
        }
        true
    }

    pub fn pick_welcome_home(&mut self, home: ModelHome) {
        if let Some(welcome) = self.welcome.as_mut() {
            welcome.chosen = true;
        }
        self.pull_account();
        self.account.home = home;
    }

    /// Save the choices and seat the player in front of Dicebound.
    pub fn finish_welcome(&mut self) {
        self.keep_account();
        self.welcome = None;
        let dicebound = self
            .scenarios
            .iter()
            .find(|scene| scene.ruleset == "dicebound" && !scene.file.is_empty())
            .or_else(|| self.scenarios.iter().find(|scene| !scene.file.is_empty()))
            .map(|scene| scene.id.clone());
        if let Some(id) = dicebound {
            self.pick_table_scenario(&id);
        }
        self.show_play();
    }
}

pub fn sheet(s: &Studio, k: &Kit, window: (f32, f32)) -> Option<El> {
    let welcome = s.welcome.as_ref()?;
    let home = match s.account.home {
        ModelHome::Local => 0,
        ModelHome::Api => 1,
        ModelHome::Offline => 2,
    };
    let picked = s.narrator.text.trim();
    let wanted = match picked.is_empty() {
        true => s.account.wanted_model(),
        false => picked,
    };
    let gm_note = match (s.account.home, &welcome.local) {
        (ModelHome::Local, Local::Checking(_)) => "Looking for Ollama on this computer…".to_string(),
        (ModelHome::Local, Local::Ready(narrator)) => format!("Ollama is running with {narrator}. Play stays on this computer."),
        (ModelHome::Local, Local::Missing) => format!(
            "Ollama isn't running here, or {wanted} isn't installed. Install Ollama from ollama.com and add {wanted}, or choose Offline to play now."
        ),
        (ModelHome::Api, _) => "Uses an OpenAI-compatible service. Your key stays in this computer's keychain.".into(),
        (ModelHome::Offline, _) => "A scripted GM runs the scenario with no AI model. You can change this later in Account.".into(),
    };
    let mut card = col()
        .key("welcome")
        .w(560.0)
        .padding(28.0)
        .gap(16.0)
        .radius(8.0)
        .fill(shell::color("#16202c"))
        .border(1.0, shell::cream().alpha(0.14))
        .child(shell::stack_title(k, "Welcome to Enedi"))
        .child(shell::prose(
            k,
            "Two quick choices, then you're at the table with The Bell's Red Requiem.",
        ))
        .child(crate::account::named_field(
            k,
            "Your name",
            "How the table knows you",
            &s.account_name,
            |s| &mut s.account_name,
            false,
        ))
        .child(shell::kicker(k, "Who runs the game?"))
        .child(
            SegmentedControl::new(&["On this computer", "Cloud API", "Offline"], Some(home))
                .label("Game master")
                .width(None)
                .on_pick(|s: &mut Studio, i, _| {
                    s.pick_welcome_home(match i {
                        1 => ModelHome::Api,
                        2 => ModelHome::Offline,
                        _ => ModelHome::Local,
                    });
                })
                .build(k)
                .key("welcome-home"),
        )
        .child(shell::prose(k, &gm_note).key("welcome-gm-note"));
    if s.account.home == ModelHome::Api {
        card = card.children(crate::account::api_fields(s, k));
    }
    let blocked = s.account.home == ModelHome::Local && !matches!(welcome.local, Local::Ready(_));
    card = card.child(
        row().w_full().child(rune::el().grow(1.0)).child(
            Button::new("Start playing")
                .variant(ButtonVariant::Submit)
                .disabled(blocked)
                .help(if blocked {
                    "Choose Offline, or start Ollama first"
                } else {
                    "Save and open Play"
                })
                .on_press(|s: &mut Studio| s.finish_welcome())
                .build(k)
                .key("welcome-start"),
        ),
    );
    Some(
        rune::el()
            .key("welcome-scrim")
            .absolute(0.0, 0.0)
            .w(window.0)
            .h(window.1)
            .fill(shell::color("#0c0a08").alpha(0.72))
            .center()
            .on_press(|_: &mut Studio| {})
            .child(card),
    )
}
