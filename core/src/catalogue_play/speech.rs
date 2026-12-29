//! Telling a scene's words apart from what someone in it says.

use std::sync::LazyLock;

use regex::Regex;

const MUTTERS: &[&str] = &[
    "mutter", "mutters", "say", "says", "said", "whisper", "whispers", "warn", "warns", "ask",
    "asks", "reply", "replies", "replied", "calls", "called", "shouts",
];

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

/// Who may be heard in a scene.
#[derive(Default)]
pub(crate) struct Cast {
    /// Everyone the scenario names.
    pub people: Vec<String>,
    /// Those of them who are here.
    pub here: Vec<String>,
    /// The player's own character, whose words are never someone else's.
    pub player: String,
    /// What the player has just said.
    pub said: String,
    /// Whom the action itself names as speaking.
    pub hint: Option<String>,
}

/// One reply, in quotation marks, and whose it is.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub who: String,
    pub text: String,
}

const NAME: &str = r"[A-Z][\w.'\-]+(?:\s+[A-Z][\w.'\-]+){0,3}";

pub(crate) fn pattern(text: &str) -> Regex {
    Regex::new(text).unwrap_or_else(|err| panic!("{text}: {err}"))
}

static LABELS_IN_A_ROW: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r#"(["”.!?])[ \t]+({NAME}\s*:\s*["“])"#)));
static LABELLED: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r#"^\s*({NAME})\s*:\s*["“](.+?)["”]\s*$"#)));
static LABELLED_LAST: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r#"\.\s*({NAME})\s*:\s*["“](.+?)["”]\s*$"#)));
static QUOTED: LazyLock<Regex> = LazyLock::new(|| pattern("[\"“”„‟]([^\"“”„‟]+)[\"“”„‟]"));
static BARE_NAME: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[A-Z][\w.'’\-]+(?:\s+[A-Z][\w.'’\-]+){0,3}$"));
static YOU_SAY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\byou\b(?:\s+\w+){0,4}\s+(?:say|says|said|ask|asks|asked|whisper|whispers|tell|tells|mutter|mutters|call|calls|shout|shouts)\b",
    )
});
static THEY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)\b(?:he|his|him|she|her|they|their)\b"));
static WRITTEN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\b(?:marked|reads|read|written|inscribed|labeled|labelled|letter|page|note|scrap|ink|paper|vellum)\b|\b(?:the|these|those)\s+words\b|\bwords?\s+(?:on|upon|across|read|written|say|said|are)\b",
    )
});
fn last_name(name: &str) -> String {
    name.split_whitespace()
        .last()
        .unwrap_or_default()
        .to_lowercase()
}

impl Cast {
    /// Whoever is named last before a quote, unless the player is speaking.
    fn named_before(&self, before: &str, player: &str) -> Option<&String> {
        let low = before.to_lowercase();
        let mut best: Option<(&String, usize)> = None;
        for name in &self.people {
            let full = name.trim().to_lowercase();
            if full == player {
                continue;
            }
            for token in [full.clone(), last_name(&full)] {
                if token.chars().count() < 3 {
                    continue;
                }
                let word = pattern(&format!(r"\b{}\b", regex::escape(&token)));
                for found in word.find_iter(&low) {
                    if best.is_none_or(|(_, at)| found.end() > at) {
                        best = Some((name, found.end()));
                    }
                }
            }
        }
        let you = YOU_SAY.find_iter(&low).last().map_or(0, |cue| cue.end());
        best.filter(|(_, at)| you <= *at).map(|(name, _)| name)
    }

    fn own_words(&self, quote: &str) -> bool {
        let bare = |text: &str| plain(text).trim().to_string();
        let quote = bare(quote);
        !quote.is_empty() && quote == bare(&self.said)
    }

    /// The people a line's label may mean.
    fn labelled_as(&self, who: &str) -> Option<&String> {
        let who = who.to_lowercase();
        self.people
            .iter()
            .find(|name| who == name.trim().to_lowercase() || who.contains(&last_name(name)))
    }

    /// Take what people here say out of a scene's words.
    pub fn split(&self, told: &str) -> (String, Vec<Line>) {
        let player = self.player.trim().to_lowercase();
        let told = LABELS_IN_A_ROW.replace_all(told, "$1\n$2");
        let mut lines = Vec::new();
        let mut kept: Vec<String> = Vec::new();
        for raw in told.split('\n') {
            let label = LABELLED.captures(raw).map(|found| (0, found)).or_else(|| {
                let found = LABELLED_LAST.captures(raw)?;
                Some((found.get(1)?.start(), found))
            });
            let named = label.and_then(|(lead, found)| {
                let who = found[1].trim().to_string();
                let name = self.labelled_as(&who)?;
                (who.to_lowercase() != player)
                    .then(|| (raw[..lead].trim(), name, found[2].trim().to_string()))
            });
            let Some((lead, name, quote)) = named else {
                kept.push(raw.into());
                continue;
            };
            if self.own_words(&quote) {
                continue;
            }
            if !self.here.contains(name) && self.hint.as_ref() != Some(name) {
                kept.push(raw.into());
                continue;
            }
            if !lead.is_empty() {
                kept.push(lead.into());
            }
            lines.push(Line {
                who: name.clone(),
                text: quote,
            });
        }
        let whole = kept.join("\n");
        let told: Vec<String> = whole
            .trim()
            .split('\n')
            .map(|para| self.lift(para, &player, &mut lines))
            .collect();
        (prose(&told.join("\n")), lines)
    }

    /// Quotes buried in a paragraph belong to whoever it is about.
    fn lift(&self, para: &str, player: &str, lines: &mut Vec<Line>) -> String {
        let mut out = String::new();
        let mut speaker: Option<&String> = None;
        let mut at = 0;
        let led = |before: &str| {
            let lead = before.trim_end();
            lead.strip_suffix(':')
                .unwrap_or(lead)
                .trim_end()
                .to_string()
        };
        for found in QUOTED.captures_iter(para) {
            let (Some(whole), Some(quote)) = (found.get(0), found.get(1)) else {
                continue;
            };
            let before = &para[at..whole.start()];
            let quote = quote.as_str().trim();
            if WRITTEN.is_match(before) {
                out += &para[at..whole.end()];
                speaker = None;
                at = whole.end();
                continue;
            }
            let lead = led(before);
            if self.own_words(quote) {
                speaker = self.named_before(before, player).or(speaker);
                if !lead.is_empty() && !BARE_NAME.is_match(lead.trim()) {
                    out += &format!("{lead} ");
                }
                at = whole.end();
                continue;
            }
            let you = YOU_SAY.is_match(before);
            let mut who = self.named_before(before, player);
            if who.is_none() && !you {
                if speaker.is_some() && self.named_before(before, "").is_none() {
                    who = speaker;
                }
                who = who.or(self.hint.as_ref());
                if let ([only], None, true) = (self.here.as_slice(), who, THEY.is_match(before)) {
                    who = Some(only);
                }
            }
            let heard = who.filter(|who| {
                who.trim().to_lowercase() != player
                    && (self.here.contains(who) || self.hint.as_ref() == Some(who))
            });
            if let Some(who) = heard {
                if !lead.is_empty() {
                    out += &format!("{lead} ");
                }
                lines.push(Line {
                    who: who.clone(),
                    text: quote.into(),
                });
            } else {
                out += &para[at..whole.end()];
            }
            speaker = heard;
            at = whole.end();
        }
        out + &para[at..]
    }
}

static SILENT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\b(?:says|said|offers|offered|gives|gave) nothing\b|\bnor does (?:he|she|they) (?:offer|say|speak|answer)\b|\b(?:does|did|will) not (?:answer|reply|respond|speak|say a word)\b|\boffers? no (?:answer|reply|more|word)\b|\bwithout a word\b",
    )
});

/// One speaker's lines in a row are one reply.
pub(crate) fn joined(lines: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for line in lines {
        match out.last_mut() {
            Some(last) if last.who == line.who => {
                last.text = format!("{} {}", last.text, line.text).trim().to_string();
            }
            _ => out.push(line),
        }
    }
    out
}

/// A scene cannot say that someone is silent above what they said.
pub(crate) fn without_silence(prose: &str) -> String {
    let told: Vec<String> = prose
        .split('\n')
        .map(|para| {
            let kept: Vec<&str> = sentences(para)
                .into_iter()
                .filter(|sentence| !sentence.is_empty() && !SILENT.is_match(sentence))
                .collect();
            kept.join(" ")
        })
        .collect();
    told.join("\n").trim().to_string()
}

/// A page or a place's clock without the lines someone was made to say in it.
pub(crate) fn unspoken(told: &str, people: &[String]) -> String {
    let mut names: Vec<&str> = people.iter().map(|name| name.trim()).collect();
    names.retain(|name| !name.is_empty());
    if names.is_empty() {
        return told.into();
    }
    names.sort_by_key(|name| std::cmp::Reverse(name.chars().count()));
    let names: Vec<String> = names.into_iter().map(regex::escape).collect();
    let label = pattern(&format!(
        r#"(?i)(?:^|\n)\s*(?:{})\s*:\s*["“]"#,
        names.join("|")
    ));
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = label.find_at(told, at) {
        let after = &told[found.end()..];
        // The quote that ends the line, however many are inside it.
        let end = after.match_indices(['"', '”']).find_map(|(from, quote)| {
            let rest = &after[from + quote.len()..];
            let blank = rest.len() - rest.trim_start().len();
            let line = rest[..blank].rfind('\n');
            let close = found.end() + from + quote.len();
            if blank == rest.len() {
                Some(told.len())
            } else {
                line.map(|line| close + line)
            }
        });
        let Some(end) = end else { break };
        out += &told[at..found.start()];
        out.push('\n');
        at = end;
    }
    out += &told[at..];
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().to_string()
}
