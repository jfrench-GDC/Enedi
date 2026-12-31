//! Copy the content that `packaging/content-allowlist.txt` lets into the app.

use std::path::Path;

pub fn allowed(path: &str, rules: &str) -> bool {
    let rules = rules.lines().map(str::trim);
    rules
        .filter(|rule| !rule.is_empty() && !rule.starts_with('#'))
        .any(|rule| match rule.strip_suffix("**") {
            Some(folder) => path.starts_with(folder),
            None => path == rule,
        })
}

/// Copy a folder, taking only the files whose path in it is wanted.
pub fn copy(from: &Path, to: &Path, wanted: &dyn Fn(&str) -> bool) -> usize {
    let mut copied = 0;
    let mut folders = vec![from.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let within = path.strip_prefix(from).unwrap();
            if wanted(&within.to_string_lossy().replace('\\', "/")) {
                let to = to.join(within);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::copy(&path, to).unwrap();
                copied += 1;
            }
        }
    }
    copied
}

/// The shipped games and rulebooks. A listed file that is gone stops the package.
pub fn shipped(to: &Path) -> usize {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine");
    let rules = include_str!("../../../packaging/content-allowlist.txt");
    for rule in rules.lines().map(str::trim) {
        let named = !rule.is_empty() && !rule.starts_with('#') && !rule.contains('*');
        assert!(!named || engine.join(rule).is_file(), "{rule} is gone");
    }
    copy(&engine, to, &|path| allowed(path, rules))
}
