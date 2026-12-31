//! A Python that notes who called it. Nothing in the app should. It is a shell
//! script, so the tests that lay it do not run on Windows.

use std::path::{Path, PathBuf};

pub struct Trap {
    folder: PathBuf,
    called: PathBuf,
}

impl Trap {
    pub fn in_folder(folder: &Path) -> Trap {
        let trap = Trap {
            folder: folder.join("trap"),
            called: folder.join("python-was-called"),
        };
        std::fs::create_dir(&trap.folder).expect("a folder");
        let text = format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n",
            trap.called.display()
        );
        for name in ["python", "python3"] {
            let file = trap.folder.join(name);
            std::fs::write(&file, &text).expect("the trap");
            may_run(&file);
        }
        trap
    }

    /// What a program needs so that any call for Python lands here.
    pub fn settings(&self) -> [(String, String); 2] {
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let python = path(&self.folder.join("python3"));
        [
            ("PATH".into(), path(&self.folder)),
            ("DM_PYTHON".into(), python),
        ]
    }

    pub fn was_never_called(&self) {
        let called = std::fs::read_to_string(&self.called);
        assert!(
            called.is_err(),
            "Python was called: {}",
            called.unwrap_or_default()
        );
    }

    /// Call it once, so that a trap which cannot spring is not taken for silence.
    pub fn springs(&self) {
        let done = std::process::Command::new(self.folder.join("python3"))
            .arg("hello")
            .status();
        assert!(!done.expect("the trap").success());
        assert_eq!(
            std::fs::read_to_string(&self.called).expect("its note"),
            "hello\n"
        );
        std::fs::remove_file(&self.called).expect("its note");
    }
}

#[cfg(unix)]
fn may_run(file: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(file, PermissionsExt::from_mode(0o755)).expect("the trap");
}

#[cfg(not(unix))]
fn may_run(_: &Path) {}
