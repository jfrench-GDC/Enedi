import { test } from "@playwright/test";
import { execFile } from "node:child_process";
import { resolve } from "node:path";
import { promisify } from "node:util";

const root = resolve(__dirname, "../..");

/** Each script opens separate pages for the players and the GM, and restarts the host under them. */
async function play(script: string, browser: string) {
  await promisify(execFile)("node", [resolve(root, "core/tests", script)], {
    env: {
      ENEDI_HOST: resolve(root, "core/target/debug/enedi_host"),
      DM_STUDIO_WEB: resolve(root, "studio/target/web"),
      DM_ENGINE_DIR: resolve(root, "engine"),
      ENEDI_CATALOG_SCENARIO: resolve(root, "engine/scenarios/nightmare_dicebound.yaml"),
      ...process.env,
      ENEDI_BROWSER: browser,
    },
  });
}

test("two players and a GM keep a procedure table through a failed save and a restart", async ({ browserName }) => {
  await play("native_browser_reconnect.mjs", browserName);
});

test("a player, a second page and a GM keep a shipped adventure through a restart", async ({ browserName }) => {
  await play("native_catalog_reconnect.mjs", browserName);
});
