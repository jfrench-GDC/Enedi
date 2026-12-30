// node admin-check.mjs <package.json beside node_modules>   Only for a temporary copy.
// DATABASE_URL, AUTH and API in the environment. Tries hiding and editing over the Data API.
import { createRequire } from 'node:module';
import { randomBytes } from 'node:crypto';
import assert from 'node:assert/strict';
const pg = createRequire(process.argv[2])('pg');
const { AUTH, API, LIVE_HOST } = process.env;
assert(API && !API.includes(LIVE_HOST), 'refusing the live Data API');
assert(!process.env.DATABASE_URL.includes(LIVE_HOST), 'refusing the live database');
const db = new pg.Client({ connectionString: process.env.DATABASE_URL });
await db.connect();
const ORIGIN = 'http://localhost';
const run = randomBytes(4).toString('hex');
const say = (words) => console.log('ok   ' + words);
async function tokenFrom(url, headers) {
  const r = await fetch(url, { headers: { Origin: ORIGIN, ...headers } });
  const body = await r.json().catch(() => ({}));
  const token = r.headers.get('set-auth-jwt') || body?.token || body?.session?.token;
  assert(token, `no token: ${r.status}`);
  return token;
}
async function account(name, role) {
  const email = `listing-check-${name}-${run}@example.com`, password = randomBytes(16).toString('hex');
  const post = (path, body) => fetch(`${AUTH}/${path}`, {
    method: 'POST', headers: { 'content-type': 'application/json', Origin: ORIGIN }, body: JSON.stringify(body) });
  for (let i = 0; ; i++) {
    const r = await post('sign-up/email', { name: `Listing check ${name}`, email, password });
    if (r.ok) break;
    assert(i < 30 && (r.status >= 500 || r.status === 404), `sign-up ${r.status}`);
    await new Promise((go) => setTimeout(go, 3000));
  }
  await db.query('update neon_auth."user" set "emailVerified" = true, role = $2 where email = $1', [email, role]);
  const r = await post('sign-in/email', { email, password });
  const cookie = r.headers.getSetCookie().map((c) => c.split(';')[0]).find((c) => c.includes('session_token'));
  assert(cookie, `sign-in ${r.status}`);
  return tokenFrom(`${AUTH}/get-session`, { Cookie: cookie });
}
async function rest(token, method, path, body) {
  const r = await fetch(`${API}/${path}`, { method,
    headers: { Authorization: `Bearer ${token}`, Prefer: 'return=minimal', 'content-type': 'application/json' },
    body: body && JSON.stringify(body) });
  const text = await r.text();
  let json; try { json = JSON.parse(text); } catch {}
  return { status: r.status, ok: r.ok, json, text: text.slice(0, 300) };
}
const good = (r, what) => { assert(r.ok, `${what}: ${r.status} ${r.text}`); return r.json; };
try {
  const player = await account('player', 'user'), admin = await account('admin', 'admin');
  const nobody = await tokenFrom(`${AUTH}/token/anonymous`, {});
  say('signed in a player and an admin, and opened the shop signed out');
  const id = (await db.query(
    `insert into public.shop_submissions (owner_id, kind, item_id, title, status, price_minor, price_currency)
     values ('listing-check', 'scenario', 'check-${run}', 'Before', 'approved', 450, 'GBP') returning id`)).rows[0].id;
  const hide = { item_kind: 'scenario', item: 'ember-hollow', hide: true };
  const words = { new_title: 'After', new_summary: 'New words', new_credits: { author: 'Mira' }, new_price_minor: 700, new_price_currency: 'EUR' };
  const catalog = { item_kind: 'scenario', item: 'ember-hollow', ...words, new_picture: null };
  const listing = { submission: id, ...words, new_picture: null };
  for (const [who, token] of [['signed out', nobody], ['a player', player]]) {
    for (const [path, body] of [['rpc/admin_hide_catalog', hide], ['rpc/admin_edit_catalog', catalog],
      ['rpc/admin_edit_listing', listing], ['rpc/admin_add_picture', { data: 'abc' }],
      ['shop_catalog', { kind: 'scenario', item_id: 'x', hidden: true }]]) {
      const r = await rest(token, 'POST', path, body);
      assert([401, 403].includes(r.status), `${who} on ${path}: ${r.status} ${r.text}`);
    }
  }
  say('refused every change from someone signed out and from a player');
  const data = randomBytes(1_000_000).toString('base64');
  const picture = good(await rest(admin, 'POST', 'rpc/admin_add_picture', { data }), 'picture');
  assert.match(String(picture), /^[0-9a-f-]{36}$/);
  good(await rest(admin, 'POST', 'rpc/admin_hide_catalog', hide), 'hide');
  good(await rest(admin, 'POST', 'rpc/admin_edit_catalog', { ...catalog, new_picture: picture }), 'edit built-in');
  good(await rest(admin, 'POST', 'rpc/admin_edit_listing', { ...listing, new_picture: picture }), 'edit listing');
  say('the admin added a 1 MB picture, hid a built-in item and edited both kinds of listing');
  const [row] = good(await rest(nobody, 'GET', 'shop_catalog?select=*&limit=500'), 'read catalog').filter((r) => r.item_id === 'ember-hollow');
  assert(row.hidden && row.title === 'After' && row.price_minor === 700 && row.price_currency === 'EUR' && row.picture_id === picture);
  const [seen] = good(await rest(player, 'GET', `shop_listings?select=*&id=eq.${id}`), 'read listings');
  assert(seen.title === 'After' && seen.price_minor === 700 && seen.price_currency === 'EUR' && seen.picture_id === picture);
  const [pic] = good(await rest(nobody, 'GET', `shop_pictures?select=id,data&id=eq.${picture}`), 'read picture');
  assert.equal(pic.data, data);
  say('players see the new words, prices and picture');
  good(await rest(admin, 'POST', 'rpc/admin_hide_catalog', { ...hide, hide: false }), 'bring back');
  const edits = (await db.query('select count(*)::int as n from public.shop_edits')).rows[0].n;
  assert.equal(edits, 4);
  assert.deepEqual((await rest(player, 'GET', 'shop_edits?select=*')).json ?? [], [] );
  say('every change is on record, and a player cannot read the record');
} catch (err) {
  console.error('FAILED ' + err.message); process.exitCode = 1;
} finally { await db.end(); }
