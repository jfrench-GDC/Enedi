import { expect, test } from "@playwright/test";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pressToSend } from "../../core/tests/desk_press.mjs";

const root = resolve(__dirname, "../..");

const SCENARIO = `
id: harbour
title: The Harbour
ruleset: harbour-rules
starting_location: quay
locations:
- {id: quay, name: The Quay, description: Wet boards., exits: []}
party: [{id: ada, name: Ada}]
procedures:
- id: wait
  steps: [{op: emit, event: waited, for: narrative}]
`;

test("a player stops the GM's reply and asks again", async ({ page }) => {
  const folder = mkdtempSync(join(tmpdir(), "enedi-stop-"));
  writeFileSync(join(folder, "harbour.yaml"), SCENARIO);
  // The model holds every reply until the test lets it speak.
  const held: ServerResponse[] = [];
  const model = createServer((request, response) => {
    let asked = "";
    request.on("data", (chunk) => (asked += chunk)).on("end", () => {
      held.push(response);
      // The table first asks which press a line means. Here it means none.
      if (asked.includes("You match a player's typed words")) say('{"choice": 0, "to": 0}');
    });
  });
  await new Promise<void>((done) => model.listen(0, "127.0.0.1", done));
  const say = (words: string) => {
    const reply = held.shift();
    reply?.writeHead(200, { "Content-Type": "application/json" });
    reply?.end(JSON.stringify({ choices: [{ message: { content: words } }] }));
  };
  const host = spawn(
    process.env.ENEDI_HOST ?? resolve(root, "core/target/debug/enedi_host"),
    ["--db", join(folder, "table.sqlite"), "--campaign", "harbour", "--scenario", join(folder, "harbour.yaml"), "--bind", "127.0.0.1:0"],
    {
      env: {
        DM_STUDIO_WEB: resolve(root, "studio/target/web"),
        ...process.env,
        ENEDI_HOST_TOKEN: "host-token",
        ENEDI_GUEST_TOKEN: "guest-token",
        DM_PROVIDER: "openai",
        DM_OPENAI_URL: `http://127.0.0.1:${(model.address() as AddressInfo).port}/v1`,
        DM_OPENAI_KEY: "unused",
      },
    },
  );
  try {
    const address = await new Promise<string>((found, failed) => {
      host.on("exit", (code) => failed(new Error(`the host exited with ${code}`)));
      host.stdout.on("data", (chunk) => {
        const line = String(chunk).match(/enedi-host (\S+)/);
        if (line) found(line[1]);
      });
    });
    await page.goto(`http://${address}/join?k=guest-token`);
    const button = (name: string | RegExp) => page.getByRole("button", { name }).first();
    await pressToSend(button(/Ada/), "/api/seats/claim");
    // Studio draws its own fields, so a line is typed and not filled in.
    const line = page.getByRole("textbox", { name: "Talk, look, act…" });
    await line.focus();
    await page.keyboard.type("I listen at the door.", { delay: 20 });
    await button("Send").press("Enter");
    await expect.poll(() => held.length, { timeout: 20_000 }).toBe(1);
    await pressToSend(button("Stop the GM"), "/api/turn/stop");
    await expect(page.getByText(/The GM was stopped/).first()).toBeVisible({ timeout: 20_000 });
    await expect(button("Stop the GM")).toHaveCount(0);

    // The late reply is for nobody. The line is back in its box, to ask again.
    say("You fall into the sea.");
    await expect(line).toHaveValue("I listen at the door.");
    await button("Send").press("Enter");
    await expect.poll(() => held.length, { timeout: 20_000 }).toBe(1);
    say("Someone hums behind it.");
    await expect(page.getByText(/Someone hums behind it/).first()).toBeAttached({ timeout: 20_000 });
    await expect(page.getByText(/fall into the sea/)).toHaveCount(0);
  } finally {
    host.kill();
    model.close();
    model.closeAllConnections();
    rmSync(folder, { recursive: true, force: true });
  }
});
