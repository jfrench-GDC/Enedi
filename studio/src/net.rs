//! What differs between the desktop app and the browser build: running work off
//! the frame, and speaking HTTP to the table.
//!
//! On the desktop the table is a local process reached over a socket from a
//! worker thread. In the browser the table is the server that sent the page:
//! requests go through `fetch` to the same origin, and the browser keeps the
//! table's cookies (token, seat, GM).

/// The browser build: the table that served the page is the live table, and the
/// host's files are reached through that table's host endpoints.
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
pub async fn fetch(
    method: &str,
    path: &str,
    body: Option<(&str, &[u8])>,
) -> Result<(u16, String), String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let init = web_sys::RequestInit::new();
    init.set_method(method);
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let headers = web_sys::Headers::new().map_err(js_error)?;
    headers
        .set("Accept", "application/json")
        .map_err(js_error)?;
    if let Some((mime, data)) = body {
        headers.set("Content-Type", mime).map_err(js_error)?;
        init.set_body(&js_sys::Uint8Array::from(data).into());
    }
    init.set_headers(&headers.into());
    let request = web_sys::Request::new_with_str_and_init(path, &init).map_err(js_error)?;
    let window = web_sys::window().ok_or("No browser window.")?;
    let reply = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| UNREACHABLE.to_string())?;
    let reply: web_sys::Response = reply.dyn_into().map_err(js_error)?;
    let text = JsFuture::from(reply.text().map_err(js_error)?)
        .await
        .map_err(|_| UNREACHABLE.to_string())?;
    Ok((reply.status(), text.as_string().unwrap_or_default()))
}

/// What the browser says when the table that served the page has gone away.
pub const UNREACHABLE: &str = "Can't reach the table. The host may have stopped it.";

/// A blocking request from the page: `(status, body)`. Platform calls and the
/// host's authoring tools are blocking on the desktop too; the browser has no
/// threads to put them on, so this is a synchronous `XMLHttpRequest`.
#[cfg(target_arch = "wasm32")]
pub fn fetch_blocking(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<(u16, String), String> {
    let xhr = web_sys::XmlHttpRequest::new().map_err(js_error)?;
    xhr.open_with_async(method, url, false).map_err(js_error)?;
    for (name, value) in headers {
        xhr.set_request_header(name, value).map_err(js_error)?;
    }
    xhr.send_with_opt_u8_array(body)
        .map_err(|_| UNREACHABLE.to_string())?;
    let status = xhr.status().map_err(js_error)?;
    if status == 0 {
        return Err(UNREACHABLE.into());
    }
    Ok((
        status,
        xhr.response_text().map_err(js_error)?.unwrap_or_default(),
    ))
}

/// A JSON request to one of the table's host endpoints. Errors carry the table's own words.
#[cfg(target_arch = "wasm32")]
pub fn table_json<T: serde::de::DeserializeOwned>(
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
) -> Result<T, String> {
    let payload = body.map(|body| body.to_string());
    let headers: &[(&str, &str)] = if payload.is_some() {
        &[
            ("Accept", "application/json"),
            ("Content-Type", "application/json"),
        ]
    } else {
        &[("Accept", "application/json")]
    };
    let (status, text) =
        fetch_blocking(method, path, headers, payload.as_deref().map(str::as_bytes))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| format!("The table sent an unreadable reply ({status})."))?;
    if !(200..300).contains(&status) {
        return Err(value
            .get("error")
            .and_then(|error| error.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("The table refused that ({status}).")));
    }
    serde_json::from_value(value).map_err(|err| err.to_string())
}

/// The page's `localStorage`: only the Enedi session and Studio's plain settings live here.
#[cfg(target_arch = "wasm32")]
pub fn stored(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

#[cfg(target_arch = "wasm32")]
pub fn store(key: &str, value: Option<&str>) -> Result<(), String> {
    let storage = web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .ok_or("This browser keeps no local storage for the page.")?;
    match value {
        Some(value) => storage.set_item(key, value),
        None => storage.remove_item(key),
    }
    .map_err(js_error)
}

/// The page's `sessionStorage`: command ids that must survive a reload of this tab.
#[cfg(target_arch = "wasm32")]
pub fn session_stored(key: &str) -> Option<String> {
    web_sys::window()?
        .session_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

#[cfg(target_arch = "wasm32")]
pub fn session_store(key: &str, value: Option<&str>) -> Result<(), String> {
    let storage = web_sys::window()
        .and_then(|window| window.session_storage().ok().flatten())
        .ok_or("This browser keeps no session storage for the page.")?;
    match value {
        Some(value) => storage.set_item(key, value),
        None => storage.remove_item(key),
    }
    .map_err(js_error)
}

/// Leave this page for another table's address.
#[cfg(target_arch = "wasm32")]
pub fn go_to(url: &str) -> Result<(), String> {
    web_sys::window()
        .ok_or("No browser window.")?
        .location()
        .assign(url)
        .map_err(js_error)
}

/// Party tables that share one invite clear `dm_gm` on `/play`; switching the
/// scenario then needs the GM desk. Studio stashes the pick and opens `/gm`.
#[cfg(target_arch = "wasm32")]
const PENDING_SWITCH: &str = "enedi.pending_table_switch";

#[cfg(target_arch = "wasm32")]
pub fn needs_gm_desk(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    (lower.contains("/gm") && lower.contains("change"))
        || lower.contains("open the gm desk")
        || lower.contains("open /gm")
}

#[cfg(target_arch = "wasm32")]
pub fn stash_pending_switch(file: &str, scenario_id: &str, fresh: bool) -> Result<(), String> {
    store(
        PENDING_SWITCH,
        Some(&format!("{file}\n{scenario_id}\n{fresh}")),
    )
}

#[cfg(target_arch = "wasm32")]
pub fn take_pending_switch() -> Option<(String, String, bool)> {
    let raw = stored(PENDING_SWITCH)?;
    let _ = store(PENDING_SWITCH, None);
    let mut lines = raw.lines();
    let file = lines.next()?.to_string();
    let id = lines.next()?.to_string();
    let fresh = lines.next()? == "true";
    if file.is_empty() || id.is_empty() {
        return None;
    }
    Some((file, id, fresh))
}

/// Open an https link in a new browser tab.
#[cfg(target_arch = "wasm32")]
pub fn open_tab(url: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or("No browser window.")?;
    window
        .open_with_url_and_target(url, "_blank")
        .map_err(js_error)?;
    Ok(())
}

/// Hand the browser a text file to save.
#[cfg(target_arch = "wasm32")]
pub fn download(name: &str, text: &str) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or("No browser window.")?;
    let parts = js_sys::Array::of1(&text.into());
    let blob = web_sys::Blob::new_with_str_sequence(&parts).map_err(js_error)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js_error)?;
    let link: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(js_error)?
        .dyn_into()
        .map_err(|_| "The browser could not save the file.")?;
    link.set_href(&url);
    link.set_download(name);
    link.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

/// An address for bytes the page already holds. It lasts as long as the page.
#[cfg(target_arch = "wasm32")]
pub fn object_url(bytes: &[u8]) -> Result<String, String> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence(&parts).map_err(js_error)?;
    web_sys::Url::create_object_url_with_blob(&blob).map_err(js_error)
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
