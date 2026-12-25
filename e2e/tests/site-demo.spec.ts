import { expect, test } from "@playwright/test";

test("the marketing demo keeps the light press and opens a place from the keyboard", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("body")).toHaveClass(/press/);
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(245, 232, 208)");
  const first = page.locator("#minster-map button").first();
  await first.focus();
  await expect(first).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(first).toHaveAttribute("aria-pressed", "true");
});

test("the waitlist dialog opens from the keyboard", async ({ page }) => {
  await page.goto("/");
  const trigger = page.locator("#waitlist-open");
  await trigger.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#waitlist")).toBeVisible();
  await expect(page.locator("#wl-email")).toBeVisible();
});

test("reopening the waitlist keeps the preview invite", async ({ page }) => {
  await page.goto("/");
  await page.locator("#waitlist-open").click();
  await page.locator("#wl-email").fill("ada@example.com");
  await page.locator("input[name=roles][value=player]").check();
  await page.locator("input[name=consent_email]").check();
  await page.locator("#wl-next").click();
  await expect(page.locator("#wl-step-title")).toContainText("Sign-ups aren't connected yet");
  await page.locator("[data-wl-close]").click();
  await page.locator("#waitlist-open").click();
  await expect(page.locator("#wl-step-title")).toContainText("Sign-ups aren't connected yet");
  await expect(page.locator("#wl-email")).toHaveCount(0);
});

test("research Finish does not ask for the email again", async ({ page }) => {
  await page.goto("/");
  await page.locator("#waitlist-open").click();
  await page.locator("#wl-email").fill("ada@example.com");
  await page.locator("input[name=roles][value=player]").check();
  await page.locator("input[name=consent_email]").check();
  await page.locator("#wl-next").click();
  await page.locator("#wl-research").click();
  await expect(page.locator("#wl-next")).toHaveText(/Next|Finish/);
  await page.locator("#wl-rest").click();
  await expect(page.locator("#wl-status")).not.toContainText("Enter your email address.");
  await expect(page.locator("#wl-step-title")).toContainText("Finished, but nothing was sent");
});

test("the walkthrough film opens from the keyboard", async ({ page }) => {
  await page.goto("/");
  const trigger = page.locator("button.film-open[data-film]");
  await trigger.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#walkthrough")).toBeVisible();
});
