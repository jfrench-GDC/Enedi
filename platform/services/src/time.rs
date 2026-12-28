//! UTC timestamps matching Node `Date#toISOString` for the social parsers.

/// Format Unix milliseconds as `YYYY-MM-DDTHH:MM:SS.sssZ`.
pub fn iso_from_unix_ms(ms: i64) -> String {
    let (days, tod) = if ms >= 0 {
        (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000))
    } else {
        let days = ms.div_euclid(86_400_000);
        let tod = ms.rem_euclid(86_400_000);
        (days, tod)
    };
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3_600_000;
    let min = (tod % 3_600_000) / 60_000;
    let sec = (tod % 60_000) / 1_000;
    let milli = tod % 1_000;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{milli:03}Z")
}

/// Parse common social timestamps. Returns Unix milliseconds.
pub fn parse_unix_ms(value: &str) -> Option<i64> {
    let s = value.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        // Bare integers are treated as milliseconds when large, else seconds.
        return Some(if n.abs() < 10_000_000_000 {
            n * 1000
        } else {
            n
        });
    }
    parse_iso_ms(s)
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    if bytes.get(4) != Some(&b'-') {
        return None;
    }
    let month: u32 = s.get(5..7)?.parse().ok()?;
    if bytes.get(7) != Some(&b'-') {
        return None;
    }
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let sep = *bytes.get(10)?;
    if sep != b'T' && sep != b't' && sep != b' ' {
        return None;
    }
    let hour: u32 = s.get(11..13)?.parse().ok()?;
    if bytes.get(13) != Some(&b':') {
        return None;
    }
    let min: u32 = s.get(14..16)?.parse().ok()?;
    if bytes.get(16) != Some(&b':') {
        return None;
    }
    let sec: u32 = s.get(17..19)?.parse().ok()?;
    let mut rest = &s[19..];
    let mut milli = 0u32;
    if rest.starts_with('.') {
        let frac: String = rest[1..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        rest = &rest[1 + frac.len()..];
        let mut digits = frac;
        while digits.len() < 3 {
            digits.push('0');
        }
        milli = digits.get(..3)?.parse().ok()?;
    }
    let offset_min = parse_offset(rest)?;
    let days = days_from_civil(year, month, day)?;
    let tod =
        (hour as i64) * 3_600_000 + (min as i64) * 60_000 + (sec as i64) * 1_000 + milli as i64;
    Some(days * 86_400_000 + tod - (offset_min as i64) * 60_000)
}

fn parse_offset(rest: &str) -> Option<i32> {
    if rest.is_empty() || rest == "Z" || rest == "z" {
        return Some(0);
    }
    let (sign, body) = if let Some(body) = rest.strip_prefix('+') {
        (1, body)
    } else {
        let body = rest.strip_prefix('-')?;
        (-1, body)
    };
    let (hh, mm) = if let Some((h, m)) = body.split_once(':') {
        (h, m)
    } else if body.len() == 4 {
        (&body[..2], &body[2..])
    } else if body.len() == 2 {
        (body, "00")
    } else {
        return None;
    };
    let hours: i32 = hh.parse().ok()?;
    let mins: i32 = mm.parse().ok()?;
    Some(sign * (hours * 60 + mins))
}

/// Node `iso`: invalid dates become `now`.
pub fn iso(value: &str, now_ms: i64) -> String {
    match parse_unix_ms(value) {
        Some(ms) => iso_from_unix_ms(ms),
        None => iso_from_unix_ms(now_ms),
    }
}

pub fn now_unix_ms() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        unsafe { enedi_now_ms() }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "enedi")]
extern "C" {
    fn enedi_now_ms() -> i64;
}

fn days_from_civil(year: i32, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || day == 0 || day > 31 {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u32;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era as i64 * 146097 + doe as i64 - 719468)
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i32 + era as i32 * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiktok_unix_seconds_match_node_iso() {
        assert_eq!(
            iso_from_unix_ms(1_764_547_200_000),
            "2025-12-01T00:00:00.000Z"
        );
    }

    #[test]
    fn bluesky_created_at_keeps_utc() {
        assert_eq!(iso("2026-12-01T10:00:00Z", 0), "2026-12-01T10:00:00.000Z");
    }

    #[test]
    fn instagram_offset_without_colon_parses() {
        assert_eq!(
            iso("2026-12-04T00:00:00+0000", 0),
            "2026-12-04T00:00:00.000Z"
        );
    }
}
