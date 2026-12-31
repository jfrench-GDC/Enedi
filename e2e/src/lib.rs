//! Real browsers for the tests: Chromium, Firefox and WebKit, each driven by its own WebDriver program.
//!
//! Every page talks to its table through a small server in the test, which notes each request and can lose one on
//! the way. That works the same in all three browsers.

mod driver;
mod page;
mod relay;
mod table;

pub use driver::Kind;
pub use page::{keys, Page, Query};
pub use relay::{Exchange, Relay};
pub use table::{built_studio, root, scratch, Scratch, Table};

use std::time::{Duration, Instant};

/// Asks again and again until there is an answer, or says what never came.
pub fn until<T>(seconds: u64, what: &str, mut ask: impl FnMut() -> Option<T>) -> T {
    let late = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(found) = ask() {
            return found;
        }
        assert!(Instant::now() < late, "after {seconds} seconds: {what}");
        pause(100);
    }
}

pub fn pause(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

/// Runs each named test in Chromium, Firefox and WebKit, as `chromium::name`, `firefox::name` and `webkit::name`.
#[macro_export]
macro_rules! in_every_browser {
    ($($name:ident),+ $(,)?) => {
        mod chromium {
            $(#[test] fn $name() { super::$name($crate::Kind::Chromium); })+
        }
        mod firefox {
            $(#[test] fn $name() { super::$name($crate::Kind::Firefox); })+
        }
        mod webkit {
            $(#[test] fn $name() { super::$name($crate::Kind::Webkit); })+
        }
    };
}
