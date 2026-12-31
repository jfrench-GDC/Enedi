// Serves one of these functions on this computer, the way Neon calls it, so that
// core's tests and tools/check-shop.sh can try the code that will be deployed.
//   node serve.mjs shop|socialsync
// SOCIAL_STAND_IN names a stand-in that gets every https request in a network's place.
import { createServer } from 'node:http';

const standIn = process.env.SOCIAL_STAND_IN;
if (standIn) {
  const send = globalThis.fetch;
  globalThis.fetch = (url, init) =>
    send(String(url).startsWith('https:') ? `${standIn}/${encodeURIComponent(url)}` : url, init);
}

const { default: served } = await import(`./${process.argv[2]}/index.mjs`);

const server = createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const reply = await served.fetch(
    new Request(`http://127.0.0.1${request.url}`, {
      method: request.method,
      headers: request.headers,
      body: parts.length ? Buffer.concat(parts) : undefined,
    }),
  );
  response.writeHead(reply.status, Object.fromEntries(reply.headers));
  response.end(Buffer.from(await reply.arrayBuffer()));
});
server.listen(0, '127.0.0.1', () => console.log(`http://127.0.0.1:${server.address().port}`));
