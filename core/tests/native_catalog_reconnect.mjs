// Two browser pages and a GM page play a catalogue table, then reconnect
// after the native host restarts. A strike must wound the foe.
import * as playwright from "../../e2e/node_modules/playwright/index.mjs";
import { spawn } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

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
const seed = join(root, "seed.json");
writeFileSync(
  seed,
  JSON.stringify({
    id: "minster-requiem",
    scenario_id: "minster-requiem",
    title: "The Bell's Red Requiem",
    status: "active",
    ruleset: "dicebound",
    current_location: "the-dock",
    seats: ["pc"],
    turn_order: ["pc"],
    document: { procedures: [] },
    facts: [
      { id: "dock-fog", text: "the fog hides a second skiff", kind: "gm_secret", known_by: [] },
    ],
  }),
);

function startHost(reset) {
  const args = [
    "--db",
    db,
    "--campaign",
    "minster-requiem",
    "--bind",
    `127.0.0.1:${port}`,
    "--seed",
    seed,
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

/** The page draws its buttons itself, so a click cannot wait for one the desk still greys out. */
async function press(button) {
  await button.first().waitFor({ timeout: 15000 });
  const late = Date.now() + 15000;
  while (!(await button.first().isEnabled())) {
    if (Date.now() > late) throw new Error(`still greyed out: ${button}`);
    await button.page().waitForTimeout(50);
  }
  await button.first().click({ force: true });
}

async function clickNamed(page, name) {
  await press(page.getByRole("button", { name, exact: true }));
}

async function clickMatch(page, pattern) {
  await press(page.getByRole("button", { name: pattern }));
}

/**
 * Press Continue for each roll the table stops on, and return the settled state.
 * A press that lands while the page is redrawing is lost, so it is made again,
 * as a person would.
 */
async function continued(page) {
  const late = Date.now() + 60000;
  let state = await pageState(page);
  while (state.body.roll_continue) {
    if (Date.now() > late) throw new Error("Continue never settled the roll");
    const settled = page
      .waitForResponse(
        (response) => response.url().includes("/api/act") && response.request().method() === "POST",
        { timeout: 5000 },
      )
      .catch(() => null);
    await clickNamed(page, "Continue");
    const reply = await settled;
    if (reply && !reply.ok()) throw new Error(`continue refused ${reply.status()}`);
    state = await pageState(page);
  }
  return state;
}

function townsman(state) {
  return (state.enemies || []).find((row) => row && row.name === "Red Townsman");
}

function hp(foe) {
  return foe?.hp ?? foe?.hit_points;
}

function heldLantern(state) {
  const pc = state.pc || {};
  const rows = [...(pc.hands || []), ...(pc.inventory || [])];
  return rows.some((row) => row === "lantern" || row?.id === "lantern");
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
  const playerCtx = await browser.newContext(view);
  const guestCtx = await browser.newContext(view);
  const gmCtx = await browser.newContext(view);
  const player = await playerCtx.newPage();
  const guest = await guestCtx.newPage();
  const gm = await gmCtx.newPage();

  await openDesk(player, "/join?k=guest-token");
  await clickNamed(player, "Play as Charles Mayhew");
  await clickNamed(player, "Charles Mayhew As written, with the scenario's sheet");
  await clickNamed(player, "Play as Charles Mayhew");
  await clickNamed(player, "Take the example dice");
  await player.getByRole("button", { name: "Look around", exact: true }).waitFor({ timeout: 15000 });
  await clickNamed(player, "Look around");
  const took = player.waitForResponse(
    (response) => response.request().method() === "POST" && response.url().includes("/api/"),
    { timeout: 15000 },
  );
  await clickNamed(player, "Dock Lantern");
  await took;
  const taken = await pageState(player);
  if (!heldLantern(taken.body)) {
    throw new Error(`lantern was not taken: ${JSON.stringify(taken.body.pc)}`);
  }

  let foe = null;
  for (let round = 0; round < 8; round++) {
    const rolled = player.waitForResponse(
      (response) => response.url().includes("/api/round") && response.request().method() === "POST",
      { timeout: 15000 },
    );
    await clickMatch(player, /Roll|Next round/);
    const reply = await rolled;
    if (!reply.ok()) throw new Error(`round refused ${reply.status()}`);
    const state = await continued(player);
    foe = townsman(state.body);
    if (foe) break;
  }
  if (!foe) throw new Error("Red Townsman did not appear after eight rounds");
  const before = hp(foe);
  if (before == null) throw new Error(`Red Townsman has no hit points: ${JSON.stringify(foe)}`);

  const struck = player.waitForResponse(
    (response) => response.url().includes("/api/strike") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await clickMatch(player, /Strike Red Townsman/);
  const strikeReply = await struck;
  if (!strikeReply.ok()) throw new Error(`strike refused ${strikeReply.status()}`);
  const afterStrike = await continued(player);
  const wounded = townsman(afterStrike.body);
  const woundedHp = hp(wounded);
  if (woundedHp == null || !(woundedHp < before)) {
    throw new Error(`a strike must wound Red Townsman: before ${before}, after ${woundedHp}`);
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
  await openDesk(gm, "/gm?k=host-token");
  const gmText = await gm.locator("body").innerText();
  if (gmText.includes("Sign in to play")) {
    throw new Error("the GM page still draws the account overlay");
  }
  const fact = gm.getByLabel("Fact");
  await fact.waitFor({ timeout: 15000 });
  await fact.click({ force: true });
  // The page swaps in a text field when the box takes focus.
  await fact.and(gm.locator("input, textarea, [contenteditable]")).first().fill(SECRET, { timeout: 15000 });
  const noted = gm.waitForResponse(
    (response) => response.url().includes("/api/gm/act") && response.request().method() === "POST",
    { timeout: 15000 },
  );
  await clickNamed(gm, "Keep secret");
  const noteReply = await noted;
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
  if (!heldLantern(playerAfter.body)) {
    throw new Error("the lantern did not survive the restart");
  }
  const kept = townsman(playerAfter.body);
  if (!kept || hp(kept) !== woundedHp) {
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
  console.log("catalogue browser reconnect proof passed");
} finally {
  await stopHost(host);
  await browser.close();
  rmSync(root, { recursive: true, force: true });
}
