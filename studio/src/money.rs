//! Planned Shop prices in the reader's own currency.
//!
//! A seller names a price in their currency and the Shop stores just that. The
//! conversion happens here, at a published rate that is fetched again every hour
//! the Shop is open. Nobody is charged, so the figure is always "about".

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

use enedi_core::platform::currency::{self, CURRENCIES, Currency};
use rune::El;
use rune_kit::{Field, Kit, Select, SelectAppearance};
use serde::Deserialize;
use web_time::Instant;

use crate::account::Account;
use crate::model::Studio;
use crate::platform::{self, Apply};
#[cfg(target_arch = "wasm32")]
use crate::ureq;

/// Frankfurter blends the rates central banks publish. It is free for commercial
/// use and needs no account, and the request says nothing about who is asking.
const RATES_URL: &str = "https://api.frankfurter.dev/v2/rates?base=USD&quotes=";
const REFRESH: Duration = Duration::from_secs(60 * 60);
const RETRY: Duration = Duration::from_secs(5 * 60);
/// Past this the seller's own price is shown alone.
const STALE: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// How much of each currency one US dollar buys.
#[derive(Default)]
pub struct Rates {
    per_dollar: BTreeMap<String, f64>,
    fetched: Option<Instant>,
    asked: Option<Instant>,
}

#[derive(Deserialize)]
struct Row {
    quote: String,
    rate: f64,
}

impl Rates {
    fn get(&self, code: &str) -> Option<f64> {
        self.fetched
            .filter(|at| at.elapsed() < STALE)
            .and_then(|_| self.per_dollar.get(code).copied())
    }

    /// Whether to ask now: every hour, and sooner after a failure.
    fn due(&self) -> bool {
        let since = |at: Option<Instant>, wait| at.is_none_or(|at| at.elapsed() >= wait);
        since(self.fetched, REFRESH) && since(self.asked, RETRY)
    }

    fn take(&mut self, per_dollar: BTreeMap<String, f64>) {
        self.per_dollar = per_dollar;
        self.fetched = Some(Instant::now());
    }

    #[cfg(test)]
    pub fn seed(&mut self, rates: &[(&str, f64)]) {
        self.take(
            rates
                .iter()
                .map(|(code, rate)| (code.to_string(), *rate))
                .collect(),
        );
    }
}

fn read(body: &str) -> Option<BTreeMap<String, f64>> {
    let rows: Vec<Row> = serde_json::from_str(body).ok()?;
    let mut rates: BTreeMap<String, f64> = rows
        .into_iter()
        .filter(|row| row.rate.is_finite() && row.rate > 0.0)
        .map(|row| (row.quote, row.rate))
        .collect();
    if rates.is_empty() {
        return None;
    }
    rates.insert("USD".into(), 1.0);
    Some(rates)
}

fn fetch() -> Option<BTreeMap<String, f64>> {
    let quotes: Vec<&str> = CURRENCIES
        .iter()
        .map(|currency| currency.code)
        .filter(|code| *code != "USD")
        .collect();
    let reply = platform::agent()
        .get(&format!("{RATES_URL}{}", quotes.join(",")))
        .call()
        .ok()?;
    read(&reply.into_string().ok()?)
}

impl Studio {
    /// Keep the rates current while the Shop is open. A failure keeps the last ones.
    pub fn refresh_rates(&mut self) {
        if cfg!(test) || !self.platform.rates.due() {
            return;
        }
        self.platform.rates.asked = Some(Instant::now());
        self.platform.run(|| {
            let rates = fetch();
            Box::new(move |s: &mut Studio| {
                if let Some(rates) = rates {
                    s.platform.rates.take(rates);
                }
            }) as Apply
        });
    }
}

/// The currency picked on the Account page, if one was.
pub fn chosen(account: &Account) -> Option<&'static Currency> {
    currency::find(&account.currency)
}

/// The currency prices are shown in, and a new submission starts with.
pub fn home(account: &Account) -> &'static Currency {
    chosen(account).unwrap_or_else(local)
}

/// The currency of the region this computer is set to.
pub fn local() -> &'static Currency {
    static LOCAL: OnceLock<&'static Currency> = OnceLock::new();
    LOCAL.get_or_init(|| {
        if cfg!(test) {
            return currency::fallback();
        }
        system_locale()
            .and_then(|locale| currency::of_locale(&locale))
            .unwrap_or_else(currency::fallback)
    })
}

#[cfg(target_arch = "wasm32")]
fn system_locale() -> Option<String> {
    web_sys::window()?.navigator().language()
}

#[cfg(target_os = "macos")]
fn system_locale() -> Option<String> {
    said("defaults", &["read", "-g", "AppleLocale"])
}

#[cfg(windows)]
fn system_locale() -> Option<String> {
    let key = r"HKCU\Control Panel\International";
    let out = said("reg", &["query", key, "/v", "LocaleName"])?;
    out.split_whitespace().last().map(str::to_string)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "macos", windows)))]
fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MONETARY", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
}

#[cfg(any(target_os = "macos", windows))]
fn said(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashes up.
        command.creation_flags(0x0800_0000);
    }
    let out = command.output().ok().filter(|out| out.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The price as its seller gave it, or nothing when it is free.
pub fn asked(minor: i64, code: &str) -> Option<String> {
    let currency = currency::find(code)?;
    (minor > 0).then(|| currency.label(minor))
}

/// The price for this reader: converted where a rate is known, with the
/// seller's own beside it, and the seller's own alone otherwise.
pub fn shown(s: &Studio, minor: i64, code: &str) -> Option<String> {
    let theirs = asked(minor, code)?;
    let from = currency::find(code)?;
    let to = home(&s.account);
    let rates = &s.platform.rates;
    let converted = (from != to)
        .then(|| from.convert(minor, rates.get(from.code)?, to, rates.get(to.code)?))
        .flatten();
    Some(match converted {
        Some(minor) => format!("about {} ({theirs})", to.label(minor)),
        None => theirs,
    })
}

fn name(currency: &Currency) -> String {
    format!("{} · {}", currency.code, currency.name)
}

/// A list of currencies. `automatic` adds a first choice that follows the computer.
#[allow(clippy::too_many_arguments)]
pub fn picker(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    menu: &'static str,
    label: &str,
    automatic: Option<&'static Currency>,
    current: Option<&'static Currency>,
    pick: impl Fn(&mut Studio, Option<&'static Currency>) + Clone + 'static,
) -> El {
    let first = automatic.map(|local| format!("Automatic ({})", local.code));
    let labels: Vec<String> = first
        .iter()
        .cloned()
        .chain(CURRENCIES.iter().map(name))
        .collect();
    let shown = current.map(name).or(first).unwrap_or_default();
    Field::new()
        .label(label)
        .control(
            Select::new(menu, &labels)
                .appearance(SelectAppearance::Field)
                .menu_width(300.0)
                .fill()
                .label(label)
                .current(Some(shown.as_str()))
                .open(s.audio_menu == menu)
                .on_toggle(move |s: &mut Studio| {
                    if s.audio_menu == menu {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = menu.into();
                    }
                })
                .on_close(move |s: &mut Studio| {
                    if s.audio_menu == menu {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    s.audio_menu.clear();
                    pick(
                        s,
                        CURRENCIES.iter().find(|currency| name(currency) == value),
                    );
                })
                .build(k, layer),
        )
        .build(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_read_and_nonsense_is_not() {
        let rates = read(
            r#"[{"date":"2026-12-30","base":"USD","quote":"GBP","rate":0.78368},
                {"date":"2026-12-30","base":"USD","quote":"JPY","rate":0}]"#,
        )
        .unwrap();
        assert_eq!(rates.get("GBP"), Some(&0.78368));
        assert_eq!(rates.get("USD"), Some(&1.0));
        assert_eq!(rates.get("JPY"), None);
        assert!(read("[]").is_none());
        assert!(read("<html>").is_none());
    }

    #[test]
    fn rates_are_asked_for_once_and_then_kept_for_an_hour() {
        let mut rates = Rates::default();
        assert!(rates.due());
        rates.asked = Some(Instant::now());
        assert!(!rates.due(), "a failure waits before asking again");
        rates.asked = None;
        rates.seed(&[("GBP", 0.8)]);
        assert!(!rates.due());
        assert_eq!(rates.get("GBP"), Some(0.8));
    }

    /// Asks the live service. `cargo test live_rates -- --ignored`.
    #[test]
    #[ignore]
    fn live_rates_cover_every_currency() {
        let rates = fetch().expect("rates");
        for currency in CURRENCIES {
            assert!(rates.contains_key(currency.code), "{}", currency.code);
        }
    }
}
