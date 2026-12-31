//! Heuristics that catch a test being weakened. Override with ENEDI_CHANGE_TESTING.

fn needle(left: &str, right: &str) -> String {
    format!("{left}{right}")
}

/// Debug macro outside `tests/` and `*_test.rs`, unless it sits in a `#[cfg(test)]` module.
///
/// Somebody else's minified script in a `vendor` folder is one long line, where a
/// log call and the word "token" say nothing about each other, so it is not read.
pub fn accidental_debug(path: &str, text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    if path.ends_with(".min.js") && path.split('/').any(|part| part == "vendor") {
        return hits;
    }
    let dbg_needle = needle("dbg", "!(");
    let break_needle = needle("break", "point(");
    let pdb_needle = needle("pdb.", "set_trace");
    let log_needle = needle("console", ".log");
    let test_file = is_test_path(path);
    let mut depth: i32 = 0;
    let mut cfg_depth: Option<i32> = None;
    let mut arm_cfg = false;
    for (index, line) in text.lines().enumerate() {
        let line_no = index + 1;
        if line.trim_start().starts_with("#[cfg(test)]") {
            arm_cfg = true;
        }
        let opens_cfg = arm_cfg && line.contains('{');
        let in_cfg_test = cfg_depth.is_some() || opens_cfg;
        if !test_file && !in_cfg_test && line.contains(&dbg_needle) && !is_comment_line(line) {
            hits.push(format!(
                "{path}:{line_no} accidental debug macro outside tests"
            ));
        }
        if line.contains(&break_needle) && !is_comment_line(line) {
            hits.push(format!("{path}:{line_no} accidental debugger stop"));
        }
        if line.contains(&pdb_needle) && !is_comment_line(line) {
            hits.push(format!("{path}:{line_no} accidental python debugger stop"));
        }
        if line.contains(&log_needle) && logs_secret(line) && !is_comment_line(line) {
            hits.push(format!("{path}:{line_no} console log mentions a secret"));
        }
        depth += brace_delta(line);
        if opens_cfg {
            cfg_depth = Some(depth);
            arm_cfg = false;
        }
        if let Some(floor) = cfg_depth {
            if depth < floor {
                cfg_depth = None;
            }
        }
    }
    hits
}

fn logs_secret(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["password", "secret", "token", "api_key", "private_key"]
        .iter()
        .any(|word| lower.contains(word))
}

fn brace_delta(line: &str) -> i32 {
    let mut delta = 0;
    for ch in line.chars() {
        if ch == '{' {
            delta += 1;
        } else if ch == '}' {
            delta -= 1;
        }
    }
    delta
}

pub fn is_test_path(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    path.split(['/', '\\'])
        .any(|part| part == "tests" || part == "test")
        || name.starts_with("test_")
        || name.ends_with("_test.rs")
        || name.ends_with("_test.py")
        || name.contains(".spec.")
}

fn is_comment_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with('*')
        || trimmed.starts_with("/*")
}

/// Removed assertions or `mode: sum` in a test diff. Comments are ignored.
/// A line that is removed and added again in the same file is treated as a move.
pub fn weakened_assertions(diff: &str) -> Vec<String> {
    let mut current = String::new();
    let mut added: Vec<(String, String)> = Vec::new();
    let mut removed: Vec<(String, String)> = Vec::new();
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current = path.to_string();
            continue;
        }
        if line.starts_with("+++ ")
            || line.starts_with("--- ")
            || line.starts_with("@@")
            || line.starts_with("diff ")
        {
            continue;
        }
        if !is_test_path(&current) {
            continue;
        }
        if let Some(body) = line.strip_prefix('+') {
            added.push((current.clone(), body.to_string()));
        } else if let Some(body) = line.strip_prefix('-') {
            removed.push((current.clone(), body.to_string()));
        }
    }
    let mut hits = Vec::new();
    for (path, body) in &removed {
        let code = code_portion(body);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        let moved = added
            .iter()
            .any(|(other, added_body)| other == path && code_portion(added_body).trim() == trimmed);
        if moved {
            continue;
        }
        if deletes_assert(trimmed) {
            hits.push(format!(
                "{path} removes an assertion ({}); set ENEDI_CHANGE_TESTING to a sentence if this is intentional",
                trimmed.chars().take(80).collect::<String>()
            ));
        } else if deletes_mode_sum(trimmed) {
            hits.push(format!(
                "{path} removes mode: sum; set ENEDI_CHANGE_TESTING to a sentence if this is intentional"
            ));
        }
    }
    hits
}

fn code_portion(line: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut in_string: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(quote) = in_string {
            out.push(ch);
            if ch == quote && !escaped(&chars, i) {
                in_string = None;
            }
            i += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_string = Some(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if ch == '#' {
            break;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn escaped(chars: &[char], index: usize) -> bool {
    let mut slashes = 0;
    let mut cursor = index;
    while cursor > 0 && chars[cursor - 1] == '\\' {
        slashes += 1;
        cursor -= 1;
    }
    slashes % 2 == 1
}

fn deletes_assert(code: &str) -> bool {
    if code.contains("assert_eq") || code.contains("assertEqual") || code.contains("self.assert") {
        return true;
    }
    if code.contains("assert!") || code.contains("assert(") {
        return true;
    }
    code.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .any(|word| word == "assert")
}

fn deletes_mode_sum(code: &str) -> bool {
    let compact = code.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.contains("mode: sum")
        || compact.contains("\"mode\": \"sum\"")
        || compact.contains("'mode': 'sum'")
}

#[cfg(test)]
mod tests {
    use super::{accidental_debug, weakened_assertions};

    #[test]
    fn dbg_outside_tests_is_flagged() {
        let debug_macro = format!("{}{}", "dbg", "!(");
        let text = format!("fn main() {{\n    {debug_macro}value);\n}}\n");
        let hits = accidental_debug("core/src/executor.rs", &text);
        assert!(hits.iter().any(|hit| hit.contains("debug macro")));
        let allowed = accidental_debug("core/tests/campaign_command.rs", &text);
        assert!(allowed.is_empty());
        let cfg = format!("#[cfg(test)]\nmod tests {{\n    fn t() {{ {debug_macro}1); }}\n}}\n");
        assert!(accidental_debug("core/src/lib.rs", &cfg).is_empty());
        let logs = format!("{}(token)", super::needle("console", ".log"));
        assert!(accidental_debug("e2e/vendor/axe.min.js", &logs).is_empty());
        assert_eq!(accidental_debug("site/axe.min.js", &logs).len(), 1);
        assert_eq!(accidental_debug("e2e/vendor/page.js", &logs).len(), 1);
    }

    #[test]
    fn removed_assert_in_a_test_is_flagged_and_a_comment_is_not() {
        let diff = "\
--- a/engine/tests/test_play.py
+++ b/engine/tests/test_play.py
@@ -1,2 +1,1 @@
-        self.assertEqual(left, right)
+        left
-        # self.assertEqual(left, right)
";
        let hits = weakened_assertions(diff);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("assert"));
    }

    #[test]
    fn removed_mode_sum_is_flagged() {
        let diff = "\
+++ b/engine/tests/fixtures/search.yaml
@@ -1 +0,0 @@
-mode: sum
";
        let hits = weakened_assertions(diff);
        assert_eq!(hits.len(), 1);
    }
}
