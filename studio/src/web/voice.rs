//! The browser build has no audio output yet: a voice never opens.

use std::path::Path;

use crate::audio::LoopSpan;

pub struct Voice;

impl Voice {
    pub fn open(
        _path: &Path,
        _span: LoopSpan,
        _level: f32,
        _speed: f32,
        _at: f64,
    ) -> Result<Self, String> {
        Err("Sound plays in the desktop app.".into())
    }

    pub fn retune(&self, _span: LoopSpan, _level: f32, _speed: f32) {}

    pub fn time(&self) -> f64 {
        0.0
    }

    pub fn duration(&self) -> f64 {
        0.0
    }

    pub fn fraction(&self) -> f32 {
        0.0
    }

    pub fn seek(&self, _fraction: f32) {}

    pub fn ended(&self) -> bool {
        true
    }

    pub fn pause(&self) {}
}
