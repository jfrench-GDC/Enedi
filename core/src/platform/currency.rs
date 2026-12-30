//! The currencies a planned price can be in, and how one reads and converts.
//!
//! An amount is a whole number of the currency's smallest unit: cents for
//! dollars, whole yen for yen. Nothing here charges anyone.

/// The highest planned price, in smallest units. `accounts_store.sql` holds the same limit.
pub const MAX_PRICE_MINOR: i64 = 1_000_000_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Currency {
    pub code: &'static str,
    pub name: &'static str,
    /// How many digits follow the point.
    pub decimals: u32,
    /// Countries whose people pay in it, as two-letter codes.
    regions: &'static str,
}

const fn currency(
    code: &'static str,
    name: &'static str,
    decimals: u32,
    regions: &'static str,
) -> Currency {
    Currency {
        code,
        name,
        decimals,
        regions,
    }
}

#[rustfmt::skip]
pub const CURRENCIES: &[Currency] = &[
    currency("USD", "US dollar", 2, "US PR GU VI EC SV"),
    currency("EUR", "Euro", 2, "AT BE BG HR CY EE FI FR DE GR IE IT LV LT LU MT NL PT SK SI ES AD MC SM VA ME XK"),
    currency("GBP", "British pound", 2, "GB GG JE IM"),
    currency("AED", "UAE dirham", 2, "AE"),
    currency("ARS", "Argentine peso", 2, "AR"),
    currency("AUD", "Australian dollar", 2, "AU"),
    currency("BRL", "Brazilian real", 2, "BR"),
    currency("CAD", "Canadian dollar", 2, "CA"),
    currency("CHF", "Swiss franc", 2, "CH LI"),
    currency("CLP", "Chilean peso", 0, "CL"),
    currency("CNY", "Chinese yuan", 2, "CN"),
    currency("COP", "Colombian peso", 2, "CO"),
    currency("CZK", "Czech koruna", 2, "CZ"),
    currency("DKK", "Danish krone", 2, "DK GL FO"),
    currency("EGP", "Egyptian pound", 2, "EG"),
    currency("HKD", "Hong Kong dollar", 2, "HK"),
    currency("HUF", "Hungarian forint", 2, "HU"),
    currency("IDR", "Indonesian rupiah", 2, "ID"),
    currency("ILS", "Israeli shekel", 2, "IL"),
    currency("INR", "Indian rupee", 2, "IN"),
    currency("ISK", "Icelandic krona", 0, "IS"),
    currency("JPY", "Japanese yen", 0, "JP"),
    currency("KES", "Kenyan shilling", 2, "KE"),
    currency("KRW", "South Korean won", 0, "KR"),
    currency("KWD", "Kuwaiti dinar", 3, "KW"),
    currency("MAD", "Moroccan dirham", 2, "MA"),
    currency("MXN", "Mexican peso", 2, "MX"),
    currency("MYR", "Malaysian ringgit", 2, "MY"),
    currency("NGN", "Nigerian naira", 2, "NG"),
    currency("NOK", "Norwegian krone", 2, "NO"),
    currency("NZD", "New Zealand dollar", 2, "NZ"),
    currency("PEN", "Peruvian sol", 2, "PE"),
    currency("PHP", "Philippine peso", 2, "PH"),
    currency("PLN", "Polish zloty", 2, "PL"),
    currency("QAR", "Qatari riyal", 2, "QA"),
    currency("RON", "Romanian leu", 2, "RO"),
    currency("SAR", "Saudi riyal", 2, "SA"),
    currency("SEK", "Swedish krona", 2, "SE"),
    currency("SGD", "Singapore dollar", 2, "SG"),
    currency("THB", "Thai baht", 2, "TH"),
    currency("TRY", "Turkish lira", 2, "TR"),
    currency("TWD", "New Taiwan dollar", 2, "TW"),
    currency("UAH", "Ukrainian hryvnia", 2, "UA"),
    currency("VND", "Vietnamese dong", 0, "VN"),
    currency("ZAR", "South African rand", 2, "ZA"),
];

pub fn find(code: &str) -> Option<&'static Currency> {
    CURRENCIES.iter().find(|currency| currency.code == code)
}

/// US dollars, where nothing better is known.
pub fn fallback() -> &'static Currency {
    &CURRENCIES[0]
}

/// The currency of a system language setting such as `en_GB.UTF-8` or `pt-BR`.
/// A Mac adds `@currency=` when its owner picked another one.
pub fn of_locale(locale: &str) -> Option<&'static Currency> {
    if let Some((_, chosen)) = locale.split_once("currency=") {
        let code: String = chosen
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if let Some(found) = find(&code.to_ascii_uppercase()) {
            return Some(found);
        }
    }
    let plain = locale.split(['.', '@']).next()?;
    let region = plain
        .split(['_', '-'])
        .skip(1)
        .find(|part| part.len() == 2)?
        .to_ascii_uppercase();
    CURRENCIES
        .iter()
        .find(|currency| currency.regions.split(' ').any(|code| code == region))
}

impl Currency {
    /// A typed price such as `4.50`, `£4` or `4,50`. Empty is free.
    pub fn read(&self, typed: &str) -> Result<i64, String> {
        let example = match self.decimals {
            0 => "450",
            3 => "4.500",
            _ => "4.50",
        };
        let wrong = || {
            format!(
                "Enter the planned price in {} as a plain number, such as {example}.",
                self.code
            )
        };
        let typed = typed.trim();
        if typed.is_empty() {
            return Ok(0);
        }
        let typed = typed.trim_start_matches(['$', '£', '€', '¥']).trim();
        // A comma can stand for the point, but `1,000` could mean either.
        let (whole, part) = match typed.split_once(['.', ',']) {
            Some((_, part)) if part.is_empty() => return Err(wrong()),
            Some((_, part)) if typed.contains(',') && part.len() > 2 => return Err(wrong()),
            Some(parts) => parts,
            None => (typed, ""),
        };
        let digits = |text: &str| text.chars().all(|c| c.is_ascii_digit());
        let decimals = self.decimals as usize;
        if whole.is_empty() || !digits(whole) || !digits(part) || part.len() > decimals {
            return Err(wrong());
        }
        format!("{whole}{part:0<decimals$}")
            .parse::<i64>()
            .ok()
            .filter(|minor| *minor <= MAX_PRICE_MINOR)
            .ok_or_else(|| "That planned price is too high.".to_string())
    }

    /// An amount as a plain number, as it would be typed.
    pub fn plain(&self, minor: i64) -> String {
        let unit = 10_i64.pow(self.decimals);
        let whole = minor / unit;
        match self.decimals as usize {
            0 => whole.to_string(),
            decimals => format!("{whole}.{:0decimals$}", minor % unit),
        }
    }

    /// An amount with its code, since several currencies share a sign.
    pub fn label(&self, minor: i64) -> String {
        let sign = match self.code {
            "GBP" => "£",
            "EUR" => "€",
            "JPY" | "CNY" => "¥",
            "USD" | "AUD" | "CAD" | "NZD" | "HKD" | "SGD" => "$",
            _ => "",
        };
        format!("{sign}{} {}", self.plain(minor), self.code)
    }

    /// This amount in `to`. Each rate is how much of its currency one US dollar buys.
    pub fn convert(&self, minor: i64, rate: f64, to: &Currency, to_rate: f64) -> Option<i64> {
        let usable = |rate: f64| rate.is_finite() && rate > 0.0;
        if !usable(rate) || !usable(to_rate) {
            return None;
        }
        let amount = minor as f64 / 10_f64.powi(self.decimals as i32) / rate * to_rate;
        let made = (amount * 10_f64.powi(to.decimals as i32)).round();
        // A price too small to show would read as free.
        (made >= 1.0 && made < 1e15).then_some(made as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_prices_become_smallest_units() {
        let gbp = find("GBP").unwrap();
        for (typed, minor) in [
            ("", 0),
            ("0", 0),
            ("4", 400),
            ("£4.5", 450),
            (" 4.05 ", 405),
            ("4,50", 450),
        ] {
            assert_eq!(gbp.read(typed), Ok(minor), "{typed}");
        }
        for typed in [
            "-1", "4.505", "1,000", "1,000.00", "4.", ".50", "£", "free", "+4",
        ] {
            assert!(gbp.read(typed).is_err(), "{typed}");
        }
        assert!(gbp.read("99999999999999999999").is_err());
        assert_eq!(find("JPY").unwrap().read("450"), Ok(450));
        assert!(find("JPY").unwrap().read("4.5").is_err());
        assert_eq!(find("KWD").unwrap().read("1.250"), Ok(1250));
    }

    #[test]
    fn every_currency_reads_back_what_it_writes() {
        for currency in CURRENCIES {
            assert_eq!(currency.read(&currency.plain(12_345)), Ok(12_345));
            assert_eq!(find(currency.code), Some(currency), "listed twice");
        }
        assert_eq!(find("GBP").unwrap().label(405), "£4.05 GBP");
        assert_eq!(find("PLN").unwrap().label(450), "4.50 PLN");
    }

    #[test]
    fn the_currency_follows_the_country_of_the_computer() {
        for (locale, code) in [
            ("en_GB", "GBP"),
            ("de_DE.UTF-8", "EUR"),
            ("zh-Hans-CN", "CNY"),
            ("en_US@currency=GBP", "GBP"),
        ] {
            assert_eq!(of_locale(locale).unwrap().code, code, "{locale}");
        }
        assert_eq!(of_locale("C.UTF-8"), None);
        assert_eq!(of_locale("en"), None);
    }

    #[test]
    fn a_price_converts_through_the_dollar() {
        let (gbp, jpy, usd) = (
            find("GBP").unwrap(),
            find("JPY").unwrap(),
            find("USD").unwrap(),
        );
        assert_eq!(gbp.convert(400, 0.8, usd, 1.0), Some(500));
        assert_eq!(gbp.convert(400, 0.8, jpy, 160.0), Some(800));
        assert_eq!(gbp.convert(400, 0.0, usd, 1.0), None);
        assert_eq!(jpy.convert(1, 160.0, find("KWD").unwrap(), 0.0001), None);
    }
}
