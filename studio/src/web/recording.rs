//! The browser build has no microphone capture yet.

pub struct Recording;

impl Recording {
    pub fn start() -> Result<Self, String> {
        Err("Recording works in the desktop app.".into())
    }

    pub fn finished(&self) -> bool {
        true
    }

    pub fn stop(self) -> Result<Vec<u8>, String> {
        Err("Recording works in the desktop app.".into())
    }
}
