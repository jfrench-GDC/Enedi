import assert from 'node:assert/strict';
import test from 'node:test';
import { rustCall } from './rust.mjs';
import { fetchPlatform, SyncSkip } from './adapter.mjs';

test('bluesky keeps own posts, drops reposts, links to the post', async () => {
  const posts = await rustCall('social.parse_bluesky', {
    handle: 'enedi.bsky.social',
    json: {
      feed: [
        {
          post: {
            uri: 'at://did:plc:abc/app.bsky.feed.post/3kxyz',
            author: { handle: 'enedi.bsky.social', displayName: 'Enedi' },
            record: { text: 'Dicebound is live', createdAt: '2026-12-01T10:00:00Z' },
            embed: { images: [{ thumb: 'https://cdn.bsky.app/t.jpg' }] },
          },
        },
        { post: { uri: 'at://other/app.bsky.feed.post/1', record: { text: 'x' } }, reason: { $type: 'repost' } },
      ],
    },
  });
  assert.equal(posts.length, 1);
  assert.equal(posts[0].url, 'https://bsky.app/profile/enedi.bsky.social/post/3kxyz');
  assert.equal(posts[0].media_url, 'https://cdn.bsky.app/t.jpg');
  assert.equal(posts[0].author, 'Enedi');
  assert.equal(posts[0].posted_at, '2026-12-01T10:00:00.000Z');
});

test('youtube rss entries become posts with thumbnails and decoded titles', async () => {
  const xml = `<?xml version="1.0"?><feed><author><name>Enedi</name></author>
    <entry><yt:videoId>abc123</yt:videoId><title>Dice &amp; Doom</title>
    <link rel="alternate" href="https://www.youtube.com/watch?v=abc123"/>
    <published>2026-11-30T12:00:00+00:00</published>
    <media:group><media:thumbnail url="https://i.ytimg.com/vi/abc123/hq.jpg" width="480"/>
    <media:description>Session zero</media:description></media:group></entry></feed>`;
  const [p] = await rustCall('social.parse_youtube', { xml });
  assert.equal(p.external_id, 'abc123');
  assert.equal(p.author, 'Enedi');
  assert.equal(p.text, 'Dice & Doom\n\nSession zero');
  assert.equal(p.media_url, 'https://i.ytimg.com/vi/abc123/hq.jpg');
  assert.equal(p.url, 'https://www.youtube.com/watch?v=abc123');
});

test('youtube channel id is found on a handle page', async () => {
  const html = '<link rel="canonical" href="https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv">';
  assert.equal(await rustCall('social.channel_id_from_page', { html }), 'UCabcdefghijklmnopqrstuv');
  assert.equal(await rustCall('social.channel_id_from_page', { html: '<html></html>' }), '');
});

test('x tweets link to the status', async () => {
  const [p] = await rustCall('social.parse_x', {
    json: { data: [{ id: '42', text: 'hi', created_at: '2026-12-02T00:00:00Z' }] },
    handle: 'enedi',
  });
  assert.equal(p.url, 'https://x.com/enedi/status/42');
});

test('discord skips system messages and links into the guild channel', async () => {
  const posts = await rustCall('social.parse_discord', {
    messages: [
      { id: '1', type: 0, content: 'Patch notes', author: { username: 'justin' }, timestamp: '2026-12-03T00:00:00Z',
        attachments: [{ url: 'https://cdn.discordapp.com/a.png', content_type: 'image/png' }] },
      { id: '2', type: 7, content: 'joined' },
      { id: '3', type: 0, content: '   ', attachments: [], embeds: [] },
    ],
    guild_id: 'G',
    channel_id: 'C',
  });
  assert.deepEqual(posts.map((p) => p.external_id), ['1']);
  assert.equal(posts[0].url, 'https://discord.com/channels/G/C/1');
  assert.equal(posts[0].media_url, 'https://cdn.discordapp.com/a.png');
});

test('instagram uses the thumbnail for videos', async () => {
  const posts = await rustCall('social.parse_instagram', {
    json: {
      data: [
        { id: 'a', caption: 'pic', media_type: 'IMAGE', media_url: 'https://ig/a.jpg', permalink: 'https://instagram.com/p/a', timestamp: '2026-12-04T00:00:00+0000' },
        { id: 'b', media_type: 'VIDEO', media_url: 'https://ig/b.mp4', thumbnail_url: 'https://ig/b.jpg', permalink: 'https://instagram.com/p/b', timestamp: '2026-12-04T00:00:00+0000' },
      ],
    },
  });
  assert.equal(posts[0].media_url, 'https://ig/a.jpg');
  assert.equal(posts[1].media_url, 'https://ig/b.jpg');
});

test('tiktok converts unix seconds', async () => {
  const [p] = await rustCall('social.parse_tiktok', {
    json: { data: { videos: [{ id: 'v', title: 'Roll', create_time: 1764547200, share_url: 'https://tiktok.com/v', cover_image_url: 'https://c' }] } },
    handle: 'enedi',
  });
  assert.equal(p.posted_at, '2025-12-01T00:00:00.000Z');
});

test('token-gated platforms skip with an actionable message when unconfigured', async () => {
  const account = { handle: 'enedi', source_id: '' };
  const ctx = {
    fetchImpl: () => assert.fail('no network'),
    env: {},
    tokenStore: { get: async () => null, set: async () => {} },
    remember: () => {},
  };
  for (const platform of ['x', 'discord', 'instagram', 'tiktok']) {
    await assert.rejects(
      fetchPlatform({ ...account, platform }, ctx),
      (err) => err instanceof SyncSkip && /Add|Set/.test(err.message),
      platform,
    );
  }
  await assert.rejects(fetchPlatform({ platform: 'bluesky', handle: '', source_id: '' }, ctx), SyncSkip);
});
