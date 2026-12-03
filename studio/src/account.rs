//! Who sits at this machine, and which model the next table asks.
//!
//! The choice is kept in `prototype/data/studio-settings.json`, beside the other
//! studio data, and is passed when a table starts. It is not written into a scenario.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Studio;
use crate::shell;
use crate::table::Launch;

pub struct ModelDiscovery {
    url: String,
    result: Receiver<Result<Vec<String>, String>>,
}

/// Where the GM's model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelHome {
    /// A model on this machine, through Ollama.
    Local,
    /// An OpenAI-compatible API.
    Api,
    /// The scripted GM. No model is called.
    Offline,
}

impl Default for ModelHome {
    fn default() -> Self {
        Self::Local
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub home: ModelHome,
    #[serde(default = "default_ollama")]
    pub ollama_url: String,
    #[serde(default)]
    pub narrator: String,
    #[serde(default)]
    pub decider: String,
    #[serde(default)]
    pub api_url: String,
    #[serde(default)]
    pub api_model: String,
    #[serde(default, skip_serializing)]
    pub api_key: String,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            name: String::new(),
            home: ModelHome::Local,
            ollama_url: default_ollama(),
            narrator: String::new(),
            decider: String::new(),
            api_url: String::new(),
            api_model: String::new(),
            api_key: String::new(),
        }
    }
}

fn default_ollama() -> String {
    "http://localhost:11434".into()
}

impl Account {
    pub fn load() -> Account {
        let Ok(text) = fs::read_to_string(settings_path()) else {
            return Account::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn launch(&self) -> Launch {
        let narrator = self.narrator.trim().to_string();
        let decider = self.decider.trim().to_string();
        let (provider, model, decider) = match self.home {
            ModelHome::Offline => ("scripted", String::new(), String::new()),
            ModelHome::Api => ("openai", self.api_model.trim().to_string(), String::new()),
            ModelHome::Local if !decider.is_empty() => ("routed", narrator, decider),
            ModelHome::Local => ("ollama", narrator, String::new()),
        };
        Launch {
            provider: provider.to_string(),
            model,
            decider,
            ollama_url: self.ollama_url.trim().trim_end_matches('/').to_string(),
            api_url: self.api_url.trim().trim_end_matches('/').to_string(),
            api_key: self.api_key.trim().to_string(),
            manual: false,
        }
    }
}

fn settings_path() -> PathBuf {
    crate::hold::data_root().join("studio-settings.json")
}

pub fn store(account: &Account) -> Result<(), String> {
    store_to(&settings_path(), account)
        .map_err(|error| format!("Could not save settings: {error}"))
}

fn store_to(path: &Path, account: &Account) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_nanos();
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), stamp));
    let mut file = fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, account)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Models named in an Ollama `/api/tags` body.
pub fn models_in_tags(body: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(body)
        .map_err(|_| "Ollama answered, and the list was not readable.".to_string())?;
    let Some(models) = value.get("models").and_then(|value| value.as_array()) else {
        return Err("Ollama answered, and the list was not readable.".into());
    };
    let mut names = Vec::new();
    for model in models {
        if let Some(name) = model.get("name").and_then(|value| value.as_str()) {
            let name = name.trim();
            if !name.is_empty() {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

pub fn ollama_models(base: &str) -> Result<Vec<String>, String> {
    let body = http_get(&format!("{}/api/tags", base.trim().trim_end_matches('/')))?;
    models_in_tags(&body)
}

fn http_get(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or("That address needs to start with http://.")?;
    let (hostport, path) = match rest.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    if hostport.is_empty() || hostport.starts_with(':') {
        return Err("That address needs a host.".into());
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) || hostport.contains('@')
        || url.contains(['?', '#'])
    {
        return Err("Use an Ollama base URL without credentials, query, or fragment.".into());
    }
    let addr = if !hostport.contains(':') || hostport.ends_with(']') {
        format!("{hostport}:80")
    } else {
        hostport.to_owned()
    };
    let sockets = addr.to_socket_addrs().map_err(|_| "Could not resolve the Ollama address.")?;
    let mut stream = sockets.take(6)
        .find_map(|socket| TcpStream::connect_timeout(&socket, Duration::from_secs(2)).ok())
        .ok_or("Could not connect to Ollama at the configured address.")?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let request = format!("GET {path} HTTP/1.0\r\nHost: {hostport}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|_| "Ollama did not answer on this machine.".to_string())?;
    let mut buf = String::new();
    stream
        .read_to_string(&mut buf)
        .map_err(|_| "Ollama did not answer on this machine.".to_string())?;
    let (head, body) = buf
        .split_once("\r\n\r\n")
        .or_else(|| buf.split_once("\n\n"))
        .ok_or("Ollama answered, and the list was not readable.")?;
    let status = head.lines().next().unwrap_or("");
    if !status.contains(" 200 ") {
        return Err("Ollama did not answer on this machine.".into());
    }
    Ok(body.to_string())
}

pub fn page(s: &Studio, k: &Kit) -> (El, El, El) {
    let identity = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .padding(12.0)
        .radius(4.0)
        .fill(shell::color("#211e1b"))
        .border(1.0, shell::cream().alpha(0.12))
        .child(shell::kicker(k, "Account"))
        .child(shell::prose(
            k,
            "Your name on this machine. The next table uses the GM you set below.",
        ))
        .child(named_field(
            k,
            "Name",
            "How the table knows you",
            &s.account_name,
            |s| &mut s.account_name,
            false,
        ));

    let mut gm = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .padding(12.0)
        .radius(4.0)
        .fill(shell::color("#211e1b"))
        .border(1.0, shell::cream().alpha(0.12))
        .child(shell::kicker(k, "The GM"))
        .child(shell::prose(k, &next_table(s)))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .wrap()
                .child(home_button(
                    k,
                    "On this machine",
                    "model-local",
                    s.account.home == ModelHome::Local,
                    ModelHome::Local,
                ))
                .child(home_button(
                    k,
                    "An API",
                    "model-api",
                    s.account.home == ModelHome::Api,
                    ModelHome::Api,
                ))
                .child(home_button(
                    k,
                    "No model",
                    "model-offline",
                    s.account.home == ModelHome::Offline,
                    ModelHome::Offline,
                )),
        );

    gm = match s.account.home {
        ModelHome::Local => gm.children(local_fields(s, k)),
        ModelHome::Api => gm.children(api_fields(s, k)),
        ModelHome::Offline => gm.child(shell::prose(
            k,
            "The table runs with the scripted GM. No model is called.",
        )),
    };
    if !s.model_note.is_empty() {
        gm = gm.child(shell::kicker(k, &s.model_note));
    }
    if !s.account_save_error.is_empty() {
        gm = gm.child(shell::prose(k, &s.account_save_error).key("settings-save-error"));
    }
    if s.desk.is_some() {
        gm = gm.child(shell::prose(
            k,
            "This table is already open. It keeps the GM it started with.",
        ));
    }

    let voice = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .padding(12.0)
        .radius(4.0)
        .fill(shell::color("#211e1b"))
        .border(1.0, shell::cream().alpha(0.12))
        .child(shell::kicker(k, "Voice"))
        .child(shell::prose(k, &voice_detail()).key("settings-voice"))
        .child(shell::prose(
            k,
            "Settings save automatically on this machine. Scenario files are left as they are.",
        ));

    let mut body = col()
        .w(560.0)
        .min_w(0.0)
        .gap(18.0)
        .child(identity)
        .child(gm)
        .child(voice);
    if !s.status.is_empty()
        && s.surface == crate::model::Surface::Account
        && !s.status.starts_with("Playing ")
        && !s.status.starts_with("Stopped")
    {
        body = body.child(shell::prose(k, &s.status).key("settings-status"));
    }

    (
        col().w(0.0),
        shell::scrolling(
            col()
                .w_full()
                .min_w(0.0)
                .padding(24.0)
                .pl(shell::PAGE_INSET)
                .child(body),
        ),
        col().w(0.0),
    )
}

fn voice_detail() -> String {
    let prototype = crate::hold::prototype_root();
    let output = std::process::Command::new("python3")
        .args([
            "-c",
            "from dmcore.voice import get_transcriber; print(get_transcriber().status().get('detail',''))",
        ])
        .current_dir(&prototype)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output();
    match output {
        Ok(result) if result.status.success() => {
            let detail = String::from_utf8_lossy(&result.stdout).trim().to_string();
            if detail.is_empty() {
                "Voice status was empty.".into()
            } else {
                detail
            }
        }
        Ok(result) => {
            let err = String::from_utf8_lossy(&result.stderr).trim().to_string();
            if err.is_empty() {
                "Could not check Hex transcription on this machine.".into()
            } else {
                err.lines().last().unwrap_or("Could not check Hex transcription.").to_string()
            }
        }
        Err(_) => "Could not check Hex transcription on this machine.".into(),
    }
}

fn next_table(s: &Studio) -> String {
    let launch = s.account.launch();
    match launch.provider.as_str() {
        "scripted" => "The next table uses the scripted GM.".into(),
        "openai" => {
            let model = if launch.model.is_empty() {
                "its usual model"
            } else {
                launch.model.as_str()
            };
            if launch.api_key.is_empty() && std::env::var("DM_OPENAI_KEY").ok().is_none_or(|key| key.trim().is_empty()) {
                format!("API model: {model}. No key is configured; only unauthenticated endpoints can work.")
            } else {
                format!("API model: {model}. A key is configured; the provider has not been verified.")
            }
        }
        "routed" => {
            let narrator = if launch.model.is_empty() {
                "the usual narrator"
            } else {
                launch.model.as_str()
            };
            format!(
                "The next table decides with {} and narrates with {narrator}.",
                launch.decider
            )
        }
        _ => {
            let model = if launch.model.is_empty() {
                "its usual local model"
            } else {
                launch.model.as_str()
            };
            format!("The next table asks {model} on this machine.")
        }
    }
}

fn local_fields(s: &Studio, k: &Kit) -> Vec<El> {
    let mut fields = vec![
        shell::prose(
            k,
            "The narrator writes the scene. Name a decider and it picks the engine's actions, then the narrator only speaks. Leave the decider empty and one model does both.",
        ),
        named_field(
            k,
            "Ollama address",
            "http://localhost:11434",
            &s.ollama_url,
            |s| &mut s.ollama_url,
            false,
        ),
        Button::new("Look for models")
            .variant(ButtonVariant::Outline)
            .disabled(s.model_discovery.is_some())
            .on_press(|s: &mut Studio| s.look_for_models())
            .build(k)
            .key("look-models"),
    ];
    if !s.found_models.is_empty() {
        fields.push(shell::kicker(k, "On this machine"));
        fields.push(shell::prose(
            k,
            "Choose a narrator, and a decider if you want the turn split.",
        ));
    }
    for (index, name) in s.found_models.iter().enumerate() {
        let narrator_on = s.account.narrator == *name;
        let decider_on = s.account.decider == *name;
        let pick = name.clone();
        let decide = name.clone();
        fields.push(
            row()
                .gap(8.0)
                .items_center()
                .child(
                    Button::new(name.clone())
                        .variant(if narrator_on {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |s: &mut Studio| s.use_narrator(&pick))
                        .build(k)
                        .key(format!("pick-narrator-{index}")),
                )
                .child(
                    Button::new("Decider")
                        .variant(if decider_on {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |s: &mut Studio| s.use_decider(&decide))
                        .build(k)
                        .key(format!("pick-decider-{index}")),
                ),
        );
    }
    fields.push(named_field(
        k,
        "Narrator",
        "Leave empty for the usual local model",
        &s.narrator,
        |s| &mut s.narrator,
        false,
    ));
    fields.push(named_field(
        k,
        "Decider",
        "Optional. A smaller model that decides",
        &s.decider,
        |s| &mut s.decider,
        false,
    ));
    fields
}

fn api_fields(s: &Studio, k: &Kit) -> Vec<El> {
    vec![
        shell::prose(
            k,
            "An OpenAI-compatible API. Enter a key for this session or set DM_OPENAI_KEY before starting Studio. Keys are not saved to settings.",
        ),
        named_field(
            k,
            "API address",
            "Leave empty for the usual API",
            &s.api_url,
            |s| &mut s.api_url,
            false,
        ),
        named_field(
            k,
            "Model",
            "Leave empty for the usual API model",
            &s.api_model,
            |s| &mut s.api_model,
            false,
        ),
        named_field(
            k,
            "API key",
            "Stays on this machine",
            &s.api_key,
            |s| &mut s.api_key,
            true,
        ),
    ]
}

fn home_button(k: &Kit, label: &str, key: &str, on: bool, home: ModelHome) -> El {
    Button::new(label)
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut Studio| s.set_model_home(home))
        .build(k)
        .key(key)
}

fn named_field(
    k: &Kit,
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    on_edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
    secure: bool,
) -> El {
    let mut input = TextInput::new(edit)
        .label(label)
        .placeholder(placeholder)
        .spellcheck(false)
        .width(Some(520.0));
    if secure {
        input = input.secure();
    }
    Field::new()
        .label(label)
        .control(
            input
                .on_edit(on_edit)
                .on_change(|s: &mut Studio, _| s.keep_account())
                .build(k),
        )
        .build(k)
}

impl Studio {
    pub fn show_account(&mut self) {
        self.surface = crate::model::Surface::Account;
    }

    pub fn set_model_home(&mut self, home: ModelHome) {
        self.pull_account();
        self.account.home = home;
        self.keep_account();
        self.model_note = match home {
            ModelHome::Local => "The next table asks a model on this machine.".into(),
            ModelHome::Api => "The next AI table will use the configured API. The service may charge for requests.".into(),
            ModelHome::Offline => "The next table uses the scripted GM.".into(),
        };
    }

    pub fn use_narrator(&mut self, name: &str) {
        self.narrator = TextEdit::new(name);
        self.pull_account();
        self.keep_account();
        self.model_note = format!("{name} will narrate the next table.");
    }

    pub fn use_decider(&mut self, name: &str) {
        self.decider = TextEdit::new(name);
        self.pull_account();
        self.keep_account();
        self.model_note = format!("{name} will decide the next table.");
    }

    pub fn look_for_models(&mut self) {
        self.pull_account();
        let url = self.account.ollama_url.clone();
        let query = url.clone();
        let (send, result) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(ollama_models(&query));
        });
        self.found_models.clear();
        self.model_note = "Checking Ollama for available models…".into();
        self.model_discovery = Some(ModelDiscovery { url, result });
    }

    pub fn take_model_discovery(&mut self) -> bool {
        let Some(discovery) = self.model_discovery.as_ref() else { return false; };
        let result = match discovery.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("The Ollama check stopped before returning a result.".into()),
        };
        let url_matches = discovery.url == self.ollama_url.text.trim();
        self.model_discovery = None;
        if self.account.home != ModelHome::Local || !url_matches {
            self.found_models.clear();
            if self.account.home == ModelHome::Local {
                self.model_note = "The Ollama address changed. Check for models again.".into();
            }
            return true;
        }
        match result {
            Ok(names) => {
                let count = names.len();
                self.found_models = names;
                self.model_note = if count == 0 {
                    "Ollama answered, and it has no models.".into()
                } else {
                    format!("{count} models on this machine.")
                };
            }
            Err(err) => {
                self.found_models.clear();
                self.model_note = err;
            }
        }
        true
    }

    pub fn keep_account(&mut self) {
        self.pull_account();
        if cfg!(test) {
            return;
        }
        match store(&self.account) {
            Ok(()) => {
                self.account_save_error.clear();
                if self.surface == crate::model::Surface::Account {
                    self.status = "Saved on this machine.".into();
                }
            }
            Err(error) => self.account_save_error = error,
        }
    }

    pub fn pull_account(&mut self) {
        let home = self.account.home;
        self.account.name = self.account_name.text.trim().to_string();
        self.account.ollama_url = self.ollama_url.text.trim().to_string();
        self.account.narrator = self.narrator.text.trim().to_string();
        self.account.decider = self.decider.text.trim().to_string();
        self.account.api_url = self.api_url.text.trim().to_string();
        self.account.api_model = self.api_model.text.trim().to_string();
        self.account.api_key = self.api_key.text.trim().to_string();
        self.account.home = home;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_pair_is_routed_and_an_api_model_stays_one_model() {
        let mut account = Account::default();
        account.narrator = "narrator:8b".into();
        account.decider = "decider:1b".into();
        let launch = account.launch();
        assert_eq!(launch.provider, "routed");
        assert_eq!(launch.model, "narrator:8b");
        assert_eq!(launch.decider, "decider:1b");
        let args = crate::table::serve_args("ember_hollow.yaml", 9, "studio", &launch);
        assert!(args.windows(2).any(|pair| pair == ["--provider", "routed"]));
        assert!(args.windows(2).any(|pair| pair == ["--model", "narrator:8b"]));
        assert!(args.windows(2).any(|pair| pair == ["--decider", "decider:1b"]));

        account.home = ModelHome::Api;
        account.api_model = "table-gm".into();
        account.api_key = "secret".into();
        let launch = account.launch();
        assert_eq!(launch.provider, "openai");
        assert_eq!(launch.model, "table-gm");
        assert_eq!(launch.api_key, "secret");
        assert!(launch.decider.is_empty());

        account.home = ModelHome::Offline;
        assert_eq!(account.launch().provider, "scripted");

        account.home = ModelHome::Local;
        account.decider.clear();
        let launch = account.launch();
        assert_eq!(launch.provider, "ollama");
        assert!(launch.decider.is_empty());
        let args = crate::table::serve_args("ember_hollow.yaml", 9, "studio", &launch);
        assert!(args.windows(2).any(|pair| pair == ["--provider", "ollama"]));
        assert!(!args.windows(2).any(|pair| pair[0] == "--decider"));
    }

    #[test]
    fn an_empty_narrator_leaves_the_model_to_the_table() {
        let launch = Account::default().launch();
        assert_eq!(launch.provider, "ollama");
        assert!(launch.model.is_empty());
        let args = crate::table::serve_args("ember_hollow.yaml", 9, "studio", &launch);
        assert!(!args.windows(2).any(|pair| pair[0] == "--model"));
    }

    #[test]
    fn a_tags_body_lists_the_models_on_this_machine() {
        let names = models_in_tags(
            r#"{"models":[{"name":"decider:1b"},{"name":"narrator:8b"},{"name":"narrator:8b"}]}"#,
        )
        .expect("tags");
        assert_eq!(names, vec!["decider:1b".to_string(), "narrator:8b".to_string()]);
    }

    #[test]
    fn discovery_resolves_localhost_and_lists_models() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            use std::io::BufRead;
            let (mut client, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(&mut client);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "GET /api/tags HTTP/1.0\r\n");
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" { break; }
            }
            client.write_all(b"HTTP/1.0 200 OK\r\n\r\n{\"models\":[{\"name\":\"local:1b\"}]}").unwrap();
        });
        assert_eq!(ollama_models(&format!("http://localhost:{port}")).unwrap(), ["local:1b"]);
        server.join().unwrap();
    }

    #[test]
    fn settings_keep_preferences_but_do_not_serialize_api_keys() {
        let legacy = serde_json::from_str::<Account>(r#"{"name":"Keeper","api_key":"old-secret"}"#).unwrap();
        assert_eq!(legacy.launch().api_key, "old-secret");
        let saved = serde_json::to_string(&legacy).unwrap();
        assert!(saved.contains("Keeper"));
        assert!(!saved.contains("old-secret") && !saved.contains("api_key"));
    }
}
