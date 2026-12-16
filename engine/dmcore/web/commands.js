/* Command identity for the player and GM desks.

The browser mints an id when a play or GM command is sent, and reuses that
id if the same request is retried before the server answers. Several
commands can be outstanding at once: a dropped response followed by another
command keeps the first id. A delivered response, including a rules refusal,
closes that one id. A dropped connection or a 5xx keeps it.
*/
(function (global) {
  const KEY = "dm-pending-command";
  const GM_OPS = { end_turn: true, procedure_answer: true, procedure_cancel: true };

  function mint() {
    if (global.crypto && typeof global.crypto.randomUUID === "function") {
      return global.crypto.randomUUID();
    }
    return "cmd-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2);
  }

  function tracked(path, body) {
    if (!body || typeof body !== "object" || Array.isArray(body)) return false;
    if (path === "/api/act") return true;
    return path === "/api/gm/act" && !!GM_OPS[body.op];
  }

  function fingerprint(path, body) {
    const copy = {};
    Object.keys(body).sort().forEach((key) => {
      if (key !== "command_id") copy[key] = body[key];
    });
    return path + "\n" + JSON.stringify(copy);
  }

  function readMap() {
    let raw = null;
    try {
      raw = JSON.parse(global.sessionStorage.getItem(KEY) || "null");
    } catch (_) {
      raw = null;
    }
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
    if (typeof raw.fingerprint === "string" && typeof raw.command_id === "string") {
      return raw.command_id ? { [raw.fingerprint]: raw.command_id } : {};
    }
    const pending = {};
    Object.keys(raw).forEach((key) => {
      if (typeof raw[key] === "string" && raw[key]) pending[key] = raw[key];
    });
    return pending;
  }

  function writeMap(pending) {
    try {
      const keys = Object.keys(pending);
      if (!keys.length) global.sessionStorage.removeItem(KEY);
      else global.sessionStorage.setItem(KEY, JSON.stringify(pending));
    } catch (_) { /* a private window can still send a fresh id */ }
  }

  function stamp(path, body) {
    if (!tracked(path, body)) return body;
    if (typeof body.command_id === "string" && body.command_id) return body;
    const mark = fingerprint(path, body);
    const pending = readMap();
    const command_id = pending[mark] || mint();
    pending[mark] = command_id;
    writeMap(pending);
    const copy = {};
    Object.keys(body).forEach((key) => { copy[key] = body[key]; });
    copy.command_id = command_id;
    return copy;
  }

  function settle(path, body) {
    if (!tracked(path, body)) return;
    const mark = fingerprint(path, body);
    const pending = readMap();
    if (!Object.prototype.hasOwnProperty.call(pending, mark)) return;
    delete pending[mark];
    writeMap(pending);
  }

  global.DMCommands = { stamp: stamp, settle: settle, fingerprint: fingerprint };
})(window);
