//! What differs between the desktop app and the browser build: running work off
//! the frame, and speaking HTTP to the table.
//!
//! On the desktop the table is a local process reached over a socket from a
//! worker thread. In the browser the table is the server that sent the page:
//! requests go through `fetch` to the same origin, and the browser keeps the
//! table's cookies (token, seat, GM).

/// The browser build: Studio is one table's page, with no local files or other tables to go to.
pub const IN_BROWSER: bool = cfg!(target_arch = "wasm32");

/// Run `job` off the frame: a thread on the desktop. The browser has no threads,
/// so it runs in place (browser-only work is async and goes through [`spawn`]).
pub fn background<F: FnOnce() + Send + 'static>(job: F) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(job);
    #[cfg(target_arch = "wasm32")]
    job();
}

/// Drive an async task: on its own thread on the desktop, as a browser task on the web.
#[cfg(target_arch = "wasm32")]
pub fn spawn<F: std::future::Future<Output = ()> + 'static>(task: F) {
    wasm_bindgen_futures::spawn_local(task);
}

/// Poll a future to completion on this thread. Desktop requests are blocking
/// calls inside `async fn`s, so they finish on the first poll.
#[cfg(not(target_arch = "wasm32"))]
pub fn block_on<F: std::future::Future>(task: F) -> F::Output {
    let mut task = std::pin::pin!(task);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(out) = task.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

/// A same-origin request from the page: `(status, body)`.
#[cfg(target_arch = "wasm32")]
pub async fn fetch(method: &str, path: &str, body: Option<(&str, &[u8])>) -> Result<(u16, String), String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let init = web_sys::RequestInit::new();
    init.set_method(method);
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let headers = web_sys::Headers::new().map_err(js_error)?;
    headers.set("Accept", "application/json").map_err(js_error)?;
    if let Some((mime, data)) = body {
        headers.set("Content-Type", mime).map_err(js_error)?;
        init.set_body(&js_sys::Uint8Array::from(data).into());
    }
    init.set_headers(&headers.into());
    let request = web_sys::Request::new_with_str_and_init(path, &init).map_err(js_error)?;
    let window = web_sys::window().ok_or("No browser window.")?;
    let reply = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|err| format!("The table did not answer: {}", js_error(err)))?;
    let reply: web_sys::Response = reply.dyn_into().map_err(js_error)?;
    let text = JsFuture::from(reply.text().map_err(js_error)?)
        .await
        .map_err(|err| format!("The table closed the reply: {}", js_error(err)))?;
    Ok((reply.status(), text.as_string().unwrap_or_default()))
}

#[cfg(target_arch = "wasm32")]
fn js_error(value: wasm_bindgen::JsValue) -> String {
    value.as_string().unwrap_or_else(|| format!("{value:?}"))
}

/// A query parameter of the page's address (`?k=…`).
#[cfg(target_arch = "wasm32")]
pub fn page_param(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    search.trim_start_matches('?').split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| value.to_string())
    })
}

/// The page's path (`/play`, `/gm`, …).
#[cfg(target_arch = "wasm32")]
pub fn page_path() -> String {
    web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default()
}
