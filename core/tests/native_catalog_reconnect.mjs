// Two browser pages and a GM page play a shipped adventure by its own rulebook, then
// reconnect after the native host restarts. A blow must wound the foe.
import * as playwright from "../../e2e/node_modules/playwright/index.mjs";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { press, pressFor, pressToSend } from "./desk_press.mjs";

const hostBin = process.env.ENEDI_HOST;
const web = process.env.DM_STUDIO_WEB;
const scenario = process.env.ENEDI_CATALOG_SCENARIO;
const python = process.env.DM_PYTHON || "python3";
const engine = process.env.DM_ENGINE_DIR;
const port = Number(process.env.ENEDI_HOST_PORT || "18766");
if (!hostBin || !web || !scenario || !engine) {
  throw new Error("set ENEDI_HOST, DM_STUDIO_WEB, ENEDI_CATALOG_SCENARIO, and DM_ENGINE_DIR");
}

const root = mkdtempSync(join(tmpdir(), "enedi-catalog-reconnect-"));
const db = join(root, "table.sqlite");
function startHost(reset) {
  const args = [
    "--db",
    db,
    "--campaign",
    "minster-requiem",
    "--bind",
    `127.0.0.1:${port}`,
    "--scenario",
    scenario,
  ];
  if (reset) args.push("--reset");
  const child = spawn(hostBin, args, {
    env: {
      ...process.env,
      ENEDI_HOST_TOKEN: "host-token",
      ENEDI_GUEST_TOKEN: "guest-token",
      ENEDI_CATALOG_SEED: "23",
      DM_PYTHON: python,
      DM_ENGINE_DIR: engine,
      DM_STUDIO_WEB: web,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("host did not start")), 20000);
    child.stdout.on("data", (chunk) => {
      if (String(chunk).includes("enedi-host")) {
        clearTimeout(timer);
        resolve(child);
      }
    });
    child.stderr.on("data", (chunk) => {
      process.stderr.write(chunk);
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

async function pageWorld(page) {
  return page.evaluate(async () => {
    const response = await fetch("/api/gm/world", { credentials: "same-origin" });
    return { status: response.status, body: await response.json() };
  });
}

function payloadText(value) {
  return JSON.stringify(value);
}

const SECRET = "the tide covers a locked chest";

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
  const text = await page.locator("body").innerText();
  if (text.includes("Sign in to play")) {
    throw new Error("the Studio sign-in overlay still covers the desk");
  }
}

/** The button with this name, or whose name matches this pattern. */
function button(page, name) {
  return page.getByRole("button", { name, exact: typeof name === "string" });
}

/** The press that asked for a roll also throws it, so the state settles with no second press. */
async function settled(page) {
  const late = Date.now() + 15000;
  let state = await pageState(page);
  while (state.body.roll_continue) {
    if (Date.now() > late) throw new Error("the roll waited for a second press");
    await page.waitForTimeout(50);
    state = await pageState(page);
  }
  return state;
}

/** What the GM's desk knows of the foe: the players never see its hit points. */
async function townsman(gm) {
  const world = await pageWorld(gm);
  return (world.body.enemies || []).find((row) => row && row.name === "Red Townsman");
}

function heldBoard(state) {
  const pc = state.pc || {};
  const rows = [...(pc.hands || []), ...(pc.inventory || [])];
  return rows.some((row) => row === "nail-board" || row?.id === "nail-board");
}

/** The first of these buttons that can be pressed, or null. All are greyed out while the page
 * waits for its last press to be answered, so this waits for one. */
async function lit(page, buttons) {
  for (const late = Date.now() + 15000; Date.now() < late; await page.waitForTimeout(100)) {
    for (const one of buttons) {
      for (let index = 0; index < (await one.count()); index++) {
        if (await one.nth(index).isEnabled()) return one.nth(index);
      }
    }
  }
  return null;
}

async function stopHost(child) {
  if (!child || child.killed) return;
  child.kill("SIGTERM");
  await new Promise((resolve) => child.on("exit", resolve));
}

const browser = await playwright[process.env.ENEDI_BROWSER || "chromium"].launch();
let host = await startHost(true);
try {
  // Tall enough that no button is scrolled off the page.
  const view = { viewport: { width: 1280, height: 2600 } };
  const playerCtx = await browser.newContext(view);
  const guestCtx = await browser.newContext(view);
  const gmCtx = await browser.newContext(view);
  const player = await playerCtx.newPage();
  const guest = await guestCtx.newPage();
  const gm = await gmCtx.newPage();

  await openDesk(player, "/join?k=guest-token");
  const written = button(player, "Charles Mayhew As written, with the scenario's sheet");
  await pressFor(button(player, "Play as Charles Mayhew"), written);
  await press(written);
  await pressFor(button(player, "Play as Charles Mayhew"), button(player, "Roll the round"));
  const took = await pressToSend(button(player, "The Nail Board"), "/api/take");
  if (!took.ok()) throw new Error(`take refused ${took.status()}`);
  const taken = await pageState(player);
  if (!heldBoard(taken.body)) {
    throw new Error(`the board was not taken: ${JSON.stringify(taken.body.pc)}`);
  }
  for (const place of ["the-causeway", "the-town-square"]) {
    const moved = await pressToSend(button(player, "Unexplored Go and see"), "/api/move");
    if (!moved.ok()) throw new Error(`the way to ${place} refused ${moved.status()}`);
    const at = (await pageState(player)).body.location?.id;
    if (at !== place) throw new Error(`walked to ${at}, not ${place}`);
  }

  await openDesk(gm, "/gm?k=host-token");
  const before = (await townsman(gm))?.hp;
  if (before == null) throw new Error("no Red Townsman stands in the square");
  let woundedHp = before;
  for (let press = 0; press < 40 && !(woundedHp < before); press++) {
    const next = await lit(player, [
      button(player, "Red Townsman · enemy"),
      button(player, "Roll the round"),
      button(player, "Let the enemy act"),
      button(player, "Take it"),
      button(player, "End turn"),
    ]);
    if (!next) {
      const names = await player.getByRole("button").allInnerTexts();
      throw new Error(`nothing to press in the fight: ${names.join(" | ")}`);
    }
    const reply = await pressToSend(next, "/api/act");
    if (!reply.ok()) throw new Error(`the fight refused ${reply.status()}: ${await reply.text()}`);
    await settled(player);
    woundedHp = (await townsman(gm))?.hp ?? 0;
  }
  if (!(woundedHp < before)) {
    throw new Error(`no blow wounded Red Townsman: before ${before}, after ${woundedHp}`);
  }

  await openDesk(guest, "/join?k=guest-token");
  const guestText = await guest.locator("body").innerText();
  const guestState = await pageState(guest);
  if (guestState.body.seat === "pc") {
    throw new Error("the second page took the occupied seat");
  }
  const guestClaim = await guest.evaluate(async () => {
    const response = await fetch("/api/seats/claim", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ seat: "pc" }),
    });
    return { status: response.status, body: await response.json() };
  });
  if (guestClaim.status === 200 && guestClaim.body.seat === "pc") {
    throw new Error("the second page claimed the occupied seat");
  }
  const guestSeats = guestState.body.seats || [];
  if (guestSeats.some((row) => row && row.id === "pc" && row.open === true)) {
    throw new Error(`the occupied seat is still open: ${JSON.stringify(guestSeats)}`);
  }
  const gmText = await gm.locator("body").innerText();
  if (gmText.includes("Sign in to play")) {
    throw new Error("the GM page still draws the account overlay");
  }
  const fact = gm.getByLabel("Fact");
  // The page swaps in a text field when the box takes focus.
  const field = fact.and(gm.locator("input, textarea, [contenteditable]"));
  await pressFor(fact, field);
  await field.first().fill(SECRET, { timeout: 15000 });
  const noteReply = await pressToSend(button(gm, "Keep secret"), "/api/gm/act");
  if (!noteReply.ok()) throw new Error(`GM secret refused ${noteReply.status()}`);
  const gmWorld = await pageWorld(gm);
  const gmFacts = (gmWorld.body.facts || []).map((row) => row && row.text);
  if (!gmFacts.includes(SECRET)) {
    throw new Error(`GM world missed the secret: ${JSON.stringify(gmWorld.body.facts)}`);
  }
  if (payloadText((await pageState(guest)).body).includes(SECRET)) {
    throw new Error("the second page saw a GM secret");
  }
  if (payloadText((await pageState(player)).body).includes(SECRET)) {
    throw new Error("the player page saw a GM secret");
  }
  const guestWorld = await pageWorld(guest);
  if (guestWorld.status !== 403) {
    throw new Error(`guest world before restart: ${guestWorld.status}`);
  }
  const playerPage = await player.locator("body").innerText();
  const guestPage = await guest.locator("body").innerText();
  if (playerPage.includes(SECRET) || guestPage.includes(SECRET)) {
    throw new Error("a player or guest page showed the GM secret");
  }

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
  await reloadDesk(player);
  await reloadDesk(guest);
  await reloadDesk(gm);

  const playerAfter = await pageState(player);
  if (playerAfter.body.seat !== "pc") {
    throw new Error(`player lost the seat after restart: ${playerAfter.body.seat}`);
  }
  if (!heldBoard(playerAfter.body)) {
    throw new Error("the board did not survive the restart");
  }
  const kept = await townsman(gm);
  if ((kept?.hp ?? 0) !== woundedHp) {
    throw new Error(`wounded foe after restart: ${JSON.stringify(kept)}`);
  }
  const playerText = await player.locator("body").innerText();
  if (!playerText.includes("Release my seat") || playerText.includes("Choose a seat.")) {
    throw new Error(`player lost the seat on the desk: ${playerText.slice(0, 400)}`);
  }
  if (payloadText(playerAfter.body).includes(SECRET)) {
    throw new Error("the player page saw a GM secret after restart");
  }
  if (payloadText((await pageState(guest)).body).includes(SECRET)) {
    throw new Error("the second page saw a GM secret after restart");
  }
  const guestWorldAfter = await pageWorld(guest);
  if (guestWorldAfter.status !== 403) {
    throw new Error(`guest world after restart: ${guestWorldAfter.status}`);
  }
  const playerPageAfter = await player.locator("body").innerText();
  const guestPageAfter = await guest.locator("body").innerText();
  if (playerPageAfter.includes(SECRET) || guestPageAfter.includes(SECRET)) {
    throw new Error("a player or guest page showed the GM secret after restart");
  }
  const gmAfter = await pageWorld(gm);
  const keptFacts = (gmAfter.body.facts || []).map((row) => row && row.text);
  if (!keptFacts.includes(SECRET)) {
    throw new Error(`GM secret did not survive the restart: ${JSON.stringify(gmAfter.body.facts)}`);
  }
  console.log("shipped adventure browser reconnect proof passed");
} finally {
  await stopHost(host);
  await browser.close();
  rmSync(root, { recursive: true, force: true });
}
