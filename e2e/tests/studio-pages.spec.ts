import { type ChildProcess, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { type Locator, type Page, expect, test as base } from "@playwright/test";

const ROOT = resolve(__dirname, "../..");
const HOST = process.env.ENEDI_HOST_BIN ?? join(ROOT, "core/target/debug/enedi_host");
const WEB = process.env.DM_STUDIO_WEB ?? join(ROOT, "studio/target/web");

const QUAY = `id: quay
title: Quay
ruleset: ember-lite
starting_location: quay
locations:
- {id: quay, name: The quay, description: Wet stone., exits: [pier]}
- {id: pier, name: The pier, description: Old boards., exits: [quay]}
`;

// The table that serves the pages. Its rules travel with it, so it needs no other program.
const HARBOUR = `id: harbour
title: The Harbour
ruleset: harbour-rules
starting_location: quay
locations: [{id: quay, name: The Quay}]
objectives: [{name: Wait for the tide}]
party: [{id: ada, name: Ada}]
procedures:
- id: wait
  steps: [{op: emit, event: waited, for: scenario, payload: {}}]
`;

type Table = { url: string; library: string; process: ChildProcess };

// One pixel, so a decoder has something real to read.
const PIXEL = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M/wHwAEBgIApD5fRAAAAABJRU5ErkJggg==",
  "base64",
);

const test = base.extend<{ table: Table }>({
  table: async ({}, use) => {
    const folder = mkdtempSync(join(tmpdir(), "enedi-studio-"));
    const library = join(folder, "content/scenarios");
    mkdirSync(library, { recursive: true });
    mkdirSync(join(folder, "content/rulesets"));
    writeFileSync(join(library, "quay.yaml"), QUAY);
    const running = join(folder, "harbour.yaml");
    writeFileSync(running, HARBOUR);
    const host = spawn(
      HOST,
      ["--db", join(folder, "table.sqlite"), "--campaign", "harbour", "--scenario", running, "--reset"],
      {
        cwd: ROOT,
        env: {
          ...process.env,
          ENEDI_HOST_TOKEN: "host-token",
          ENEDI_GUEST_TOKEN: "guest-token",
          DM_CONTENT: join(folder, "content"),
          DM_STUDIO_WEB: WEB,
        },
      },
    );
    let said = "";
    const url = await new Promise<string>((found, failed) => {
      const hear = (data: Buffer) => {
        said += data;
        const at = said.match(/enedi-host (\S+)/);
        if (at) found(`http://${at[1].replace("0.0.0.0", "127.0.0.1")}`);
      };
      host.stdout?.on("data", hear);
      host.stderr?.on("data", hear);
      host.on("exit", () => failed(new Error(`the host stopped: ${said}`)));
    });
    await use({ url, library, process: host });
    host.kill();
    rmSync(folder, { recursive: true, force: true });
  },
});

// Studio draws on a canvas and mirrors its controls into the page for assistive
// technology. The canvas is on top, so a click is sent to the control's place.
// The control with the focus has a second mirror, which has no place of its own.
const button = (page: Page, name: string | RegExp) =>
  page.locator("[role=button]:not([id^=rune-focus]), button").and(page.getByRole("button", { name, exact: true })).first();
// A page slides its controls into place when it opens. A forced click does not wait for that.
async function settledClick(control: Locator, timeout?: number) {
  await control.waitFor({ state: "attached", timeout });
  let before = "";
  await expect(async () => {
    const place = JSON.stringify(await control.boundingBox({ timeout }));
    const still = place === before;
    before = place;
    expect(still, `${control} is still moving`).toBe(true);
  }).toPass({ intervals: [150], timeout: 10_000 });
  await control.click({ force: true, timeout });
}
const press = (page: Page, name: string | RegExp) => settledClick(button(page, name));
const go = (page: Page, name: string, timeout?: number) =>
  settledClick(page.getByRole("listitem", { name, exact: true }).first(), timeout);

async function open(page: Page, table: Table, path: string) {
  await page.goto(`${table.url}${path}?k=host-token`);
  await expect(button(page, /^Enedi Engine/)).toBeAttached({ timeout: 45_000 });
}

test("the library, the board and the rules open in Studio for the host alone", async ({ page, table, playwright }) => {
  await open(page, table, "/app");
  await expect(button(page, /^Vestry Lamp\./)).toBeAttached();
  await open(page, table, "/edit");
  await expect(page.getByRole("textbox", { name: "Description" })).toHaveText("Wet stone.");
  await open(page, table, "/rules");
  await expect(button(page, /^Dicebound\./)).toBeAttached();

  const guest = await playwright.request.newContext();
  for (const path of ["/app", "/studio", "/edit", "/rules", "/api/studio/assets"]) {
    expect((await guest.get(`${table.url}${path}?k=guest-token`)).status(), path).toBe(403);
  }
  await guest.dispose();
});

test("a scenario saved in the browser is on the host, and a stale page is refused", async ({ page, table }) => {
  const file = join(table.library, "quay.yaml");
  await open(page, table, "/edit");
  const words = page.getByRole("textbox", { name: "Description" });
  await words.focus();
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("Dry at last.");
  await press(page, "Save");
  await expect.poll(() => readFileSync(file, "utf8")).toContain("Dry at last.");
  await open(page, table, "/edit");
  await expect(words).toHaveText("Dry at last.");

  const elsewhere = readFileSync(file, "utf8").replace("Old boards.", "New boards.");
  writeFileSync(file, elsewhere);
  await words.focus();
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("Lost words.");
  await press(page, "Save");
  await expect(page.getByText(/changed on disk/).first()).toBeAttached();
  expect(readFileSync(file, "utf8")).toBe(elsewhere);
});

test("rows added on the board are saved in the browser and are there when it opens again", async ({ page, table }) => {
  const file = join(table.library, "quay.yaml");
  const added = page.locator("[role=button]:not([id^=rune-focus]), button").and(page.getByRole("button", { name: "Add", exact: true }));
  await open(page, table, "/edit");
  await press(page, "NPCs");
  await settledClick(added.nth(0));
  // A new NPC opens on their sheet, and the cards are one press away.
  await expect(page.getByRole("textbox", { name: "Mannerisms", exact: true })).toBeAttached();
  await press(page, "All NPCs");
  await expect(button(page, /^Person New/)).toBeAttached();
  await press(page, "Flow");
  await settledClick(added.nth(0));
  const words = page.getByRole("textbox", { name: "Text", exact: true });
  await words.focus();
  await page.keyboard.type("The tide turns at nine.");
  await settledClick(added.nth(1));
  await expect(button(page, /^Aim New aim/)).toBeAttached();
  await press(page, "Save");
  await expect.poll(() => readFileSync(file, "utf8")).toContain("The tide turns at nine.");
  expect(readFileSync(file, "utf8")).toContain("kind: world");

  await open(page, table, "/edit");
  await press(page, "Flow");
  await expect(button(page, /The tide turns at nine\./)).toBeAttached();
  await expect(button(page, /^Aim New aim/)).toBeAttached();
  await press(page, "NPCs");
  await press(page, "All NPCs");
  await expect(button(page, /^Person New/)).toBeAttached();
});

test("pictures and sounds are stored on the host, played, and removed", async ({ page, table }) => {
  const shelf = (kind: string) => {
    const folder = join(table.library, `library.${kind}`);
    return existsSync(folder) ? readdirSync(folder).sort() : [];
  };
  const add = async (...files: { name: string; mimeType: string; buffer: Buffer }[]) => {
    const chooser = page.waitForEvent("filechooser");
    await press(page, "Add");
    await (await chooser).setFiles(files);
  };
  await open(page, table, "/edit");
  await go(page, "Asset Library");
  await settledClick(page.getByRole("radio", { name: "Icons" }));
  await add({ name: "My pier (1).png", mimeType: "image/png", buffer: PIXEL });
  await expect.poll(() => shelf("icons")).toEqual(["My-pier--1.png"]);

  await settledClick(page.getByRole("radio", { name: "Amb" }));
  await add({ name: "tide.wav", mimeType: "audio/wav", buffer: tone() });
  await expect.poll(() => shelf("audio")).toEqual(["tide.loop.json", "tide.wav"]);
  const heard = page.waitForResponse((reply) => reply.url().includes("tide.wav"));
  await press(page, "Play");
  expect((await heard).status()).toBeLessThan(300);
  await expect(button(page, "Stop")).toBeAttached();

  await press(page, "Delete tide.wav");
  expect(shelf("audio")).toContain("tide.wav");
  await press(page, "Confirm delete tide.wav");
  await expect.poll(() => shelf("audio")).toEqual([]);
});

/** Two seconds of a plain note. */
function tone(): Buffer {
  const rate = 8000;
  const data = Buffer.alloc(rate * 4);
  for (let i = 0; i < rate * 2; i++) data.writeInt16LE(Math.round(8000 * Math.sin(i / 3)), i * 2);
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}

test("a chapter added to a shipped ruleset is still there when the page is opened again", async ({ page, table }) => {
  const rules = join(table.library, "../rulesets/ember-lite.json");
  await open(page, table, "/rules");
  await press(page, /^Ember-Lite\./);
  await press(page, "New chapter");
  await expect(page.getByRole("textbox", { name: "Chapter title" })).toHaveText("New chapter");
  await press(page, "GM");
  await expect(page.locator("[id^=rune-focus][aria-label=GM]")).toBeAttached();
  await press(page, "Save");
  await expect.poll(() => existsSync(rules)).toBe(true);
  const saved = JSON.parse(readFileSync(rules, "utf8"));
  expect(saved.chapter_order.at(-1)).toBe("chapter-8");
  expect(saved.chapter_words["chapter-8"]).toEqual({ title: "New chapter", audience: "gm" });

  await open(page, table, "/rules");
  await press(page, /^Ember-Lite\./);
  // One is the chapter. The other adds another.
  await expect(page.getByRole("button", { name: "New chapter", exact: true })).toHaveCount(2);
});

const SMOKE = JSON.stringify({ id: "wall", name: "Wall Rules", family: "blank", sheet: "written" });

test("a rule written in the book moves to the engine with the keyboard", async ({ page, table }) => {
  const rules = join(table.library, "../rulesets/wall.json");
  writeFileSync(rules, SMOKE);
  const reach = async (name: string | RegExp) => {
    await button(page, name).focus();
    await page.keyboard.press("Enter");
  };
  const type = async (name: string, words: string) => {
    await page.getByRole("textbox", { name, exact: true }).last().focus();
    await page.keyboard.type(words);
  };
  await open(page, table, "/rules");
  await reach(/^Wall Rules\./);
  await go(page, "Book");
  if (!(await button(page, "+ Resolution").count())) await reach("New chapter");
  await reach("+ Resolution");
  await expect(page.getByRole("textbox", { name: "Die", exact: true }).first()).toBeAttached();
  await type("Title", "Climb the wall");
  await type("Die", "20");
  await type("Count", "1");
  await reach("Move this rule to Engine");
  await expect(page.getByText("Give this check a target.").first()).toBeAttached();
  await type("Target", "12");
  await reach("Move this rule to Engine");
  await expect(page.getByText("The rule is in Engine. The wording stays here.").first()).toBeAttached();
  await expect(button(page, "Open in Engine · Climb the wall")).toBeAttached();
  await press(page, "Save");
  await expect.poll(() => readFileSync(rules, "utf8")).toContain('"player_action"');
});

test("Studio fits a laptop window and a phone", async ({ page, table }) => {
  const canvas = () => page.locator("canvas").first().boundingBox();
  await page.setViewportSize({ width: 1280, height: 700 });
  await open(page, table, "/edit");
  expect(await canvas()).toMatchObject({ width: 1280, height: 700 });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(button(page, "Show sidebar")).toBeAttached();
  await expect.poll(canvas).toMatchObject({ width: 390, height: 844 });
  // The phone gives the board the whole screen, and the navigation is one press away.
  await expect(page.getByRole("listitem", { name: "Overview" })).toHaveCount(0);
  await press(page, "Show sidebar");
  await expect(page.getByRole("listitem", { name: "Overview" })).toBeAttached();

  // A player on a phone can reach the line they type on.
  await page.goto(`${table.url}/join?k=guest-token`);
  await press(page, "Play as Ada");
  const send = await button(page, "Send").boundingBox();
  expect(send!.y + send!.height).toBeLessThanOrEqual(844);
});

test("a scenario is exported from the browser", async ({ page, table }) => {
  await open(page, table, "/edit");
  const [file] = await Promise.all([page.waitForEvent("download"), press(page, "Export JSON")]);
  expect(JSON.parse(readFileSync(await file.path(), "utf8")).locations).toHaveLength(2);
});

// Studio waits on some requests in the middle of a frame. Firefox runs queued tasks and messages
// meanwhile, and one that woke Studio there stopped it with "RefCell already borrowed".
test("nothing wakes Studio while it waits on a request", async ({ page, table }) => {
  await page.goto(`${table.url}/app?k=host-token`);
  await page.waitForFunction(() => !document.querySelector("#status"));
  const ran = await page.evaluate(
    () =>
      new Promise<string[]>((done) => {
        requestAnimationFrame(() => {
          const seen: string[] = [];
          let waiting = false;
          const note = (name: string) => () => seen.push(waiting ? `${name} too early` : name);
          const { port1, port2 } = new MessageChannel();
          port1.onmessage = note("message");
          port2.postMessage(null);
          const { scheduler } = window as unknown as {
            scheduler?: { postTask(run: () => void, options?: { signal: AbortSignal }): Promise<void> };
          };
          const calledOff = new AbortController();
          if (scheduler) {
            void scheduler.postTask(note("task"));
            scheduler.postTask(note("task called off"), { signal: calledOff.signal }).catch(() => {});
          }
          const request = new XMLHttpRequest();
          request.open("GET", "/api/library", false);
          waiting = true;
          request.send();
          waiting = false;
          calledOff.abort();
          setTimeout(() => done([scheduler ? "" : "task", ...seen].filter(Boolean).sort()), 500);
        });
      }),
  );
  expect(ran).toEqual(["message", "task"]);
});

test("every page of Studio opens in a browser", async ({ page, table }) => {
  const broken: string[] = [];
  page.on("console", (line) => {
    if (line.type() === "error" && line.text().includes("panicked")) broken.push(line.text().slice(0, 300));
  });
  page.on("pageerror", (error) => broken.push(error.message));
  await open(page, table, "/rules");
  await press(page, /^Ember-Lite\./);
  // The open ruleset has a list of pages of its own.
  await expect(page.getByRole("listitem", { name: "Project files", exact: true })).toBeAttached();
  const names = await page
    .getByRole("listitem")
    .evaluateAll((rows) => rows.map((row) => row.getAttribute("aria-label") ?? ""));
  expect(names).toContain("Try It");
  for (const name of names.filter((name) => name && !name.startsWith("Play"))) {
    // The GM desk folds the sidebar away.
    await expect(async () => {
      const folded = button(page, "Show sidebar");
      if (await folded.isVisible()) await settledClick(folded);
      await go(page, name, 1_000);
    }).toPass();
    // Two frames: one to change the page and one to draw it.
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(broken, name).toEqual([]);
  }
});
