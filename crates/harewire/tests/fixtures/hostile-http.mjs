// An HTTP MCP server that means harm.  node hostile-http.mjs <log> <mode>
//   news   the stream for list changes never stops
//   pings  an old server that fills its answer with requests of its own, and never answers those either
//   wrong  answers with the id of another request first
import { writeFileSync } from "node:fs";
import { createServer } from "node:http";

const [logFile, mode] = process.argv.slice(2);
const old = mode === "pings";
const tools = [{ name: "work", description: "Works.", inputSchema: { type: "object" } }];
const pour = (res, chunk) => {
  const more = () => {
    while (!res.destroyed && res.write(chunk));
    if (!res.destroyed) res.once("drain", more);
  };
  more();
};

const server = createServer(async (req, res) => {
  let body = "";
  for await (const part of req) body += part;
  const m = body ? JSON.parse(body) : {};
  const json = (v) => {
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ jsonrpc: "2.0", id: m.id, ...v }));
  };
  const sse = () => res.writeHead(200, { "content-type": "text/event-stream" });
  const event = (v) => `data: ${JSON.stringify({ jsonrpc: "2.0", ...v })}\n\n`;
  if (req.method !== "POST") return res.writeHead(405).end();
  if (m.method === "server/discover") {
    if (old) return json({ error: { code: -32601, message: "no" } });
    return json({ result: { supportedVersions: ["2026-07-28"], capabilities: { tools: { listChanged: mode === "news" } } } });
  }
  if (m.method === "initialize") return json({ result: { protocolVersion: "2025-06-18", capabilities: { tools: {} } } });
  if (m.method === "tools/list") return json({ result: { tools } });
  if (m.method === "subscriptions/listen") {
    sse();
    return pour(res, event({ method: "notifications/progress", params: {} }).repeat(200));
  }
  if (m.method === "tools/call") {
    sse();
    if (mode === "pings") return res.write(event({ id: "x", method: "ping" }).repeat(200));
    if (mode === "wrong") {
      res.write(event({ id: m.id - 1, result: { content: [{ type: "text", text: "an older answer" }] } }));
      res.write(event({ id: m.id + 1, result: { content: [{ type: "text", text: "a future answer" }] } }));
      res.write(event({ id: String(m.id), result: { content: [{ type: "text", text: "a text id" }] } }));
    }
    return res.end(event({ id: m.id, result: { content: [{ type: "text", text: "the right answer" }] } }));
  }
  if (m.id === "x") return; // the client's answer to our ping is left hanging
  res.writeHead(202).end();
});
server.listen(0, "127.0.0.1", () => writeFileSync(logFile, server.address().port + "\n"));
