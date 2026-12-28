//! Listening to a clip and cutting it.

use super::*;

impl Studio {
    pub fn audio_names(&self) -> Vec<String> {
        let Some(dir) = self.audio_folder() else {
            return Vec::new();
        };
        crate::audio::list(&dir)
    }

    pub fn is_previewing(&self) -> bool {
        self.preview.is_some() || self.filter_voice.is_some()
    }

    pub fn playing_clip(&self, scenario_file: &str, name: &str) -> bool {
        self.preview_owner == scenario_file
            && self.preview_file == name
            && (self.preview.is_some() || self.filter_voice.is_some())
    }

    pub fn playhead(&self) -> f32 {
        if let Some(voice) = &self.filter_voice {
            return voice.fraction();
        }
        let Some(player) = &self.preview else {
            return 0.0;
        };
        let duration = player.duration().unwrap_or(0.0);
        if duration <= 0.0 {
            return 0.0;
        }
        (player.time() / duration).clamp(0.0, 1.0) as f32
    }

    pub fn clip_clock(&self) -> (f64, f64) {
        if let Some(voice) = &self.filter_voice {
            return (voice.time(), voice.duration());
        }
        let Some(player) = &self.preview else {
            return (0.0, 0.0);
        };
        (player.time(), player.duration().unwrap_or(0.0))
    }

    pub fn play_loop(&mut self, name: &str) {
        if name.is_empty() {
            self.stop_loop();
            return;
        }
        let owner = self
            .open_scenario()
            .map(|scene| scene.file.clone())
            .unwrap_or_default();
        if self.playing_clip(&owner, name) {
            self.stop_loop();
            return;
        }
        let Some(path) = self.audio_folder().map(|dir| dir.join(name)) else {
            self.status = "This scenario has no audio folder.".into();
            return;
        };
        if !crate::shelf_files::is_file(&path) {
            self.status = format!("{name} is not in this scenario's audio folder.");
            return;
        }
        self.stop_loop();
        let span = crate::audio::shown(&path);
        self.preview_path = path.clone();
        self.preview_owner = self
            .open_scenario()
            .map(|scene| scene.file.clone())
            .unwrap_or_default();
        self.preview_file = name.to_string();
        if self.start_filtered(&path, span, true) {
            self.status = format!("Playing {name}.");
            return;
        }
        let player = crate::shelf_files::player(&path);
        player.set_looping(span.native_loop());
        self.arm(span, &player);
        player.play();
        self.preview = Some(player);
        self.status = format!("Playing {name}.");
    }

    pub fn toggle_audio_edit(&mut self, scenario_file: &str, name: &str) {
        let key = format!("{scenario_file}-{name}");
        if self.audio_edit == key {
            self.audio_edit.clear();
        } else {
            self.audio_edit = key;
        }
    }

    pub fn play_clip(&mut self, scenario_file: &str, name: &str) {
        if self.playing_clip(scenario_file, name) {
            self.stop_loop();
            return;
        }
        self.open_clip(scenario_file, name, true);
    }

    pub fn scrub_clip(&mut self, scenario_file: &str, name: &str, fraction: f32, exact: bool) {
        if !self.playing_clip(scenario_file, name) {
            self.open_clip(scenario_file, name, false);
        }
        self.scrub_want = Some(fraction.clamp(0.0, 1.0));
        self.scrub_exact = exact;
        self.apply_scrub();
    }

    pub fn follow_preview(&mut self) {
        self.apply_scrub();
        if self.sync_filter() {
            return;
        }
        self.wrap_preview();
    }

    /// Keep a filtered preview on the staged tone. Returns when that voice owns playback.
    pub(super) fn sync_filter(&mut self) -> bool {
        let path = self.preview_path.clone();
        if !crate::shelf_files::is_file(&path) || self.preview_file.is_empty() {
            return false;
        }
        let span = crate::audio::shown_asset(&path);
        if !span.needs_voice() {
            if let Some(voice) = self.filter_voice.take() {
                let at = voice.time();
                drop(voice);
                self.reopen_unfiltered(&path, at);
            }
            return false;
        }
        if self
            .filter_voice
            .as_ref()
            .is_some_and(|voice| voice.ended())
        {
            self.stop_loop();
            return false;
        }
        if let Some(voice) = &self.filter_voice {
            voice.retune(span, self.preview_level, self.preview_rate);
            return true;
        }
        let at = self.preview.as_ref().map(Player::time).unwrap_or(0.0);
        if let Some(player) = self.preview.take() {
            player.pause();
        }
        self.drop_overlap();
        match crate::voice::Voice::open(&path, span, self.preview_level, self.preview_rate, at) {
            Ok(voice) => {
                self.filter_voice = Some(voice);
                true
            }
            Err(err) => {
                self.status = err;
                self.reopen_unfiltered(&path, at);
                false
            }
        }
    }

    pub(super) fn reopen_unfiltered(&mut self, path: &std::path::Path, at: f64) {
        let span = crate::audio::shown_asset(path);
        let player = crate::shelf_files::player(&path);
        player.set_looping(span.native_loop());
        player.set_rate(self.preview_rate);
        player.set_volume((span.gain * self.preview_level).clamp(0.0, 1.0));
        if at > 0.05 {
            player.seek(at);
        }
        player.play();
        self.preview = Some(player);
    }

    /// Keep preview playback inside the loop marks.
    ///
    /// A partial region cannot use the player's whole-file loop. The return is a second
    /// voice that starts at the loop mark while the first is still leaving, with an
    /// equal-power crossfade so the join does not dip. Fade out belongs to a clip that
    /// plays once. Fade in belongs to the first pass.
    pub(super) fn wrap_preview(&mut self) {
        if self.scrub_want.is_some() {
            self.drop_overlap();
            return;
        }
        let Some(player) = &self.preview else {
            return;
        };
        let ended = matches!(player.state(), rune::PlayerState::Ended);
        if !player.is_playing() && !ended && self.preview_seam.is_none() {
            return;
        }
        let path = if crate::shelf_files::is_file(&self.preview_path) {
            self.preview_path.clone()
        } else if let Some(path) =
            crate::audio::folder(&self.preview_owner).map(|dir| dir.join(&self.preview_file))
        {
            path
        } else {
            return;
        };
        let span = crate::audio::shown_asset(&path);
        let duration = player.duration().unwrap_or(0.0);
        let time = player.time();
        if (player.rate() - self.preview_rate).abs() > 0.0005 {
            player.set_rate(self.preview_rate);
        }
        let native = span.native_loop();
        if player.looping() != native {
            player.set_looping(native);
        }
        let base = (span.gain * self.preview_level).clamp(0.0, 1.0);
        if !span.looping {
            let level = if duration > 0.0 {
                let start = f64::from(span.start) * duration;
                let end = f64::from(span.end) * duration;
                (span.once_level(time, start, end) * self.preview_level).clamp(0.0, 1.0)
            } else {
                base
            };
            self.set_heard(player, level);
            if ended {
                self.stop_loop();
            }
            return;
        }
        if native || duration <= 0.0 {
            self.set_heard(player, base);
            return;
        }
        let start = f64::from(span.start) * duration;
        let end = f64::from(span.end) * duration;
        let region = (end - start).max(0.05);
        let asked = f64::from(span.crossfade);
        let lead = if asked > 0.05 { asked } else { 0.08 }.clamp(0.04, region * 0.5);
        if self.preview_seam.is_none() && time + 0.05 < start {
            player.seek(start);
            if !player.is_playing() {
                player.play();
            }
            return;
        }
        if self.preview_seam.is_none() && time >= end - lead && time < end {
            let next = crate::shelf_files::player(&path);
            next.set_looping(false);
            next.set_rate(self.preview_rate);
            next.set_volume(0.0);
            next.seek(start);
            next.play();
            self.preview_next = Some(next);
            self.preview_seam = Some(time);
        }
        if let Some(seam) = self.preview_seam {
            let along = ((time - seam) / lead).clamp(0.0, 1.0);
            let (out_gain, in_gain) = crate::audio::cross_gains(along);
            self.set_heard(player, base * out_gain);
            let incoming_at = self.preview_next.as_ref().map(Player::time).unwrap_or(0.0);
            if let Some(next) = &self.preview_next {
                if (next.rate() - self.preview_rate).abs() > 0.0005 {
                    next.set_rate(self.preview_rate);
                }
                self.set_heard(next, base * in_gain);
            }
            let arrived = incoming_at >= start - 0.03 && incoming_at < end;
            let faded = arrived && incoming_at + 0.03 >= start + lead;
            let overdue = time >= end + 0.2;
            if faded || (overdue && arrived) {
                if let Some(old) = self.preview.take() {
                    old.pause();
                }
                self.preview = self.preview_next.take();
                self.preview_seam = None;
                self.preview_laps = self.preview_laps.saturating_add(1);
                if let Some(next) = &self.preview {
                    self.set_heard(next, base);
                    if !next.is_playing() {
                        next.play();
                    }
                }
            } else if overdue {
                player.seek(start);
                if !player.is_playing() {
                    player.play();
                }
                self.drop_overlap();
                self.preview_laps = self.preview_laps.saturating_add(1);
            }
            return;
        }
        let body = (span.loop_body(time, start, self.preview_laps == 0) * self.preview_level)
            .clamp(0.0, 1.0);
        self.set_heard(player, body);
        if ended || time >= end {
            player.seek(start);
            if ended || !player.is_playing() {
                player.play();
            }
            self.preview_laps = self.preview_laps.saturating_add(1);
        }
    }

    pub(super) fn apply_scrub(&mut self) {
        let Some(fraction) = self.scrub_want else {
            return;
        };
        if let Some(voice) = &self.filter_voice {
            voice.seek(fraction);
            if self.scrub_exact {
                self.scrub_want = None;
            }
            return;
        }
        let Some(player) = &self.preview else {
            return;
        };
        let duration = player.duration().unwrap_or(0.0);
        if duration <= 0.0 {
            return;
        }
        let to = f64::from(fraction) * duration;
        if self.scrub_exact {
            player.seek(to);
            self.scrub_want = None;
        } else {
            player.seek_fast(to);
        }
    }

    pub(super) fn open_clip(&mut self, scenario_file: &str, name: &str, play: bool) {
        let Some(dir) = crate::audio::folder(scenario_file) else {
            self.status = "This scenario has no audio folder.".into();
            return;
        };
        let (path, span, take) = if name.ends_with(".playlist.json") {
            let Some(list) = crate::audio::read_playlist(&dir.join(name)) else {
                self.status = format!("{name} is not in this scenario's audio folder.");
                return;
            };
            let Some(take) = self.choose_take(&list.takes, play) else {
                self.status = "This playlist has no takes.".into();
                return;
            };
            let path = dir.join(&take);
            (path, list.span, take)
        } else {
            (
                dir.join(name),
                crate::audio::shown(&dir.join(name)),
                String::new(),
            )
        };
        if !crate::shelf_files::is_file(&path) {
            self.status = format!(
                "{} is not in this scenario's audio folder.",
                path.file_name()
                    .and_then(|file| file.to_str())
                    .unwrap_or(name)
            );
            return;
        }
        let heard = take.clone();
        self.stop_loop();
        self.preview_path = path.clone();
        self.preview_owner = scenario_file.to_string();
        self.preview_file = name.to_string();
        if !heard.is_empty() {
            self.last_take = heard.clone();
            self.preview_take = heard.clone();
        }
        if self.start_filtered(&path, span, play) {
            if play {
                self.status = if heard.is_empty() {
                    format!("Playing {name}.")
                } else {
                    format!("Playing {heard}.")
                };
            }
            return;
        }
        let player = crate::shelf_files::player(&path);
        player.set_looping(span.native_loop());
        self.arm(span, &player);
        if play {
            player.play();
            self.status = if heard.is_empty() {
                format!("Playing {name}.")
            } else {
                format!("Playing {heard}.")
            };
        }
        self.preview = Some(player);
    }

    pub(super) fn start_filtered(
        &mut self,
        path: &std::path::Path,
        span: crate::audio::LoopSpan,
        play: bool,
    ) -> bool {
        if !span.needs_voice() {
            return false;
        }
        let (pitch, volume) = crate::audio::roll();
        let (rate, level) = crate::audio::vary(span, pitch, volume);
        self.preview_rate = rate;
        self.preview_level = level;
        match crate::voice::Voice::open(path, span, level, rate, 0.0) {
            Ok(voice) => {
                if !play {
                    voice.pause();
                }
                self.filter_voice = Some(voice);
                true
            }
            Err(err) => {
                self.status = err;
                false
            }
        }
    }

    pub(super) fn choose_take(&self, takes: &[String], play: bool) -> Option<String> {
        if play {
            crate::audio::pick_take(takes, &self.last_take, crate::audio::roll().0)
        } else if takes.iter().any(|take| take == &self.last_take) {
            Some(self.last_take.clone())
        } else {
            takes.first().cloned()
        }
    }

    pub(super) fn arm(&mut self, span: crate::audio::LoopSpan, player: &Player) {
        let (pitch, volume) = crate::audio::roll();
        let (rate, level) = crate::audio::vary(span, pitch, volume);
        self.preview_rate = rate;
        self.preview_level = level;
        player.set_rate(rate);
        player.set_volume((span.gain * level).clamp(0.0, 1.0));
    }

    pub fn playing_take(&self) -> &str {
        &self.preview_take
    }

    pub fn stop_preview_owned(&mut self, scenario_file: &str) {
        if self.preview_owner == scenario_file {
            self.stop_loop();
        }
    }

    pub fn stop_loop(&mut self) {
        if let Some(player) = &self.preview {
            player.pause();
        }
        self.preview = None;
        self.filter_voice = None;
        self.preview_owner.clear();
        self.preview_file.clear();
        self.preview_take.clear();
        self.preview_rate = 1.0;
        self.preview_level = 1.0;
        self.preview_laps = 0;
        self.drop_overlap();
        self.preview_path = std::path::PathBuf::new();
        self.scrub_want = None;
    }

    pub(super) fn drop_overlap(&mut self) {
        if let Some(player) = self.preview_next.take() {
            player.pause();
        }
        self.preview_seam = None;
    }

    pub(super) fn set_heard(&self, player: &Player, level: f32) {
        let level = level.clamp(0.0, 1.0);
        if (player.volume() - level).abs() > 0.0005 {
            player.set_volume(level);
        }
    }
}
