//! What the model is told of the boatman and his knife, and which of a player's
//! words are about them. They are named here because the shipped scene is.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::catalogue_play::captain::{CAPTAIN, KNIFE};
use crate::catalogue_play::speech::pattern;
use crate::catalogue_play::table::Table;
use crate::catalogue_play::value::*;
use crate::provider;

macro_rules! words {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| pattern($text));
    };
}

words!(BLADE, r"(?i)\b(knife|blade)\b");
words!(TAKING, r"(?i)\btake\b");
words!(
    ASKING,
    r"(?i)\b(convince|persuade|ask|beg|reason|plead|resolve|insight|talk|give|borrow|hand|please)\b|\blet me\b|\bmay i\b|\bcould i\b|\bwould you\b"
);
words!(
    SNATCHING,
    r"(?i)\b(finesse|brawn|force|wrench|snatch|grab|steal|yank|wrest|pull)\b"
);
words!(
    LORE,
    r"(?i)\bwhat do you mean\b|\b(?:do you know|can you tell|tell me|ask (?:him|you|the ))\b|\b(?:anything (?:i|you) should|should i know|any (?:advice|warning))\b|\b(?:what|why|where|how)\b.{0,48}\b(?:fog|bell|town|inspector|jamerson|here|this place)\b|\b(?:fog|bell|town|inspector|jamerson)\b.{0,40}\?"
);
words!(HIM, r"(?i)\b(?:captain|skiffman)\b");
words!(
    COURTESY,
    r"(?i)\b(?:thank(?:s|\s+you)?|cheers|much appreciated|appreciate it|obliged|goodbye|farewell|good luck|godspeed|take care)\b"
);
words!(
    PASSAGE,
    r"(?i)\b(cast off|take me|get me off|leave with (?:him|you)|come with you|let'?s go|get in the (?:skiff|boat)|back in the (?:skiff|boat)|take us)\b"
);
words!(
    SEND_HIM,
    r"(?i)\b(go without me|leave me|send him|you go|i(?:'ll| will) stay|stay behind|cast off without)\b"
);

const AT_THE_TILLER: &str = "Scene: the captain is at the tiller. Speak only as him when \
    addressed. His HARD CEILING below is the whole of what he may say — answer the player's words \
    as a person; do not dump every fact; asked beyond the ceiling he hedges or refuses (no \
    invented prisons, kings, or inland secrets). If he plainly agrees to take the player off, emit \
    {\"type\": \"depart\"}; if the player sends him away, emit {\"type\": \"remain\"}. If a plea \
    to leave is genuinely in doubt, emit {\"type\": \"talk\", \"topic\": \"plea\"} (Resolve DC 12) \
    and stop.";
const KNIFE_UNTOLD: &str = "The skiffman keeps a knife on his belt, but he has not brought it up \
    yet and the player does not know of it. When he answers the player's question (talk topic \
    ask), he mentions it in his own words: his hand stays on it; it is the only thing he trusts in \
    the fog. Do not emit a knife talk until he has said so. Do not emit take for it.";
const KNIFE_TOLD: &str = "Fisher's Knife is on the skiffman's belt, not in the skiff. If their \
    words ask, convince, or talk him into giving it, emit {\"type\": \"talk\", \"topic\": \
    \"knife\", \"ability\": \"ask\"}. He stays. Only after he has refused (the engine records it), \
    if their words force, take, grab, or snatch it, emit ability \"force\": he goes overboard and \
    the player loses 1 Sanity. Before he has refused, force does nothing. Do not name either \
    ability, or that cost, in the narration. Do not emit take for it.";

/// Which way at the knife the words are, when they name it. Neither way leaves
/// it where it is.
fn approach(said: &str) -> Option<&'static str> {
    if !BLADE.is_match(said) {
        return None;
    }
    let social = ASKING.is_match(said);
    if SNATCHING.is_match(said) || (TAKING.is_match(said) && !social) {
        Some("force")
    } else {
        social.then_some("ask")
    }
}

/// Whether the words are about the knife at all, and settled one way or not.
pub(super) fn about_the_knife(said: &str) -> bool {
    approach(said).is_some()
}

/// Leaving and staying are the boatman's scene, not a request for his knife or a
/// look, so they are kept only when the player asked for them.
pub(super) fn asked_to_part(said: &str, actions: &mut Vec<Value>) {
    let knife = about_the_knife(said);
    actions.retain(|action| match action["type"].as_str() {
        Some("depart") => !knife && PASSAGE.is_match(said),
        Some("remain") => !knife && SEND_HIM.is_match(said),
        _ => true,
    });
}

/// Whether the words name him by his calling.
pub(super) fn names_him(person: &Value, said: &str) -> bool {
    person["id"] == CAPTAIN && HIM.is_match(said)
}

impl Table {
    pub(super) fn captain_told(&self, who: Option<&str>, state: Option<&str>) -> Vec<String> {
        let mut out = Vec::new();
        match state {
            Some("escaped") => out.push(
                "Scene: the player left with the captain. The dock is behind them.".to_string(),
            ),
            Some("left") => out.push(
                "Scene: the captain has cast off without the player. Do not speak as him; he is \
                 not here."
                    .into(),
            ),
            Some("here") => {
                out.push(AT_THE_TILLER.into());
                let belt = self
                    .object(KNIFE)
                    .is_some_and(|knife| knife["data"]["held_by"] == CAPTAIN);
                if let Some(who) = who.filter(|who| belt && self.carried(who, KNIFE).is_none()) {
                    let told = truthy(&self.knife_state(who)["mentioned"]);
                    out.push(if told { KNIFE_TOLD } else { KNIFE_UNTOLD }.into());
                }
            }
            _ => {}
        }
        out
    }

    /// Whether the player presses him for what he knows. Thanks are not a question.
    fn asks_him(&self, said: &str, who: &str) -> bool {
        if self.captain_state(who).as_deref() != Some("here")
            || BLADE.is_match(said)
            || PASSAGE.is_match(said)
            || SEND_HIM.is_match(said)
            || provider::player_wants_to_look(said)
            || provider::player_wants_to_glance(said)
            || provider::player_wants_to_take(said)
            || provider::player_wants_to_move(said)
            || !self.pages_named(said, who).is_empty()
        {
            return false;
        }
        LORE.is_match(said)
            || (!COURTESY.is_match(said) && HIM.is_match(said) && said.contains('?'))
    }

    /// The player's words choose what is tried with him, not the model.
    pub(super) fn boatman_asked(&self, said: &str, who: &str, actions: &mut Vec<Value>) {
        let is = |action: &Value, kinds: &[&str]| {
            kinds.contains(&action["type"].as_str().unwrap_or_default())
        };
        if BLADE.is_match(said) {
            let way = approach(said);
            actions.retain(|action| {
                !is(action, &["depart", "remain", "take"])
                    && !(way.is_some() && is(action, &["look", "roll_round"]))
                    && !(action["type"] == "talk" && action["topic"] == "knife")
            });
            let mut talk = json!({"type": "talk", "actor": who, "topic": "knife"});
            if let Some(way) = way {
                talk["ability"] = json!(way);
            }
            actions.push(talk);
            return;
        }
        const BUSY: &[&str] = &[
            "talk",
            "look",
            "glance",
            "examine",
            "read",
            "take",
            "depart",
            "remain",
            "use_ability",
            "strike",
            "improvise",
        ];
        if self.asks_him(said, who) && !actions.iter().any(|action| is(action, BUSY)) {
            // Left to itself a model makes up what he knows.
            actions.retain(|action| action["type"] != "move");
            actions.push(json!({"type": "talk", "actor": who, "topic": "ask"}));
        }
    }
}
