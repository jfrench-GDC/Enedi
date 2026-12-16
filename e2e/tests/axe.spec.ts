import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test("axe reports a control with no accessible name", async ({ page }) => {
  await page.setContent(
    "<!DOCTYPE html><html lang='en'><head><title>Broken</title></head><body><button></button></body></html>",
  );
  const results = await new AxeBuilder({ page }).analyze();
  expect(results.violations.length).toBeGreaterThan(0);
});

test("axe accepts a named control", async ({ page }) => {
  await page.setContent(
    "<!DOCTYPE html><html lang='en'><head><title>Ready</title></head><body><button>Save</button></body></html>",
  );
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa"])
    .analyze();
  expect(results.violations).toEqual([]);
});
