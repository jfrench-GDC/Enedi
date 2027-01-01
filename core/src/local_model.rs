//! Which local model runs the game when nobody has picked one.
//!
//! Each model here was played at a table before it was added. A model that
//! nobody tried may not hold to the facts, so it is never chosen by itself.

/// The most accurate model we played, and among the fastest. It is the usual
/// one on a computer with room for it.
pub const LARGE: &str = "gemma4:26b-mlx";
/// Models that stay small while they are loaded, the usual one first.
pub const SMALL: &[&str] = &["qwen3:8b", "qwen3:14b"];

/// The memory a computer needs for the large model, which takes 18 GB when it
/// is loaded and grows from there up to `limit`. Linux reports a little less
/// than is built in, so this is somewhat under 64 GB.
const ROOM: u64 = 60 << 30;
/// How large the model may grow on a computer with plenty of memory.
const MOST: u64 = 40 << 30;

/// How large a model may grow before it is unloaded, where it has to be. Ollama
/// keeps its work on every past prompt, for models in Apple's MLX form without
/// an end: about 0.6 GB a line, up to 77 GB. Loading it again takes some
/// seconds, so a model that nobody saw grow like this is left alone.
pub fn limit(model: &str, memory: Option<u64>) -> Option<u64> {
    let memory = memory.filter(|_| model == LARGE)?;
    Some(MOST.min(memory / 2))
}

/// The model to install when none of the usual ones is there.
pub fn wanted(memory: Option<u64>) -> &'static str {
    match memory {
        Some(bytes) if bytes >= ROOM => LARGE,
        _ => SMALL[0],
    }
}

/// The best usual model among those installed, for a computer with this much
/// memory. An unknown amount counts as little.
pub fn usual(installed: &[String], memory: Option<u64>) -> Option<&'static str> {
    std::iter::once(wanted(memory))
        .chain(SMALL.iter().copied())
        .find(|name| has(installed, name))
}

/// Whether a model is installed. Ollama lists a name without a tag as "latest".
pub fn has(installed: &[String], name: &str) -> bool {
    let full = |name: &str| match name.rsplit('/').next().unwrap_or(name).contains(':') {
        true => name.to_ascii_lowercase(),
        false => format!("{}:latest", name.to_ascii_lowercase()),
    };
    installed.iter().any(|found| full(found) == full(name))
}

/// The memory of the computer that runs the model, when that is this one.
pub fn memory_at(base_url: &str) -> Option<u64> {
    let host = base_url.split("://").last().unwrap_or("");
    let here = ["localhost", "127.0.0.1", "[::1]"].iter().any(|name| {
        host.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']))
    });
    here.then(memory).flatten()
}

#[cfg(unix)]
fn memory() -> Option<u64> {
    // SAFETY: sysconf only reads a setting of the system.
    let (pages, size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    let positive = |value| u64::try_from(value).ok().filter(|value| *value > 0);
    positive(pages)?.checked_mul(positive(size)?)
}

#[cfg(not(unix))]
fn memory() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_computer_gets_the_model_it_has_room_for() {
        let (big, little) = (Some(64 << 30), Some(48 << 30));
        let both = names(&["qwen3:8b", LARGE]);
        assert_eq!(usual(&both, big), Some(LARGE));
        assert_eq!(usual(&both, little), Some("qwen3:8b"));
        assert_eq!(usual(&both, None), Some("qwen3:8b"));
        // What is there is used before anything has to be installed.
        assert_eq!(usual(&names(&["qwen3:14b"]), big), Some("qwen3:14b"));
        assert_eq!(usual(&names(&[LARGE]), little), None);
        assert_eq!(usual(&names(&["nuextract3:latest"]), big), None);
        assert_eq!((wanted(big), wanted(little)), (LARGE, "qwen3:8b"));
    }

    #[test]
    fn only_the_model_that_grows_has_a_limit() {
        let gb = |size: u64| Some(size << 30);
        assert_eq!(limit(LARGE, gb(192)), gb(40));
        assert_eq!(limit(LARGE, gb(64)), gb(32));
        // Ollama on another computer may serve others, and its size is unknown.
        assert_eq!(limit(LARGE, None), None);
        assert_eq!(limit("qwen3:8b", gb(192)), None);
    }

    #[test]
    fn a_name_without_a_tag_is_the_latest() {
        let found = names(&["house:latest", "hf.co/Some/Model-GGUF:Q4_K_M"]);
        assert!(has(&found, "house"));
        assert!(has(&found, "hf.co/some/model-gguf:q4_k_m"));
        assert!(!has(&found, "house:8b"));
    }

    #[test]
    fn memory_is_read_only_for_a_model_on_this_computer() {
        assert_eq!(memory_at("http://192.168.1.20:11434"), None);
        assert_eq!(memory_at("http://localhost.example:11434"), None);
        #[cfg(unix)]
        assert!(memory_at("http://localhost:11434").is_some_and(|bytes| bytes > 1 << 28));
    }
}
