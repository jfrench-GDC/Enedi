//! Who sits at this machine, and which model the next table asks.
//!
//! The choice is kept in `engine/data/studio-settings.json`, beside the other
//! studio data, and is passed when a table starts. It is not written into a scenario.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, TextInput};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use enedi_core::local_model;

#[cfg(not(feature = "native"))]
use crate::keyring;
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
    /// Empty asks the usual local model for this computer.
    #[serde(default)]
    pub narrator: String,
    /// Which form of these settings a file holds.
    #[serde(default)]
    pub form: u32,
    /// Empty lets the narrator decide too.
    #[serde(default)]
    pub decider: String,
    #[serde(default)]
    pub api_url: String,
    #[serde(default)]
    pub api_model: String,
    #[serde(default, skip_serializing)]
    pub api_key: String,
    /// Google Drive OAuth access token for Pack Import (local prefs only).
    #[serde(default)]
    pub google_drive_token: String,
    /// The currency prices are shown in. Empty follows this computer's region.
    #[serde(default)]
    pub currency: String,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            name: String::new(),
            home: ModelHome::Local,
            ollama_url: default_ollama(),
            narrator: String::new(),
            form: FORM,
            decider: String::new(),
            api_url: String::new(),
            api_model: String::new(),
            api_key: String::new(),
            google_drive_token: String::new(),
            currency: String::new(),
        }
    }
}

fn default_ollama() -> String {
    "http://localhost:11434".into()
}

/// From form 1 on, an empty narrator stands for the usual local model. Before
/// that, the usual models of the day were written out as if someone had picked
/// them. The small decider then did what nobody had asked for in over half of
/// the lines we played, so a narrator decides unless someone picks another.
const FORM: u32 = 1;
const OLD_USUAL: &str = "qwen3:8b";
const OLD_DECIDER: &str = "hf.co/LiquidAI/LFM2.5-230M-GGUF:Q4_K_M";

impl Account {
    pub fn load() -> Account {
        let mut account: Account = read_settings()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        account.take_usual_model();
        if account.api_key.is_empty() {
            account.api_key = saved_key();
            remember_saved_key(&account.api_key);
        } else if save_key(&account.api_key).is_ok() {
            // An older settings file held the key in plain text. Rewriting drops it.
            let _ = write_settings(&account);
        }
        account
    }

    fn take_usual_model(&mut self) {
        if self.form < 1 {
            if self.narrator.trim() == OLD_USUAL {
                self.narrator.clear();
            }
            if self.decider.trim() == OLD_DECIDER {
                self.decider.clear();
            }
        }
        self.form = FORM;
    }

    /// The local model to install when nobody picked one and none is there.
    pub fn wanted_model(&self) -> &'static str {
        local_model::wanted(local_model::memory_at(self.ollama_url.trim()))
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
            lan: false,
        }
    }
}

pub fn settings_exist() -> bool {
    read_settings().is_some()
}

#[cfg(not(target_arch = "wasm32"))]
fn settings_path() -> PathBuf {
    crate::hold::data_root().join("studio-settings.json")
}

#[cfg(not(target_arch = "wasm32"))]
fn read_settings() -> Option<String> {
    fs::read_to_string(settings_path()).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn write_settings(account: &Account) -> std::io::Result<()> {
    store_to(&settings_path(), account)
}

/// The browser keeps plain preferences in the page's storage, never a token or key.
#[cfg(target_arch = "wasm32")]
const SETTINGS_KEY: &str = "com.dungeonmaster.studio.settings";

#[cfg(target_arch = "wasm32")]
fn read_settings() -> Option<String> {
    crate::net::stored(SETTINGS_KEY)
}

#[cfg(target_arch = "wasm32")]
fn write_settings(account: &Account) -> std::io::Result<()> {
    let mut plain = account.clone();
    plain.google_drive_token.clear();
    let text = serde_json::to_string(&plain)?;
    crate::net::store(SETTINGS_KEY, Some(&text)).map_err(std::io::Error::other)
}

pub fn store(account: &Account) -> Result<(), String> {
    write_settings(account).map_err(|error| format!("Could not save settings: {error}"))?;
    save_key(&account.api_key)
}

const KEY_SERVICE: &str = "com.dungeonmaster.studio";
const KEY_ACCOUNT: &str = "gm-api-key";

/// The API key last read from or written to the system keychain for this process.
/// After the first successful unlock, Account/poll paths reuse this and do not
/// re-hit Keychain (avoids macOS ACL prompts on every platform refresh).
fn stored_key() -> &'static Mutex<Option<String>> {
    static STORED: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    STORED.get_or_init(|| Mutex::new(None))
}

fn remember_saved_key(key: &str) {
    *stored_key().lock().unwrap_or_else(|err| err.into_inner()) = Some(key.to_string());
}

fn saved_key() -> String {
    if cfg!(test) {
        return String::new();
    }
    let mut stored = stored_key().lock().unwrap_or_else(|err| err.into_inner());
    if let Some(key) = stored.as_ref() {
        return key.clone();
    }
    let key = keyring::Entry::new(KEY_SERVICE, KEY_ACCOUNT)
        .and_then(|entry| entry.get_password())
        .unwrap_or_default();
    *stored = Some(key.clone());
    key
}

fn save_key(key: &str) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let mut stored = stored_key().lock().unwrap_or_else(|err| err.into_inner());
    if stored.as_deref() == Some(key) {
        return Ok(());
    }
    let result = keyring::Entry::new(KEY_SERVICE, KEY_ACCOUNT).and_then(|entry| {
        if key.is_empty() {
            match entry.delete_credential() {
                Err(keyring::Error::NoEntry) => Ok(()),
                other => other,
            }
        } else {
            entry.set_password(key)
        }
    });
    match result {
        Ok(()) => {
            *stored = Some(key.to_string());
            Ok(())
        }
        Err(error) => Err(format!(
            "Could not save the API key to the system keychain: {error}"
        )),
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn store_to(path: &Path, account: &Account) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let stamp = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), stamp));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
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
    if url.chars().any(|c| c.is_whitespace() || c.is_control())
        || hostport.contains('@')
        || url.contains(['?', '#'])
    {
        return Err("Use an Ollama base URL without credentials, query, or fragment.".into());
    }
    let addr = if !hostport.contains(':') || hostport.ends_with(']') {
        format!("{hostport}:80")
    } else {
        hostport.to_owned()
    };
    let sockets = addr
        .to_socket_addrs()
        .map_err(|_| "Could not resolve the Ollama address.")?;
    let mut stream = sockets
        .take(6)
        .find_map(|socket| TcpStream::connect_timeout(&socket, Duration::from_secs(2)).ok())
        .ok_or("Could not connect to Ollama at the configured address.")?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let request = format!("GET {path} HTTP/1.0\r\nHost: {hostport}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|_| "Ollama did not answer.".to_string())?;
    let mut buf = String::new();
    stream
        .read_to_string(&mut buf)
        .map_err(|_| "Ollama did not answer.".to_string())?;
    let (head, body) = buf
        .split_once("\r\n\r\n")
        .or_else(|| buf.split_once("\n\n"))
        .ok_or("Ollama answered, and the list was not readable.")?;
    let status = head.lines().next().unwrap_or("");
    if !status.contains(" 200 ") {
        return Err("Ollama did not answer.".into());
    }
    Ok(body.to_string())
}

pub fn page(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    let home = match s.account.home {
        ModelHome::Local => 0,
        ModelHome::Api => 1,
        ModelHome::Offline => 2,
    };
    let identity = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(crate::paper::section_title(k, "Profile"))
        .child(named_field(
            k,
            "Name",
            "How the table knows you",
            &s.account_name,
            |s| &mut s.account_name,
            false,
        ))
        .child(crate::money::picker(
            s,
            k,
            layer,
            "account-currency",
            "Show prices in",
            Some(crate::money::local()),
            crate::money::chosen(&s.account),
            |s, currency| {
                s.account.currency = currency.map_or("", |found| found.code).into();
                s.keep_account();
            },
        ));

    let mut gm = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(crate::paper::section_title(k, "AI GM"))
        .child(shell::prose(k, &next_table(s)))
        .child(
            SegmentedControl::new(&["Local", "API", "Offline"], Some(home))
                .label("GM model")
                .width(None)
                .on_pick(|s: &mut Studio, i, _| {
                    let home = match i {
                        1 => ModelHome::Api,
                        2 => ModelHome::Offline,
                        _ => ModelHome::Local,
                    };
                    s.set_model_home(home);
                })
                .build(k)
                .key("model-home"),
        );

    gm = if crate::net::IN_BROWSER {
        col().w_full().min_w(0.0).gap(10.0).child(crate::paper::section_title(k, "AI GM")).child(shell::prose(
            k,
            "This table's GM, its model and any API keys are set on the computer hosting it. \
             Keys are never kept in a browser.",
        ).key("settings-gm-host"))
    } else {
        match s.account.home {
            ModelHome::Local => gm.children(local_fields(s, k)),
            ModelHome::Api => gm.children(api_fields(s, k)),
            ModelHome::Offline => gm.child(shell::prose(
                k,
                "No AI. The GM follows the scenario as written.",
            )),
        }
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
        .child(crate::paper::section_title(k, "Voice"))
        .child(shell::prose(k, &voice_status()).key("settings-voice"));

    let mut body = col()
        .w(560.0)
        .min_w(0.0)
        .gap(32.0)
        .child(crate::news::account_section(s, k))
        .child(identity)
        .child(gm)
        .child(voice);
    #[cfg(not(target_arch = "wasm32"))]
    {
        body = body.child(crate::problems::section(k));
    }
    let status = s.page_status();
    if !status.is_empty() && s.surface == crate::model::Surface::Account {
        body = body.child(shell::prose(k, status).key("settings-status"));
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

fn voice_slot() -> &'static Mutex<Option<String>> {
    static VOICE: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    VOICE.get_or_init(|| Mutex::new(None))
}

/// Dictation status, checked once on a worker thread so the Account page never waits.
fn voice_status() -> String {
    static ASKED: std::sync::Once = std::sync::Once::new();
    if cfg!(test) {
        return "Dictation is checked when Studio runs.".into();
    }
    if crate::net::IN_BROWSER {
        return "Dictation records with the desktop app's microphone; the browser has no recorder yet.".into();
    }
    ASKED.call_once(|| {
        crate::net::background(|| {
            let detail = voice_detail();
            *voice_slot().lock().unwrap_or_else(|err| err.into_inner()) = Some(detail);
        });
    });
    voice_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone()
        .unwrap_or_else(|| "Checking dictation…".into())
}

pub fn voice_checking() -> bool {
    !cfg!(test)
        && voice_slot()
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .is_none()
}

fn voice_detail() -> String {
    let ffmpeg = which_ffmpeg();
    let directory = parakeet_dir();
    let report = enedi_core::voice::status_report(&directory, &ffmpeg, false, true);
    report
        .get("detail")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or("Could not check dictation.")
        .to_string()
}

fn which_ffmpeg() -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        if candidate.is_file() {
            return candidate.to_string_lossy().into_owned();
        }
    }
    String::new()
}

fn parakeet_dir() -> PathBuf {
    if let Ok(path) = std::env::var("DM_PARAKEET_DIR") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let platform = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let env = serde_json::json!({
        "LOCALAPPDATA": std::env::var("LOCALAPPDATA").unwrap_or_default(),
        "APPDATA": std::env::var("APPDATA").unwrap_or_default(),
        "XDG_CACHE_HOME": std::env::var("XDG_CACHE_HOME").unwrap_or_default(),
    });
    enedi_core::voice::default_cache(platform, &home, &env)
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
            if launch.api_key.is_empty()
                && std::env::var("DM_OPENAI_KEY")
                    .ok()
                    .is_none_or(|key| key.trim().is_empty())
            {
                format!(
                    "API model: {model}. No key is configured; only unauthenticated endpoints can work."
                )
            } else {
                format!(
                    "API model: {model}. A key is configured; the provider has not been verified."
                )
            }
        }
        "routed" => {
            let narrator = local_name(s, &launch);
            format!(
                "The next table decides with {} and narrates with {narrator}.",
                launch.decider
            )
        }
        _ => {
            let model = local_name(s, &launch);
            format!("The next table uses {model}.")
        }
    }
}

/// The local model a table will ask, as far as it is known before the table opens.
fn local_name(s: &Studio, launch: &Launch) -> String {
    match launch.model.as_str() {
        "" => format!(
            "the usual local model, which is {} if Ollama has it",
            s.account.wanted_model()
        ),
        model => model.to_string(),
    }
}

fn local_fields(s: &Studio, k: &Kit) -> Vec<El> {
    let mut fields = vec![
        shell::prose(
            k,
            "The narrator model tells the story. A second, smaller model can decide what happens, and is optional.",
        ),
        // A button is as wide as its words.
        row().child(
            Button::new("Look for models")
                .variant(ButtonVariant::Outline)
                .disabled(s.model_discovery.is_some())
                .on_press(|s: &mut Studio| s.look_for_models())
                .build(k)
                .key("look-models"),
        ),
    ];
    if !s.found_models.is_empty() {
        fields.push(shell::kicker(k, "Models"));
        fields.push(shell::prose(k, "Pick a narrator. Decider is optional."));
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
    // Advanced settings stay closed until asked.
    fields.push(row().child(crate::parts::button(
        k,
        crate::parts::Rank::Quiet,
        if s.account_advanced {
            "Hide advanced settings"
        } else {
            "Advanced settings"
        },
        "account-advanced",
        |s: &mut Studio| s.account_advanced = !s.account_advanced,
    )));
    if !s.account_advanced {
        return fields;
    }
    fields.push(named_field(
        k,
        "Ollama address",
        "http://localhost:11434",
        &s.ollama_url,
        |s| &mut s.ollama_url,
        false,
    ));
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

pub(crate) fn api_fields(s: &Studio, k: &Kit) -> Vec<El> {
    let mut fields = vec![shell::prose(
        k,
        "The key is saved in this computer's keychain, not in the settings file.",
    )];
    if !crate::hold::is_packaged() {
        fields.push(shell::prose(
            k,
            "You're running a development binary. macOS may ask for the keychain after each rebuild; \
             choose Always Allow, or use the packaged Enedi.app so the grant sticks. After the first \
             unlock in a run, Studio keeps the key in memory and does not ask again until you change it.",
        ).key("settings-keychain-dev"));
    }
    fields.push(named_field(
        k,
        "API address",
        "Leave empty for the usual API",
        &s.api_url,
        |s| &mut s.api_url,
        false,
    ));
    fields.push(named_field(
        k,
        "Model",
        "Leave empty for the usual API model",
        &s.api_model,
        |s| &mut s.api_model,
        false,
    ));
    fields.push(named_field(
        k,
        "API key",
        "Saved in your keychain",
        &s.api_key,
        |s| &mut s.api_key,
        true,
    ));
    fields
}

pub(crate) fn named_field(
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
        self.enter_surface(crate::model::Surface::Account);
    }

    pub fn set_model_home(&mut self, home: ModelHome) {
        self.pull_account();
        self.account.home = home;
        self.keep_account();
        self.model_note = match home {
            ModelHome::Local => "Next table uses a local model.".into(),
            ModelHome::Api => "Next table uses this API.".into(),
            ModelHome::Offline => "Next table uses the scripted GM.".into(),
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
        crate::net::background(move || {
            let _ = send.send(ollama_models(&query));
        });
        self.found_models.clear();
        self.model_note = "Checking Ollama for available models…".into();
        self.model_discovery = Some(ModelDiscovery { url, result });
    }

    pub fn take_model_discovery(&mut self) -> bool {
        let Some(discovery) = self.model_discovery.as_ref() else {
            return false;
        };
        let result = match discovery.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                Err("The Ollama check stopped before returning a result.".into())
            }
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
                    format!("{count} models found.")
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
                    self.status = "Saved.".into();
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
        self.account.google_drive_token = self.google_drive_token.text.trim().to_string();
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
    }

    #[test]
    fn an_empty_narrator_leaves_the_model_to_the_table() {
        let mut account = Account::default();
        account.narrator.clear();
        account.decider.clear();
        let launch = account.launch();
        assert_eq!(launch.provider, "ollama");
        assert!(launch.model.is_empty());
    }

    #[test]
    fn the_old_usual_model_is_not_taken_for_a_choice() {
        let load = |text: &str| {
            let mut account: Account = serde_json::from_str(text).unwrap();
            account.take_usual_model();
            account
        };
        assert_eq!(load(r#"{"narrator":"qwen3:8b"}"#).narrator, "");
        assert_eq!(load(r#"{"narrator":"qwen3:14b"}"#).narrator, "qwen3:14b");
        // Picked since then, it is a choice like any other.
        let picked = Account {
            narrator: "qwen3:8b".into(),
            ..Account::default()
        };
        let saved = serde_json::to_string(&picked).unwrap();
        assert_eq!(load(&saved).narrator, "qwen3:8b");

        let decided = |name: &str| load(&format!(r#"{{"decider":"{name}"}}"#));
        assert_eq!(decided(OLD_DECIDER).launch().provider, "ollama");
        assert_eq!(decided("judge:1b").launch().decider, "judge:1b");
        assert_eq!(Account::default().launch().provider, "ollama");
        let picked = Account {
            decider: OLD_DECIDER.into(),
            ..Account::default()
        };
        let saved = serde_json::to_string(&picked).unwrap();
        assert_eq!(load(&saved).launch().decider, OLD_DECIDER);
    }

    #[test]
    fn a_tags_body_lists_the_models_on_this_machine() {
        let names = models_in_tags(
            r#"{"models":[{"name":"decider:1b"},{"name":"narrator:8b"},{"name":"narrator:8b"}]}"#,
        )
        .expect("tags");
        assert_eq!(
            names,
            vec!["decider:1b".to_string(), "narrator:8b".to_string()]
        );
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
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            client
                .write_all(b"HTTP/1.0 200 OK\r\n\r\n{\"models\":[{\"name\":\"local:1b\"}]}")
                .unwrap();
        });
        assert_eq!(
            ollama_models(&format!("http://localhost:{port}")).unwrap(),
            ["local:1b"]
        );
        server.join().unwrap();
    }

    #[test]
    fn settings_keep_preferences_but_do_not_serialize_api_keys() {
        let legacy =
            serde_json::from_str::<Account>(r#"{"name":"Keeper","api_key":"old-secret"}"#).unwrap();
        assert_eq!(legacy.launch().api_key, "old-secret");
        let saved = serde_json::to_string(&legacy).unwrap();
        assert!(saved.contains("Keeper"));
        assert!(!saved.contains("old-secret") && !saved.contains("api_key"));
    }
}
