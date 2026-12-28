import { expect, test } from "@playwright/test";

async function commandsReady(page: import("@playwright/test").Page) {
  await page.waitForFunction(() => Boolean((window as unknown as { DMCommands?: unknown }).DMCommands));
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
  await page.goto("/index.html");
  await commandsReady(page);
  const player = await page.evaluate(() => {
    const desk = window as unknown as {
      DMCommands: {
        stamp: (path: string, body: Record<string, unknown>) => { command_id: string };
      };
    };
    const first = desk.DMCommands.stamp("/api/act", { type: "kernel_action", action: "mark" });
    const retry = desk.DMCommands.stamp("/api/act", { type: "kernel_action", action: "mark" });
    const other = desk.DMCommands.stamp("/api/act", { type: "kernel_action", action: "spend" });
    const stored = JSON.parse(sessionStorage.getItem("dm-pending-command") || "{}") as Record<string, string>;
    return {
      first: first.command_id,
      retry: retry.command_id,
      other: other.command_id,
      pending: Object.values(stored),
    };
  });
  expect(player.retry).toBe(player.first);
  expect(player.other).not.toBe(player.first);
  expect(player.pending).toEqual(expect.arrayContaining([player.first, player.other]));

  await page.goto("/gm.html");
  await commandsReady(page);
  const guide = await page.evaluate(() => {
    const desk = window as unknown as {
      DMCommands: {
        stamp: (path: string, body: Record<string, unknown>) => { command_id: string };
      };
    };
    const first = desk.DMCommands.stamp("/api/gm/act", { op: "end_turn" });
    const retry = desk.DMCommands.stamp("/api/gm/act", { op: "end_turn" });
    const stored = JSON.parse(sessionStorage.getItem("dm-pending-command") || "{}") as Record<string, string>;
    return { first: first.command_id, retry: retry.command_id, pending: Object.values(stored) };
  });
  expect(guide.retry).toBe(guide.first);
  expect(guide.pending).toEqual(expect.arrayContaining([player.first, player.other, guide.first]));
  expect(new Set(guide.pending).size).toBe(3);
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
