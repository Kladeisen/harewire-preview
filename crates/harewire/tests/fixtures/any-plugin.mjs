// A test plugin for every contract that can also misbehave.
// node any-plugin.mjs <id> <contract> [version=1.0] [mode]

import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const [id, contract, version = "1.0", mode = ""] = process.argv.slice(2);
const send = (m) => console.log(JSON.stringify({ jsonrpc: "2.0", ...m }));
const runs = new Map();
// mode `file:<path>`: a store that remembers, one JSON event per line.
const kept = mode.startsWith("file:") ? mode.slice(5) : null;
if (kept && existsSync(kept)) {
  for (const line of readFileSync(kept, "utf8").trim().split("\n")) {
    const { run, ...event } = JSON.parse(line);
    runs.set(run, [...(runs.get(run) ?? []), event]);
  }
}

const answers = {
  hello() {
    if (mode === "garbage") console.log("this is not JSON");
    if (mode === "no-hello") process.exit(3);
    return { id, contract, version };
  },
  // tool
  // mode `needs`: says that it runs in a fence, as only a tool of harewire's own can.
  spec: () => ({
    description: "test tool", effect: mode === "needs" ? "exec" : "read", parameters: { type: "object" },
    ...(mode === "needs" && { needs: "needs", subject: "command" }),
  }),
  tools: () => [{ name: "", ...answers.spec() }],
  call({ args }) {
    if (mode === "crash") {
      console.error("tool plugin fell over");
      process.exit(7);
    }
    return { output: `called with ${JSON.stringify(args)}` };
  },
  // policy: allows only what is granted and named file.read
  decide({ tool, grants }) {
    if (mode === "crash") process.exit(7);
    return grants.includes(tool) && tool === "file.read" ? { allow: true } : { allow: false, reason: "only reading here" };
  },
  // store
  append({ run, ts, kind, data }) {
    if (!runs.has(run)) runs.set(run, []);
    const events = runs.get(run);
    events.push({ seq: events.length + 1, ts, kind, data });
    if (kept) appendFileSync(kept, JSON.stringify({ run, ...events.at(-1) }) + "\n");
    return events.length;
  },
  events: ({ run }) => runs.get(run) ?? [],
  take(params) {
    if (version === "1.0" && "since" in params) throw new Error("unexpected since");
    return { at: params.since ?? 0, changes: [] };
  },
};

createInterface({ input: process.stdin }).on("line", (line) => {
  const m = JSON.parse(line);
  if (m.method === "call" && (mode === "hang" || mode === "busy")) {
    if (m.params.args.child) spawn("ping.exe", ["-n", "60", "127.0.0.1"], { stdio: "ignore" });
    appendFileSync(m.params.workspace + "/ran.txt", process.pid + "\n");
    // Keep stdout busy past the limit, then give a late answer so even a broken test ends.
    if (mode === "busy") {
      const until = Date.now() + 4000;
      const news = '{"jsonrpc":"2.0","method":"changed"}\n'.repeat(256);
      function talk() {
        if (Date.now() >= until) return send({ id: m.id, result: { output: "too late" } });
        if (process.stdout.write(news)) setImmediate(talk);
        else process.stdout.once("drain", talk);
      }
      talk();
    }
    return;
  }
  if (m.method === "run") {
    if (mode === "hang") return setInterval(() => {}, 1000); // deaf to `cancel` too
    if (mode === "legacy") {
      if (m.params.story.some(e => "from" in e)) throw new Error("unexpected story field");
      if (version === "1.1") send({ method: "said", params: { text: "legacy", wants: 0 } });
      return send({ id: m.id, result: { text: "legacy" } });
    }
    if (mode === "greedy") {
      // Never asks for a step, then claims success.
      send({ id: 1, method: "tool", params: { call: "a", tool: "file.write", args: { path: "x.txt", content: "x" } } });
      return send({ id: m.id, result: { text: "all done" } });
    }
  }
  if (answers[m.method]) send({ id: m.id, result: answers[m.method](m.params) });
});
