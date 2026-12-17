//! Check lines and the process exit.
//!
//! A required check that was not run is a failure. An advisory check may be
//! skipped and still leave a zero exit. The summary never says passed when a
//! required check was skipped.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ok,
    Fail,
    Advisory,
    Warn,
    Note,
}

struct Line {
    kind: Kind,
    check: String,
    detail: String,
}

pub struct Report {
    lines: Vec<Line>,
}

impl Report {
    pub fn new() -> Self {
        Self { lines: Vec::new() }
    }

    pub fn ok(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Ok, check, detail);
    }

    pub fn fail(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Fail, check, detail);
    }

    /// A required check did not run. This fails the process.
    pub fn skip(&mut self, check: &str, detail: impl Into<String>) {
        self.fail(check, detail);
    }

    /// A check that is allowed to be absent. It does not fail the process.
    pub fn advisory(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Advisory, check, detail);
    }

    pub fn warn(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Warn, check, detail);
    }

    pub fn note(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Note, check, detail);
    }

    fn push(&mut self, kind: Kind, check: &str, detail: impl Into<String>) {
        self.lines.push(Line {
            kind,
            check: check.to_string(),
            detail: detail.into(),
        });
    }

    pub fn finish(self) -> i32 {
        let mut failed = false;
        let mut advisory = false;
        for line in &self.lines {
            let label = match line.kind {
                Kind::Ok => "ok",
                Kind::Fail => "fail",
                Kind::Advisory => "advisory",
                Kind::Warn => "warn",
                Kind::Note => "note",
            };
            if line.detail.is_empty() {
                println!("{label}\t{}", line.check);
            } else {
                println!("{label}\t{}\t{}", line.check, line.detail);
            }
            if line.kind == Kind::Fail {
                failed = true;
            }
            if line.kind == Kind::Advisory {
                advisory = true;
            }
        }
        if failed {
            println!("enedi-check: failed");
            1
        } else if advisory {
            println!("enedi-check: completed with advisory skips");
            0
        } else {
            println!("enedi-check: passed");
            0
        }
    }
}
