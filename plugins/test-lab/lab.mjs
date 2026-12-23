// For tests and demos only, no plugin needs it: a throwaway project with the real harewire.exe in it, and a stand-in
// for a model's provider on this PC. Nothing here goes to the network.

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { suite, test } from "node:test";
import { pathToFileURL } from "node:url";

export const PLUGINS = path.resolve(import.meta.dirname, "..");
export const REPO = path.dirname(PLUGINS);
const built = ["bin/harewire.exe", "target/release/harewire.exe"].map((file) => path.join(REPO, file));
export const EXE = process.env.HAREWIRE_EXE ?? built.find((file) => existsSync(file)) ?? built[1];
export const NODE = process.execPath;

/** Forward slashes, so a path can stand in TOML and in a command as it is. */
export const slash = (p) => p.replaceAll("\\", "/");

// ---- config -----------------------------------------------------------------------------------

/** A value as TOML on one line. */
export function toml(value) {
  if (Array.isArray(value)) return `[${value.map(toml).join(", ")}]`;
  if (value && typeof value === "object") {
    const fields = Object.entries(value).filter(([, v]) => v !== undefined);
    return `{ ${fields.map(([k, v]) => `${/^[\w-]+$/.test(k) ? k : JSON.stringify(k)} = ${toml(v)}`).join(", ")} }`;
  }
  return JSON.stringify(value);
}

/** One plugin slot: `slot("policy", { use, command, config })`, or `slot("[tool]", …)` for a list. */
export const slot = (name, fields) =>
  `[${name}]\n${Object.entries(fields).filter(([, v]) => v !== undefined).map(([k, v]) => `${k} = ${toml(v)}`).join("\n")}\n`;

export const TOOLS = `tools = ["file.read", "file.list", "file.search", "file.edit", "file.write", "shell"]\n`;
export const ASK = slot("policy", { use: "policy.ask" });
export const STORE = slot("store", { use: "store.sqlite", config: { path: ".harewire/runs.db" } });
export const SNAPSHOT = slot("snapshot", { use: "snapshot.local", config: { path: ".harewire/files.db" } });
/** The offline loop: a fixed list of steps, `{ tool, args }` or `{ say }`. */
export const scripted = (...steps) => slot("loop", { use: "loop.scripted", config: { steps } });

const bridge = slash(path.join(REPO, "adapters", "pi"));
/** pi's real loop, as the bridge of this repo runs it. */
export const PI = ["node", "--permission", "--allow-net", `--allow-fs-read=${bridge}`, `${bridge}/loop-pi.mjs`];

/** `[models]` with the stand-in provider in it. */
export const model = (url, more = {}) =>
  slot("models.m", { url, model: "stand-in", context: 100_000, max_output: 4000, price: { input: 1, output: 2 }, ...more });

// ---- the project folder ------------------------------------------------------------------------

/** The ones that are still there. If a script dies, they go with it. */
const open = new Set();
process.on("exit", () => {
  for (const lab of open) {
    try {
      lab.close();
    } catch {}
  }
});

export class Lab {
  constructor(name) {
    if (!existsSync(EXE)) throw new Error(`no harewire.exe at ${EXE}. Build it, or set HAREWIRE_EXE`);
    const base = path.join(tmpdir(), "harewire-plugins");
    mkdirSync(base, { recursive: true });
    this.dir = mkdtempSync(path.join(base, `${name}-`));
    // What harewire keeps outside the project. Never the user's own place.
    this.home = path.join(REPO, ".home", "labs", path.basename(this.dir));
    this.env = { ...process.env, LOCALAPPDATA: this.home, HAREWIRE_HOME: path.join(REPO, ".home"), PATH: `${path.dirname(NODE)};${process.env.PATH}` };
    open.add(this);
  }
  path(name) {
    return path.join(this.dir, name);
  }
  write(files) {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(path.dirname(this.path(name)), { recursive: true });
      writeFileSync(this.path(name), text);
    }
    return this;
  }
  read(name) {
    return existsSync(this.path(name)) ? readFileSync(this.path(name), "utf8") : null;
  }
  /** Lines at the top of a TOML file come before the first table, so `head` goes first. */
  config(head, ...slots) {
    const text = [head, ...slots].join("\n");
    if (text.includes("/loop-pi.mjs") && !existsSync(path.join(REPO, "adapters", "pi", "node_modules"))) {
      throw new Error("pi's packages are not here. Once, in adapters/pi: npm ci --ignore-scripts");
    }
    return this.write({ "harewire.toml": text });
  }
  start(args) {
    const child = spawn(EXE, args, { cwd: this.dir, env: this.env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    const began = Date.now();
    const ran = { child, out: "", err: "" };
    child.stdout.setEncoding("utf8").on("data", (t) => (ran.out += t));
    child.stderr.setEncoding("utf8").on("data", (t) => (ran.err += t));
    ran.over = new Promise((done, fail) => {
      child.on("error", fail);
      child.on("close", (code) => done({ code, out: ran.out, err: ran.err, ms: Date.now() - began }));
    });
    return ran;
  }
  /** `harewire <args>` until it is over. */
  harewire(...args) {
    return this.start(args).over;
  }
  /** One request, with everything the config can do agreed to. */
  ask(goal, ...flags) {
    return this.harewire(goal, "--trust", ...flags);
  }
  /** The events of a run, the last one if none is named. */
  events(run) {
    const db = new DatabaseSync(this.path(".harewire/runs.db"), { readOnly: true });
    try {
      run ??= db.prepare("SELECT run FROM events WHERE run <> 'project' ORDER BY ts DESC, seq DESC LIMIT 1").get()?.run;
      const rows = db.prepare("SELECT seq, ts, kind, data FROM events WHERE run = ? ORDER BY seq").all(run);
      return rows.map((r) => ({ run, ...r, data: JSON.parse(r.data) }));
    } finally {
      db.close();
    }
  }
  /** What each tool call came to: `[tool, "ok" | "error" | "denied" | "unknown", output]`. */
  outcomes(run) {
    const how = { "tool.denied": "denied", "tool.unknown": "unknown" };
    return this.events(run)
      .filter((e) => ["tool.outcome", "tool.denied", "tool.unknown"].includes(e.kind))
      .map(({ kind, data }) => [data.tool, how[kind] ?? (data.is_error ? "error" : "ok"), data.output]);
  }
  /** Like a person at the keyboard: Ctrl+C once `sign` exists in the folder. `ms` is how long it took to end from then on. */
  async interrupted(sign, ...args) {
    const script = path.join(PLUGINS, "test-lab", "ctrl-c.ps1");
    const line = args.map((a) => (/[\s"]/.test(a) ? `"${a.replaceAll('"', '\\"')}"` : a)).join(" ");
    const flags = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, "-Exe", EXE, "-Dir", this.dir, "-Sign", this.path(sign)];
    const shell = spawn("powershell.exe", flags, { env: { ...this.env, LAB_LINE: line }, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    let text = "";
    shell.stdout.setEncoding("utf8").on("data", (t) => (text += t));
    shell.stderr.setEncoding("utf8").on("data", (t) => (text += t));
    await new Promise((done) => shell.on("close", done));
    const code = /^exit (-?\d+)/m.exec(text)?.[1];
    if (code === undefined) throw new Error(`could not press Ctrl+C: ${text}`);
    return { code: Number(code), text, ms: Number(/^after (\d+) ms/m.exec(text)[1]) };
  }
  close() {
    // Windows lets go of a folder a moment after the last program in it is gone.
    const gone = { recursive: true, force: true, maxRetries: 9, retryDelay: 50 };
    rmSync(this.dir, gone);
    rmSync(this.home, gone);
    open.delete(this);
  }
}

/** After the test, and the last thing first: a program goes before the folder it runs in. */
const chores = new WeakMap();
function afterwards(t, chore) {
  if (!t) return;
  if (!chores.has(t)) {
    chores.set(t, []);
    t.after(async () => {
      for (const c of chores.get(t).reverse()) await c();
    });
  }
  chores.get(t).push(chore);
}

/** `test` of node:test, but four at a time once `play()` is called. Each test has its own folder, so none is in another's way. */
export function sideBySide(name) {
  const all = [];
  return { test: (what, f) => all.push([what, f]), play: () => suite(name, { concurrency: 4 }, () => all.forEach(([what, f]) => test(what, f))) };
}

/** A lab that is cleaned up when the test is over. */
export function lab(t, name) {
  const made = new Lab(name);
  afterwards(t, () => made.close());
  return made;
}

/** Run a Node program to its end. `crashAt` stops it just before it changes a file for that time, and it then exits with 86. */
export function node(argv, { cwd, env, crashAt } = {}) {
  const crash = crashAt === undefined ? [] : ["--import", pathToFileURL(path.join(PLUGINS, "test-lab", "crash-at.mjs")).href];
  const child = spawn(NODE, [...crash, ...argv], { cwd, env: { ...process.env, ...env, CRASH_AT: String(crashAt) }, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
  let [out, err] = ["", ""];
  child.stdout.setEncoding("utf8").on("data", (d) => (out += d));
  child.stderr.setEncoding("utf8").on("data", (d) => (err += d));
  return new Promise((done) => child.on("close", (code) => done({ code, out, err })));
}

/** `f(n)` for every point at which this program changes a file, six at a time. `f(0)` runs it whole and returns what `node` gave. */
export async function everyCrash(f) {
  const count = Number(/\[(\d+) changes\]/.exec((await f(0)).err)?.[1]);
  if (!count) throw new Error("it changed nothing, so there is nothing to interrupt");
  const points = Array.from({ length: count }, (_, i) => i + 1);
  await Promise.all(Array.from({ length: 6 }, async () => {
    for (let n; (n = points.shift()); ) await f(n);
  }));
  return count;
}

/** Wait until `f` gives something. */
export async function until(what, f, seconds = 20) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; ) {
    const value = await f();
    if (value) return value;
    await new Promise((done) => setTimeout(done, 25));
  }
  throw new Error(`gave up waiting for ${what}`);
}

/** Every process on this PC: `{ pid, parent, name, line, born }`. Only for looking up your own: never print what is somebody else's. */
async function processes() {
  const born = "@{ n = 'Born'; e = { if ($_.CreationDate) { ([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds() } else { 0 } } }";
  const ask = `Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine, ${born} | ConvertTo-Json -Compress`;
  const shell = spawn("powershell.exe", ["-NoProfile", "-Command", ask], { windowsHide: true, stdio: ["ignore", "pipe", "ignore"] });
  let text = "";
  shell.stdout.setEncoding("utf8").on("data", (t) => (text += t));
  await new Promise((done) => shell.on("close", done));
  return JSON.parse(text).map((p) => ({ pid: p.ProcessId, parent: p.ParentProcessId, name: p.Name, line: p.CommandLine ?? "", born: p.Born }));
}

/**
 * Everything `pid` started, directly or not. Windows gives the number of a program that ended to the next one, and a child keeps the
 * number of its parent. So a child only counts if it is younger than its parent. Otherwise it is somebody else's.
 */
export async function family(pid) {
  const all = await processes();
  const found = [];
  for (const queue = all.filter((p) => p.pid === pid); queue.length; ) {
    const parent = queue.shift();
    const children = all.filter((p) => p.parent === parent.pid && p.pid !== p.parent && p.born >= parent.born);
    found.push(...children);
    queue.push(...children);
  }
  return found;
}

/** Programs that should be gone but are still there after a while: those of a `family`, or those with a text in their command line. */
export async function remaining(which, seconds = 5) {
  const mine = typeof which === "string" ? (p) => p.line.includes(which) : (p) => which.some((x) => x.pid === p.pid && x.born === p.born);
  for (const end = Date.now() + seconds * 1000; ; ) {
    const left = (await processes()).filter(mine);
    if (!left.length || Date.now() > end) return left;
  }
}

// ---- a stand-in for the provider ---------------------------------------------------------------

/**
 * Answers like an OpenAI-compatible provider, on 127.0.0.1, and keeps everything it was sent.
 * `answer(request, n)` returns `{ text, calls: [[tool, args]] }`, `{ status, error }` or `{ hang: true }`; a list is played in order.
 */
export async function provider(t, answer) {
  const seen = [];
  const next = Array.isArray(answer) ? (_, n) => answer[n] ?? { text: "The stand-in has no more answers." } : answer;
  const server = createServer((req, res) => {
    let body = "";
    req.setEncoding("utf8").on("data", (d) => (body += d)).on("end", async () => {
      const request = JSON.parse(body);
      seen.push({ raw: `${JSON.stringify(req.headers)}\n${body}`, request });
      const { text = "", calls = [], status = 200, error, hang, pieces = 6 } = await next(request, seen.length - 1);
      if (status !== 200) {
        res.writeHead(status, { "content-type": "application/json" });
        return res.end(JSON.stringify({ error: { message: error ?? "no" } }));
      }
      const send = (delta, finish_reason = null, usage = null) => {
        const choices = [{ index: 0, delta, finish_reason }];
        res.write(`data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "stand-in", choices, usage })}\n\n`);
      };
      res.writeHead(200, { "content-type": "text/event-stream" });
      send({ role: "assistant", content: "" });
      if (hang) return; // leaves the line open
      for (let i = 0; i < text.length; i += pieces) send({ content: text.slice(i, i + pieces) });
      calls.forEach(([name, args], index) =>
        send({ tool_calls: [{ index, id: `call_${index}`, type: "function", function: { name, arguments: JSON.stringify(args) } }] }));
      // Counted the way harewire guesses: four letters to a token.
      const [input, output] = [body.length, text.length + JSON.stringify(calls).length].map((n) => Math.ceil(n / 4));
      send({}, calls.length ? "tool_calls" : "stop", { prompt_tokens: input, completion_tokens: output, total_tokens: input + output });
      res.end("data: [DONE]\n\n");
    });
  });
  await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
  const close = () => {
    server.closeAllConnections();
    return new Promise((done) => server.close(done));
  };
  afterwards(t, close);
  return { url: `http://127.0.0.1:${server.address().port}/v1`, seen, close, sent: () => seen.map((s) => s.raw).join("\n") };
}

// ---- a plugin, spoken to by hand ----------------------------------------------------------------

/** Start a plugin program and speak its contract the way harewire does. `answer(method, params)` is harewire's side for a loop. */
export function plugin(t, argv, { cwd, env, answer } = {}) {
  const child = spawn(argv[0], argv.slice(1), { cwd, env: { ...process.env, ...env }, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
  const waiting = new Map();
  const heard = [];
  let id = 0, rest = "", err = "";
  const send = (m) => child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...m })}\n`);
  child.stdin.on("error", () => {});
  child.stderr.setEncoding("utf8").on("data", (d) => (err += d));
  child.stdout.setEncoding("utf8").on("data", async (d) => {
    const lines = (rest + d).split("\n");
    rest = lines.pop();
    for (const m of lines.map((l) => JSON.parse(l))) {
      if (m.method) {
        heard.push(m);
        const result = await answer?.(m.method, m.params);
        if (m.id !== undefined) send(result instanceof Error ? { id: m.id, error: { message: result.message } } : { id: m.id, result: result ?? {} });
        continue;
      }
      const asked = waiting.get(m.id);
      waiting.delete(m.id);
      if (!asked) heard.push(m); // an answer to something that was no question
      else if (m.error) asked.fail(new Error(m.error.message));
      else asked.done(m.result);
    }
  });
  const over = new Promise((done) => child.on("close", (code) => {
    waiting.forEach(({ fail }) => fail(new Error(`the plugin is gone (exit ${code}): ${err}`)));
    done(code);
  }));
  afterwards(t, async () => {
    child.stdin.end();
    const late = setTimeout(() => child.kill(), 3000);
    await over;
    clearTimeout(late);
  });
  return {
    child, heard, over, send,
    ask: (method, params = {}) => new Promise((done, fail) => {
      waiting.set(++id, { done, fail });
      send({ id, method, params });
    }),
    tell: (method, params = {}) => send({ method, params }),
    stderr: () => err,
  };
}
