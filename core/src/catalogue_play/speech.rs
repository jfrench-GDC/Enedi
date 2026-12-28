//! Telling a scene's words apart from what someone in it says.

const QUOTES: &[char] = &['"', '“', '”', '„', '‟'];

const MUTTERS: &[&str] = &[
    "mutter", "mutters", "say", "says", "said", "whisper", "whispers", "warn", "warns", "ask",
    "asks", "reply", "replies", "replied", "calls", "called", "shouts",
];

pub(crate) fn quotes(text: &str) -> bool {
    text.contains(QUOTES)
}

/// Whether a line gives one of these people a quoted reply: `Tom: "No."`
pub(crate) fn labelled(text: &str, people: &[String]) -> bool {
    let low = text.to_lowercase();
    people.iter().any(|name| {
        let name = name.trim().to_lowercase();
        !name.is_empty()
            && low.match_indices(&name).any(|(at, _)| {
                low[at + name.len()..]
                    .trim_start()
                    .strip_prefix(':')
                    .is_some_and(|rest| rest.trim_start().starts_with(['"', '“']))
            })
    })
}

/// Sentences, split where one ends and white space follows.
pub(crate) fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut ended = false;
    let mut skip = false;
    for (at, letter) in text.char_indices() {
        if skip {
            if letter.is_whitespace() {
                continue;
            }
            start = at;
            skip = false;
        }
        if ended && letter.is_whitespace() {
            out.push(&text[start..at]);
            start = text.len();
            skip = true;
        }
        ended = matches!(letter, '.' | '!' | '?');
    }
    out.push(&text[start..]);
    out
}

/// "He mutters." is left behind when the words it led to have moved.
fn dangling(sentence: &str) -> bool {
    let bare = sentence.trim_end_matches([',', '.']);
    if sentence.len() - bare.len() > 1 {
        return false;
    }
    let low = bare.trim_end().to_lowercase();
    let words: Vec<&str> = low.split_whitespace().collect();
    matches!(words.as_slice(), ["he" | "she" | "they", said] if MUTTERS.contains(said))
        && !matches!(words.last(), Some(&"reply"))
}

/// A scene's words with nobody speaking in them, tidied into one paragraph.
pub(crate) fn prose(text: &str) -> String {
    let lines: Vec<String> = text.trim().split('\n').map(squeezed).collect();
    let whole = lines.join("\n");
    let kept: Vec<&str> = sentences(whole.trim())
        .into_iter()
        .map(str::trim)
        .filter(|sentence| !sentence.is_empty() && !dangling(sentence))
        .collect();
    kept.join(" ")
}

/// Runs of spaces and tabs become one space.
fn squeezed(line: &str) -> String {
    let mut out = String::new();
    let mut blank = String::new();
    for letter in line.chars() {
        if letter == ' ' || letter == '\t' {
            blank.push(letter);
            continue;
        }
        out += if blank.len() > 1 { " " } else { &blank };
        blank.clear();
        out.push(letter);
    }
    out.trim().to_string()
}

fn plain(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words
        .join(" ")
        .to_lowercase()
        .chars()
        .filter(|letter| letter.is_alphanumeric() || *letter == '_' || *letter == ' ')
        .collect()
}

/// The framing around a page, without sentences that only read it out again.
pub(crate) fn without_page(told: &str, page: &str) -> String {
    let page = plain(page);
    let kept: Vec<&str> = sentences(told)
        .into_iter()
        .map(str::trim)
        .filter(|sentence| {
            let said = plain(sentence);
            if sentence.is_empty() || (said.chars().count() >= 18 && page.contains(&said)) {
                return false;
            }
            let words: Vec<&str> = said
                .split_whitespace()
                .filter(|word| word.chars().count() > 3)
                .collect();
            let hits = words.iter().filter(|word| page.contains(*word)).count();
            words.len() < 4 || hits < (words.len() * 65 / 100).max(3)
        })
        .collect();
    kept.join(" ")
}
