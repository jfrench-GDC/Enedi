// Presses on a desk page. The page draws its own buttons on a canvas, so a press
// that lands while it is redrawing is lost. A person would press again; so do these.
// Nothing is pressed again once the page has sent a request, so a refusal still shows.

/** Wait until a button is lit and has stopped moving, then press it. */
export async function press(button) {
  const one = button.first();
  const page = one.page();
  await one.waitFor({ timeout: 15000 });
  const late = Date.now() + 15000;
  let before = null;
  for (;;) {
    const lit = await one.isEnabled();
    const place = JSON.stringify(await one.boundingBox());
    if (lit && place === before) break;
    if (Date.now() > late) throw new Error(`${lit ? "still moving" : "still greyed out"}: ${button}`);
    before = place;
    await page.waitForTimeout(100);
  }
  await one.click({ force: true });
}

/** Press a button until what it opens is on the page. */
export async function pressFor(button, sign) {
  const late = Date.now() + 45000;
  while (Date.now() < late) {
    if (await button.count()) await press(button);
    const shown = await sign.first().waitFor({ timeout: 5000 }).then(() => true, () => false);
    if (shown) return;
  }
  throw new Error(`pressing ${button} never showed ${sign}`);
}

/** Press a button until the page posts to `path`, and return the host's reply. */
export async function pressToSend(button, path) {
  const page = button.page();
  for (let tries = 0; tries < 4; tries++) {
    const sent = page
      .waitForRequest(
        (request) => request.method() === "POST" && new URL(request.url()).pathname === path,
        { timeout: 6000 },
      )
      .catch(() => null);
    await press(button);
    const request = await sent;
    if (!request) continue;
    const reply = await request.response();
    if (!reply) throw new Error(`${path} got no reply`);
    return reply;
  }
  throw new Error(`pressing ${button} never sent ${path}`);
}
