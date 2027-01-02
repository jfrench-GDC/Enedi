//! A page in a browser, with the ways a person finds and presses things on it.

use crate::driver::{Driver, Kind};
use crate::relay::{Exchange, Relay};
use crate::{pause, until};
use base64::Engine as _;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Finds controls the way assistive technology does. Studio draws on a canvas and mirrors its controls into the page.
const FIND: &str = r#"
const plain = (text) => (text || '').replace(/\s+/g, ' ').trim();
const ROLES = { button: 'button', a: 'link', textarea: 'textbox', li: 'listitem', dialog: 'dialog' };
const FIELDS = { checkbox: 'checkbox', radio: 'radio', button: 'button', submit: 'button', reset: 'button' };
const role = (el) => {
  const tag = el.localName;
  if (el.hasAttribute('role')) return el.getAttribute('role');
  if (tag === 'a' && !el.hasAttribute('href')) return '';
  if (tag === 'input') return FIELDS[el.type] || 'textbox';
  return ROLES[tag] || (el.isContentEditable ? 'textbox' : '');
};
const label = (el) => {
  const by = el.getAttribute('aria-labelledby');
  if (by) return plain(by.split(/\s+/).map((id) => document.getElementById(id)?.textContent).join(' '));
  if (el.hasAttribute('aria-label')) return plain(el.getAttribute('aria-label'));
  if (el.labels?.length) return plain([...el.labels].map((l) => l.textContent).join(' '));
  if (['input', 'textarea'].includes(el.localName)) return plain(el.placeholder || el.title);
  const words = [...el.childNodes].map((n) => (n.nodeType === 3 ? n.data : n.localName === 'img' ? n.alt : n.nodeType === 1 ? label(n) : ''));
  return plain(words.join(' ')) || plain(el.title);
};
const heard = (el) => {
  if (el.closest('[aria-hidden="true"]')) return false;
  const style = getComputedStyle(el);
  return style.visibility !== 'hidden' && el.getClientRects !== undefined && !gone(el);
};
const gone = (el) => {
  for (let at = el; at; at = at.parentElement) if (getComputedStyle(at).display === 'none') return true;
  return false;
};
const fits = (q, text) => q.like ? new RegExp(q.like).test(text) : q.exact ? text === q.name : text.toLowerCase().includes(q.name.toLowerCase());
const find = (q) => {
  let all = [...document.querySelectorAll(q.css || '*')];
  if (q.role) all = all.filter((el) => role(el) === q.role && heard(el));
  if (q.name != null || q.like) all = all.filter((el) => fits(q, label(el)));
  if (q.words) {
    const said = new RegExp(q.words);
    const says = (el) => said.test(plain(el.textContent));
    all = all.filter((el) => !['script', 'style', 'html', 'head', 'title'].includes(el.localName) && says(el) && ![...el.children].some(says));
  }
  return q.nth == null ? all : all.slice(q.nth, q.nth + 1);
};
const box = (el) => { const b = el.getBoundingClientRect(); return [b.x, b.y, b.width, b.height]; };
"#;

/// Which controls to look for. The first one is used where one is needed.
#[derive(Debug, Clone)]
pub struct Query(Value);

impl Query {
    pub fn css(css: &str) -> Self {
        Query(json!({ "css": css }))
    }

    /// A control with this role and exactly this name.
    pub fn role(role: &str, name: &str) -> Self {
        Query(json!({ "role": role, "name": name, "exact": true }))
    }

    /// A control with this role whose name matches a pattern, in JavaScript's own form.
    pub fn role_like(role: &str, pattern: &str) -> Self {
        Query(json!({ "role": role, "like": pattern }))
    }

    pub fn button(name: &str) -> Self {
        Self::role("button", name)
    }

    pub fn field(name: &str) -> Self {
        Self::role("textbox", name)
    }

    /// Words on the page that match a pattern.
    pub fn words(pattern: &str) -> Self {
        Query(json!({ "words": pattern }))
    }

    /// Only those that also fit this selector.
    pub fn and_css(mut self, css: &str) -> Self {
        self.0["css"] = json!(css);
        self
    }

    pub fn nth(mut self, nth: usize) -> Self {
        self.0["nth"] = json!(nth);
        self
    }
}

pub struct Page {
    driver: Driver,
    pub relay: Relay,
}

impl Page {
    pub fn open(kind: Kind, relay: Relay, width: u32, height: u32) -> Self {
        let page = Page {
            // Only Studio, at a table, draws with WebGL.
            driver: Driver::start(kind, relay.plays_a_table()),
            relay,
        };
        page.resize(width, height);
        page
    }

    pub fn kind(&self) -> Kind {
        self.driver.kind()
    }

    /// Sizes the page itself, whatever the browser puts around it.
    pub fn resize(&self, width: u32, height: u32) {
        if self.kind() == Kind::Chromium {
            // A window stops at 500 pixels, and a phone is narrower.
            let size = json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false });
            let command = json!({ "cmd": "Emulation.setDeviceMetricsOverride", "params": size });
            self.driver.post("/goog/cdp/execute", command);
        } else if self.kind() == Kind::Firefox {
            self.driver
                .post("/moz/context", json!({ "context": "chrome" }));
            let script = "const { style } = window.gBrowser.selectedBrowser;
                          for (const [side, size] of [['width', arguments[0]], ['height', arguments[1]]]) {
                            for (const name of [side, `min-${side}`, `max-${side}`]) style.setProperty(name, `${size}px`);
                          }";
            let sized = json!({ "script": script, "args": [width, height] });
            self.driver.post("/execute/sync", sized);
            self.driver
                .post("/moz/context", json!({ "context": "content" }));
            until(5, "Firefox would not take this size", || {
                (self.size() == (width, height)).then_some(())
            });
        } else {
            let (mut w, mut h) = (width, height);
            for _ in 0..4 {
                let before = self.size();
                if before == (width, height) {
                    return;
                }
                self.driver.post(
                    "/window/rect",
                    json!({ "x": 0, "y": 0, "width": w, "height": h }),
                );
                // A busy machine resizes the page late. Correcting from the
                // old size would overshoot.
                let asked = Instant::now();
                pause(150);
                while self.size() == before && asked.elapsed() < Duration::from_secs(3) {
                    pause(50);
                }
                let (iw, ih) = self.size();
                if (iw, ih) == (width, height) {
                    return;
                }
                w = w.saturating_add_signed(width as i32 - iw as i32);
                h = h.saturating_add_signed(height as i32 - ih as i32);
            }
        }
        assert_eq!(
            self.size(),
            (width, height),
            "{:?} would not take this size",
            self.kind()
        );
    }

    fn size(&self) -> (u32, u32) {
        let size = self.eval("return [innerWidth, innerHeight]", json!([]));
        let side = |i: usize| size[i].as_f64().unwrap_or(0.0).round() as u32;
        (side(0), side(1))
    }

    pub fn goto(&self, path: &str) {
        self.driver
            .post("/url", json!({ "url": self.relay.url(path) }));
    }

    pub fn reload(&self) {
        self.driver.post("/refresh", json!({}));
    }

    /// Runs a script in the page. `arguments[0]` and on are the arguments, and `find` is there to look for controls.
    pub fn eval(&self, script: &str, args: Value) -> Value {
        self.driver.post(
            "/execute/sync",
            json!({ "script": format!("{FIND}{script}"), "args": args }),
        )
    }

    /// The same for a script that gives a promise.
    pub fn eval_later(&self, script: &str, args: Value) -> Value {
        let whole = format!(
            "{FIND}const done = arguments[arguments.length - 1]; const args = [...arguments];
             (async () => {{ {script} }})().then((v) => done({{ v }}), (e) => done({{ e: String(e) }}));"
        );
        let answer = self
            .driver
            .post("/execute/async", json!({ "script": whole, "args": args }));
        assert!(answer["e"].is_null(), "in the page: {}", answer["e"]);
        answer["v"].clone()
    }

    /// Asks the table from the page, with the page's own seat. Returns the status and the body.
    pub fn fetch(&self, method: &str, path: &str, body: Value) -> (u64, Value) {
        let got = self.eval_later(
            "const [method, path, sent] = args;
             const headers = { 'Content-Type': 'application/json' };
             const extra = method === 'GET' ? {} : { headers, body: JSON.stringify(sent) };
             const reply = await fetch(path, { method, credentials: 'same-origin', ...extra });
             return [reply.status, await reply.json().catch(() => null)];",
            json!([method, path, body]),
        );
        (got[0].as_u64().unwrap_or(0), got[1].clone())
    }

    pub fn count(&self, query: &Query) -> usize {
        let count = self.eval("return find(arguments[0]).length", json!([query.0]));
        count.as_u64().unwrap_or(0) as usize
    }

    pub fn has(&self, query: &Query) -> bool {
        self.count(query) > 0
    }

    pub fn wait(&self, seconds: u64, query: &Query) {
        let late = Instant::now() + Duration::from_secs(seconds);
        while !self.has(query) {
            assert!(
                Instant::now() < late,
                "{:?}: after {seconds} seconds there is no {query:?}. The page says:\n{}\nIts errors: {:?}",
                self.kind(),
                self.text().chars().take(1500).collect::<String>(),
                self.errors()
            );
            pause(100);
        }
    }

    pub fn wait_gone(&self, seconds: u64, query: &Query) {
        until(seconds, &format!("{query:?} is still there"), || {
            (!self.has(query)).then_some(())
        });
    }

    /// The words on the whole page.
    pub fn text(&self) -> String {
        let text = self.eval(
            "return document.body ? document.body.innerText : ''",
            json!([]),
        );
        text.as_str().unwrap_or("").to_string()
    }

    /// A field's value, or the words in a control.
    pub fn value(&self, query: &Query) -> Option<String> {
        let script = "const [el] = find(arguments[0]); return el ? plain(/^(input|textarea|select)$/.test(el.localName) ? el.value : el.textContent) : null";
        self.eval(script, json!([query.0]))
            .as_str()
            .map(String::from)
    }

    /// The names of every control with this role, in order.
    pub fn names(&self, role: &str) -> Vec<String> {
        let names = self.eval(
            "return find({ role: arguments[0] }).map(label)",
            json!([role]),
        );
        let names = names.as_array().cloned().unwrap_or_default();
        names
            .iter()
            .filter_map(|n| n.as_str().map(String::from))
            .collect()
    }

    /// Where a control is: left, top, width and height.
    pub fn place(&self, query: &Query) -> Option<[f64; 4]> {
        let place = self.eval(
            "const [el] = find(arguments[0]); return el ? box(el) : null",
            json!([query.0]),
        );
        let side = |i: usize| place[i].as_f64();
        Some([side(0)?, side(1)?, side(2)?, side(3)?])
    }

    pub fn enabled(&self, query: &Query) -> bool {
        let script = "const [el] = find(arguments[0]); return !!el && !el.disabled && el.getAttribute('aria-disabled') !== 'true'";
        self.eval(script, json!([query.0])) == json!(true)
    }

    /// Presses the mouse at a place on the page.
    pub fn click_at(&self, x: f64, y: f64) {
        let actions = json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "duration": 0, "origin": "viewport", "x": x.round() as i64, "y": y.round() as i64 },
                { "type": "pointerDown", "button": 0 },
                { "type": "pointerUp", "button": 0 },
            ],
        }]);
        self.driver.post("/actions", json!({ "actions": actions }));
    }

    /// Turns the mouse wheel at a point of the window.
    pub fn wheel_at(&self, x: f64, y: f64, down: f64) {
        let actions = json!([{
            "type": "wheel", "id": "wheel",
            "actions": [{
                "type": "scroll", "duration": 0, "origin": "viewport",
                "x": x.round() as i64, "y": y.round() as i64, "deltaX": 0, "deltaY": down.round() as i64,
            }],
        }]);
        self.driver.post("/actions", json!({ "actions": actions }));
    }

    /// Waits until a control is lit and has stopped moving, then presses it with the mouse.
    pub fn press(&self, query: &Query) {
        self.press_within(query, 15);
    }

    pub fn press_within(&self, query: &Query, seconds: u64) {
        self.wait(seconds, query);
        // The page may move under a control that was already in view, so each look scrolls again where it must.
        // Scrolling a control that already shows would part Studio's drawing from the controls that mirror it.
        let bring = || {
            self.eval(
                "const [el] = find(arguments[0]);
                 if (!el) return false;
                 const b = el.getBoundingClientRect(), x = b.x + b.width / 2, y = b.y + b.height / 2;
                 const shows = (at) => {
                   if (!at || at === document.documentElement) return x >= 0 && y >= 0 && x < innerWidth && y < innerHeight;
                   const c = at.getBoundingClientRect();
                   const cut = getComputedStyle(at).overflow !== 'visible';
                   return (!cut || (x >= c.left && x < c.right && y >= c.top && y < c.bottom)) && shows(at.parentElement);
                 };
                 if (shows(el.parentElement)) return true;
                 el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
                 return false;",
                json!([query.0]),
            )
        };
        // A control that no scrolling can show is pressed where it is, so this only counts a few tries.
        let mut tries = 0;
        let mut before = None;
        let [x, y, w, h] = until(
            seconds,
            &format!("{query:?} is greyed out or still moving"),
            || {
                let there = tries > 20 || bring() == true;
                tries += 1;
                let place = self.place(query).filter(|_| there && self.enabled(query));
                let still = place.is_some() && place == before;
                before = place;
                place.filter(|_| still)
            },
        );
        self.click_at(x + w / 2.0, y + h / 2.0);
    }

    /// Presses until what it opens is on the page. The page draws its own controls, so a press that lands while it
    /// redraws is lost. A person would press again, and so does this.
    pub fn press_for(&self, query: &Query, sign: &Query) {
        let late = Instant::now() + Duration::from_secs(45);
        while Instant::now() < late {
            if self.has(query) {
                self.press(query);
            }
            for _ in 0..50 {
                if self.has(sign) {
                    return;
                }
                pause(100);
            }
        }
        panic!("pressing {query:?} never showed {sign:?}");
    }

    /// Presses until the page posts to `path`, and returns what the table replied. Nothing is pressed again once a
    /// request has gone, so a refusal still shows.
    pub fn press_to_send(&self, query: &Query, path: &str) -> Exchange {
        let before = self.relay.sent(path).len();
        for _ in 0..4 {
            self.press(query);
            for _ in 0..60 {
                if self.relay.sent(path).len() > before {
                    return until(30, &format!("{path} got no reply"), || {
                        self.relay
                            .sent(path)
                            .get(before)
                            .filter(|e| e.done)
                            .cloned()
                    });
                }
                pause(100);
            }
        }
        panic!("pressing {query:?} never sent {path}");
    }

    pub fn focus(&self, query: &Query) {
        self.wait(15, query);
        self.eval(
            "const all = find(arguments[0]); all[0].focus()",
            json!([query.0]),
        );
    }

    /// Presses keys one after another, as a keyboard does. Use the names in `keys`.
    pub fn type_text(&self, text: &str) {
        let mut actions = Vec::new();
        for letter in text.chars() {
            actions.push(json!({ "type": "keyDown", "value": letter }));
            actions.push(json!({ "type": "keyUp", "value": letter }));
            actions.push(json!({ "type": "pause", "duration": 10 }));
        }
        self.keys(actions);
    }

    /// Holds the first key while the second is pressed.
    pub fn chord(&self, held: char, key: char) {
        self.keys(vec![
            json!({ "type": "keyDown", "value": held }),
            json!({ "type": "keyDown", "value": key }),
            json!({ "type": "keyUp", "value": key }),
            json!({ "type": "keyUp", "value": held }),
        ]);
    }

    /// Chooses everything in the field that has the focus.
    pub fn select_all(&self) {
        self.chord(
            if cfg!(target_os = "macos") {
                keys::META
            } else {
                keys::CONTROL
            },
            'a',
        );
    }

    fn keys(&self, actions: Vec<Value>) {
        let actions = json!([{ "type": "key", "id": "keyboard", "actions": actions }]);
        self.driver.post("/actions", json!({ "actions": actions }));
    }

    /// The picture on the screen: its width, its height, and red, green, blue and alpha for each pixel.
    pub fn screenshot(&self) -> (u32, u32, Vec<[u8; 4]>) {
        let shot = self.driver.get("/screenshot");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(shot.as_str().unwrap_or(""))
            .expect("a screenshot");
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut reader = decoder.read_info().expect("a PNG");
        let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut pixels).expect("a frame");
        let (all, _) = pixels[..info.buffer_size()].as_chunks::<4>();
        (info.width, info.height, all.to_vec())
    }

    /// Hands these files to the page the next time it asks a person to pick some: name, type and bytes.
    pub fn next_files(&self, files: &[(&str, &str, &[u8])]) {
        let engine = base64::engine::general_purpose::STANDARD;
        let files: Vec<Value> = files
            .iter()
            .map(|(name, kind, bytes)| json!({ "name": name, "type": kind, "data": engine.encode(bytes) }))
            .collect();
        self.eval("window.__test.files = arguments[0]", json!([files]));
    }

    /// The files the page has offered to save: name and text.
    pub fn downloads(&self) -> Vec<(String, String)> {
        let saved = self.eval("return window.__test.downloads", json!([]));
        let saved = saved.as_array().cloned().unwrap_or_default();
        let part = |v: &Value, key: &str| v[key].as_str().unwrap_or("").to_string();
        saved
            .iter()
            .map(|v| (part(v, "name"), part(v, "text")))
            .collect()
    }

    /// Crashes and errors since the page opened.
    pub fn errors(&self) -> Vec<String> {
        let errors = self.eval(
            "return window.__test ? window.__test.errors : []",
            json!([]),
        );
        let errors = errors.as_array().cloned().unwrap_or_default();
        errors
            .iter()
            .filter_map(|e| e.as_str().map(String::from))
            .collect()
    }
}

pub mod keys {
    pub const ENTER: char = '\u{E007}';
    pub const TAB: char = '\u{E004}';
    pub const ESCAPE: char = '\u{E00C}';
    pub const CONTROL: char = '\u{E009}';
    pub const META: char = '\u{E03D}';
}
