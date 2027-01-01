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

test("the headings and the demo come into view, and the demo plays to its end", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await page.locator("#play").scrollIntoViewIfNeeded();
  await expect(page.locator("#theater")).toBeVisible();
  await page.locator("#actions .act", { hasText: "Question the skiffman" }).click();
  await expect(page.locator("#actions .act", { hasText: "Ask for his knife" })).toBeVisible();
  // Always the first thing the page offers. Every run ends, well or badly, and the button for
  // another says "Try again" when Charles has died.
  const again = page.getByRole("button", { name: /^(Play|Try) again/ }).first();
  for (let turn = 0; turn < 80 && !(await again.isVisible()); turn += 1) {
    await page.locator("#actions .act:visible").first().click({ timeout: 5000 });
  }
  await expect(again).toBeVisible();
  for (const heading of await page.locator(".reveal").all()) {
    await heading.scrollIntoViewIfNeeded();
    await expect(heading).toHaveCSS("opacity", "1");
  }
  expect(errors).toEqual([]);
});

test("the waitlist says what is missing beside each question", async ({ page }) => {
  await page.goto("/");
  await page.locator("#waitlist-open").click();
  await expect(page.locator("#wl-step-title")).toBeFocused();
  await page.locator("#wl-next").click();
  await expect(page.locator("#wl-email-err")).toHaveText("Enter your email address.");
  await expect(page.locator("#wl-roles-err")).toHaveText("Choose at least one.");
  await expect(page.locator("#wl-status")).toHaveText("3 answers are needed before you continue.");
  await expect(page.locator("#wl-email")).toBeFocused();
  await expect(page.locator("#wl-email")).toHaveAttribute("aria-invalid", "true");
  await page.locator("#wl-email").fill("ada@example.com");
  await expect(page.locator("#wl-email-err")).toBeHidden();
});

test("the waitlist keeps a radio answer and hands over the answers as a file", async ({ page }) => {
  await page.goto("/");
  await page.locator("#waitlist-open").click();
  await page.locator("#wl-email").fill("ada@example.com");
  await page.locator("input[name=roles][value=gm]").check();
  await page.locator("input[name=consent_email]").check();
  await page.locator("#wl-next").click();
  await page.locator("#wl-research").click();
  await page.locator("input[name=gm_sell][value=maybe]").check();
  await page.locator("#wl-next").click();
  await expect(page.locator("[data-earnings]")).toHaveCount(3);
  await page.locator("#wl-back").click();
  await expect(page.locator("input[name=gm_sell][value=maybe]")).toBeChecked();
  await page.locator("#wl-rest").click();
  const download = page.waitForEvent("download");
  await page.locator("#wl-download").click();
  const chunks: Buffer[] = [];
  for await (const chunk of await (await download).createReadStream()) chunks.push(chunk as Buffer);
  const saved = JSON.parse(Buffer.concat(chunks).toString());
  expect(saved.answers).toEqual({ gm_sell: "maybe" });
  expect(saved.pricing_experiment.shown).toBe(true);
});

test("a signup that fails to send keeps what was typed and can be tried again", async ({ page }) => {
  let posts = 0;
  await page.route("**/collect", (route) => route.fulfill({ status: ++posts === 1 ? 500 : 200, body: "" }));
  await page.goto("/");
  await page.locator("#wl-form").evaluate((form) => form.setAttribute("data-endpoint", "/collect"));
  await page.locator("#waitlist-open").click();
  await page.locator("#wl-email").fill("ada@example.com");
  await page.locator("input[name=roles][value=player]").check();
  await page.locator("input[name=consent_email]").check();
  await page.locator("#wl-next").click();
  await expect(page.locator("#wl-status")).toContainText("We couldn't save your place");
  await expect(page.locator("#wl-email")).toHaveValue("ada@example.com");
  await page.locator("#wl-next", { hasText: "Try again" }).click();
  await expect(page.locator("#wl-step-title")).toHaveText("You're on the list.");
  expect(posts).toBe(2);
});
