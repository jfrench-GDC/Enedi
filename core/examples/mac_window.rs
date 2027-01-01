//! Opens the finished Mac app and asks macOS whether its window is there.
//!
//!   mac_window <Enedi.app>
//!
//! The Windows job asks for its window with PowerShell. This looks for an ordinary window
//! on the screen that belongs to the started app, and that the app then stays open.

#[cfg(target_os = "macos")]
mod screen {
    use std::ffi::{c_long, c_void};

    type Ref = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: Ref) -> c_long;
        fn CFArrayGetValueAtIndex(array: Ref, index: c_long) -> Ref;
        fn CFDictionaryGetValue(from: Ref, key: Ref) -> Ref;
        fn CFNumberGetValue(number: Ref, kind: c_long, into: *mut i32) -> u8;
        fn CFRelease(what: Ref);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGWindowOwnerPID: Ref;
        static kCGWindowLayer: Ref;
        fn CGWindowListCopyWindowInfo(option: u32, beside: u32) -> Ref;
    }
    const ON_SCREEN_ONLY: u32 = 1;
    const SIGNED_32: c_long = 3;

    /// SAFETY: `window` must be a live dictionary of the window list.
    unsafe fn number(window: Ref, key: Ref) -> Option<i32> {
        let value = CFDictionaryGetValue(window, key);
        let mut read = 0;
        (!value.is_null() && CFNumberGetValue(value, SIGNED_32, &mut read) != 0).then_some(read)
    }

    /// How many ordinary windows this process shows. Menus and the Dock sit on other layers.
    pub fn windows_of(process: u32) -> usize {
        // SAFETY: the list is checked for null, read only within its length, and released once.
        unsafe {
            let list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY, 0);
            if list.is_null() {
                return 0;
            }
            let found = (0..CFArrayGetCount(list))
                .map(|at| CFArrayGetValueAtIndex(list, at))
                .filter(|window| {
                    number(*window, kCGWindowOwnerPID) == i32::try_from(process).ok()
                        && number(*window, kCGWindowLayer) == Some(0)
                })
                .count();
            CFRelease(list);
            found
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    use std::time::Duration;
    let app = std::env::args().nth(1).expect("name the installed app");
    let program = std::path::Path::new(&app).join("Contents/MacOS/Enedi");
    let mut app = std::process::Command::new(program).spawn().unwrap();
    let mut shown = 0;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(end) = app.try_wait().unwrap() {
            panic!("Enedi closed by itself: {end}");
        }
        shown = screen::windows_of(app.id());
        if shown > 0 {
            break;
        }
    }
    std::thread::sleep(Duration::from_secs(5));
    let ended = app.try_wait().unwrap();
    let _ = app.kill();
    let _ = app.wait();
    assert!(ended.is_none(), "Enedi closed soon after it opened");
    assert!(shown > 0, "no window of Enedi opened in a minute");
    println!("Enedi opened its window and stayed open");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("mac_window runs only on macOS");
    std::process::exit(2);
}
