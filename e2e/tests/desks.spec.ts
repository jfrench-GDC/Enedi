import { expect, test } from "@playwright/test";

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

// 22. The player desk, the GM desk, and the browser reuse an id, and the browser keeps every outstanding id.
test("the browser reuses a player id, a GM id, and every outstanding id", async ({ page }) => {
  await page.goto("/index.html");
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
