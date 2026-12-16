import { expect, test } from "@playwright/test";

test("the marketing homepage is the light press", async ({ page }) => {
  await page.goto("/");

  await expect(page.locator("body")).toHaveClass(/press/);
  await expect(page.locator("body")).toHaveCSS(
    "background-color",
    "rgb(245, 232, 208)",
  );
  await expect(page.locator(".mast-name img")).toHaveAttribute(
    "alt",
    "Enedi Engine",
  );
  await expect(page.locator(".stones img")).toBeVisible();
  await expect(
    page.locator(".hero").getByRole("link", { name: "Play the demo" }),
  ).toBeVisible();
});
