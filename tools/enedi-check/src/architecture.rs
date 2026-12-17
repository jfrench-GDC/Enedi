//! Rendering and transport files should not grow a new gameplay command call.
//!
//! Studio is a host and `engine/dmcore/web` is the browser. The real
//! `apply_command` callers today are `engine/dmcore/core_bridge.py`,
//! `engine/dmcore/procedure_play.py`, and `core/src/executor.rs`, which are
//! outside the watched prefixes. A new call inside the watched trees is
//! reported and does not fail the hook: which Studio file may submit a
//! command later is not a clean deny-list.

pub fn watches(path: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|prefix| path.starts_with(prefix))
}

pub fn new_apply_command(path: &str, added_lines: &[String]) -> Vec<String> {
    let needle = format!("{}{}", "apply_", "command(");
    let mut hits = Vec::new();
    for (index, line) in added_lines.iter().enumerate() {
        if is_comment(line) {
            continue;
        }
        if line.contains(&needle) {
            hits.push(format!(
                "{path}:{} adds apply_command in a rendering or transport file; reported only, this check does not fail the hook",
                index + 1
            ));
        }
    }
    hits
}

fn is_comment(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with('*')
        || trimmed.starts_with("/*")
}

#[cfg(test)]
mod tests {
    use super::new_apply_command;

    #[test]
    fn an_added_call_is_reported() {
        let call = format!("{}{}", "apply_", "command");
        let line = format!("    {call}(session, command)");
        let hits = new_apply_command("studio/src/shell.rs", &[line]);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("does not fail"));
    }

    #[test]
    fn a_comment_is_not_reported() {
        let call = format!("{}{}", "apply_", "command(");
        let line = format!("// host {call} later");
        let hits = new_apply_command("engine/dmcore/web/ui.js", &[line]);
        assert!(hits.is_empty());
    }
}
