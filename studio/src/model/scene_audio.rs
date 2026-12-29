//! The sound of a scene: its beds, its one-shots, and the noise of the dice.

use super::*;

/// Soft attack when a place bed first enters the mix (scenario load / new layer).
pub(super) const SCENE_BED_FADE_IN_MS: u64 = 1800;
pub(super) const SCENE_BED_FADE_IN_S: f32 = 1.8;

pub(super) struct SceneBed {
    source: String,
    player: Player,
    /// Plays when the gain is above the recording. The clip player cannot go past 1.
    boost: Option<crate::voice::Voice>,
    /// Final mix gain once a fade-in finishes (may be > 1 when a Voice boost carries it).
    target_gain: f32,
    fade_from: f32,
    fade_started: Option<web_time::Instant>,
    fade_ms: u64,
}

pub(super) fn json_str(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

pub(super) fn scene_binding(state: &serde_json::Value) -> bool {
    if crate::chargen::open(state) {
        return true;
    }
    let pool = state
        .get("system")
        .and_then(|system| system.get("pool"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if !pool {
        return false;
    }
    let Some(pc) = state.get("pc") else {
        return false;
    };
    pc.get("vitals_chosen") == Some(&serde_json::Value::Bool(false))
        || pc.get("dice_chosen") == Some(&serde_json::Value::Bool(false))
}

pub(super) fn scene_layers(loc: &serde_json::Value) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    if let Some(rows) = loc
        .get("ambience_layers")
        .and_then(|value| value.as_array())
    {
        if !rows.is_empty() {
            for row in rows {
                let (file, gain) = match row {
                    serde_json::Value::String(text) => (text.clone(), 0.75),
                    _ => {
                        let file = json_str(row, "file");
                        let url = if file.is_empty() {
                            json_str(row, "url")
                        } else {
                            file
                        };
                        let gain = row
                            .get("gain")
                            .and_then(|value| value.as_f64())
                            .unwrap_or(0.75) as f32;
                        (url, gain)
                    }
                };
                if !file.is_empty() {
                    out.push((file, gain));
                }
            }
            return out;
        }
    }
    let file = json_str(loc, "ambience_file");
    let url = if file.is_empty() {
        json_str(loc, "ambience")
    } else {
        file
    };
    if !url.is_empty() {
        let gain = loc
            .get("ambience_gain")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.82) as f32;
        out.push((url, gain));
    }
    out
}

pub(super) fn audio_name(source: &str) -> Option<&str> {
    let source = source.trim().trim_start_matches('/');
    let name = source.rsplit('/').next().unwrap_or("").trim();
    let name = name.split('?').next().unwrap_or("").trim();
    if name.is_empty() || name.contains("..") {
        None
    } else {
        Some(name)
    }
}

pub(super) fn sfx_ref(value: &serde_json::Value) -> (String, f32) {
    match value {
        serde_json::Value::String(text) => (text.clone(), 0.7),
        serde_json::Value::Object(_) => {
            let file = json_str(value, "file");
            let url = if file.is_empty() {
                json_str(value, "url")
            } else {
                file
            };
            let gain = value
                .get("gain")
                .and_then(|item| item.as_f64())
                .unwrap_or(0.7) as f32;
            (url, gain)
        }
        _ => (String::new(), 0.7),
    }
}

impl Studio {
    /// Play the scenario's beds. Separate from the asset-library preview.
    pub fn sync_scene_audio(&mut self) {
        let Some(state) = self.table_state.clone() else {
            self.hush_scene();
            return;
        };
        if scene_binding(&state) || crate::desk::campaign_ending(&state) == Some("You died") {
            self.hush_scene();
            return;
        }
        let loc = state
            .get("location")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let id = json_str(&loc, "id");
        let layers = scene_layers(&loc);
        let music = {
            let file = json_str(&loc, "music_file");
            if file.is_empty() {
                json_str(&loc, "music")
            } else {
                file
            }
        };
        let music_gain = loc
            .get("music_gain")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.55) as f32;
        let mark = format!(
            "{id}|{}|{music}|{music_gain:.3}",
            layers
                .iter()
                .map(|(url, gain)| format!("{url}:{gain:.3}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        let moved = !self.scene_place.is_empty() && !id.is_empty() && self.scene_place != id;
        // The in-play editor owns the beds until it closes. A table refresh must not
        // put the saved mix back over the sliders.
        if !self.scene_muted && !self.editor_open && mark != self.scene_mark {
            self.scene_mark = mark;
            let mut beds = layers;
            if !music.is_empty() {
                beds.push((music, music_gain));
            }
            self.apply_beds(&beds);
        }
        if moved {
            let steps = json_str(&loc, "footsteps");
            if !steps.is_empty() {
                self.play_oneshot(&steps, 0.72);
            }
        }
        if !id.is_empty() {
            self.scene_place = id;
        }
        self.sync_sfx(&state);
    }

    pub fn set_scene_beds(&mut self, mark: String, beds: Vec<(String, f32)>) {
        if self.scene_muted {
            return;
        }
        if mark == self.scene_mark {
            return;
        }
        self.scene_mark = mark;
        self.apply_beds(&beds);
    }

    /// Keep a player that is already on this file and only move its gain.
    /// A new file opens (faded in). A file that left the mix stops. The others keep playing.
    pub(super) fn apply_beds(&mut self, beds: &[(String, f32)]) {
        let mut old = std::mem::take(&mut self.scene_beds);
        let mut next = Vec::new();
        for (source, gain) in beds {
            if source.is_empty() {
                continue;
            }
            let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
            if let Some(index) = old.iter().position(|bed| bed.source == *source) {
                let mut bed = old.remove(index);
                bed.fade_started = None;
                bed.target_gain = gain;
                self.ride(&mut bed, gain, true);
                next.push(bed);
            } else if let Some(player) = self.open_bed(source, 0.0, true) {
                // Start silent and rise — abrupt full-level beds on scenario load feel wrong.
                let mut bed = SceneBed {
                    source: source.clone(),
                    player,
                    boost: None,
                    target_gain: gain,
                    fade_from: 0.0,
                    fade_started: Some(web_time::Instant::now()),
                    fade_ms: SCENE_BED_FADE_IN_MS,
                };
                if gain > 1.0 {
                    if let Some(path) = self.local_audio(&bed.source) {
                        let span = crate::audio::LoopSpan::full()
                            .with_gain(gain)
                            .with_looping(true)
                            .with_fade_in(SCENE_BED_FADE_IN_S);
                        if let Ok(voice) = crate::voice::Voice::open(&path, span, 1.0, 1.0, 0.0) {
                            bed.player.pause();
                            bed.boost = Some(voice);
                            bed.fade_started = None;
                        }
                    }
                }
                next.push(bed);
            }
        }
        for bed in old {
            bed.player.pause();
        }
        self.scene_beds = next;
    }

    /// Ease new ambience/music beds up to their target gain. Returns true while fading.
    pub fn tick_scene_bed_fades(&mut self) -> bool {
        let mut busy = false;
        for bed in &mut self.scene_beds {
            let Some(started) = bed.fade_started else {
                continue;
            };
            if bed.boost.is_some() {
                // Voice beds carry their own fade_in envelope.
                bed.fade_started = None;
                continue;
            }
            let ms = bed.fade_ms.max(1) as f32;
            let t = (started.elapsed().as_millis() as f32 / ms).clamp(0.0, 1.0);
            let target = bed.target_gain.min(1.0);
            let gain = bed.fade_from + (target - bed.fade_from) * t;
            bed.player.set_volume(gain.clamp(0.0, 1.0));
            if t >= 1.0 {
                bed.fade_started = None;
                if bed.target_gain > 1.0 {
                    // Hand off to the boost path once the soft attack has finished.
                }
            } else {
                busy = true;
            }
        }
        busy
    }

    pub fn play_oneshot(&mut self, source: &str, gain: f32) {
        if self.scene_muted || source.is_empty() {
            return;
        }
        if let Some(player) = self.scene_shot.take() {
            player.pause();
        }
        self.scene_boost = None;
        self.scene_shot_source = source.to_string();
        let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
        if gain > 1.0 {
            if let Some(path) = self.local_audio(source) {
                let span = crate::audio::LoopSpan::full()
                    .with_gain(gain)
                    .with_looping(false);
                if let Ok(voice) = crate::voice::Voice::open(&path, span, 1.0, 1.0, 0.0) {
                    self.scene_boost = Some(voice);
                    return;
                }
            }
        }
        self.scene_shot = self.open_bed(source, gain.min(1.0), false);
    }

    /// Move the preview of this file without restarting it.
    pub fn tune_shot(&mut self, source: &str, gain: f32) {
        if source.is_empty() || self.scene_shot_source != source {
            return;
        }
        let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
        if let Some(voice) = &self.scene_boost {
            voice.retune(
                crate::audio::LoopSpan::full()
                    .with_gain(gain)
                    .with_looping(false),
                1.0,
                1.0,
            );
            return;
        }
        if gain > 1.0 {
            if let Some(player) = self.scene_shot.take() {
                let at = player.time();
                player.pause();
                if let Some(path) = self.local_audio(source) {
                    let span = crate::audio::LoopSpan::full()
                        .with_gain(gain)
                        .with_looping(false);
                    if let Ok(voice) = crate::voice::Voice::open(&path, span, 1.0, 1.0, at) {
                        self.scene_boost = Some(voice);
                        return;
                    }
                }
                player.set_volume(1.0);
                if !player.is_playing() {
                    player.play();
                }
                self.scene_shot = Some(player);
                return;
            }
        }
        if let Some(player) = &self.scene_shot {
            player.set_volume(gain.min(1.0));
        }
    }

    /// Keep a bed playing, and carry a gain the clip player cannot.
    pub(super) fn ride(&self, bed: &mut SceneBed, gain: f32, looping: bool) {
        let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
        if gain <= 1.0 {
            if bed.boost.take().is_some() && !bed.player.is_playing() {
                bed.player.play();
            }
            if (bed.player.volume() - gain).abs() > 0.001 {
                bed.player.set_volume(gain);
            }
            return;
        }
        let span = crate::audio::LoopSpan::full()
            .with_gain(gain)
            .with_looping(looping);
        if let Some(voice) = &bed.boost {
            voice.retune(span, 1.0, 1.0);
            return;
        }
        let Some(path) = self.local_audio(&bed.source) else {
            bed.player.set_volume(1.0);
            return;
        };
        let at = bed.player.time();
        match crate::voice::Voice::open(&path, span, 1.0, 1.0, at) {
            Ok(voice) => {
                bed.player.pause();
                bed.boost = Some(voice);
            }
            Err(_) => bed.player.set_volume(1.0),
        }
    }

    pub(super) fn hush_scene(&mut self) {
        self.stop_beds();
        self.scene_mark.clear();
        self.scene_shot_source.clear();
        self.scene_boost = None;
        if let Some(player) = self.scene_shot.take() {
            player.pause();
        }
        self.clear_dice_sfx();
    }

    pub(super) fn clear_dice_sfx(&mut self) {
        for voice in self.dice_voices.drain(..) {
            voice.pause();
        }
        self.dice_sfx_due.clear();
        self.dice_tumble_at = None;
    }

    pub fn toggle_scene_mute(&mut self) {
        self.scene_muted = !self.scene_muted;
        if self.scene_muted {
            self.hush_scene();
        } else {
            // Resume the current mix without replaying footsteps from a previous place.
            self.scene_place.clear();
            self.sync_scene_audio();
        }
    }

    pub(super) fn stop_beds(&mut self) {
        for bed in self.scene_beds.drain(..) {
            bed.player.pause();
        }
    }

    pub(super) fn open_bed(&self, source: &str, gain: f32, looping: bool) -> Option<Player> {
        let player = if let Some(path) = self.local_audio(source) {
            crate::shelf_files::player(&path)
        } else {
            let request = Player::request(self.remote_audio(source)?);
            // A page's own cookies name the person, and it cannot send a header here.
            if crate::net::IN_BROWSER {
                request.audio()
            } else {
                let token = self
                    .desk
                    .as_ref()
                    .map(|desk| desk.token().to_string())
                    .unwrap_or_default();
                request
                    .header("Cookie", format!("dm_token={token}"))
                    .audio()
            }
        };
        player.set_looping(looping);
        player.set_volume(gain.clamp(0.0, 1.0));
        player.play();
        Some(player)
    }

    pub(super) fn local_audio(&self, source: &str) -> Option<std::path::PathBuf> {
        let name = audio_name(source)?;
        let id = self.desk.as_ref().map(|desk| desk.scenario_id.as_str())?;
        let file = self
            .scenarios
            .iter()
            .find(|scene| scene.id == id)?
            .file
            .as_str();
        let path = crate::audio::folder(file)?.join(name);
        crate::shelf_files::is_file(&path).then_some(path)
    }

    pub(super) fn remote_audio(&self, source: &str) -> Option<String> {
        let source = source.trim();
        if source.starts_with("http://") || source.starts_with("https://") {
            return Some(source.to_string());
        }
        let port = self.desk.as_ref()?.port;
        let name = audio_name(source)?;
        if crate::net::IN_BROWSER {
            return Some(format!("/audio/{name}"));
        }
        Some(format!("http://127.0.0.1:{port}/audio/{name}"))
    }

    pub(super) fn sync_sfx(&mut self, state: &serde_json::Value) {
        if self.play_gate_sfx(state) {
            return;
        }
        let Some(rows) = state.get("transcript").and_then(|value| value.as_array()) else {
            return;
        };
        // A long game sends only its latest lines, and says how many came before.
        let before = state["transcript_before"].as_u64().unwrap_or(0);
        for (index, row) in (before..).zip(rows).collect::<Vec<_>>().into_iter().rev() {
            let Some(sfx) = row.get("meta").and_then(|meta| meta.get("sfx")) else {
                continue;
            };
            if sfx.is_null() {
                continue;
            }
            let mark = format!("{}:{index}:{sfx}", json_str(state, "campaign_id"));
            if mark == self.scene_sfx {
                return;
            }
            self.scene_sfx = mark;
            let (file, gain) = sfx_ref(sfx);
            if !file.is_empty() {
                self.play_oneshot(&file, gain);
            }
            return;
        }
    }

    /// Prefer outcome-band cues from theater / incoming attacks, matching the browser desk.
    pub(super) fn play_gate_sfx(&mut self, state: &serde_json::Value) -> bool {
        for key in ["last_theater", "last_incoming", "last_gate"] {
            let Some(gate) = state.get(key).filter(|value| value.is_object()) else {
                continue;
            };
            let event = gate
                .get("event_id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| gate.to_string());
            if event.is_empty() {
                continue;
            }
            let outcome = json_str(gate, "outcome");
            let mark = format!(
                "{}:gate:{key}:{event}:{outcome}",
                json_str(state, "campaign_id")
            );
            if mark == self.scene_sfx {
                return true;
            }
            let band = gate.get("band_sfx").filter(|value| value.is_object());
            let chosen = match outcome.as_str() {
                "success" | "crit" => band.and_then(|map| map.get("success")),
                "partial" => band.and_then(|map| map.get("partial")),
                _ => band.and_then(|map| map.get("fail")),
            }
            .or_else(|| gate.get("sfx"));
            let Some(sfx) = chosen.filter(|value| !value.is_null()) else {
                continue;
            };
            self.scene_sfx = mark;
            let (file, gain) = sfx_ref(sfx);
            if !file.is_empty() {
                self.play_oneshot(&file, gain);
            }
            return true;
        }
        false
    }

    /// One Voice per hit on the shared tumble clock. Pool rattles; d20 hits once (or twice for boss).
    pub(super) fn queue_dice_sfx(&mut self) {
        if self.scene_muted {
            return;
        }
        self.prune_dice_voices();
        let takes = self.dice_roll_takes();
        if takes.is_empty() {
            return;
        }
        let kind = self.dice_sfx_kind;
        let count = match kind {
            crate::desk::DiceSfxKind::Pool => self.dice_sfx_count.clamp(1, 4),
            crate::desk::DiceSfxKind::D20 => self.dice_sfx_count.clamp(1, 2),
            crate::desk::DiceSfxKind::Hits => self.dice_sfx_count.clamp(1, 12),
        };
        let start = self.dice_tumble_at.unwrap_or_else(web_time::Instant::now);
        self.dice_sfx_due.clear();
        for index in 0..count {
            for (delay_ms, gain) in crate::desk::dice_hit_schedule(index, kind) {
                let (pick_u, _) = crate::audio::roll();
                let pick_u = (pick_u + index as f32 * 0.23 + gain * 0.17) % 1.0;
                let take = crate::audio::pick_take(&takes, &self.last_dice_take, pick_u)
                    .unwrap_or_else(|| takes[index % takes.len()].clone());
                self.last_dice_take = take.clone();
                self.dice_sfx_due.push((
                    start + std::time::Duration::from_millis(delay_ms),
                    take,
                    gain,
                ));
            }
        }
        self.tick_dice_sfx();
    }

    pub fn tick_dice_sfx(&mut self) -> bool {
        self.prune_dice_voices();
        let now = web_time::Instant::now();
        let sfx_until = match self.dice_sfx_kind {
            crate::desk::DiceSfxKind::Pool => self.dice_until,
            crate::desk::DiceSfxKind::D20 | crate::desk::DiceSfxKind::Hits => {
                self.theater_dice_until
            }
        };
        if sfx_until.is_some_and(|until| now >= until) {
            self.dice_tumble_at = None;
        }
        if self.dice_sfx_due.is_empty() {
            return !self.dice_voices.is_empty();
        }
        let mut waiting = Vec::new();
        let due: Vec<(String, f32)> = self
            .dice_sfx_due
            .drain(..)
            .filter_map(|(at, take, gain)| {
                if at <= now {
                    Some((take, gain))
                } else {
                    waiting.push((at, take, gain));
                    None
                }
            })
            .collect();
        self.dice_sfx_due = waiting;
        for (take, gain) in due {
            self.play_dice_layer(&take, gain);
        }
        !self.dice_sfx_due.is_empty() || !self.dice_voices.is_empty()
    }

    pub(super) fn prune_dice_voices(&mut self) {
        self.dice_voices.retain(|voice| {
            if voice.ended() {
                voice.pause();
                false
            } else {
                true
            }
        });
    }

    pub(super) fn play_dice_layer(&mut self, source: &str, gain_scale: f32) {
        if self.scene_muted || source.is_empty() {
            return;
        }
        let Some(path) = self.local_audio(source) else {
            return;
        };
        let mut span = crate::audio::read_span(&path).with_looping(false);
        match self.dice_sfx_kind {
            // Pool / hits sidecars: bright small-die rattle.
            crate::desk::DiceSfxKind::Pool | crate::desk::DiceSfxKind::Hits => {
                if (span.pitch_max - span.pitch_min).abs() < 0.01 {
                    span = span.with_pitch_min(-2.5).with_pitch_max(3.5);
                }
                if (span.volume_max - span.volume_min).abs() < 0.01 {
                    span = span.with_volume_min(0.62).with_volume_max(1.0);
                }
            }
            // D20: same takes, pitched down into a heavier single-die hit.
            crate::desk::DiceSfxKind::D20 => {
                span = span
                    .with_pitch_min(-11.0)
                    .with_pitch_max(-4.0)
                    .with_volume_min(0.78)
                    .with_volume_max(1.0);
            }
        }
        let (pitch_u, volume_u) = crate::audio::roll();
        let (rate, level) = crate::audio::vary(span, pitch_u, volume_u);
        let level = (level * gain_scale.clamp(0.05, 1.0)).clamp(0.0, 1.0);
        if let Ok(voice) = crate::voice::Voice::open(&path, span, level, rate, 0.0) {
            self.dice_voices.push(voice);
        }
    }
}
