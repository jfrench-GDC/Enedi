//! A "no" from the table. It ends the test, unless the test expected it.

use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use serde_json::Value;

thread_local! {
    static EXPECTED: Cell<u32> = const { Cell::new(0) };
}

/// What the table said, and the whole reply when there was one.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub why: String,
    pub said: Value,
}

pub fn refuse(why: impl Into<String>, said: Value) -> ! {
    let refusal = Refusal {
        why: why.into(),
        said,
    };
    if EXPECTED.get() > 0 {
        // Nothing is printed for a refusal that a test waits for.
        resume_unwind(Box::new(refusal))
    }
    panic!("refused: {}", refusal.why)
}

/// Do something that has to be refused. Any other failure stays a failure.
pub fn refusal<T>(act: impl FnOnce() -> T) -> Refusal {
    EXPECTED.set(EXPECTED.get() + 1);
    let ended = catch_unwind(AssertUnwindSafe(act));
    EXPECTED.set(EXPECTED.get() - 1);
    match ended {
        Ok(_) => panic!("this had to be refused"),
        Err(why) => match why.downcast::<Refusal>() {
            Ok(refusal) => *refusal,
            Err(other) => resume_unwind(other),
        },
    }
}

/// The words of a refusal that has to come.
pub fn denied<T>(act: impl FnOnce() -> T) -> String {
    refusal(act).why
}
