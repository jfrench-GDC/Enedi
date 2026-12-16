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
