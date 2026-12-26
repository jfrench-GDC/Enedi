// Two browser pages join a native host, survive a process restart, and keep
// transcript, turn order, idempotency, one pending decision, and per-seat visibility.
import { chromium } from "../../e2e/node_modules/playwright/index.mjs";
import { spawn } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const hostBin = process.env.ENEDI_HOST;
const web = process.env.DM_STUDIO_WEB;
const port = Number(process.env.ENEDI_HOST_PORT || "18765");
if (!hostBin || !web) {
  throw new Error("set ENEDI_HOST and DM_STUDIO_WEB");
}

const root = mkdtempSync(join(tmpdir(), "enedi-browser-reconnect-"));
const db = join(root, "table.sqlite");
const seed = join(root, "seed.json");
writeFileSync(
  seed,
  JSON.stringify({
    id: "dock",
    title: "Dock",
    status: "active",
    current_location: "dock",
    secret: "the-bell-is-under-the-dock",
    facts: [
      { id: "open-fact", text: "the lantern is lit", known_by: ["ada"] },
      { id: "hidden-fact", text: "the bell is under the dock", kind: "gm_secret" },
    ],
    seats: ["ada", "bram"],
    turn_order: ["ada", "bram"],
    document: {
      procedures: [
        {
          id: "mark",
          label: "Mark",
          player_action: true,
          steps: [{ op: "set", name: "note", type: "boolean", value: { lit: true } }],
        },
        {
          id: "ask",
          label: "Ask",
          player_action: true,
          steps: [
            {
              op: "choice",
              as: "n",
              type: "number",
              participant: "gm",
              prompt: "Approve this action before it runs.",
            },
          ],
        },
      ],
    },
  }),
);

function startHost(reset) {
  const args = ["--db", db, "--campaign", "dock", "--bind", `127.0.0.1:${port}`, "--seed", seed];
  if (reset) args.push("--reset");
  const child = spawn(hostBin, args, {
    env: {
      ...process.env,
      ENEDI_HOST_TOKEN: "host-token",
      ENEDI_GUEST_TOKEN: "guest-token",
      DM_STUDIO_WEB: web,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("host did not start")), 10000);
    child.stdout.on("data", (chunk) => {
      if (String(chunk).includes("enedi-host")) {
        clearTimeout(timer);
        resolve(child);
      }
    });
    child.on("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`host exited ${code}`));
    });
  });
}

async function json(page, path, body) {
  return page.evaluate(
    async ({ path, body }) => {
      const response = await fetch(path, {
        method: body ? "POST" : "GET",
        headers: body ? { "Content-Type": "application/json" } : undefined,
        body: body ? JSON.stringify(body) : undefined,
        credentials: "same-origin",
      });
      const text = await response.text();
      let parsed = null;
      try {
        parsed = JSON.parse(text);
      } catch {
        parsed = { text };
      }
      return { status: response.status, body: parsed };
    },
    { path, body },
  );
}

async function openDesk(page) {
  const wasm = page.waitForResponse(
    (response) => response.url().includes("app_bg.wasm") && response.ok(),
    { timeout: 30000 },
  );
  await page.goto(`http://127.0.0.1:${port}/join?k=guest-token`, { waitUntil: "domcontentloaded" });
  await wasm;
  await page.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  const html = await page.content();
  if (html.includes("Join the table") && html.includes("Pick an open seat")) {
    throw new Error("the player page is still the thin join page");
  }
  if (!html.includes("app.js")) {
    throw new Error("the player page did not load the wasm desk");
  }
}

async function claim(page, seat) {
  await openDesk(page);
  const claimed = await json(page, "/api/seats/claim", { seat });
  if (claimed.status !== 200 || claimed.body.seat !== seat) {
    throw new Error(`claim ${seat} failed ${JSON.stringify(claimed)}`);
  }
}

async function stopHost(child) {
  if (!child || child.killed) return;
  child.kill("SIGTERM");
  await new Promise((resolve) => child.on("exit", resolve));
}

const browser = await chromium.launch();
let host = await startHost(true);
try {
  const adaCtx = await browser.newContext();
  const bramCtx = await browser.newContext();
  const gmCtx = await browser.newContext();
  const ada = await adaCtx.newPage();
  const bram = await bramCtx.newPage();
  const gm = await gmCtx.newPage();
  await claim(ada, "ada");
  await claim(bram, "bram");
  await gm.goto(`http://127.0.0.1:${port}/gm?k=host-token`, { waitUntil: "domcontentloaded" });
  await gm.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  const adaState = await json(ada, "/api/state");
  const bramState = await json(bram, "/api/state");
  if (!JSON.stringify(adaState.body).includes("the lantern is lit")) {
    throw new Error(`ada missing open fact: ${JSON.stringify(adaState.body)}`);
  }
  if (JSON.stringify(bramState.body).includes("the lantern is lit")) {
    throw new Error("bram saw ada's fact");
  }
  if (JSON.stringify(adaState.body).includes("the-bell-is-under-the-dock")) {
    throw new Error("ada saw the secret");
  }
  const noted = await json(ada, "/api/turn", { text: "Ada lights the lantern." });
  if (noted.status !== 200) throw new Error(`transcript failed ${JSON.stringify(noted)}`);
  const played = await json(ada, "/api/act", {
    type: "kernel_action",
    action: "mark",
    command_id: "cmd-mark",
  });
  if (played.status !== 200) throw new Error(`play failed ${JSON.stringify(played)}`);
  const replay = await json(ada, "/api/act", {
    type: "kernel_action",
    action: "mark",
    command_id: "cmd-mark",
  });
  if (replay.status !== 200) throw new Error(`replay failed ${JSON.stringify(replay)}`);

  const failedSave = await gm.evaluate(async () => {
    const auth = await fetch("/", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ op: "authenticate", connection_id: "gm", token: "host-token" }),
    }).then((r) => r.json());
    await fetch("/", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        op: "attach",
        connection_id: "gm",
        connection_token: auth.connection_token,
        campaign_id: "dock",
      }),
    });
    return fetch("/", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        op: "fail_save",
        connection_id: "gm",
        connection_token: auth.connection_token,
      }),
    }).then((r) => r.json());
  });
  if (failedSave.ok === false) throw new Error(`fail_save refused ${JSON.stringify(failedSave)}`);
  const failed = await json(bram, "/api/act", {
    type: "kernel_action",
    action: "ask",
    command_id: "cmd-ask",
  });
  if (failed.status === 200) throw new Error("failed save applied");
  const asked = await json(bram, "/api/act", {
    type: "kernel_action",
    action: "ask",
    command_id: "cmd-ask",
  });
  if (asked.status !== 200) throw new Error(`ask failed ${JSON.stringify(asked)}`);
  const waiting = await json(gm, "/api/state");
  if (!JSON.stringify(waiting.body).includes("Approve this action before it runs.")) {
    throw new Error(`pending decision missing before restart ${JSON.stringify(waiting.body)}`);
  }

  await stopHost(host);
  host = await startHost(false);

  await ada.reload();
  await bram.reload();
  await gm.reload();
  await ada.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  await bram.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  await gm.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  const adaAfter = await json(ada, "/api/state");
  const bramAfter = await json(bram, "/api/state");
  const gmAfter = await json(gm, "/api/state");
  if (adaAfter.body.seat !== "ada" || bramAfter.body.seat !== "bram") {
    throw new Error(`seats after restart ${adaAfter.body.seat} ${bramAfter.body.seat}`);
  }
  if (!JSON.stringify(adaAfter.body).includes("the lantern is lit")) {
    throw new Error("ada lost her fact after restart");
  }
  if (JSON.stringify(bramAfter.body).includes("the lantern is lit")) {
    throw new Error("bram saw ada's fact after restart");
  }
  if (JSON.stringify(adaAfter.body).includes("the-bell-is-under-the-dock")) {
    throw new Error("ada saw the secret after restart");
  }
  if (!JSON.stringify(adaAfter.body.transcript || []).includes("Ada lights the lantern.")) {
    throw new Error(`transcript missing after restart ${JSON.stringify(adaAfter.body.transcript)}`);
  }
  const order = adaAfter.body.turn_order || [];
  if (JSON.stringify(order) !== JSON.stringify(["ada", "bram"])) {
    throw new Error(`turn order ${JSON.stringify(order)}`);
  }
  if (!JSON.stringify(gmAfter.body).includes("Approve this action before it runs.")) {
    throw new Error(`pending decision missing after restart ${JSON.stringify(gmAfter.body)}`);
  }
  const again = await json(ada, "/api/act", {
    type: "kernel_action",
    action: "mark",
    command_id: "cmd-mark",
  });
  if (again.status !== 200) throw new Error(`idempotent replay failed ${JSON.stringify(again)}`);
  console.log("browser reconnect proof passed");
} finally {
  await stopHost(host);
  await browser.close();
  rmSync(root, { recursive: true, force: true });
}
