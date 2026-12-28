//! Engine kernel documents and the drafts the Engine editor holds.

use std::collections::{BTreeMap, HashSet};

use rune::TextEdit;
use rune_kit::NumberFieldState;
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize)]
pub struct KernelCatalog {
    pub version: i64,
    pub hosts: Vec<String>,
    pub targets: Vec<String>,
    pub effects: Vec<String>,
    #[serde(default)]
    pub track_kinds: Vec<String>,
    #[serde(default)]
    pub icons: Vec<String>,
    #[serde(default)]
    pub protocols: BTreeMap<String, ProtocolVocabulary>,
    pub templates: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
pub struct ProtocolVocabulary {
    pub moves: Vec<String>,
    pub resource: String,
    pub roles: Vec<String>,
    pub discount_moves: Vec<String>,
    pub win: Vec<String>,
    pub lose: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelSpec {
    pub version: i64,
    pub host: String,
    pub resources: Vec<KernelResource>,
    pub actions: Vec<KernelAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracks: Option<Vec<KernelTrack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_struggle: Option<KernelStruggle>,
}

impl KernelSpec {
    pub const HOST: &'static str = "pool_spend_roll";
    pub const CARD_TEMPLATE: &'static str = "card_struggle";
    pub const VERSION: i64 = 1;

    pub(crate) fn supported(&self, catalog: &KernelCatalog) -> bool {
        self.version == Self::VERSION
            && self.version == catalog.version
            && self.host == Self::HOST
            && catalog.hosts.contains(&self.host)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum EngineSpec {
    Pool(KernelSpec),
    Quorum(QuorumKernel),
}

impl EngineSpec {
    pub const QUORUM: &'static str = "quorum_v1";

    pub(crate) fn supported(&self, catalog: &KernelCatalog) -> bool {
        match self {
            Self::Pool(spec) => spec.supported(catalog),
            Self::Quorum(spec) => {
                spec.version == KernelSpec::VERSION
                    && spec.version == catalog.version
                    && spec.host == Self::QUORUM
                    && spec.protocol.id == Self::QUORUM
                    && catalog.hosts.contains(&spec.host)
                    && catalog
                        .protocols
                        .get(Self::QUORUM)
                        .is_some_and(|vocabulary| {
                            let protocol = &spec.protocol;
                            vocabulary.resource == "Attention"
                                && vocabulary
                                    .win
                                    .iter()
                                    .map(String::as_str)
                                    .collect::<HashSet<_>>()
                                    == HashSet::from(["min_seals", "max_open_challenges"])
                                && vocabulary
                                    .lose
                                    .iter()
                                    .map(String::as_str)
                                    .collect::<HashSet<_>>()
                                    == HashSet::from(["ticks_lte", "drift_gte"])
                                && !vocabulary.roles.is_empty()
                                && protocol.moves.len() == vocabulary.moves.len()
                                && quorum_moves_supported(&protocol.moves, vocabulary)
                        })
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct QuorumKernel {
    version: i64,
    host: String,
    protocol: QuorumProtocol,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuorumProtocol {
    id: String,
    moves: Vec<QuorumMove>,
    win: QuorumWin,
    lose: QuorumLose,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumMove {
    id: String,
    cost: QuorumCost,
    #[serde(
        default,
        deserialize_with = "present_discounts",
        skip_serializing_if = "Option::is_none"
    )]
    discounts: Option<BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    op: Option<String>,
}

pub(crate) const FRAME_OPS: [&str; 7] = [
    "insert_warrant",
    "open_challenge",
    "add_cites",
    "amend_warrant",
    "reveal_fact",
    "seal_frame",
    "wait",
];
pub(crate) const DISCOUNT_OPS: [&str; 2] = ["insert_warrant", "open_challenge"];

pub(crate) fn quorum_move_key(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn quorum_moves_supported(moves: &[QuorumMove], vocabulary: &ProtocolVocabulary) -> bool {
    let authored = moves.iter().any(|row| row.op.is_some());
    let ids_ok = if authored {
        moves
            .iter()
            .all(|row| row.op.is_some() && quorum_move_key(&row.id))
            && moves
                .iter()
                .map(|row| row.id.as_str())
                .collect::<HashSet<_>>()
                .len()
                == moves.len()
            && {
                let ops: HashSet<_> = moves.iter().filter_map(|row| row.op.as_deref()).collect();
                ops.len() == FRAME_OPS.len() && FRAME_OPS.iter().all(|op| ops.contains(op))
            }
    } else {
        vocabulary
            .moves
            .iter()
            .all(|id| moves.iter().filter(|row| row.id == *id).count() == 1)
    };
    ids_ok
        && moves.iter().all(|row| {
            row.discounts.as_ref().is_none_or(|discounts| {
                let allowed = match row.op.as_deref() {
                    Some(op) => DISCOUNT_OPS.contains(&op),
                    None => vocabulary.discount_moves.contains(&row.id),
                };
                allowed && discounts.keys().all(|role| vocabulary.roles.contains(role))
            })
        })
}

fn present_discounts<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BTreeMap<String, i64>>, D::Error> {
    BTreeMap::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumCost {
    #[serde(rename = "Attention")]
    attention: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
enum QuorumSeals {
    Count(i64),
    All(QuorumAll),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum QuorumAll {
    All,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumWin {
    min_seals: QuorumSeals,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    max_open_challenges: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumLose {
    ticks_lte: i64,
    drift_gte: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelResource {
    pub id: String,
    pub label: String,
    pub initial: i64,
    pub maximum: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelTrack {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub initial: i64,
    pub maximum: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelAction {
    pub id: String,
    pub label: String,
    pub target: String,
    pub cost: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit: Option<KernelEffect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<KernelRoll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub miss: Option<KernelEffect>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum KernelRoll {
    Threshold {
        sides: i64,
        threshold: i64,
    },
    Table {
        sides: i64,
        outcomes: Vec<KernelBand>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelBand {
    pub id: String,
    pub label: String,
    pub min: i64,
    pub max: i64,
    pub effect: KernelEffect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelStruggle {
    pub icons: Vec<String>,
    pub hand: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opposition_hand: Option<Vec<String>>,
    pub cards: Vec<KernelCard>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelCard {
    pub id: String,
    pub label: String,
    pub icons: BTreeMap<String, i64>,
    pub plays: Vec<KernelPlay>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelPlay {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub icon_cost: i64,
    pub cost: BTreeMap<String, i64>,
    pub win: KernelEffect,
    pub tie: KernelEffect,
    pub loss: KernelEffect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum KernelEffect {
    None,
    Adjust { resource: String, amount: i64 },
    AdjustTrack { track: String, amount: i64 },
}

#[derive(Deserialize)]
pub struct KernelPreview {
    pub target: String,
    pub roll: Option<i64>,
    pub hit: Option<bool>,
    pub outcome: Option<KernelOutcome>,
    pub struggle: Option<KernelContest>,
    pub before: BTreeMap<String, BTreeMap<String, i64>>,
    pub balances: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub before_tracks: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub tracks: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub before_hands: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub hands: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
pub struct KernelOutcome {
    pub label: String,
}

#[derive(Deserialize)]
pub struct KernelContest {
    pub card: String,
    pub icon: String,
    pub icon_cost: i64,
    pub strength: i64,
    pub opposition: i64,
}

#[derive(Deserialize)]
pub struct QuorumPreview {
    pub before: QuorumSnapshot,
    pub after: QuorumSnapshot,
    pub blocked: Option<String>,
}

#[derive(Deserialize)]
pub struct QuorumSnapshot {
    pub attention: i64,
    pub ticks: i64,
    pub drift: i64,
    pub seals: i64,
    pub open_challenges: i64,
    pub status: String,
}

pub struct DraftResource {
    pub id: String,
    pub label: TextEdit,
    pub initial: NumberFieldState,
    pub maximum: NumberFieldState,
}

pub struct DraftTrack {
    pub limit: DraftResource,
    pub kind: String,
}

pub struct DraftAction {
    pub id: String,
    pub label: TextEdit,
    pub target: String,
    pub costs: BTreeMap<String, NumberFieldState>,
    pub roll: Option<DraftRoll>,
    pub hit: DraftEffect,
    pub miss: Option<DraftEffect>,
}

pub struct DraftRoll {
    pub sides: NumberFieldState,
    pub threshold: NumberFieldState,
    pub outcomes: Option<Vec<DraftBand>>,
}

pub struct DraftBand {
    pub id: String,
    pub label: TextEdit,
    pub min: NumberFieldState,
    pub max: NumberFieldState,
    pub effect: DraftEffect,
}

pub struct DraftStruggle {
    pub icons: Vec<String>,
    pub hand: Vec<String>,
    pub opposition_hand: Option<Vec<String>>,
    pub cards: Vec<DraftCard>,
}

pub struct DraftCard {
    pub id: String,
    pub label: TextEdit,
    pub icons: BTreeMap<String, NumberFieldState>,
    pub plays: Vec<DraftPlay>,
}

pub struct DraftPlay {
    pub id: String,
    pub label: TextEdit,
    pub icon: String,
    pub icon_cost: NumberFieldState,
    pub costs: BTreeMap<String, NumberFieldState>,
    pub effects: [DraftEffect; 3],
}

pub enum DraftEffect {
    None,
    Adjust {
        resource: String,
        amount: NumberFieldState,
    },
    AdjustTrack {
        track: String,
        amount: NumberFieldState,
    },
}

pub struct DraftQuorumMove {
    pub id: String,
    pub id_edit: TextEdit,
    pub attention: NumberFieldState,
    pub discounts: Option<BTreeMap<String, NumberFieldState>>,
    pub op: Option<String>,
}

const LEGACY_MOVE_OPS: [(&str, &str); 7] = [
    ("cite", "add_cites"),
    ("challenge", "open_challenge"),
    ("revise", "amend_warrant"),
    ("propose", "insert_warrant"),
    ("retrieve", "reveal_fact"),
    ("seal", "seal_frame"),
    ("pass", "wait"),
];

/// The operation behind a move saved before books could rename one.
pub(crate) fn legacy_move_op(id: &str) -> Option<&'static str> {
    LEGACY_MOVE_OPS
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, op)| *op)
}

pub struct DraftQuorum {
    pub moves: Vec<DraftQuorumMove>,
    pub min_seals: Option<NumberFieldState>,
    pub max_open_challenges: Option<NumberFieldState>,
    pub ticks_lte: NumberFieldState,
    pub drift_gte: NumberFieldState,
    pub sample_role: String,
    pub preview: Option<QuorumPreview>,
}

impl DraftQuorum {
    pub(crate) fn new(protocol: QuorumProtocol) -> Self {
        Self {
            moves: protocol
                .moves
                .into_iter()
                .map(|row| DraftQuorumMove {
                    id_edit: TextEdit::new(&row.id),
                    id: row.id,
                    attention: quorum_number_edit(row.cost.attention),
                    discounts: row.discounts.map(|values| {
                        values
                            .into_iter()
                            .map(|(role, value)| (role, quorum_number_edit(value)))
                            .collect()
                    }),
                    op: row.op,
                })
                .collect(),
            min_seals: match protocol.win.min_seals {
                QuorumSeals::Count(count) => Some(quorum_number_edit(count)),
                QuorumSeals::All(_) => None,
            },
            max_open_challenges: protocol.win.max_open_challenges.map(quorum_number_edit),
            ticks_lte: quorum_number_edit(protocol.lose.ticks_lte),
            drift_gte: quorum_number_edit(protocol.lose.drift_gte),
            sample_role: "composer".into(),
            preview: None,
        }
    }

    fn bind_ops(&mut self) {
        if self.moves.iter().all(|row| row.op.is_some()) {
            return;
        }
        for row in &mut self.moves {
            if row.op.is_none() {
                row.op = legacy_move_op(&row.id).map(str::to_string);
            }
        }
    }

    pub fn rename_move(&mut self, index: usize, action: &mut String) -> Result<(), String> {
        let Some(row) = self.moves.get(index) else {
            return Ok(());
        };
        let previous = row.id.clone();
        let typed = row.id_edit.text.trim().to_ascii_lowercase();
        if typed == self.moves[index].id {
            return Ok(());
        }
        if !quorum_move_key(&typed) {
            return Err("A move name must be a short lowercase key such as lodge.".into());
        }
        if self
            .moves
            .iter()
            .enumerate()
            .any(|(other, row)| other != index && row.id == typed)
        {
            return Err("Each move needs its own name.".into());
        }
        self.bind_ops();
        if self.moves[index].op.is_none() {
            return Err("This move has no Frame operation to keep after a rename.".into());
        }
        self.moves[index].id = typed.clone();
        if *action == previous {
            *action = typed;
        }
        Ok(())
    }

    pub(crate) fn spec(&self) -> Result<QuorumKernel, String> {
        let moves = self
            .moves
            .iter()
            .map(|row| {
                let typed = row.id_edit.text.trim().to_ascii_lowercase();
                if typed != row.id {
                    return Err(format!(
                        "{} is not a usable move name.",
                        row.id_edit.text.trim()
                    ));
                }
                let discounts = row
                    .discounts
                    .as_ref()
                    .map(|discounts| {
                        discounts
                            .iter()
                            .map(|(role, amount)| {
                                Ok((
                                    role.clone(),
                                    engine_number(amount, &format!("{} {role} discount", row.id))?,
                                ))
                            })
                            .collect::<Result<BTreeMap<_, _>, String>>()
                    })
                    .transpose()?;
                Ok(QuorumMove {
                    id: row.id.clone(),
                    cost: QuorumCost {
                        attention: engine_number(
                            &row.attention,
                            &format!("{} Attention cost", row.id),
                        )?,
                    },
                    discounts,
                    op: row.op.clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(QuorumKernel {
            version: KernelSpec::VERSION,
            host: EngineSpec::QUORUM.into(),
            protocol: QuorumProtocol {
                id: EngineSpec::QUORUM.into(),
                moves,
                win: QuorumWin {
                    min_seals: match &self.min_seals {
                        Some(count) => QuorumSeals::Count(engine_number(count, "Minimum seals")?),
                        None => QuorumSeals::All(QuorumAll::All),
                    },
                    max_open_challenges: self
                        .max_open_challenges
                        .as_ref()
                        .map(|count| engine_number(count, "Maximum open challenges"))
                        .transpose()?,
                },
                lose: QuorumLose {
                    ticks_lte: engine_number(&self.ticks_lte, "Ticks threshold")?,
                    drift_gte: engine_number(&self.drift_gte, "Drift threshold")?,
                },
            },
        })
    }
}

pub struct EngineDraft {
    pub(crate) saved: Option<EngineSpec>,
    pub resources: Vec<DraftResource>,
    pub actions: Vec<DraftAction>,
    pub tracks: Vec<DraftTrack>,
    pub struggle: Option<DraftStruggle>,
    pub quorum: Option<DraftQuorum>,
    pub action: String,
    pub face: NumberFieldState,
    pub preview: Option<KernelPreview>,
    pub note: String,
}

pub fn number_edit(value: i64) -> NumberFieldState {
    NumberFieldState::new(Some(value as f64))
}

fn quorum_number_edit(value: i64) -> NumberFieldState {
    // Keep exact wire integers on load; the spinner itself uses f64.
    let mut field = NumberFieldState::empty();
    field.set_value_formatted(Some(value as f64), value.to_string());
    field
}

pub(crate) fn engine_number(edit: &NumberFieldState, label: &str) -> Result<i64, String> {
    edit.text()
        .trim()
        .parse()
        .map_err(|_| format!("{label}: enter a whole number."))
}

impl From<&KernelEffect> for DraftEffect {
    fn from(effect: &KernelEffect) -> Self {
        match effect {
            KernelEffect::None => Self::None,
            KernelEffect::Adjust { resource, amount } => Self::Adjust {
                resource: resource.clone(),
                amount: number_edit(*amount),
            },
            KernelEffect::AdjustTrack { track, amount } => Self::AdjustTrack {
                track: track.clone(),
                amount: number_edit(*amount),
            },
        }
    }
}

impl DraftEffect {
    pub fn adjust(resource: String) -> Self {
        Self::Adjust {
            resource,
            amount: number_edit(1),
        }
    }

    pub fn adjust_track(track: String) -> Self {
        Self::AdjustTrack {
            track,
            amount: number_edit(1),
        }
    }

    pub(crate) fn spec(&self, label: &str) -> Result<KernelEffect, String> {
        Ok(match self {
            Self::None => KernelEffect::None,
            Self::Adjust { resource, amount } => KernelEffect::Adjust {
                resource: resource.clone(),
                amount: engine_number(amount, label)?,
            },
            Self::AdjustTrack { track, amount } => KernelEffect::AdjustTrack {
                track: track.clone(),
                amount: engine_number(amount, label)?,
            },
        })
    }

    fn uses(&self, id: &str, track: bool) -> bool {
        match self {
            Self::Adjust { resource, .. } => !track && resource == id,
            Self::AdjustTrack { track: key, .. } => track && key == id,
            Self::None => false,
        }
    }
}

impl Default for DraftRoll {
    fn default() -> Self {
        Self {
            sides: number_edit(20),
            threshold: number_edit(10),
            outcomes: None,
        }
    }
}

fn draft_amounts(values: &BTreeMap<String, i64>) -> BTreeMap<String, NumberFieldState> {
    values
        .iter()
        .map(|(id, amount)| (id.clone(), number_edit(*amount)))
        .collect()
}

fn kernel_amounts(
    values: &BTreeMap<String, NumberFieldState>,
    context: &str,
) -> Result<BTreeMap<String, i64>, String> {
    let mut result = BTreeMap::new();
    for (id, edit) in values {
        let amount = engine_number(edit, &format!("{context} · {id}"))?;
        if amount != 0 {
            result.insert(id.clone(), amount);
        }
    }
    Ok(result)
}

impl DraftRoll {
    fn new(roll: &KernelRoll) -> Self {
        match roll {
            KernelRoll::Threshold { sides, threshold } => Self {
                sides: number_edit(*sides),
                threshold: number_edit(*threshold),
                outcomes: None,
            },
            KernelRoll::Table { sides, outcomes } => Self {
                sides: number_edit(*sides),
                threshold: number_edit(1),
                outcomes: Some(
                    outcomes
                        .iter()
                        .map(|row| DraftBand {
                            id: row.id.clone(),
                            label: TextEdit::new(&row.label),
                            min: number_edit(row.min),
                            max: number_edit(row.max),
                            effect: (&row.effect).into(),
                        })
                        .collect(),
                ),
            },
        }
    }

    pub(crate) fn spec(&self, id: &str) -> Result<KernelRoll, String> {
        let sides = engine_number(&self.sides, &format!("{id} die sides"))?;
        if let Some(bands) = &self.outcomes {
            let outcomes = bands
                .iter()
                .map(|row| {
                    let context = format!("{id} · {}", row.id);
                    Ok(KernelBand {
                        id: row.id.clone(),
                        label: row.label.text.clone(),
                        min: engine_number(&row.min, &format!("{context} first face"))?,
                        max: engine_number(&row.max, &format!("{context} last face"))?,
                        effect: row.effect.spec(&format!("{context} adjustment"))?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(KernelRoll::Table { sides, outcomes })
        } else {
            Ok(KernelRoll::Threshold {
                sides,
                threshold: engine_number(&self.threshold, &format!("{id} hit threshold"))?,
            })
        }
    }

    fn add_band(&mut self, min: i64, max: i64) {
        let Some(rows) = &mut self.outcomes else {
            return;
        };
        if rows.len() >= 32 {
            return;
        }
        let id = (1..)
            .map(|n| format!("outcome_{n}"))
            .find(|id| rows.iter().all(|row| row.id != *id))
            .unwrap();
        rows.push(DraftBand {
            id,
            label: TextEdit::new("New outcome"),
            min: number_edit(min),
            max: number_edit(max),
            effect: DraftEffect::None,
        });
    }
}

impl DraftStruggle {
    fn new(wire: &KernelStruggle) -> Self {
        Self {
            icons: wire.icons.clone(),
            hand: wire.hand.clone(),
            opposition_hand: wire.opposition_hand.clone(),
            cards: wire
                .cards
                .iter()
                .map(|card| DraftCard {
                    id: card.id.clone(),
                    label: TextEdit::new(&card.label),
                    icons: draft_amounts(&card.icons),
                    plays: card
                        .plays
                        .iter()
                        .map(|play| DraftPlay {
                            id: play.id.clone(),
                            label: TextEdit::new(&play.label),
                            icon: play.icon.clone(),
                            icon_cost: number_edit(play.icon_cost),
                            costs: draft_amounts(&play.cost),
                            effects: [&play.win, &play.tie, &play.loss].map(DraftEffect::from),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    pub(crate) fn spec(&self) -> Result<KernelStruggle, String> {
        let cards = self
            .cards
            .iter()
            .map(|card| {
                let plays = card
                    .plays
                    .iter()
                    .map(|play| {
                        let effect = |i: usize, branch: &str| {
                            play.effects[i].spec(&format!("{} {branch} adjustment", play.id))
                        };
                        Ok(KernelPlay {
                            id: play.id.clone(),
                            label: play.label.text.clone(),
                            icon: play.icon.clone(),
                            icon_cost: engine_number(
                                &play.icon_cost,
                                &format!("{} icons committed", play.id),
                            )?,
                            cost: kernel_amounts(&play.costs, &format!("{} cost", play.id))?,
                            win: effect(0, "win")?,
                            tie: effect(1, "tie")?,
                            loss: effect(2, "loss")?,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(KernelCard {
                    id: card.id.clone(),
                    label: card.label.text.clone(),
                    icons: kernel_amounts(&card.icons, &format!("{} icon count", card.id))?,
                    plays,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(KernelStruggle {
            icons: self.icons.clone(),
            hand: self.hand.clone(),
            opposition_hand: self.opposition_hand.clone(),
            cards,
        })
    }
}

impl EngineDraft {
    pub(crate) fn new(spec: EngineSpec, saved: bool) -> Self {
        let baseline = saved.then(|| spec.clone());
        let spec = match spec {
            EngineSpec::Pool(spec) => spec,
            EngineSpec::Quorum(spec) => {
                let quorum = DraftQuorum::new(spec.protocol);
                return Self {
                    saved: baseline,
                    action: quorum
                        .moves
                        .first()
                        .map(|row| row.id.clone())
                        .unwrap_or_default(),
                    quorum: Some(quorum),
                    resources: Vec::new(),
                    actions: Vec::new(),
                    tracks: Vec::new(),
                    struggle: None,
                    face: number_edit(1),
                    preview: None,
                    note: String::new(),
                };
            }
        };
        let resources = spec
            .resources
            .iter()
            .map(|row| DraftResource {
                id: row.id.clone(),
                label: TextEdit::new(&row.label),
                initial: number_edit(row.initial),
                maximum: number_edit(row.maximum),
            })
            .collect();
        let actions = spec
            .actions
            .iter()
            .map(|row| DraftAction {
                id: row.id.clone(),
                label: TextEdit::new(&row.label),
                target: row.target.clone(),
                costs: draft_amounts(&row.cost),
                roll: row.roll.as_ref().map(DraftRoll::new),
                hit: row
                    .hit
                    .as_ref()
                    .map_or(DraftEffect::None, DraftEffect::from),
                miss: row.miss.as_ref().map(DraftEffect::from),
            })
            .collect();
        Self {
            resources,
            actions,
            tracks: spec
                .tracks
                .iter()
                .flatten()
                .map(|row| DraftTrack {
                    kind: row.kind.clone(),
                    limit: DraftResource {
                        id: row.id.clone(),
                        label: TextEdit::new(&row.label),
                        initial: number_edit(row.initial),
                        maximum: number_edit(row.maximum),
                    },
                })
                .collect(),
            struggle: spec.card_struggle.as_ref().map(DraftStruggle::new),
            quorum: None,
            action: spec
                .actions
                .first()
                .map(|row| row.id.clone())
                .or_else(|| {
                    spec.card_struggle
                        .iter()
                        .flat_map(|s| &s.cards)
                        .flat_map(|c| &c.plays)
                        .next()
                        .map(|p| p.id.clone())
                })
                .unwrap_or_default(),
            saved: baseline,
            face: number_edit(1),
            preview: None,
            note: String::new(),
        }
    }

    pub(crate) fn spec(&self) -> Result<EngineSpec, String> {
        if let Some(quorum) = &self.quorum {
            return quorum.spec().map(EngineSpec::Quorum);
        }
        let mut resources = Vec::new();
        for row in &self.resources {
            resources.push(KernelResource {
                id: row.id.clone(),
                label: row.label.text.clone(),
                initial: engine_number(&row.initial, &format!("{} starting amount", row.id))?,
                maximum: engine_number(&row.maximum, &format!("{} maximum", row.id))?,
            });
        }
        let mut actions = Vec::new();
        for row in &self.actions {
            let roll = row
                .roll
                .as_ref()
                .map(|roll| roll.spec(&row.id))
                .transpose()?;
            let table = matches!(roll, Some(KernelRoll::Table { .. }));
            actions.push(KernelAction {
                id: row.id.clone(),
                label: row.label.text.clone(),
                target: row.target.clone(),
                cost: kernel_amounts(&row.costs, &format!("{} cost", row.id))?,
                hit: (!table)
                    .then(|| row.hit.spec(&format!("{} hit adjustment", row.id)))
                    .transpose()?,
                miss: if table || roll.is_none() {
                    None
                } else {
                    row.miss
                        .as_ref()
                        .map(|effect| effect.spec(&format!("{} miss adjustment", row.id)))
                        .transpose()?
                },
                roll,
            });
        }
        let tracks = self
            .tracks
            .iter()
            .map(|row| {
                let limit = &row.limit;
                Ok(KernelTrack {
                    id: limit.id.clone(),
                    label: limit.label.text.clone(),
                    kind: row.kind.clone(),
                    initial: engine_number(
                        &limit.initial,
                        &format!("{} starting amount", limit.id),
                    )?,
                    maximum: engine_number(&limit.maximum, &format!("{} maximum", limit.id))?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(EngineSpec::Pool(KernelSpec {
            version: KernelSpec::VERSION,
            host: KernelSpec::HOST.into(),
            resources,
            actions,
            tracks: (!tracks.is_empty()).then_some(tracks),
            card_struggle: self
                .struggle
                .as_ref()
                .map(DraftStruggle::spec)
                .transpose()?,
        }))
    }

    pub fn dirty(&self) -> bool {
        match self.spec() {
            Ok(spec) => self.saved.as_ref() != Some(&spec),
            Err(_) => true,
        }
    }

    pub fn changed(&mut self) {
        self.preview = None;
        if let Some(quorum) = &mut self.quorum {
            quorum.preview = None;
        }
        self.note.clear();
    }

    pub fn select(&mut self, id: &str) {
        self.action = id.into();
        self.face = number_edit(1);
        self.changed();
    }

    pub fn add_resource(&mut self) {
        if self.resources.len() >= 32 {
            return;
        }
        let id = (1..)
            .map(|n| format!("resource_{n}"))
            .find(|id| self.resources.iter().all(|row| row.id != *id))
            .unwrap();
        self.resources.push(DraftResource {
            id,
            label: TextEdit::new("New resource"),
            initial: number_edit(1),
            maximum: number_edit(1),
        });
        self.changed();
    }

    pub fn remove_resource(&mut self, index: usize) {
        if self.struggle.is_none() && self.resources.len() <= 1 {
            return;
        }
        let id = self.resources[index].id.clone();
        if let Some(used) = self.used_limit(&id, false) {
            self.note = format!("{used} uses {id}. Clear that cost or effect before removing it.");
            return;
        }
        for row in &mut self.actions {
            row.costs.remove(&id);
        }
        for play in self
            .struggle
            .iter_mut()
            .flat_map(|s| &mut s.cards)
            .flat_map(|c| &mut c.plays)
        {
            play.costs.remove(&id);
        }
        self.resources.remove(index);
        self.changed();
    }

    pub fn add_action(&mut self) {
        if self.actions.len() >= 32 {
            return;
        }
        let id = self.next_action_id("action");
        self.actions.push(DraftAction {
            id: id.clone(),
            label: TextEdit::new("New action"),
            target: "self".into(),
            costs: BTreeMap::new(),
            roll: None,
            hit: DraftEffect::None,
            miss: None,
        });
        self.select(&id);
    }

    pub fn remove_action(&mut self, index: usize) {
        if self.actions.len() <= 1 && (self.struggle.is_none() || self.action_count() <= 1) {
            return;
        }
        let removed = self.actions.remove(index);
        if self.action == removed.id {
            self.select_fallback();
        }
        self.changed();
    }

    pub(crate) fn plays(&self) -> impl Iterator<Item = &DraftPlay> {
        self.struggle
            .iter()
            .flat_map(|s| &s.cards)
            .flat_map(|c| &c.plays)
    }

    pub fn action_count(&self) -> usize {
        self.actions.len() + self.plays().count()
    }

    fn next_action_id(&self, prefix: &str) -> String {
        (1..)
            .map(|n| format!("{prefix}_{n}"))
            .find(|id| {
                self.actions.iter().all(|row| row.id != *id)
                    && self.plays().all(|play| play.id != *id)
            })
            .unwrap()
    }

    fn select_fallback(&mut self) {
        let next = self
            .actions
            .first()
            .map(|row| &row.id)
            .or_else(|| self.plays().next().map(|play| &play.id))
            .cloned()
            .unwrap_or_default();
        self.select(&next);
    }

    fn used_limit(&self, id: &str, track: bool) -> Option<&str> {
        let uses_effect = |fx: &DraftEffect| fx.uses(id, track);
        let uses_cost = |costs: &BTreeMap<String, NumberFieldState>| {
            !track
                && costs
                    .get(id)
                    .is_some_and(|cost| engine_number(cost, "Cost") != Ok(0))
        };
        for row in &self.actions {
            let effects_use_limit = match row.roll.as_ref().and_then(|roll| roll.outcomes.as_ref())
            {
                Some(bands) => bands.iter().any(|band| uses_effect(&band.effect)),
                None => uses_effect(&row.hit) || row.miss.as_ref().is_some_and(uses_effect),
            };
            if uses_cost(&row.costs) || effects_use_limit {
                return Some(&row.id);
            }
        }
        self.plays()
            .find(|play| uses_cost(&play.costs) || play.effects.iter().any(uses_effect))
            .map(|play| play.id.as_str())
    }

    pub fn add_track(&mut self, kind: &str) {
        if self.tracks.len() >= 32 {
            return;
        }
        let id = (1..)
            .map(|n| format!("{kind}_{n}"))
            .find(|id| self.tracks.iter().all(|row| row.limit.id != *id))
            .unwrap();
        self.tracks.push(DraftTrack {
            kind: kind.into(),
            limit: DraftResource {
                id,
                label: TextEdit::new(if kind == "clock" {
                    "New clock"
                } else {
                    "New track"
                }),
                initial: number_edit(0),
                maximum: number_edit(4),
            },
        });
        self.changed();
    }

    pub fn remove_track(&mut self, index: usize) {
        let id = &self.tracks[index].limit.id;
        if let Some(used) = self.used_limit(id, true) {
            self.note = format!("{used} uses {id}. Clear that effect before removing it.");
        } else {
            self.tracks.remove(index);
            self.changed();
        }
    }

    pub fn use_outcome_table(&mut self, index: usize) {
        let row = &mut self.actions[index];
        let automatic = row.roll.is_none();
        let roll = row.roll.get_or_insert_with(DraftRoll::default);
        if roll.outcomes.is_some() {
            return;
        }
        let sides = engine_number(&roll.sides, "Die sides")
            .unwrap_or(20)
            .clamp(2, 100);
        let threshold = if automatic {
            1
        } else {
            engine_number(&roll.threshold, "Hit threshold")
                .unwrap_or(1)
                .clamp(1, sides)
        };
        let mut bands = Vec::new();
        if threshold > 1 {
            bands.push(DraftBand {
                id: "miss".into(),
                label: TextEdit::new("Miss"),
                min: number_edit(1),
                max: number_edit(threshold - 1),
                effect: row.miss.take().unwrap_or(DraftEffect::None),
            });
        }
        bands.push(DraftBand {
            id: "hit".into(),
            label: TextEdit::new("Hit"),
            min: number_edit(threshold),
            max: number_edit(sides),
            effect: std::mem::replace(&mut row.hit, DraftEffect::None),
        });
        row.miss = None;
        roll.outcomes = Some(bands);
        self.changed();
    }

    pub fn add_band(&mut self, index: usize) {
        let roll = self.actions[index].roll.as_mut().unwrap();
        let sides = engine_number(&roll.sides, "Die sides")
            .unwrap_or(20)
            .clamp(2, 100);
        let bands = roll.outcomes.as_mut().unwrap();
        if bands.len() >= 32 {
            return;
        }
        let bounds = |row: &DraftBand| {
            Some((
                engine_number(&row.min, "").ok()?,
                engine_number(&row.max, "").ok()?,
            ))
        };
        let (min, max) = if let Some(gap) = (1..=sides).find(|face| {
            !bands
                .iter()
                .filter_map(bounds)
                .any(|(min, max)| (min..=max).contains(face))
        }) {
            (gap, gap)
        } else if let Some((band, (_, max))) = bands
            .iter_mut()
            .filter_map(|row| bounds(row).map(|range| (row, range)))
            .find(|(_, (min, max))| min < max)
        {
            band.max = number_edit(max - 1);
            (max, max)
        } else {
            self.note =
                "Every die face already has its own outcome. Increase the die size to add another."
                    .into();
            return;
        };
        roll.add_band(min, max);
        self.changed();
    }

    pub fn enable_struggle(&mut self, icon: &str) {
        if self.struggle.is_some() {
            return;
        }
        self.struggle = Some(DraftStruggle {
            icons: vec![icon.into()],
            hand: Vec::new(),
            opposition_hand: None,
            cards: Vec::new(),
        });
        self.add_card();
        self.add_play(0, icon);
    }

    pub fn remove_struggle(&mut self) {
        if self.resources.is_empty() || self.actions.is_empty() {
            return;
        }
        self.struggle = None;
        self.select_fallback();
    }

    pub fn add_card(&mut self) {
        let Some(struggle) = &mut self.struggle else {
            return;
        };
        if struggle.cards.len() >= 32 {
            return;
        }
        let Some(icon) = struggle.icons.first() else {
            return;
        };
        let id = (1..)
            .map(|n| format!("card_{n}"))
            .find(|id| struggle.cards.iter().all(|card| card.id != *id))
            .unwrap();
        if struggle.hand.is_empty() {
            struggle.hand.push(id.clone());
        }
        struggle.cards.push(DraftCard {
            id,
            label: TextEdit::new("New card"),
            icons: BTreeMap::from([(icon.clone(), number_edit(1))]),
            plays: Vec::new(),
        });
        self.changed();
    }

    pub fn remove_card(&mut self, index: usize) {
        let count = self.action_count();
        let Some(struggle) = &mut self.struggle else {
            return;
        };
        if struggle.cards.len() <= 1 || count <= struggle.cards[index].plays.len() {
            return;
        }
        let card = struggle.cards.remove(index);
        struggle.hand.retain(|id| id != &card.id);
        if struggle.hand.is_empty() {
            struggle.hand.push(struggle.cards[0].id.clone());
        }
        if let Some(hand) = &mut struggle.opposition_hand {
            hand.retain(|id| id != &card.id);
        }
        if card.plays.iter().any(|play| play.id == self.action) {
            self.select_fallback();
        }
        self.changed();
    }

    pub fn add_play(&mut self, index: usize, icon: &str) {
        let id = self.next_action_id("play");
        let card = &mut self.struggle.as_mut().unwrap().cards[index];
        if card.plays.len() >= 32 {
            return;
        }
        card.plays.push(DraftPlay {
            id: id.clone(),
            label: TextEdit::new("New play"),
            icon: icon.into(),
            icon_cost: number_edit(1),
            costs: BTreeMap::new(),
            effects: [DraftEffect::None, DraftEffect::None, DraftEffect::None],
        });
        self.select(&id);
    }

    pub fn remove_play(&mut self, card: usize, play: usize) {
        if self.action_count() <= 1 {
            return;
        }
        let removed = self.struggle.as_mut().unwrap().cards[card]
            .plays
            .remove(play);
        if self.action == removed.id {
            self.select_fallback();
        }
        self.changed();
    }
}
