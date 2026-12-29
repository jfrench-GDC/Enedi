// Serves this folder's function on this computer, the way Neon calls it, so
// tools/check-shop.sh can try what will be deployed against a copy of the store.
import { createServer } from 'node:http';
import shop from './index.mjs';

const server = createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const reply = await shop.fetch(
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
