import { expect, test } from "@playwright/test";
import { spawn, type ChildProcess } from "node:child_process";
import path from "node:path";

async function commandsReady(page: import("@playwright/test").Page) {
  await page.waitForFunction(() => Boolean((window as unknown as { DMCommands?: unknown }).DMCommands));
}

function pendingIds(page: import("@playwright/test").Page) {
  return page.evaluate(() => {
    const stored = JSON.parse(sessionStorage.getItem("dm-pending-command") || "{}") as Record<string, string>;
    return Object.values(stored);
  });
}

async function enterPlay(page: import("@playwright/test").Page) {
  const chargen = page.locator("#chargen");
  await expect(page.getByRole("heading", { name: "Ada" }).first()).toBeVisible();
  if (!(await chargen.evaluate((el) => el.classList.contains("hidden")))) {
    await page.locator("#cg-play").click();
    await expect(chargen).toHaveClass(/hidden/);
  }
  const theater = page.locator("#theater");
  if (await theater.isVisible().catch(() => false)) {
    await page.locator("#theater-ok").click();
  }
}

async function startLiveTable(): Promise<{ base: string; token: string; child: ChildProcess }> {
  const python = process.env.PYTHON || (process.platform === "win32" ? "python" : "python3");
  const child = spawn(python, [path.join(__dirname, "..", "live_table.py")], {
    cwd: path.join(__dirname, "..", "..", "engine"),
    env: {
      ...process.env,
      PYTHONPATH: path.join(__dirname, "..", "..", "engine"),
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const started = await new Promise<{ base: string; token: string }>((resolve, reject) => {
    let stdout = "";
    let stderr = "";
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      reject(new Error(`live table did not start: ${stderr}`));
    }, 30_000);
    child.stdout?.on("data", (chunk) => {
      stdout += String(chunk);
      const line = stdout.split("\n").find((row) => row.startsWith("{"));
      if (!line || settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(JSON.parse(line) as { base: string; token: string });
    });
    child.stderr?.on("data", (chunk) => {
      stderr += String(chunk);
    });
    child.on("exit", (code) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error(`live table exited ${code}: ${stderr}`));
    });
  });
  return { ...started, child };
}

test("the player desk offers Send", async ({ page }) => {
  await page.goto("/index.html");
  await expect(page).toHaveTitle(/controller/);
  await expect(page.locator("#commit")).toHaveText("Send");
});

test("the GM desk offers Advance", async ({ page }) => {
  await page.goto("/gm.html");
  await expect(page.getByRole("heading", { name: "DungeonMaster" })).toBeAttached();
  await expect(page.locator("#commit")).toHaveText("Advance");
  await expect(page.getByRole("button", { name: "End turn" })).toBeVisible();
});

test("the GM copy join control is wired", async ({ page }) => {
  await page.goto("/gm.html");
  await commandsReady(page);
  await expect(page.locator("#copy-join")).toHaveText("Copy join link");
  await page.locator("#copy-join").click();
  await expect(page.locator("#copy-join")).toHaveText("Copy join link");
});

// 22. The player desk, the GM desk, and the browser reuse an id, and the browser keeps every outstanding id.
test("the browser reuses a player id, a GM id, and every outstanding id", async ({ page }) => {
  test.setTimeout(120_000);
  const table = await startLiveTable();
  const seen: Record<string, string[]> = { "/api/act": [], "/api/gm/act": [] };
  const dropFirst = new Set<string>();
  await page.route("**/api/act", async (route) => {
    const body = route.request().postDataJSON() as { command_id?: string; action?: string };
    const commandId = String(body.command_id || "");
    seen["/api/act"].push(commandId);
    const key = `act:${body.action || ""}`;
    if (dropFirst.has(key)) {
      dropFirst.delete(key);
      await route.abort();
      return;
    }
    await route.continue();
  });
  await page.route("**/api/gm/act", async (route) => {
    const body = route.request().postDataJSON() as { command_id?: string; op?: string };
    const commandId = String(body.command_id || "");
    seen["/api/gm/act"].push(commandId);
    if (dropFirst.has("gm:end_turn")) {
      dropFirst.delete("gm:end_turn");
      await route.abort();
      return;
    }
    await route.continue();
  });

  try {
    await page.goto(`${table.base}/?k=${table.token}`);
    await commandsReady(page);
    await enterPlay(page);
    const mark = page.getByRole("button", { name: "Mark" });
    const gain = page.getByRole("button", { name: "Gain" });
    await expect(mark).toBeVisible();
    await expect(gain).toBeVisible();

    dropFirst.add("act:mark");
    await mark.click();
    await expect.poll(() => seen["/api/act"].length).toBe(1);
    const playerMark = seen["/api/act"][0];
    expect(playerMark).toBeTruthy();
    await expect(page.locator("#error")).toContainText("Can't reach the table.");

    dropFirst.add("act:gain");
    await expect(gain).toBeEnabled();
    await gain.click();
    await expect.poll(() => seen["/api/act"].length).toBe(2);
    const playerGain = seen["/api/act"][1];
    expect(playerGain).not.toBe(playerMark);
    expect(await pendingIds(page)).toEqual(expect.arrayContaining([playerMark, playerGain]));

    await expect(mark).toBeEnabled();
    await mark.click();
    await expect.poll(() => seen["/api/act"].length).toBe(3);
    expect(seen["/api/act"][2]).toBe(playerMark);
    await enterPlay(page);
    await expect.poll(async () => await pendingIds(page)).toEqual([playerGain]);

    await page.goto(`${table.base}/gm?k=${table.token}`);
    await commandsReady(page);
    const endTurn = page.getByRole("button", { name: "End turn" });
    await expect(endTurn).toBeVisible();
    dropFirst.add("gm:end_turn");
    await endTurn.click();
    await expect.poll(() => seen["/api/gm/act"].length).toBe(1);
    const gmFirst = seen["/api/gm/act"][0];
    expect(gmFirst).toBeTruthy();
    await expect(page.locator("#error")).toContainText("Can't reach the table.");
    expect(await pendingIds(page)).toEqual(expect.arrayContaining([playerGain, gmFirst]));
    await expect(endTurn).toBeEnabled();
    await endTurn.click();
    await expect.poll(() => seen["/api/gm/act"].length).toBe(2);
    expect(seen["/api/gm/act"][1]).toBe(gmFirst);
    await expect.poll(async () => await pendingIds(page)).toEqual([playerGain]);
    expect(new Set([playerMark, playerGain, gmFirst]).size).toBe(3);
  } finally {
    table.child.kill();
  }
});

test("the GM desk ends the turn with the keyboard", async ({ page }) => {
  test.setTimeout(120_000);
  const table = await startLiveTable();
  try {
    await page.goto(`${table.base}/gm?k=${table.token}`);
    await commandsReady(page);
    const endTurn = page.getByRole("button", { name: "End turn" });
    await expect(endTurn).toBeVisible();
    await page.locator("#input").focus();
    for (let step = 0; step < 8; step += 1) {
      if (await endTurn.evaluate((el) => el === document.activeElement)) break;
      await page.keyboard.press("Tab");
    }
    await expect(endTurn).toBeFocused();
    const posted = page.waitForRequest(
      (request) => request.url().includes("/api/gm/act") && request.method() === "POST",
    );
    await page.keyboard.press("Enter");
    const request = await posted;
    const body = request.postDataJSON() as { op?: string; command_id?: string };
    expect(body.op).toBe("end_turn");
    expect(body.command_id).toBeTruthy();
  } finally {
    table.child.kill();
  }
});

test("the player desk sends with the keyboard", async ({ page }) => {
  await page.goto("/index.html");
  await commandsReady(page);
  await page.locator("#input").focus();
  await expect(page.locator("#input")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.locator("#commit")).toBeFocused();
});

test("an unreachable table is reported and leaves the composer", async ({ page }) => {
  await page.goto("/index.html");
  await commandsReady(page);
  await expect(page.locator("#error")).toContainText("Can't reach the table.");
  await expect(page.locator("#input")).toBeEnabled();
});

test("a reachable player table refusal is shown", async ({ page }) => {
  await page.route("**/api/state", async (route) => {
    await route.fulfill({
      status: 500,
      contentType: "application/json",
      body: JSON.stringify({ error: "The table refused this seat." }),
    });
  });
  await page.goto("/index.html");
  await commandsReady(page);
  await expect(page.locator("#error")).toContainText("The table refused this seat.");
  await expect(page.locator("#error")).not.toContainText("Can't reach the table.");
});

test("a reachable GM table refusal is shown", async ({ page }) => {
  await page.route("**/api/state", async (route) => {
    await route.fulfill({
      status: 401,
      contentType: "application/json",
      body: JSON.stringify({ error: "Sign in to this table." }),
    });
  });
  await page.goto("/gm.html");
  await commandsReady(page);
  await expect(page.locator("#error")).toContainText("Sign in to this table.");
  await expect(page.locator("#error")).not.toContainText("Cannot reach the PC.");
});

test("an unreachable join page reports the missing table", async ({ page }) => {
  await page.goto("/join.html");
  await expect(page.locator("#err")).toContainText("Cannot reach the table.");
  await expect(page.locator("#err")).not.toContainText("Error response");
});

test("a client version mismatch refuses the desk", async ({ page }) => {
  await page.route("**/api/protocol", async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ schema: 1, client: 99 }),
    });
  });
  await page.goto("/index.html");
  await commandsReady(page);
  await expect(page.locator("#error")).toContainText("client 99");
});

test("the phone's bottom tabs open their surface", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.route("**/api/state", async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ scene: { title: "A room" }, transcript: [] }),
    });
  });
  await page.goto("/index.html");
  await commandsReady(page);
  const dock = page.getByRole("navigation", { name: "Player surfaces" });
  await expect(page.locator("#tab-hand")).toBeVisible();
  await dock.getByRole("button", { name: "You" }).click();
  await expect(page.locator("#tab-you")).toBeVisible();
  await expect(page.locator("#tab-hand")).toBeHidden();
  await dock.getByRole("button", { name: "Story" }).click();
  await expect(page.locator("#tab-hand")).toBeVisible();
});
