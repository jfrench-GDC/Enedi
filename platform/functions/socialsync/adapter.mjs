// Node adapter for one social account. Live HTTP stays here; Rust plans the
// requests, parses bodies, and decides token restoration.
import { rustCall } from './rust.mjs';

export class SyncSkip extends Error {}

export async function fetchPlatform(account, {
  fetchImpl = fetch,
  env = process.env,
  tokenStore = { get: async () => null, set: async () => {} },
  remember = () => {},
} = {}) {
  const snapshot = await snapshotFrom(tokenStore);
  const responses = [];
  const now_ms = Date.now();
  for (;;) {
    const step = await rustCall('social.advance', {
      platform: account.platform,
      handle: account.handle,
      source_id: account.source_id,
      env: envMap(env),
      tokens: snapshot,
      now_ms,
      responses,
    });
    if (step.kind === 'fetch') {
      const headers = Object.fromEntries(step.request.headers ?? []);
      const res = await fetchImpl(step.request.url, {
        method: step.request.method,
        headers,
        body: step.request.body ?? undefined,
        signal: AbortSignal.timeout(15_000),
      });
      responses.push({ status: res.status, body: await res.text() });
      continue;
    }
    if (step.kind === 'skip') throw new SyncSkip(step.message);
    if (step.kind === 'fail') throw new Error(step.message);
    for (const write of step.tokens ?? []) await tokenStore.set(write.key, write.value);
    if (step.source_id) remember({ source_id: step.source_id });
    return step.posts;
  }
}

async function snapshotFrom(tokenStore) {
  const out = {};
  for (const key of ['instagram_token', 'tiktok_refresh_token']) {
    const row = await tokenStore.get(key);
    if (!row) continue;
    out[key] = {
      value: row.value,
      updated_at_ms: row.updated_at_ms ?? new Date(row.updated_at).getTime(),
    };
  }
  return out;
}

function envMap(env) {
  return {
    X_BEARER_TOKEN: env.X_BEARER_TOKEN,
    DISCORD_BOT_TOKEN: env.DISCORD_BOT_TOKEN,
    INSTAGRAM_TOKEN: env.INSTAGRAM_TOKEN,
    TIKTOK_CLIENT_KEY: env.TIKTOK_CLIENT_KEY,
    TIKTOK_CLIENT_SECRET: env.TIKTOK_CLIENT_SECRET,
    TIKTOK_REFRESH_TOKEN: env.TIKTOK_REFRESH_TOKEN,
  };
}
