// Firefox starts sound only when the machine has an audio device. Without one, run a
// silent one first: pulseaudio --start; pactl load-module module-null-sink
import { type Page, expect, test } from "@playwright/test";

/** A page whose microphone hums, waits for ever, or is refused. */
async function desk(page: Page, microphone: "hums" | "waits" | "blocked", reply: object = {}) {
  const heard: { kind: string; sound: Buffer }[] = [];
  await page.addInitScript((kind) => {
    const live: MediaStreamTrack[] = [];
    Object.assign(window, { live });
    // WebKit may drop navigator.mediaDevices and make a new one, without anything set on it.
    MediaDevices.prototype.getUserMedia = async () => {
      if (kind === "blocked") throw new DOMException("no", "NotAllowedError");
      if (kind === "waits") await new Promise(() => {});
      const context = new AudioContext();
      const hum = context.createOscillator();
      const out = context.createMediaStreamDestination();
      hum.connect(out);
      hum.start();
      live.push(...out.stream.getTracks());
      return out.stream;
    };
  }, microphone);
  await page.route("**/api/protocol", (route) => route.fulfill({ json: { schema: 1, client: 1 } }));
  await page.route("**/api/state", (route) => route.fulfill({ json: { seated: true } }));
  await page.route("**/api/voice", (route) => route.fulfill({ json: { ok: true, detail: "ready" } }));
  await page.route("**/api/transcribe", (route) => {
    const request = route.request();
    heard.push({ kind: request.headers()["content-type"], sound: request.postDataBuffer() ?? Buffer.alloc(0) });
    return route.fulfill({ json: reply });
  });
  await page.goto("/index.html");
  await expect(page.locator("#mic")).toBeEnabled();
  await page.requestGC();
  return heard;
}

const open = (page: Page) =>
  page.evaluate(() =>
    (window as unknown as { live: MediaStreamTrack[] }).live.filter((track) => track.readyState === "live").length,
  );

test("spoken words wait in the composer and are not sent", async ({ page }) => {
  let sent = 0;
  await page.route("**/api/act", (route) => ((sent += 1), route.abort()));
  const heard = await desk(page, "hums", { ok: true, text: "I knock twice.", ms: 900 });
  await page.locator("#input").fill("Quietly,");
  await page.locator("#mic").click();
  await expect(page.locator("#mic-note")).toContainText("Listening");
  await page.waitForTimeout(500);
  await page.locator("#mic").click();
  await expect(page.locator("#input")).toHaveValue("Quietly, I knock twice.");
  await expect(page.locator("#mic")).toHaveText("Voice");
  expect(heard).toHaveLength(1);
  expect(heard[0].sound.subarray(0, 4).toString()).toBe("RIFF");
  expect(heard[0].sound.length).toBeGreaterThan(4_000);
  expect(await open(page)).toBe(0);
  expect(sent).toBe(0);
});

test("Escape cancels a recording and lets the microphone go", async ({ page }) => {
  const heard = await desk(page, "hums");
  await page.locator("#mic").click();
  await expect(page.locator("#mic-note")).toContainText("Listening");
  expect(await open(page)).toBe(1);
  await page.keyboard.press("Escape");
  await expect(page.locator("#mic-note")).toHaveText("Recording cancelled.");
  await expect(page.locator("#mic")).toHaveText("Voice");
  expect(await open(page)).toBe(0);
  expect(heard).toHaveLength(0);
});

test("a blocked microphone says what to do and the line can still be typed", async ({ page }) => {
  await desk(page, "blocked");
  await page.locator("#mic").click();
  await expect(page.locator("#mic-note")).toContainText("The microphone is blocked for this page");
  await expect(page.locator("#mic")).toHaveText("Voice");
  await expect(page.locator("#input")).toBeEnabled();
});

test("a question the player has not answered can be cancelled", async ({ page }) => {
  await desk(page, "waits");
  await page.locator("#mic").click();
  await expect(page.locator("#mic-note")).toContainText("Waiting for the microphone");
  await page.keyboard.press("Escape");
  await expect(page.locator("#mic-note")).toHaveText("Recording cancelled.");
});

test("a host that cannot write the words down leaves the draft and offers another try", async ({ page }) => {
  await desk(page, "hums", { error: "Dictation is not installed on this host." });
  await page.locator("#input").fill("I wait.");
  await page.locator("#mic").click();
  await expect(page.locator("#mic-note")).toContainText("Listening");
  await page.waitForTimeout(300);
  await page.locator("#mic").click();
  await expect(page.locator("#mic-note")).toContainText("Dictation is not installed on this host. Tap Voice to try again");
  await expect(page.locator("#input")).toHaveValue("I wait.");
  await expect(page.locator("#mic")).toBeEnabled();
});

test("a page that may not record sends a file instead", async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(window, "isSecureContext", { value: false }));
  const heard = await desk(page, "hums", { ok: true, text: "I listen at the door." });
  await expect(page.locator("#mic-note")).toContainText("send a recording");
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.locator("#mic").click()]);
  await chooser.setFiles({ name: "line.m4a", mimeType: "audio/mp4", buffer: Buffer.from("a recording") });
  await expect(page.locator("#input")).toHaveValue("I listen at the door.");
  expect(heard.map((sent) => sent.kind)).toEqual(["audio/mp4"]);
});
