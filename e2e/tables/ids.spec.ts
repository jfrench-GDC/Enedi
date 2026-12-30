import { expect, test, type Page } from "@playwright/test";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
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
- id: mark
  label: Mark
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
- id: gain
  label: Gain
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
- id: vow
  label: Vow
  player_action: true
  automation_level: adjudicated
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
`;

function pendingIds(page: Page) {
  return page.evaluate(() =>
    Object.values(JSON.parse(sessionStorage.getItem("dm-pending-command") || "{}") as Record<string, string>),
  );
}

// 22. The player's desk, the GM's desk and the browser reuse an id, and the browser keeps every outstanding id.
test("the browser reuses a player id, a GM id, and every outstanding id", async ({ page }) => {
  const folder = mkdtempSync(join(tmpdir(), "enedi-ids-"));
  writeFileSync(join(folder, "harbour.yaml"), SCENARIO);
  const host = spawn(
    process.env.ENEDI_HOST ?? resolve(root, "core/target/debug/enedi_host"),
    ["--db", join(folder, "table.sqlite"), "--campaign", "harbour", "--scenario", join(folder, "harbour.yaml"), "--bind", "127.0.0.1:0"],
    {
      env: {
        DM_STUDIO_WEB: resolve(root, "studio/target/web"),
        ...process.env,
        ENEDI_HOST_TOKEN: "host-token",
        ENEDI_GUEST_TOKEN: "guest-token",
        DM_TABLE_MANUAL: "1",
      },
    },
  );
  const opened = new Promise<string>((found, failed) => {
    let said = "";
    host.stderr.on("data", (chunk) => (said += chunk));
    host.on("exit", (code) => failed(new Error(`the host exited with ${code}: ${said}`)));
    host.stdout.on("data", (chunk) => {
      const line = String(chunk).match(/enedi-host (\S+)/);
      if (line) found(line[1]);
    });
  });
  // Every id each route was sent, and the commands whose first request never arrives.
  const sent: Record<string, string[]> = { mark: [], gain: [], procedure_answer: [] };
  const lost = new Set(["mark", "gain", "procedure_answer"]);
  await page.route(/\/api\/(gm\/)?act$/, async (route) => {
    const body = route.request().postDataJSON() as { command_id?: string; action?: string; op?: string };
    const command = body.action ?? body.op ?? "";
    sent[command]?.push(body.command_id ?? "");
    await (lost.delete(command) ? route.abort() : route.continue());
  });
  const button = (name: string | RegExp) => page.getByRole("button", { name }).first();

  try {
    const base = `http://${await opened}`;
    await page.goto(`${base}/join?k=guest-token`);
    await pressToSend(button(/Ada/), "/api/seats/claim");
    await expect(button("Mark")).toBeVisible({ timeout: 20_000 });

    // Two actions are lost on the way. The browser keeps an id for each.
    await expect(button("Mark")).toBeEnabled({ timeout: 20_000 });
    await button("Mark").press("Enter");
    await expect.poll(() => sent.mark.length, { timeout: 20_000 }).toBe(1);
    await expect(button("Gain")).toBeEnabled({ timeout: 20_000 });
    await button("Gain").press("Enter");
    await expect.poll(() => sent.gain.length, { timeout: 20_000 }).toBe(1);
    const [mark] = sent.mark;
    const [gain] = sent.gain;
    expect(new Set([mark, gain, ""]).size).toBe(3);
    await expect.poll(async () => (await pendingIds(page)).sort()).toEqual([gain, mark].sort());

    // Pressed again, Mark goes with the id it had. Gain's id is still kept.
    await button("Mark").press("Enter");
    await expect.poll(() => sent.mark, { timeout: 20_000 }).toEqual([mark, mark]);
    await expect.poll(() => pendingIds(page)).toEqual([gain]);

    // A vow waits for the GM. The GM's desk in the same browser does the same with its answer.
    await expect(button("Vow")).toBeEnabled({ timeout: 20_000 });
    const heard = page.waitForResponse((reply) => reply.url().endsWith("/api/act"));
    await pressToSend(button("Vow"), "/api/act");
    expect((await heard).status()).toBe(200);
    await page.goto(`${base}/gm?k=host-token`);
    await expect(button(/Approve/)).toBeVisible({ timeout: 30_000 });
    await button(/Approve/).press("Enter");
    await expect.poll(() => sent.procedure_answer.length, { timeout: 20_000 }).toBe(1);
    const [answer] = sent.procedure_answer;
    expect(new Set([mark, gain, answer, ""]).size).toBe(4);
    expect(await pendingIds(page)).toEqual(expect.arrayContaining([gain, answer]));
    await expect(button(/Approve/)).toBeEnabled({ timeout: 20_000 });
    await button(/Approve/).press("Enter");
    await expect.poll(() => sent.procedure_answer, { timeout: 20_000 }).toEqual([answer, answer]);
    await expect.poll(async () => (await pendingIds(page)).includes(answer)).toBe(false);
    expect(await pendingIds(page)).toContain(gain);
  } finally {
    host.kill();
    rmSync(folder, { recursive: true, force: true });
  }
});
