import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempDisposableSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export function workspace(t) {
  const dir = mkdtempDisposableSync(join(tmpdir(), "signal-"));
  t.after(() => dir.remove());
  return dir.path;
}

export function command(file, fault) {
  const preload = fault ? ["--import", new URL("./interrupt.mjs?" + fault, import.meta.url).href] : [];
  return [process.execPath, ...preload, join(import.meta.dirname, "signal.mjs"), file];
}

function requests(dir, calls) {
  const messages = [
    { method: "hello", params: { contract: "tool", config: {} } },
    ...calls.map(call => ({ method: "call", params: { workspace: dir, tool: "", args: {}, ...call } })),
  ];
  return messages.map((message, i) => JSON.stringify({ jsonrpc: "2.0", id: i + 1, ...message }) + "\n").join("");
}

export function rpc(dir, file, calls = [{}]) {
  const [node, ...args] = command(file);
  const out = execFileSync(node, args, {
    cwd: dir, input: requests(dir, calls), encoding: "utf8", windowsHide: true, timeout: 20000,
  });
  const replies = out.trimEnd().split("\n").map(line => JSON.parse(line));
  assert.equal(replies.length, calls.length + 1);
  for (const [i, reply] of replies.entries()) {
    assert.equal(reply.id, i + 1);
    assert.equal(reply.jsonrpc, "2.0");
  }
  const hello = replies.shift();
  if (hello.error) throw new Error(hello.error.message);
  assert.equal(hello.result.id, "signal");
  return replies;
}

export async function cut(dir, file, fault) {
  const [node, ...args] = command(file, fault);
  const child = spawn(node, args, { cwd: dir, windowsHide: true, timeout: 8000 });
  const finished = once(child, "close");
  let out = "", err = "";
  child.stdout.setEncoding("utf8").on("data", text => out += text);
  child.stderr.setEncoding("utf8").on("data", text => {
    err += text;
    if (fault === "stall" && err.includes("scan complete")) child.kill("SIGKILL");
  });
  child.stdin.end(requests(dir, [{}]));
  const [code, signal] = await finished;
  assert.match(err, /scan complete/);
  if (fault === "crash") assert.equal(code, 73);
  else assert.equal(signal, "SIGKILL");
  assert.equal(JSON.parse(out).result.id, "signal", "only hello should have a reply");
}
