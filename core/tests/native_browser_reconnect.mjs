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
              external: {
                domain: { type: "integer", min: 1, max: 100 },
                audience: "gm",
                timeout: "hold",
                continuation: "resume",
              },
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

async function pageState(page) {
  return page.evaluate(async () => {
    const response = await fetch("/api/state", { credentials: "same-origin" });
    return { status: response.status, body: await response.json() };
  });
}

async function waitDesk(page) {
  await page.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  await page.waitForTimeout(400);
}

async function openDesk(page, path) {
  const wasm = page.waitForResponse(
    (response) => response.url().includes("app_bg.wasm") && response.ok(),
    { timeout: 30000 },
  );
  await page.goto(`http://127.0.0.1:${port}${path}`, { waitUntil: "domcontentloaded" });
  await wasm;
  await waitDesk(page);
  const html = await page.content();
  if (html.includes("Join the table") && html.includes("Pick an open seat")) {
    throw new Error("the player page is still the thin join page");
  }
  if (!html.includes("app.js")) {
    throw new Error("the player page did not load the wasm desk");
  }
  const text = await page.locator("body").innerText();
  if (text.includes("Sign in to play")) {
    throw new Error("the Studio sign-in overlay still covers the desk");
  }
}

async function clickNamed(page, name) {
  const button = page.getByRole("button", { name, exact: true });
  await button.first().waitFor({ timeout: 15000 });
  await button.first().click({ force: true });
}

async function claim(page, seat) {
  await openDesk(page, "/join?k=guest-token");
  await clickNamed(page, `Play as ${seat}`);
  await page.getByRole("button", { name: "Mark", exact: true }).waitFor({ timeout: 15000 });
  const text = await page.locator("body").innerText();
  if (text.includes("Choose a seat.") || text.includes(`Play as ${seat}`)) {
    throw new Error(`${seat} is still choosing a seat`);
  }
}

async function gmWorld(page) {
  return page.evaluate(async () => {
    const response = await fetch("/api/gm/world", { credentials: "same-origin" });
    return { status: response.status, body: await response.json() };
  });
}

async function ask(page) {
  const sent = page.waitForResponse(
    (response) => response.url().includes("/api/act") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await clickNamed(page, "Ask");
  const reply = await sent;
  let body = null;
  try {
    body = await reply.json();
  } catch {
    body = null;
  }
  return { status: reply.status(), body };
}

async function say(page, line) {
  const box = page.getByRole("textbox", { name: "Talk, look, act…" });
  await box.waitFor({ timeout: 10000 });
  const rect = await box.evaluate((el) => {
    const bounds = el.getBoundingClientRect();
    return { x: bounds.x + Math.max(bounds.width / 2, 8), y: bounds.y + Math.max(bounds.height / 2, 8) };
  });
  const sent = page.waitForResponse(
    (response) => response.url().includes("/api/turn") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await page.mouse.click(rect.x, rect.y);
  await page.waitForTimeout(200);
  await page.keyboard.type(line, { delay: 10 });
  await clickNamed(page, "Send");
  const reply = await sent;
  if (!reply.ok()) throw new Error(`transcript refused ${reply.status()}`);
}

async function stopHost(child) {
  if (!child || child.killed) return;
  child.kill("SIGTERM");
  await new Promise((resolve) => child.on("exit", resolve));
}

const browser = await chromium.launch();
let host = await startHost(true);
try {
  const view = { viewport: { width: 1280, height: 1200 } };
  const adaCtx = await browser.newContext(view);
  const bramCtx = await browser.newContext(view);
  const gmCtx = await browser.newContext(view);
  const ada = await adaCtx.newPage();
  const bram = await bramCtx.newPage();
  const gm = await gmCtx.newPage();
  let markCommand = "";
  ada.on("response", async (response) => {
    if (response.request().method() === "POST" && response.url().includes("/api/act")) {
      try {
        const body = await response.json();
        if (body.command_id) markCommand = body.command_id;
      } catch {
        // A refused act has no stored command id.
      }
    }
  });

  await claim(ada, "ada");
  await claim(bram, "bram");
  await openDesk(gm, "/gm?k=host-token");

  const adaText = await ada.locator("body").innerText();
  const bramText = await bram.locator("body").innerText();
  if (adaText.includes("the-bell-is-under-the-dock") || adaText.includes("the bell is under the dock")) {
    throw new Error("ada saw the secret");
  }
  if (bramText.includes("the lantern is lit") || bramText.includes("the-bell-is-under-the-dock")) {
    throw new Error("bram saw a fact that is not hers");
  }
  const adaState = await pageState(ada);
  const bramState = await pageState(bram);
  if (!JSON.stringify(adaState.body).includes("the lantern is lit")) {
    throw new Error(`ada missing open fact: ${JSON.stringify(adaState.body)}`);
  }
  if (JSON.stringify(bramState.body).includes("the lantern is lit")) {
    throw new Error("bram saw ada's fact");
  }
  if (JSON.stringify(adaState.body).includes("the-bell-is-under-the-dock")) {
    throw new Error("ada saw the secret");
  }

  await say(ada, "Ada lights the lantern.");
  const noted = await pageState(ada);
  if (!JSON.stringify(noted.body.transcript || []).includes("Ada lights the lantern.")) {
    throw new Error(`transcript missing before restart ${JSON.stringify(noted.body.transcript)}`);
  }
  await clickNamed(ada, "Mark");
  await ada.waitForTimeout(800);
  if (!markCommand) throw new Error("Mark did not send a command id");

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

  const refusedAsk = await ask(bram);
  if (refusedAsk.status === 200 && !refusedAsk.body?.error) {
    throw new Error(`failed save still applied Ask ${JSON.stringify(refusedAsk)}`);
  }
  const afterFail = await gmWorld(gm);
  if (afterFail.body?.procedure_prompt) {
    throw new Error(`failed save left a pending decision ${JSON.stringify(afterFail.body.procedure_prompt)}`);
  }
  const afterFailText = await gm.locator("body").innerText();
  if (afterFailText.includes("Approve this action before it runs.")) {
    throw new Error("failed save left a pending decision");
  }

  const asked = await ask(bram);
  if (asked.status !== 200) {
    throw new Error(`Ask refused ${JSON.stringify(asked)}`);
  }
  await gm.waitForFunction(
    async () => {
      const world = await fetch("/api/gm/world", { credentials: "same-origin" }).then((response) =>
        response.json(),
      );
      return Boolean(world.procedure_prompt);
    },
    null,
    { timeout: 15000 },
  );
  await gm.getByText("Approve this action before it runs.").waitFor({ timeout: 15000 });

  await stopHost(host);
  host = await startHost(false);

  async function reloadDesk(page) {
    const wasm = page.waitForResponse(
      (response) => response.url().includes("app_bg.wasm") && response.ok(),
      { timeout: 30000 },
    );
    await page.reload({ waitUntil: "domcontentloaded" });
    await wasm.catch(() => {});
    await waitDesk(page);
  }
  await reloadDesk(ada);
  await reloadDesk(bram);
  await reloadDesk(gm);

  const adaAfterText = await ada.locator("body").innerText();
  const bramAfterText = await bram.locator("body").innerText();
  if (!adaAfterText.includes("Release my seat") || adaAfterText.includes("Choose a seat.")) {
    throw new Error(`ada lost her seat after restart: ${adaAfterText.slice(0, 400)}`);
  }
  if (!bramAfterText.includes("Release my seat") || bramAfterText.includes("Choose a seat.")) {
    throw new Error(`bram lost his seat after restart: ${bramAfterText.slice(0, 400)}`);
  }
  await ada.getByRole("button", { name: "Mark", exact: true }).waitFor({ timeout: 15000 });
  await ada.getByRole("button", { name: "LOG" }).click({ force: true });
  await ada.waitForFunction(
    () => document.body.innerText.includes("Ada lights the lantern."),
    null,
    { timeout: 15000 },
  );
  await gm.getByText("Approve this action before it runs.").waitFor({ timeout: 15000 });

  const adaAfter = await pageState(ada);
  const bramAfter = await pageState(bram);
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
  const order = adaAfter.body.turn_order || [];
  if (JSON.stringify(order) !== JSON.stringify(["ada", "bram"])) {
    throw new Error(`turn order ${JSON.stringify(order)}`);
  }
  const replay = await ada.evaluate(async (commandId) => {
    const response = await fetch("/api/act", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      credentials: "same-origin",
      body: JSON.stringify({
        type: "kernel_action",
        action: "mark",
        command_id: commandId,
      }),
    });
    return { status: response.status, body: await response.json() };
  }, markCommand);
  if (replay.status !== 200) throw new Error(`idempotent replay failed ${JSON.stringify(replay)}`);
  console.log("browser reconnect proof passed");
} finally {
  await stopHost(host);
  await browser.close();
  rmSync(root, { recursive: true, force: true });
}
