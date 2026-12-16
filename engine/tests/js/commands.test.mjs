// Outstanding play and GM commands each keep their own id.
// Run: node engine/tests/js/commands.test.mjs
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import assert from "node:assert/strict";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "../../dmcore/web/commands.js"), "utf8");

function browser() {
  const stored = new Map();
  let n = 0;
  const sessionStorage = {
    getItem: (key) => (stored.has(key) ? stored.get(key) : null),
    setItem: (key, value) => stored.set(key, String(value)),
    removeItem: (key) => stored.delete(key),
  };
  const window = {
    sessionStorage,
    crypto: { randomUUID: () => `cmd-${++n}` },
  };
  vm.runInNewContext(source, { window }, { filename: "commands.js" });
  return { DM: window.DMCommands, stored, window };
}

const play = { type: "kernel_action", action: "mark" };
const other = { type: "kernel_action", action: "spend" };
const answer = { op: "procedure_answer", decision: "decision-a", value: "Approve" };

const first = browser();
const stamped = first.DM.stamp("/api/act", play);
const retried = first.DM.stamp("/api/act", play);
assert.equal(stamped.command_id, "cmd-1");
assert.equal(retried.command_id, "cmd-1");
assert.equal(play.command_id, undefined);

const second = first.DM.stamp("/api/act", other);
assert.equal(second.command_id, "cmd-2");
assert.equal(first.DM.stamp("/api/act", play).command_id, "cmd-1");
assert.equal(first.DM.stamp("/api/act", other).command_id, "cmd-2");

first.DM.settle("/api/act", stamped);
assert.equal(first.DM.stamp("/api/act", other).command_id, "cmd-2");
assert.equal(first.DM.stamp("/api/act", play).command_id, "cmd-3");

const gm = browser();
const pending = gm.DM.stamp("/api/gm/act", answer);
const end = gm.DM.stamp("/api/gm/act", { op: "end_turn" });
assert.notEqual(pending.command_id, end.command_id);
gm.DM.settle("/api/gm/act", end);
assert.equal(gm.DM.stamp("/api/gm/act", answer).command_id, pending.command_id);

const legacy = browser();
const mark = legacy.DM.fingerprint("/api/act", play);
legacy.window.sessionStorage.setItem("dm-pending-command", JSON.stringify({
  fingerprint: mark,
  command_id: "kept",
}));
assert.equal(legacy.DM.stamp("/api/act", play).command_id, "kept");
const beside = legacy.DM.stamp("/api/act", other);
assert.equal(legacy.DM.stamp("/api/act", play).command_id, "kept");
assert.equal(beside.command_id, "cmd-1");

console.log("commands.test.mjs ok");
