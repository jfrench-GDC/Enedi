//! What a player's typed line does at a table.
//!
//! The model is shown what this seat could press on its desk now and says which
//! of them the words ask for. The host then plays that as the player's own
//! press, so the rules decide what comes of it, and the model decides nothing
//! else. A line that asks for nothing on the desk changes nothing.

use serde_json::{json, Value};

use crate::native_desk::authored_panel;
use crate::scenario_play;
use crate::scene_graph::{SceneGraph, Seen};
use crate::table_facts::{self, seat_name};

/// What the request for a choice starts with.
pub const ASKING: &str = "You match a player's typed words to the choices on their desk.";

const RULES: &str = "
- Pick the choice that the player says their character does, now. Go by meaning, not by the same words.
- Asking a person something is a choice only when a listed choice asks them the same thing.
- Pick 0 when the words are a greeting, small talk, a thought, a question about the scene, or an action that is not listed. When in doubt, pick 0.
- Never pick a choice because it would be wise or useful. The player must have asked for it.
- A choice marked \"not now\" may be picked when it is what the player tries.
- When the words hold several steps, take them in order. Going to a place comes before what the player does or asks there.
- Some steps may be done already. Pick the next one only if the words ask for it. When they ask for no more, pick 0.
- \"to\" is the number of the person the player speaks to, or 0 when they speak to nobody.

Answer with JSON only, in this form: {\"asks\": \"<what the player does next, in a few words>\", \"to\": <number>, \"choice\": <number>}";

/// Marks a choice that the same words have already played.
pub const DONE: &str = "already done";

/// One thing the seat could do.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub label: String,
    /// Why the table would refuse it now. Empty when it may be done.
    pub blocked: String,
    /// The host's operation, `scenario` or `submit`, and its command.
    pub op: &'static str,
    pub command: Value,
}

/// What the model made of a line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// An index into the choices.
    pub choice: Option<usize>,
    /// The id of the person spoken to.
    pub to: Option<String>,
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

fn rows<'a>(row: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    row[key].as_array().into_iter().flatten()
}

/// Everything this seat could do now, as its desk would show it.
pub fn choices<'a>(table: impl Into<Seen<'a>>, seat: &str, line: &str) -> Vec<Choice> {
    let Seen { campaign, graph } = table.into();
    if seat.is_empty() || scenario_play::over(campaign) {
        return Vec::new();
    }
    let waiting = campaign.get("pending").is_some_and(|row| !row.is_null());
    // A line that only asks something, or thinks it over, moves nobody and
    // strikes nobody.
    let asking = only_asks(line) || only_muses(line);
    let mut out = Vec::new();
    if !waiting && !asking {
        go_and_handle(campaign, &graph, seat, &mut out);
    }
    let desk = authored_panel(campaign, campaign, seat, "player");
    let doc = crate::seat_view::document_of(campaign);
    for row in rows(&desk, "actions") {
        let id = text(row, "id");
        // While a question is open, only its answers can be given.
        let turn = matches!(id, "end-turn" | "pass-turn");
        // What is picked from a collection is picked on the page.
        if row["pick"].is_object() || row["launch"].is_object() || row["sketch"].is_object() {
            continue;
        }
        let answers = text(row, "blocked").is_empty() && !turn;
        let talk = rows(&doc, "procedures")
            .find(|rule| rule["id"] == id)
            .and_then(crate::offers::spoken_to)
            .is_some();
        if (waiting && !answers) || (asking && !talk && !waiting) || id == "cancel" {
            continue;
        }
        let command = |target: Option<&str>| {
            if id == "end-turn" {
                return json!({"type": "end_turn", "schema": 1, "actor": seat});
            }
            if id == "pass-turn" {
                return json!({"type": "end_turn", "schema": 1, "actor": seat, "pass": true});
            }
            let mut command = json!({"type": "play", "schema": 1, "procedure": id,
                                     "actor": seat, "inputs": {}});
            if let Some(target) = target {
                command["target"] = json!(target);
            }
            if row["write"].is_i64() {
                command["text"] = json!(line);
            }
            command
        };
        let label = text(row, "label");
        let mut add = |label: String, target: Option<&str>| {
            out.push(Choice {
                label,
                blocked: text(row, "blocked").to_string(),
                op: "submit",
                command: command(target),
            });
        };
        let mut aimed = false;
        for target in rows(row, "targets") {
            aimed = true;
            let id = text(target, "id");
            let name = match text(target, "name") {
                "" => text(target, "label"),
                name => name,
            };
            add(format!("{label}, at {name}"), Some(id));
        }
        if !aimed {
            add(label.to_string(), None);
        }
    }
    out
}

/// Ways to go, and the things lying here.
fn go_and_handle(campaign: &Value, graph: &SceneGraph, seat: &str, out: &mut Vec<Choice>) {
    let view = graph.view(campaign, seat);
    let mut add = |label: String, blocked: String, command: Value| {
        out.push(Choice {
            label,
            blocked,
            op: "scenario",
            command,
        });
    };
    let place = &view["location"];
    for exit in rows(place, "exits") {
        // Only the number of a choice comes back, so the name tells nobody
        // where a way leads. It lets the words "to the bridge" find the bridge.
        let id = text(exit, "id");
        let shut = match (exit["locked"] == true, text(exit, "hint")) {
            (false, _) => String::new(),
            (true, "") => "That way is locked.".into(),
            (true, hint) => hint.into(),
        };
        add(
            format!("Go to {}", scenario_play::place_name(campaign, id)),
            shut,
            json!({"type": "move", "location": id}),
        );
    }
    for feature in rows(place, "features").filter(|row| row["found"] != true) {
        add(
            format!("Look closely at {}", text(feature, "name")),
            String::new(),
            json!({"type": "examine", "feature": feature["id"]}),
        );
    }
    for item in rows(&view, "items") {
        let name = text(item, "name");
        add(
            format!("Take {name}"),
            String::new(),
            json!({"type": "take", "item": item["id"]}),
        );
    }
    let unread = rows(&view, "items").chain(rows(&view, "held"));
    for item in unread.filter(|row| row["readable"] == true && text(row, "text").is_empty()) {
        add(
            format!("Read {}", text(item, "name")),
            String::new(),
            json!({"type": "read", "item": item["id"]}),
        );
    }
}

/// The telling words of a phrase. "stones" and "stone" are one word here.
fn telling(words: &str) -> Vec<String> {
    words
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() > 3 && *word != "with")
        .map(|word| word.trim_end_matches('s').to_string())
        .collect()
}

/// Words that turn a deed into a thought, a refusal or a plan for later.
const HEDGES: &[&str] = &[
    "not", "never", "don", "won", "cannot", "if", "would", "wouldn", "could", "couldn", "should",
    "might", "maybe", "perhaps", "think", "wonder", "later", "almost",
];

fn hedged(line: &str) -> bool {
    line.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| HEDGES.contains(&word))
}

/// How many of a choice's own words the line holds, of how many. Whom it is
/// aimed at does not count, since a name alone asks for nothing. Neither does a
/// word that an earlier step of the same line has used.
fn shared(line: &str, choice: &Choice, done: &[&Choice]) -> (usize, usize) {
    let deed = |choice: &Choice| {
        let label = choice.label.as_str();
        let deed = match choice.command["target"].is_string() {
            true => label.rsplit_once(", at ").map_or(label, |(deed, _)| deed),
            false => label,
        };
        telling(deed)
    };
    let spent: Vec<String> = done.iter().flat_map(|done| deed(done)).collect();
    let mut own = deed(choice);
    own.retain(|word| !spent.contains(word));
    let said = telling(line);
    let held = own.iter().filter(|word| said.contains(word)).count();
    (held, own.len())
}

/// Whether the line plainly asks for this choice in the choice's own words. The
/// model's pick needs no second look then.
pub fn plainly(line: &str, choice: &Choice, done: &[&Choice]) -> bool {
    let (held, of) = shared(line, choice, done);
    // Naming a bell does not say whether it is looked at or rung.
    let looks = |word: &str| {
        [
            "look", "examin", "inspect", "stud", "search", "check", "peer",
        ]
        .iter()
        .any(|start| word.starts_with(start))
    };
    if choice.command["type"] == "examine" && !line.to_lowercase().split(' ').any(looks) {
        return false;
    }
    held > 0 && held * 2 >= of && !hedged(line)
}

/// The one choice that a line names in full, or the way it sets off on. A small
/// model can miss either.
pub fn named_outright(line: &str, choices: &[Choice]) -> Option<usize> {
    if let Some(way) = sets_off(line, choices) {
        return Some(way);
    }
    if hedged(line) || only_asks(line) {
        return None;
    }
    let mut full = choices.iter().enumerate().filter(|(_, choice)| {
        let (held, of) = shared(line, choice, &[]);
        choice.blocked != DONE && of > 1 && held == of
    });
    let first = full.next()?.0;
    full.next().is_none().then_some(first)
}

/// The way a line plainly sets off on: "I go back to the square and ask her".
/// A small model fixes on the last thing said and forgets the walk before it.
fn sets_off(line: &str, choices: &[Choice]) -> Option<usize> {
    const GOING: &[&str] = &[
        "go", "head", "walk", "run", "return", "cross", "climb", "move", "travel", "hurry",
        "enter", "step", "leave", "ride", "follow",
    ];
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let who = words
        .iter()
        .position(|word| matches!(*word, "i" | "we" | "let"))?;
    let verb = words[who..]
        .iter()
        .take(4)
        .position(|word| GOING.contains(word))?;
    if words[who..who + verb]
        .iter()
        .any(|word| HEDGES.contains(word))
    {
        return None;
    }
    let toward: Vec<&str> = words[who + verb + 1..]
        .iter()
        .copied()
        .take_while(|word| !matches!(*word, "and" | "then" | "but" | "from"))
        .collect();
    let toward = telling(&toward.join(" "));
    let mut found = choices.iter().enumerate().filter(|(_, choice)| {
        let name = choice.label.strip_prefix("Go to ").unwrap_or("");
        is_way(choice) && telling(name).iter().any(|word| toward.contains(word))
    });
    let first = found.next()?.0;
    found.next().is_none().then_some(first)
}

/// Whether a choice speaks to a person.
pub fn is_topic(campaign: &Value, choice: &Choice) -> bool {
    let doc = crate::seat_view::document_of(campaign);
    let mut rules = rows(&doc, "procedures");
    rules
        .find(|rule| rule["id"] == choice.command["procedure"])
        .and_then(crate::offers::spoken_to)
        .is_some()
}

/// Whether a choice puts something the seat carries in its hand.
fn is_equip(campaign: &Value, choice: &Choice) -> bool {
    let doc = crate::seat_view::document_of(campaign);
    let mut rules = rows(&doc, "procedures");
    rules
        .find(|rule| rule["id"] == choice.command["procedure"])
        .is_some_and(|rule| {
            rows(rule, "steps").any(|step| step["op"] == "journey" && step["do"] == "equip")
        })
}

/// What a line means that names a thing for a deed with something else. "I
/// swing the board at him" is no punch: it is the blow with the board, or the
/// board has to come to hand first.
pub fn with_the_thing_named(
    campaign: &Value,
    line: &str,
    at: usize,
    choices: &[Choice],
) -> Option<usize> {
    let names = |choice: &Choice| shared(line, choice, &[]).0 > 0;
    let pick = &choices[at];
    // A model may also pick a rule for deeds of any kind, which has no target.
    let deed = pick.command["type"] == "play" && !is_topic(campaign, pick);
    if !deed || names(pick) || hedged(line) {
        return None;
    }
    let aim = &pick.command["target"];
    let strikes = |row: &Choice| {
        let target = &row.command["target"];
        target.is_string() && (aim.is_null() || target == aim)
    };
    let only = |fits: &dyn Fn(&Choice) -> bool| {
        let mut found = choices.iter().enumerate().filter(|(_, row)| fits(row));
        let first = found.next()?.0;
        found.next().is_none().then_some(first)
    };
    only(&|row| strikes(row) && names(row))
        .or_else(|| only(&|row| row.blocked != DONE && names(row) && is_equip(campaign, row)))
}

/// Whether a choice takes the party somewhere.
pub fn is_way(choice: &Choice) -> bool {
    choice.command["type"] == "move"
}

const CHECKING: &str = "You check one thing about a player's typed words at a game table: whether they say that the player's character does the DEED now.

- true: the words say it, in any words. \"I punch him\" is the deed \"Attack\". \"I swing the plank at the red man\" is \"Swing the nail board, at Red Townsman\".
- false: the words only talk, plead, threaten, think, wonder, refuse, or ask what would happen.
- false: the words leave the acting to someone else. \"I let him strike\" is not \"Attack\".
- false: the words are about another thing, person or place than the deed is, or ask a different question.
- false: the deed gives, spends or uses something that the words do not mention.

Answer with JSON only: {\"words\": \"<what the character does, in a few words>\", \"same\": true or false}";

/// The check for a choice that asks a person something. Two questions worded
/// alike pass for the same one, so the model first names what each is about.
const CHECKING_A_QUESTION: &str = "You check one thing about a player's typed words at a game table: whether they ask for the same thing as the DEED, which is a question on their desk.

First name what the WORDS want to know, and then what the DEED wants to know. Only then compare the two.

- true: both want to know about the same thing, in any words. \"Is something living down there?\" is \"Ask what hides in the mine\".
- true: the words ask the person what they saw or know of it. \"What did you see down there?\" is \"Ask what hides in the mine\".
- false: they want to know about different things, even when they are worded alike. \"What is there to drink?\" is not \"Ask what hides in the mine\".
- false: the words name the same place or person, but want to know something else about it. \"Who dug the mine?\" is not \"Ask what hides in the mine\".
- false: the words do not ask it now. They only wonder, refuse, put it off for later, or leave the asking to someone else.
- false: the DEED names a person, and the words ask somebody else.
- false: the words are a greeting, a request or small talk.

Answer with JSON only: {\"words\": \"<what the WORDS want to know> / <what the DEED wants to know>\", \"same\": true or false}";

/// Whether a choice puts a question to a person. "Ask Katarina for the fork"
/// and "Ask her to show what she has" want a deed, so they are checked like
/// any other.
fn asks_to_know(label: &str) -> bool {
    let label = label.to_lowercase();
    let mut words = label.split(|c: char| !c.is_alphanumeric());
    words.next() == Some("ask")
        && words
            .take_while(|word| !matches!(*word, "for" | "to"))
            .any(is_query)
}

/// Whether a word opens what somebody wants to know.
fn is_query(word: &str) -> bool {
    matches!(
        word,
        "what"
            | "who"
            | "whose"
            | "why"
            | "where"
            | "when"
            | "how"
            | "which"
            | "whether"
            | "if"
            | "about"
    )
}

/// A second look at a pick that the words do not plainly ask for. A wrong press
/// costs the player something, and asking once more costs a moment.
pub fn check(line: &str, choice: &Choice) -> Vec<Value> {
    let how = if asks_to_know(&choice.label) {
        CHECKING_A_QUESTION
    } else {
        CHECKING
    };
    vec![
        json!({"role": "system", "content": how}),
        json!({"role": "user", "content": format!("DEED: {}\nWORDS: {line}", choice.label)}),
    ]
}

/// The form a local model's second look is held to.
pub fn check_form() -> Value {
    json!({
        "type": "object",
        "properties": {"words": {"type": "string"}, "same": {"type": "boolean"}},
        "required": ["words", "same"],
    })
}

/// Whether the second look agreed. Anything unclear is a no.
pub fn agreed(raw: &str) -> bool {
    answer(raw).is_some_and(|found| found["same"] == true)
}

/// The last JSON object in a reply. It holds no other, and a model may send its
/// answer twice.
fn answer(raw: &str) -> Option<Value> {
    let end = raw.rfind('}')?;
    let start = raw[..=end].rfind('{')?;
    serde_json::from_str(&raw[start..=end]).ok()
}

/// Whether every part of a line says what is not done, or not done yet: "I
/// think about hitting him, but I don't."
fn only_muses(line: &str) -> bool {
    const MUSING: &[&str] = &[
        "not", "never", "don", "won", "would", "wouldn", "might", "maybe", "perhaps", "if",
        "later", "almost", "consider", "wonder",
    ];
    let line = line.to_lowercase();
    let mut parts = line
        .split([',', '.', '!', '?', ';', '—'])
        // One word alone is a name being called.
        .filter(|part| part.split_whitespace().count() > 1)
        .peekable();
    parts.peek().is_some()
        && parts.all(|part| {
            part.contains("think about")
                || part.contains("thinking of")
                || part
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| MUSING.contains(&word))
        })
}

/// Whether every sentence of a line is a question.
fn only_asks(line: &str) -> bool {
    let sentences = crate::provider::split_sentences(line.trim());
    let mut said = sentences
        .iter()
        .map(|words| words.trim())
        .filter(|words| words.chars().any(char::is_alphanumeric))
        .peekable();
    said.peek().is_some() && said.all(|words| words.ends_with('?'))
}

/// Everyone in the story, here or not, by id.
pub fn everyone(graph: &SceneGraph) -> Vec<(String, String)> {
    let ids = graph.people().into_iter();
    ids.map(|id| (id.to_string(), graph.name(id).to_string()))
        .collect()
}

/// The people here a line may be spoken to, by id.
pub fn people(graph: &SceneGraph) -> Vec<(String, String)> {
    let scene = graph.scene();
    graph
        .people()
        .into_iter()
        .filter(|id| scene.contains(*id) && graph.stands_here(id))
        .map(|id| (id.to_string(), graph.name(id).to_string()))
        .collect()
}

/// The people whom a line names.
pub fn named<'a>(people: &'a [(String, String)], line: &str) -> Vec<&'a str> {
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let called = |name: &str| {
        let name = name.to_lowercase();
        let last = name.split_whitespace().last().unwrap_or("");
        last.len() > 2 && words.contains(&last)
    };
    people
        .iter()
        .filter(|(_, name)| called(name))
        .map(|(id, _)| id.as_str())
        .collect()
}

/// The people whom a few words name where only a name is likely: "Ruth" is
/// Ruth Blake there, and "Ruth Blake" is not every Blake.
fn hailed<'a>(people: &'a [(String, String)], words: &str) -> Vec<&'a str> {
    let split = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.len() > 2 && !matches!(*word, "the" | "old"))
            .map(String::from)
            .collect()
    };
    let said = split(words);
    let held = |name: &str| {
        split(name)
            .iter()
            .filter(|word| said.contains(word))
            .count()
    };
    let most = people.iter().map(|(_, name)| held(name)).max().unwrap_or(0);
    people
        .iter()
        .filter(|(_, name)| most > 0 && held(name) == most)
        .map(|(id, _)| id.as_str())
        .collect()
}

/// The person here whom a line calls by name before or after the rest of it:
/// "Wren, how hurt is Halven?" is said to Wren.
pub fn called<'a>(people: &'a [(String, String)], line: &str) -> Option<&'a str> {
    let hails = |part: &str| {
        let [id] = hailed(people, part)[..] else {
            return None;
        };
        let (_, name) = people.iter().find(|(at, _)| at == id)?;
        let name = name.to_lowercase();
        let own: Vec<&str> = name.split_whitespace().collect();
        let only_calls = part
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .all(|word| own.contains(&word) || HAILS.contains(&word));
        only_calls.then_some(id)
    };
    let (first, _) = line.split_once(',')?;
    let (_, last) = line.rsplit_once(',')?;
    hails(first).or_else(|| hails(last))
}

/// What may stand beside a name that is called.
const HAILS: &[&str] = &["hey", "hi", "hello", "so", "well", "ok", "okay", "please"];

/// The one person here whom a line calls, or names if it names just one.
pub fn addressed(people: &[(String, String)], line: &str) -> Option<String> {
    if let Some(id) = called(people, line) {
        return Some(id.to_string());
    }
    if let [one] = asked(people, line)[..] {
        return Some(one.to_string());
    }
    match named(people, line)[..] {
        [one] => Some(one.to_string()),
        _ => None,
    }
}

/// Whom a line speaks to when it says "you" and no name, greets, or asks after someone:
/// the person last spoken to here, or the only one there is.
pub fn you(campaign: &Value, people: &[(String, String)], line: &str) -> Option<String> {
    let calls = line
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| matches!(word, "you" | "your" | "yourself"));
    if !calls && !greets(line) && !asks_about_someone(line) {
        return None;
    }
    let last = last_spoken_to(campaign);
    let last = last.filter(|last| people.iter().any(|(id, _)| id == last));
    last.or_else(|| match people {
        [(only, _)] => Some(only.clone()),
        _ => None,
    })
}

/// Whether a line opens with a greeting, which is said to somebody: "Good
/// evening. Cold night, isn't it?"
fn greets(line: &str) -> bool {
    let line = line.to_lowercase();
    let mut words = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    match words.next() {
        Some("hello" | "hi" | "hey" | "greetings" | "goodbye" | "farewell") => true,
        Some("good") => matches!(
            words.next(),
            Some("morning" | "day" | "afternoon" | "evening" | "night")
        ),
        _ => false,
    }
}

/// Whether a line asks after someone or something, as one asks a person: "Who
/// is Wren?", "Why did the fires die?" or "Tell me about the bell." What is
/// there to see, how a deed went and the player's own character are the
/// narrator's to tell, and so is a plain thing: "Does the door open?"
fn asks_about_someone(line: &str) -> bool {
    let line = line.to_lowercase().replace(['\'', '\u{2019}'], " ");
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let says = |two: &[&str]| words.windows(two.len()).any(|at| at == two);
    let asks = says(&["tell", "me", "about"])
        || says(&["tell", "me", "more", "about"])
        || says(&["tell", "me", "who"])
        || says(&["what", "happened", "to"])
        || match words[..] {
            ["who", "is" | "s" | "was" | "are" | "were", ..] | ["why", _, ..] => true,
            ["when" | "where" | "how", "did", what, ..] => what != "it",
            ["when", "was" | "were", ..] => true,
            ["did" | "does", whom, _, ..] => !matches!(whom, "the" | "it" | "a" | "an" | "any"),
            _ => false,
        };
    let of_the_scene = |word: &&str| {
        matches!(
            *word,
            "i" | "my" | "myself" | "here" | "there" | "this" | "that" | "around"
        ) || matches!(*word, "room" | "place" | "scene" | "surroundings" | "area")
    };
    asks && !words.iter().any(of_the_scene)
}

/// Whether a line asks when, or after a deed of the past, where the choice is another
/// question: "Did you take anything from the Hollow?" is not "Ask what waits in
/// the Hollow". A small model passes it on the one name they share.
pub fn asks_another(line: &str, choice: &Choice) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(String::from)
            .collect()
    };
    let queries = |words: &[String]| {
        words.iter().any(|word| {
            matches!(
                word.as_str(),
                "what" | "who" | "why" | "where" | "when" | "how" | "which"
            )
        })
    };
    let (label, line_words) = (words(&choice.label), words(line));
    let past = line_words
        .iter()
        .any(|word| matches!(word.as_str(), "did" | "have" | "has" | "had"));
    // "What happens when I go in?" does not ask for a time.
    let when = |words: &[String]| words.iter().any(|word| word == "when");
    let asks_when = when(&label) != when(&line_words)
        && line_words
            .iter()
            .find(|word| queries(std::slice::from_ref(*word)))
            .is_some_and(|word| word == "when");
    label.first().is_some_and(|word| word == "ask")
        && queries(&label)
        && only_asks(line)
        && (asks_when || past && !queries(&line_words))
}

/// Whether a line leaves a person's topic unasked: it calls somebody else, or
/// only speaks of asking: "I'll ask her later what waits there." The model's
/// second look hears just the question in such words. Somebody else counts
/// wherever they are, so `people` is everyone in the story.
pub fn leaves_unasked(
    campaign: &Value,
    people: &[(String, String)],
    line: &str,
    choice: &Choice,
) -> bool {
    let doc = crate::seat_view::document_of(campaign);
    let mut rules = rows(&doc, "procedures");
    let Some(with) = rules
        .find(|rule| rule["id"] == choice.command["procedure"])
        .and_then(crate::offers::spoken_to)
    else {
        return false;
    };
    let asked = asked(people, line);
    called(people, line).is_some_and(|id| id != with)
        || !asked.is_empty() && !asked.contains(&with)
        || asks_to_know(&choice.label) && puts_off(line)
}

/// The people whom a line says it asks: "I ask old Ruth what came."
/// After "ask her", a name is what the question is about.
fn asked<'a>(people: &'a [(String, String)], line: &str) -> Vec<&'a str> {
    let line = line.to_lowercase();
    let mut out = Vec::new();
    for part in line.split([',', '.', '!', '?', ';', '—']) {
        let words = part.split(|c: char| !c.is_alphanumeric());
        let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
        for at in (0..words.len()).filter(|at| words[*at] == "ask") {
            let whom = words[at + 1..].iter().copied().take_while(|word| {
                let ends = matches!(
                    *word,
                    "for" | "to" | "my" | "her" | "him" | "them" | "you" | "me" | "ask"
                );
                !ends && !is_query(word)
            });
            let whom: Vec<&str> = whom.collect();
            for one in whom.split(|word| *word == "and") {
                out.extend(hailed(people, &one.join(" ")));
            }
        }
    }
    out
}

/// Whether a line refuses to ask, puts it off or only wonders, in the words
/// before its question. "Maren won't tell me what waits there" does ask.
fn puts_off(line: &str) -> bool {
    let line = line.to_lowercase();
    let before = line
        .split([',', '.', '!', '?', ';', '—'])
        .find_map(|part| {
            let words = part.split(|c: char| !c.is_alphanumeric());
            let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
            let at = words.iter().position(|word| is_query(word))?;
            Some(words[..at].to_vec())
        })
        .unwrap_or_default();
    let not_now = |word: &&str| {
        // "Won't", "can't" and "don't" all leave a "t" behind.
        matches!(
            *word,
            "not" | "never" | "no" | "refuse" | "cannot" | "t" | "later" | "tomorrow" | "someday"
        )
    };
    !only_asks(&line)
        && (before.contains(&"wonder") || before.contains(&"ask") && before.iter().any(not_now))
}

/// Whether a line asks to hear something once more, so that the same words are
/// the right answer.
pub fn asks_to_hear_again(line: &str) -> bool {
    let line = line.to_lowercase();
    let has = |wanted: &[&str]| {
        line.split(|c: char| !c.is_alphanumeric())
            .any(|word| wanted.contains(&word))
    };
    has(&["repeat"]) || (has(&["again"]) && has(&["tell", "say", "remind", "explain", "hear"]))
}

/// Whether a line asks how someone is faring, which the table answers and no
/// character does unless the line calls them: "How hurt is he, and how hurt am I?"
pub fn asks_how_it_stands(line: &str) -> bool {
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let to_someone = words.iter().any(|word| matches!(*word, "you" | "your"));
    let state = |word: &str| matches!(word, "hurt" | "wounded" | "injured" | "health");
    let badly = words.windows(2).any(|two| two == ["how", "badly"]);
    !to_someone
        && only_asks(&line)
        && (words.windows(2).any(|two| match two[0] {
            "how" | "much" => state(two[1]),
            _ => false,
        }) || (badly && words.iter().any(|word| state(word))))
}

/// The question put to the model. `done` is what these words did already.
pub fn question(
    campaign: &Value,
    seat: &str,
    line: &str,
    choices: &[Choice],
    people: &[(String, String)],
    last_spoken_to: Option<&str>,
    done: &[String],
) -> Vec<Value> {
    let mut lines = vec![format!("{ASKING}{RULES}\n\nCHOICES\n0. None of these")];
    for (at, choice) in choices.iter().enumerate() {
        let now = match choice.blocked.as_str() {
            "" => String::new(),
            DONE => format!(" ({DONE})"),
            why => format!(" (not now: {why})"),
        };
        lines.push(format!("{}. {}{now}", at + 1, choice.label));
    }
    lines.push("\nPEOPLE HERE\n0. Nobody".into());
    for (at, (_, name)) in people.iter().enumerate() {
        lines.push(format!("{}. {name}", at + 1));
    }
    if let Some((_, name)) = people
        .iter()
        .find(|(id, _)| Some(id.as_str()) == last_spoken_to)
    {
        lines.push(format!("The player was last speaking to {name}."));
    }
    let here = campaign["current_location"].as_str().unwrap_or("");
    lines.push(format!(
        "\nThe player is {}, at {}.",
        seat_name(campaign, seat),
        scenario_play::place_name(campaign, here)
    ));
    if !done.is_empty() {
        lines.push(format!("ALREADY DONE for these words: {}", done.join(" ")));
    }
    vec![
        json!({"role": "system", "content": lines.join("\n")}),
        json!({"role": "user", "content": line}),
    ]
}

/// The form a local model is held to.
pub fn form(choices: usize, people: usize) -> Value {
    let whole = |most: usize| json!({"type": "integer", "enum": (0..=most).collect::<Vec<_>>()});
    json!({
        "type": "object",
        "properties": {"asks": {"type": "string"}, "to": whole(people), "choice": whole(choices)},
        "required": ["asks", "to", "choice"],
    })
}

/// Read what came back. Anything unclear is no choice.
pub fn reading(raw: &str, choices: usize, people: &[(String, String)]) -> Reading {
    let Some(found) = answer(raw) else {
        return Reading::default();
    };
    let number = |key: &str, most: usize| {
        let row = &found[key];
        let at = row
            .as_u64()
            .or_else(|| row.as_str().and_then(|word| word.trim().parse().ok()))?;
        (1..=most as u64).contains(&at).then(|| at as usize - 1)
    };
    Reading {
        choice: number("choice", choices),
        to: number("to", people.len()).map(|at| people[at].0.clone()),
    }
}

/// Whom the players last spoke to here, by the topic they pressed.
pub fn last_spoken_to(campaign: &Value) -> Option<String> {
    table_facts::lately(campaign)
        .rev()
        .take_while(|entry| entry["moved"] != true)
        .map(|entry| text(entry, "with"))
        .find(|with| !with.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_is_not_a_choice_does_nothing() {
        let people = vec![("maren".to_string(), "Old Maren".to_string())];
        let read = |raw: &str| reading(raw, 3, &people);
        assert_eq!(read("I think they want to go."), Reading::default());
        assert_eq!(read("{\"choice\": 9, \"to\": 4}"), Reading::default());
        assert_eq!(read("{\"choice\": 0, \"to\": 0}"), Reading::default());
        let picked = read("```json\n{\"asks\": \"asks her\", \"to\": \"1\", \"choice\": 2}\n```");
        assert_eq!(picked.choice, Some(1));
        assert_eq!(picked.to.as_deref(), Some("maren"));
    }

    #[test]
    fn a_question_is_not_a_deed() {
        assert!(only_asks("Is the bridge safe? Who guards it?"));
        assert!(!only_asks("I walk to the bridge. Is it safe?"));
        assert!(!only_asks("..."));
    }

    #[test]
    fn a_line_that_sets_off_goes_there() {
        let go = |name: &str| Choice {
            label: format!("Go to {name}"),
            blocked: String::new(),
            op: "scenario",
            command: json!({"type": "move", "location": name}),
        };
        let ways = [go("The Square"), go("The Cold Bridge")];
        let to = |line: &str| sets_off(line, &ways);
        assert_eq!(
            to("I go back to the square and ask Maren for a stone."),
            Some(0)
        );
        assert_eq!(to("Fine. I'll head for the bridge."), Some(1));
        for stays in [
            "I will not go to the bridge.",
            "Maren, go to the square!",
            "I ask about the bridge.",
            "I walk around and look at the bridge.",
            "I go to the river.",
        ] {
            assert_eq!(to(stays), None, "{stays}");
        }
    }

    #[test]
    fn a_question_about_someone_is_put_to_a_person() {
        for asked in [
            "Tell me about Elise.",
            "Who is Wren?",
            "who's wren",
            "Can you tell me more about the bell?",
            "Why did the fires die?",
            "Does Wren have a secret?",
            "Did Wren take anything from the Hollow?",
            "What happened to Elise?",
            "When did the cold begin?",
            "Where did Elise go?",
            "How did the fires die?",
            "When was the bell hung?",
        ] {
            assert!(asks_about_someone(asked), "{asked}");
        }
        for other in [
            "What do I see?",
            "Who is here?",
            "Who am I?",
            "Tell me about this room.",
            "Tell me what I see.",
            "Why can't I open it?",
            "Did I hit him?",
            "Does the door open?",
            "Did it work?",
            "How did it go?",
            "How did I do?",
            "Where is the bridge?",
            "When can I roll?",
            "I ring the bell.",
            "How hurt am I?",
        ] {
            assert!(!asks_about_someone(other), "{other}");
        }
        let one = vec![("maren".to_string(), "Maren".to_string())];
        let two = vec![one[0].clone(), ("tobb".to_string(), "Tobb".to_string())];
        let table = json!({});
        let to = |people: &[(String, String)]| you(&table, people, "Who is Wren?");
        assert_eq!(to(&one).as_deref(), Some("maren"));
        assert_eq!(to(&two), None);
        assert_eq!(you(&table, &one, "What do I see?"), None);
        for hail in ["Good evening. Cold night, isn't it?", "Hello!"] {
            assert_eq!(you(&table, &one, hail).as_deref(), Some("maren"), "{hail}");
            assert_eq!(you(&table, &two, hail), None, "{hail}");
        }
        assert_eq!(you(&table, &one, "A good evening for a walk."), None);
        let own = you(&table, &one, "Tell me about yourself.");
        assert_eq!(own.as_deref(), Some("maren"));
    }

    #[test]
    fn a_question_is_checked_by_what_it_asks_about() {
        let told = |label: &str| {
            let sent = check("What is there to eat?", &choice(label));
            sent[0]["content"].as_str().unwrap().to_string()
        };
        assert_eq!(told("Ask what waits in the Hollow"), CHECKING_A_QUESTION);
        assert_eq!(told("Ask Katarina about the fork"), CHECKING_A_QUESTION);
        assert_eq!(told("Ask Katarina for the fork"), CHECKING);
        assert_eq!(told("Ask Ruth for news of what came"), CHECKING);
        assert_eq!(told("Ask her to show what she has"), CHECKING);
        assert_eq!(told("Ask what he came for"), CHECKING_A_QUESTION);
        assert_eq!(told("Ask if the bridge holds"), CHECKING_A_QUESTION);
        assert_eq!(told("Swing the nail board"), CHECKING);
    }

    #[test]
    fn a_topic_is_left_unasked_by_words_that_do_not_ask_it_of_its_person() {
        let topic = json!({"id": "den", "label": "Ask what waits in the Hollow",
                           "journey": {"kind": "topic", "with": "wren"}});
        let doc = json!({"procedures": [topic]});
        let table = json!({"document": doc, "session": {"document": doc}});
        let people = [("wren", "Wren Vale"), ("oren", "Oren Vale")]
            .map(|(id, name)| (id.to_string(), name.to_string()));
        let mut waits = choice("Ask what waits in the Hollow");
        waits.command["procedure"] = json!("den");
        let left = |line: &str| leaves_unasked(&table, &people, line, &waits);
        for line in [
            "Oren, what waits in the Hollow?",
            "Oren, go and ask her what waits in the Hollow.",
            "I won't ask what waits in the Hollow.",
            "I'll ask her later what waits in the Hollow.",
            "I wonder what waits in the Hollow.",
            "No need to ask what waits in the Hollow.",
            "I refuse to ask what waits in the Hollow.",
            "I ask Oren what waits in the Hollow.",
            "Go and ask old Oren about the Hollow.",
            "I ask Oren Vale what waits in the Hollow.",
            "I can't bring myself to ask what waits in the Hollow.",
        ] {
            assert!(left(line), "{line}");
        }
        for line in [
            "Wren, what waits in the Hollow?",
            "What waits in the Hollow?",
            "Don't be shy, tell me what waits in the Hollow.",
            "I don't know what waits in the Hollow. Tell me.",
            "Don't you know what waits in the Hollow?",
            "Maren won't tell me what waits in the Hollow. Will you?",
            "I never learned what waits in the Hollow. What is it?",
            "I ask Wren what waits in the Hollow.",
            "I ask what waits in the Hollow for Oren.",
            "I ask her if Oren knows what waits in the Hollow.",
            "I ask Oren and Wren what waits in the Hollow.",
            "I ask Oren the way, then ask Wren what waits in the Hollow.",
            "I ask Vale what waits in the Hollow.",
            "I ask her what waits in the Hollow, and why Oren won't go.",
        ] {
            assert!(!left(line), "{line}");
        }
        assert!(!leaves_unasked(
            &table,
            &people,
            "Oren, strike!",
            &choice("Strike")
        ));
    }

    #[test]
    fn a_question_of_the_past_is_not_the_one_on_offer() {
        let waits = choice("Ask what waits in the Hollow");
        assert!(asks_another(
            "Did you take anything from the Hollow?",
            &waits
        ));
        let fires = choice("Ask why the fires died");
        let other = "Maren, did anyone cross the bridge just now?";
        assert!(asks_another(other, &fires));
        assert!(asks_another("When was the last fire lit?", &waits));
        assert!(!asks_another("How did the fires die?", &fires));
        let begun = choice("Ask when the cold began");
        assert!(!asks_another("When did the cold begin?", &begun));
        for same in [
            "What waits in the Hollow?",
            "Have you seen what waits in the Hollow?",
            "What happens when I go into the Hollow?",
            "Can you tell me about the Hollow?",
            "I ask her about the Hollow.",
        ] {
            assert!(!asks_another(same, &waits), "{same}");
        }
        assert!(!asks_another("Did you ring it?", &choice("Ring the bell")));
    }

    #[test]
    fn someone_may_ask_to_hear_it_again() {
        assert!(asks_to_hear_again("Can you tell me again how to beat it?"));
        assert!(asks_to_hear_again("Repeat that."));
        assert!(!asks_to_hear_again("I hit him again."));
        assert!(!asks_to_hear_again("Tell me about the bridge."));
    }

    #[test]
    fn how_someone_fares_is_asked_of_the_table() {
        for asked in [
            "How hurt is Halven now?",
            "Is it still coming at me? How hurt is it?",
            "How much health do I have?",
            "How badly am I hurt?",
        ] {
            assert!(asks_how_it_stands(asked), "{asked}");
        }
        for other in [
            "How hurt are you, Halven?",
            "How is your health?",
            "Who hurt him?",
            "I ask how hurt he is.",
        ] {
            assert!(!asks_how_it_stands(other), "{other}");
        }
    }

    #[test]
    fn a_thought_is_not_a_deed() {
        for thought in [
            "I think about attacking Halven, but I don't.",
            "I would never hit you, Halven.",
            "I might walk to the causeway later.",
        ] {
            assert!(only_muses(thought), "{thought}");
        }
        for deed in [
            "I think I'll go to the bridge.",
            "I don't wait, I attack!",
            "Let me pass. I would not harm you.",
            "...",
        ] {
            assert!(!only_muses(deed), "{deed}");
        }
    }

    fn choice(label: &str) -> Choice {
        Choice {
            label: label.into(),
            blocked: String::new(),
            op: "submit",
            command: json!({"type": "play"}),
        }
    }

    #[test]
    fn a_pick_in_other_words_gets_a_second_look() {
        let sure = |line: &str, next: &str, done: &[&str]| {
            let done: Vec<Choice> = done.iter().map(|label| choice(label)).collect();
            plainly(line, &choice(next), &done.iter().collect::<Vec<_>>())
        };
        let cottage = "I walk over to the cottage.";
        assert!(sure(cottage, "Go to Maren's Cottage", &[]));
        assert!(!sure(
            cottage,
            "Go to The Square",
            &["Go to Maren's Cottage"]
        ));
        let bridge = "I head for the bridge.";
        assert!(sure(bridge, "Go to The Cold Bridge", &["Go to The Square"]));
        assert!(!sure(bridge, "Go to The Hollow", &["Go to The Square"]));
        let ring = "Give him the signet ring and ask to pass";
        assert!(sure("I give him the signet ring.", ring, &[]));
        assert!(!sure("I would give him the signet ring.", ring, &[]));
        assert!(!sure("Lower the spear. I only want to help.", ring, &[]));
        // Naming someone is not striking them.
        let strike = Choice {
            command: json!({"type": "play", "target": "ashward"}),
            ..choice("Attack, at Ashward")
        };
        assert!(!plainly("Stay back, Ashward!", &strike, &[]));
        assert!(plainly("I attack Ashward!", &strike, &[]));
        let bell = Choice {
            command: json!({"type": "examine"}),
            ..choice("Look closely at The Old Town Bell")
        };
        assert!(plainly("I look at the old town bell.", &bell, &[]));
        assert!(!plainly("I ring the old town bell.", &bell, &[]));
    }

    #[test]
    fn a_blow_is_struck_with_the_thing_the_line_names() {
        let table = json!({"document": {"procedures": [
            {"id": "equip-board", "steps": [{"op": "journey", "do": "equip", "item": "board"}]}]}});
        let blow = |label: &str| Choice {
            command: json!({"type": "play", "target": "ashward"}),
            ..choice(&format!("{label}, at Ashward"))
        };
        let equip = Choice {
            command: json!({"type": "play", "procedure": "equip-board"}),
            ..choice("Equip The Nail Board")
        };
        let line = "I swing the board at Ashward.";
        let meant = |line: &str, desk: &[Choice]| with_the_thing_named(&table, line, 1, desk);
        let stowed = [equip, blow("Bare fist, with Brawn")];
        assert_eq!(meant(line, &stowed), Some(0));
        assert_eq!(meant("I hit Ashward with my board.", &stowed), Some(0));
        assert_eq!(meant("I punch Ashward.", &stowed), None);
        assert_eq!(meant("I would not swing the board.", &stowed), None);
        let in_hand = [blow("Swing the nail board"), blow("Bare fist")];
        assert_eq!(meant(line, &in_hand), Some(0));
        let any = [in_hand[0].clone(), choice("Attempt something")];
        assert_eq!(meant(line, &any), Some(0));
        // A thing that is only lying near is not in anyone's hand.
        let near = [choice("Take The Nail Board"), blow("Bare fist")];
        assert_eq!(meant(line, &near), None);
    }

    #[test]
    fn a_choice_named_in_full_is_the_one_meant() {
        let desk = [
            choice("Hold the Hearth Charm close"),
            choice("Hold out the warm hearthstone"),
        ];
        let line = "I hold out the warm hearthstone to the shape.";
        assert_eq!(named_outright(line, &desk), Some(1));
        assert_eq!(named_outright("I hold my breath.", &desk), None);
        assert_eq!(
            named_outright("I would never hold out the warm hearthstone.", &desk),
            None
        );
    }

    #[test]
    fn a_second_look_that_is_unclear_is_a_no() {
        assert!(agreed("{\"words\": \"attacks\", \"same\": true}"));
        assert!(!agreed("{\"words\": \"pleads\", \"same\": false}"));
        assert!(!agreed("true"));
        assert!(agreed("{\"same\": true}\n</think>\n{\"same\": true}"));
    }

    #[test]
    fn a_name_in_the_line_says_who_is_spoken_to() {
        let people = vec![
            ("maren".to_string(), "Old Maren".to_string()),
            ("halven".to_string(), "Guard Halven".to_string()),
        ];
        let to = |line: &str| addressed(&people, line);
        assert_eq!(to("Maren, who is there?").as_deref(), Some("maren"));
        assert_eq!(to("I wave at Maren and Halven."), None);
        assert_eq!(to("I walk on."), None);
        // A first name will do, also where two people share the last one.
        let macarios = [
            ("vittorio", "Vittorio Macario"),
            ("gabriela", "Gabriela Macario"),
        ]
        .map(|(id, name)| (id.to_string(), name.to_string()));
        let priest = [("malcolm".to_string(), "Father Malcolm Ainsley".to_string())];
        assert_eq!(
            addressed(&priest, "I ask my father in heaven for strength."),
            None
        );
        let malcolm = addressed(&priest, "I ask Father Malcolm for strength.");
        assert_eq!(malcolm.as_deref(), Some("malcolm"));
        for line in ["Gabriela, are you well?", "I ask Gabriela if she is well."] {
            let to = addressed(&macarios, line);
            assert_eq!(to.as_deref(), Some("gabriela"), "{line}");
        }
        // Whoever is called is spoken to, whoever else the line is about.
        for line in [
            "Maren, how hurt is Halven?",
            "Hey Old Maren, how hurt is Halven?",
            "How hurt is Halven, Maren?",
        ] {
            assert_eq!(called(&people, line), Some("maren"), "{line}");
            assert_eq!(to(line).as_deref(), Some("maren"), "{line}");
        }
        for line in [
            "How hurt is Halven?",
            "I hit Halven, how hurt is he?",
            "How hurt is Halven, and how hurt am I?",
            "Maren and Halven, listen.",
        ] {
            assert_eq!(called(&people, line), None, "{line}");
        }
    }
}
