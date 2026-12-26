// Load a join-link wasm desk and fail if the Studio account overlay is drawn.
import { chromium } from "../../e2e/node_modules/playwright/index.mjs";

const joinUrl = process.env.ENEDI_JOIN_URL;
if (!joinUrl) {
  throw new Error("set ENEDI_JOIN_URL");
}

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 1200 } });
  const wasm = page.waitForResponse(
    (response) => response.url().includes("app_bg.wasm") && response.ok(),
    { timeout: 30000 },
  );
  await page.goto(joinUrl, { waitUntil: "domcontentloaded" });
  await wasm;
  await page.waitForFunction(() => !document.querySelector("#status"), null, { timeout: 30000 });
  await page.waitForTimeout(400);
  const html = await page.content();
  if (!html.includes("app.js")) {
    throw new Error("the join page did not load the wasm desk");
  }
  const text = await page.locator("body").innerText();
  if (text.includes("Sign in to play") || html.includes("Sign in to play")) {
    throw new Error("the wasm join desk still draws the account overlay");
  }
  if ((await page.getByText("Sign in to play").count()) > 0) {
    throw new Error("the wasm join desk still exposes the sign-in overlay");
  }
  const seated =
    text.includes("Choose a seat") ||
    text.includes("Play as") ||
    (await page.getByRole("button", { name: /Play as / }).count()) > 0;
  if (!seated) {
    throw new Error(`the wasm join desk did not open: ${text.slice(0, 400)}`);
  }
  console.log("join overlay absent");
} finally {
  await browser.close();
}
