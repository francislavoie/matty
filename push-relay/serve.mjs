// Runs the relay on this computer, for trying it against stand-ins for Apple
// and Google (scripts/server-plugin live). Its settings come from the
// environment, as wrangler's secrets do: `node serve.mjs <port>`.
import { createServer } from "node:http";
import worker from "./worker.js";

const port = Number(process.argv[2] ?? 8098);
createServer(async (request, response) => {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  const hasBody = request.method !== "GET" && request.method !== "HEAD";
  const answer = await worker.fetch(
    new Request(`http://localhost:${port}${request.url}`, {
      method: request.method,
      headers: request.headers,
      body: hasBody ? Buffer.concat(chunks) : undefined,
    }),
    process.env,
  );
  response.writeHead(answer.status, Object.fromEntries(answer.headers));
  response.end(await answer.text());
}).listen(port, () => console.log(`relay on ${port}`));
