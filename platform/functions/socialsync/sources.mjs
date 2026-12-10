// Per-platform fetch + parse for the socialsync function. Parsers are pure so
// they can be tested against recorded payloads; fetchers take an injected
// `fetch` and a token store.

export const PLATFORMS = ['x', 'bluesky', 'discord', 'youtube', 'instagram', 'tiktok'];

const LIMIT = 20;
const TIMEOUT_MS = 15_000;

export class SyncSkip extends Error {}

function clip(text, n = 2000) {
  const s = String(text ?? '').trim();
  return s.length > n ? `${s.slice(0, n - 1)}…` : s;
}

function iso(value) {
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? new Date().toISOString() : d.toISOString();
}

function bare(handle) {
  return String(handle ?? '').trim().replace(/^@/, '');
}

async function getJson(fetchImpl, url, init = {}) {
  const res = await fetchImpl(url, { ...init, signal: AbortSignal.timeout(TIMEOUT_MS) });
  const text = await res.text();
  if (!res.ok) throw new Error(`${new URL(url).host} ${res.status}: ${text.slice(0, 200)}`);
  return text ? JSON.parse(text) : {};
}

async function getText(fetchImpl, url) {
  const res = await fetchImpl(url, {
    signal: AbortSignal.timeout(TIMEOUT_MS),
    headers: { 'user-agent': 'Mozilla/5.0 (compatible; EnediSocialSync/1.0)' },
  });
  const text = await res.text();
  if (!res.ok) throw new Error(`${new URL(url).host} ${res.status}`);
  return text;
}

// ---- Bluesky (public AppView, no key) -------------------------------------

export function parseBluesky(json, handle) {
  return (json.feed ?? [])
    .filter((item) => !item.reason)
    .map(({ post }) => {
      const rkey = String(post.uri ?? '').split('/').pop();
      const images = post.embed?.images ?? post.embed?.media?.images ?? [];
      const external = post.embed?.external;
      return {
        external_id: post.uri,
        author: post.author?.displayName || post.author?.handle || handle,
        text: clip(post.record?.text),
        url: `https://bsky.app/profile/${post.author?.handle ?? handle}/post/${rkey}`,
        media_url: images[0]?.thumb ?? external?.thumb ?? '',
        posted_at: iso(post.record?.createdAt ?? post.indexedAt),
      };
    })
    .filter((p) => p.external_id);
}

async function bluesky(account, { fetchImpl }) {
  const actor = bare(account.source_id || account.handle);
  if (!actor) throw new SyncSkip('Set the Bluesky handle (e.g. enedi.bsky.social).');
  const url = `https://public.api.bsky.app/xrpc/app.bsky.feed.getAuthorFeed?actor=${encodeURIComponent(actor)}&limit=${LIMIT}&filter=posts_no_replies`;
  return parseBluesky(await getJson(fetchImpl, url), actor);
}

// ---- YouTube (channel RSS, no key) ----------------------------------------

function xmlText(block, tag) {
  const m = block.match(new RegExp(`<${tag}[^>]*>([\\s\\S]*?)</${tag}>`));
  return m ? decodeXml(m[1].replace(/^<!\[CDATA\[|\]\]>$/g, '')) : '';
}

function xmlAttr(block, tag, attr) {
  const m = block.match(new RegExp(`<${tag}\\b[^>]*\\b${attr}="([^"]*)"`));
  return m ? decodeXml(m[1]) : '';
}

function decodeXml(s) {
  return s
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)))
    .replace(/&amp;/g, '&');
}

export function parseYouTube(xml) {
  const author = xmlText(xml.split('<entry>')[0], 'name');
  return [...xml.matchAll(/<entry>([\s\S]*?)<\/entry>/g)]
    .slice(0, LIMIT)
    .map(([, entry]) => {
      const id = xmlText(entry, 'yt:videoId');
      const title = xmlText(entry, 'title');
      const description = xmlText(entry, 'media:description');
      return {
        external_id: id,
        author,
        text: clip(description ? `${title}\n\n${description}` : title, 600),
        url: xmlAttr(entry, 'link', 'href') || `https://www.youtube.com/watch?v=${id}`,
        media_url: xmlAttr(entry, 'media:thumbnail', 'url'),
        posted_at: iso(xmlText(entry, 'published')),
      };
    })
    .filter((p) => p.external_id);
}

export function channelIdFromPage(html) {
  const m =
    html.match(/<link rel="canonical" href="https:\/\/www\.youtube\.com\/channel\/(UC[\w-]{22})"/) ??
    html.match(/"externalId":"(UC[\w-]{22})"/) ??
    html.match(/"channelId":"(UC[\w-]{22})"/);
  return m ? m[1] : '';
}

async function youtube(account, { fetchImpl, remember }) {
  let channel = account.source_id.trim();
  if (!channel) {
    const handle = bare(account.handle);
    if (!handle) throw new SyncSkip('Set the YouTube handle (e.g. @enedi) or channel id (UC…).');
    channel = channelIdFromPage(await getText(fetchImpl, `https://www.youtube.com/@${encodeURIComponent(handle)}`));
    if (!channel) throw new Error(`Could not find the channel id for @${handle}; paste the UC… id instead.`);
    remember({ source_id: channel });
  }
  return parseYouTube(await getText(fetchImpl, `https://www.youtube.com/feeds/videos.xml?channel_id=${channel}`));
}

// ---- X (API v2, bearer token) ---------------------------------------------

export function parseX(json, handle) {
  return (json.data ?? []).map((t) => ({
    external_id: t.id,
    author: handle,
    text: clip(t.text),
    url: `https://x.com/${handle}/status/${t.id}`,
    media_url: '',
    posted_at: iso(t.created_at),
  }));
}

async function x(account, { fetchImpl, env, remember }) {
  const token = env.X_BEARER_TOKEN;
  if (!token) throw new SyncSkip('Add X_BEARER_TOKEN to the socialsync function.');
  const handle = bare(account.handle);
  if (!handle && !account.source_id) throw new SyncSkip('Set the X handle.');
  const headers = { authorization: `Bearer ${token}` };
  let id = account.source_id.trim();
  if (!id) {
    const user = await getJson(fetchImpl, `https://api.x.com/2/users/by/username/${encodeURIComponent(handle)}`, { headers });
    id = user.data?.id ?? '';
    if (!id) throw new Error(`X user @${handle} not found.`);
    remember({ source_id: id });
  }
  const url = `https://api.x.com/2/users/${id}/tweets?max_results=${LIMIT}&exclude=replies,retweets&tweet.fields=created_at`;
  return parseX(await getJson(fetchImpl, url, { headers }), handle || id);
}

// ---- Discord (bot token, one announcements channel) -----------------------

export function parseDiscord(messages, guildId, channelId) {
  return (Array.isArray(messages) ? messages : [])
    .filter((m) => m.type === 0 || m.type === 19)
    .filter((m) => (m.content ?? '').trim() || m.attachments?.length || m.embeds?.length)
    .map((m) => {
      const image = (m.attachments ?? []).find((a) => (a.content_type ?? '').startsWith('image/'));
      const embed = (m.embeds ?? [])[0];
      return {
        external_id: m.id,
        author: m.author?.global_name || m.author?.username || 'Discord',
        text: clip(m.content || embed?.description || embed?.title),
        url: `https://discord.com/channels/${guildId}/${channelId}/${m.id}`,
        media_url: image?.url ?? embed?.image?.url ?? embed?.thumbnail?.url ?? '',
        posted_at: iso(m.timestamp),
      };
    });
}

async function discord(account, { fetchImpl, env }) {
  const token = env.DISCORD_BOT_TOKEN;
  if (!token) throw new SyncSkip('Add DISCORD_BOT_TOKEN to the socialsync function.');
  const channel = account.source_id.trim();
  if (!channel) throw new SyncSkip('Set the Discord channel id to mirror.');
  const headers = { authorization: `Bot ${token}` };
  const meta = await getJson(fetchImpl, `https://discord.com/api/v10/channels/${channel}`, { headers });
  const messages = await getJson(fetchImpl, `https://discord.com/api/v10/channels/${channel}/messages?limit=${LIMIT}`, { headers });
  return parseDiscord(messages, meta.guild_id ?? '@me', channel);
}

// ---- Instagram (Instagram API with Instagram Login, long-lived token) -----

const DAY = 86_400_000;

export function parseInstagram(json) {
  return (json.data ?? []).map((m) => ({
    external_id: m.id,
    author: m.username ?? '',
    text: clip(m.caption),
    url: m.permalink ?? '',
    media_url: m.media_type === 'VIDEO' ? (m.thumbnail_url ?? '') : (m.media_url ?? ''),
    posted_at: iso(m.timestamp),
  }));
}

async function instagram(account, { fetchImpl, env, tokens }) {
  const stored = await tokens.get('instagram_token');
  let token = stored?.value || env.INSTAGRAM_TOKEN;
  if (!token) throw new SyncSkip('Add INSTAGRAM_TOKEN (long-lived) to the socialsync function.');
  // Long-lived tokens last 60 days; refreshing weekly keeps them alive.
  if (!stored || Date.now() - new Date(stored.updated_at).getTime() > 7 * DAY) {
    const fresh = await getJson(fetchImpl, `https://graph.instagram.com/refresh_access_token?grant_type=ig_refresh_token&access_token=${encodeURIComponent(token)}`);
    if (fresh.access_token) {
      token = fresh.access_token;
      await tokens.set('instagram_token', token);
    }
  }
  const user = account.source_id.trim() || 'me';
  const fields = 'id,caption,media_type,media_url,thumbnail_url,permalink,timestamp,username';
  const url = `https://graph.instagram.com/${user}/media?fields=${fields}&limit=${LIMIT}&access_token=${encodeURIComponent(token)}`;
  return parseInstagram(await getJson(fetchImpl, url));
}

// ---- TikTok (Display API, refresh token) ----------------------------------

export function parseTikTok(json, handle) {
  return (json.data?.videos ?? []).map((v) => ({
    external_id: v.id,
    author: handle,
    text: clip(v.title || v.video_description),
    url: v.share_url ?? '',
    media_url: v.cover_image_url ?? '',
    posted_at: iso((v.create_time ?? 0) * 1000),
  }));
}

async function tiktok(account, { fetchImpl, env, tokens }) {
  const { TIKTOK_CLIENT_KEY: key, TIKTOK_CLIENT_SECRET: secret } = env;
  const stored = await tokens.get('tiktok_refresh_token');
  const refresh = stored?.value || env.TIKTOK_REFRESH_TOKEN;
  if (!key || !secret || !refresh) {
    throw new SyncSkip('Add TIKTOK_CLIENT_KEY, TIKTOK_CLIENT_SECRET and TIKTOK_REFRESH_TOKEN to the socialsync function.');
  }
  const grant = await getJson(fetchImpl, 'https://open.tiktokapis.com/v2/oauth/token/', {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams({ client_key: key, client_secret: secret, grant_type: 'refresh_token', refresh_token: refresh }),
  });
  if (!grant.access_token) throw new Error(`TikTok token refresh failed: ${grant.error_description ?? grant.error ?? 'no token'}`);
  if (grant.refresh_token && grant.refresh_token !== refresh) await tokens.set('tiktok_refresh_token', grant.refresh_token);
  const fields = 'id,title,video_description,create_time,cover_image_url,share_url';
  const json = await getJson(fetchImpl, `https://open.tiktokapis.com/v2/video/list/?fields=${fields}`, {
    method: 'POST',
    headers: { authorization: `Bearer ${grant.access_token}`, 'content-type': 'application/json' },
    body: JSON.stringify({ max_count: LIMIT }),
  });
  if (json.error?.code && json.error.code !== 'ok') throw new Error(`TikTok: ${json.error.message || json.error.code}`);
  return parseTikTok(json, bare(account.handle));
}

export const SOURCES = { x, bluesky, discord, youtube, instagram, tiktok };
