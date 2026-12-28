// Two browser pages join a native host, survive a process restart, and keep
// transcript, turn order, idempotency, one pending decision, and per-seat visibility.
import * as playwright from "../../e2e/node_modules/playwright/index.mjs";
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
      ENEDI_HOST_TEST_HOOKS: "1",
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
  if ((await page.getByText("Sign in to play").count()) > 0) {
    throw new Error("the join-link desk still exposes the sign-in overlay");
  }
}

async function clickNamed(page, name) {
  const button = page.getByRole("button", { name, exact: true });
  await button.first().waitFor({ timeout: 15000 });
  // The page draws its buttons itself, so a click cannot wait for one the desk still greys out.
  const late = Date.now() + 15000;
  while (!(await button.first().isEnabled())) {
    if (Date.now() > late) throw new Error(`still greyed out: ${name}`);
    await page.waitForTimeout(50);
  }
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

async function claimWithKeyboard(page, seat) {
  await page.locator("canvas[data-rune-canvas]").focus();
  for (let step = 0; step < 8; step++) {
    await page.keyboard.press("Tab");
    await page.waitForTimeout(60);
  }
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Mark", exact: true }).waitFor({ timeout: 15000 });
  const text = await page.locator("body").innerText();
  if (text.includes("Choose a seat.") || text.includes(`Play as ${seat}`)) {
    throw new Error(`${seat} could not claim a seat from the keyboard`);
  }
}

async function assertJoinContrast(page) {
  const shot = await page.screenshot({ type: "png" });
  const box = await page.getByRole("button", { name: "Play as ada", exact: true }).boundingBox();
  if (!box) throw new Error("Play as ada is missing for the contrast check");
  const pixels = await page.evaluate(async ({ box, shotB64 }) => {
    const img = new Image();
    img.src = "data:image/png;base64," + shotB64;
    await img.decode();
    const canvas = document.createElement("canvas");
    canvas.width = img.width;
    canvas.height = img.height;
    const ctx = canvas.getContext("2d");
    ctx.drawImage(img, 0, 0);
    const data = ctx.getImageData(Math.round(box.x), Math.round(box.y), Math.round(box.width), Math.round(box.height)).data;
    return Array.from(data);
  }, { box, shotB64: shot.toString("base64") });
  const counts = new Map();
  const parsed = [];
  for (let i = 0; i < pixels.length; i += 4) {
    const p = [pixels[i], pixels[i + 1], pixels[i + 2]];
    parsed.push(p);
    const key = p.join(",");
    counts.set(key, (counts.get(key) || 0) + 1);
  }
  const bg = [...counts.entries()].sort((a, b) => b[1] - a[1])[0][0].split(",").map(Number);
  const channel = (v) => {
    v = v / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  const lum = (p) => 0.2126 * channel(p[0]) + 0.7152 * channel(p[1]) + 0.0722 * channel(p[2]);
  const contrast = (fg, back) => {
    const lighter = Math.max(lum(fg), lum(back));
    const darker = Math.min(lum(fg), lum(back));
    return (lighter + 0.05) / (darker + 0.05);
  };
  const bright = parsed.reduce((best, p) => (lum(p) > lum(best) ? p : best), parsed[0]);
  const ratio = contrast(bright, bg);
  if (ratio < 4.5) {
    throw new Error(`Play as ada contrast ${ratio.toFixed(2)} is under 4.5:1`);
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

const browser = await playwright[process.env.ENEDI_BROWSER || "chromium"].launch();
let host = await startHost(true);
try {
  const view = { viewport: { width: 1280, height: 1200 } };
  const adaCtx = await browser.newContext(view);
  const bramCtx = await browser.newContext(view);
  const gmCtx = await browser.newContext(view);
  const ada = await adaCtx.newPage();
  const bram = await bramCtx.newPage();
  const gm = await gmCtx.newPage();
  const markCommands = [];
  ada.on("request", (request) => {
    if (request.method() === "POST" && request.url().includes("/api/act")) {
      try {
        const body = JSON.parse(request.postData() || "{}");
        if (body.action === "mark" && body.command_id) markCommands.push(body.command_id);
      } catch {
        // A malformed act is caught by the later desk assertions.
      }
    }
  });

  await openDesk(ada, "/join?k=guest-token");
  await assertJoinContrast(ada);
  await claimWithKeyboard(ada, "ada");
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
  const marked = ada.waitForResponse(
    (response) => response.url().includes("/api/act") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await clickNamed(ada, "Mark");
  const markReply = await marked;
  if (!markReply.ok()) throw new Error(`Mark refused ${markReply.status()}`);
  if (!markCommands.length) throw new Error("Mark did not send a command id");

  const failed = gm.waitForResponse(
    (response) => response.url().includes("/api/gm/fail-save") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await clickNamed(gm, "Fail the next save");
  const failedSave = await failed;
  if (!failedSave.ok()) throw new Error(`fail_save refused ${failedSave.status()}`);

  const refusedAsk = await ask(bram);
  if (refusedAsk.status === 200 && !refusedAsk.body?.error) {
    throw new Error(`failed save still applied Ask ${JSON.stringify(refusedAsk)}`);
  }
  await bram.waitForTimeout(400);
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
  await ada.getByRole("button", { name: "NARRATIVE" }).click({ force: true });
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
  await clickNamed(gm, "Resolve with 4");
  await gm.waitForFunction(
    async () => {
      const world = await fetch("/api/gm/world", { credentials: "same-origin" }).then((response) =>
        response.json(),
      );
      return !world.procedure_prompt;
    },
    null,
    { timeout: 15000 },
  );
  await ada.waitForFunction(
    () => !document.body.innerText.includes("Waiting for the acting player"),
    null,
    { timeout: 15000 },
  );
  const replayed = ada.waitForResponse(
    (response) => response.url().includes("/api/act") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await clickNamed(ada, "Mark");
  const replay = await replayed;
  if (!replay.ok()) throw new Error(`idempotent replay failed ${replay.status()}`);
  if (markCommands.length < 2 || markCommands[0] !== markCommands[1]) {
    throw new Error(`Mark replay used a new command id ${JSON.stringify(markCommands)}`);
  }
  console.log("browser reconnect proof passed");
} finally {
  await stopHost(host);
  await browser.close();
  rmSync(root, { recursive: true, force: true });
}
