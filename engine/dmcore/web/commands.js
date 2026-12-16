/* Command identity for the player and GM desks.

The browser mints an id when a play or GM command is sent, and reuses that
id if the same request is retried before the server answers. A delivered
response, including a rules refusal, closes the id. A dropped connection
or a 5xx keeps it, so the retry is the same command.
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

  function read() {
    try {
      return JSON.parse(global.sessionStorage.getItem(KEY) || "null");
    } catch (_) {
      return null;
    }
  }

  function stamp(path, body) {
    if (!tracked(path, body)) return body;
    if (typeof body.command_id === "string" && body.command_id) return body;
    const mark = fingerprint(path, body);
    const pending = read();
    const command_id = pending && pending.fingerprint === mark && pending.command_id
      ? pending.command_id
      : mint();
    try {
      global.sessionStorage.setItem(KEY, JSON.stringify({ fingerprint: mark, command_id: command_id }));
    } catch (_) { /* a private window can still send a fresh id */ }
    const copy = {};
    Object.keys(body).forEach((key) => { copy[key] = body[key]; });
    copy.command_id = command_id;
    return copy;
  }

  function settle(path, body) {
    if (!tracked(path, body)) return;
    const pending = read();
    if (!pending || pending.fingerprint !== fingerprint(path, body)) return;
    try { global.sessionStorage.removeItem(KEY); } catch (_) { /* ignore */ }
  }

  global.DMCommands = { stamp: stamp, settle: settle, fingerprint: fingerprint };
})(window);
