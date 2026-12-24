// A program that is none: it answers as docs/development/app-contract.md says, refusals included, and plays sessions
// that were written down in scripts.mjs. No model, no files, nothing leaves this PC.
//
//   node tests/page/fake.mjs [--port N] [--first]     to look at the page by hand; --first: a project without sessions
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { assemble } from "./parts.mjs";
import { choose, offers, stored } from "./scripts.mjs";

const HEAD_MOST = 16 * 1024;
const BODY_MOST = 1024 * 1024;
const TEXT_MOST = 60_000;
const BEHIND_MOST = 4 * 1024 * 1024;

class No extends Error {
  constructor(status, words) {
    super(words);
    this.status = status;
  }
}
class Stopped extends Error {}

/** As the program does it: a very long text loses its middle, and the event says so. */
function shorten(data) {
  let cut = false;
  const short = (text) => {
    if (Array.isArray(text)) return text.map(short);
    if (text && typeof text === "object")
      return Object.fromEntries(Object.entries(text).map(([k, v]) => [k, short(v)]));
    if (typeof text !== "string" || text.length <= TEXT_MOST) return text;
    const letters = [...text];
    if (letters.length <= TEXT_MOST) return text;
    cut = true;
    const gap = `\n… [${letters.length - TEXT_MOST} letters not shown] …\n`;
    return letters.slice(0, TEXT_MOST / 2).join("") + gap + letters.slice(-TEXT_MOST / 2).join("");
  };
  if (data.task) {
    data = { ...data, task: { ...data.task } };
    delete data.task.instructions;
  }
  const out = short(data);
  if (cut) out.cut = true;
  return out;
}

export async function start({
  port = 0,
  first = false,
  pace = 12,
  checks = ["python test.py"],
  budget,
  models,
  heartbeat = 10_000,
  note = "",
  ...more
} = {}) {
  const page = assemble();
  const tickets = new Set();
  const keys = new Set();
  const listeners = new Set();
  const sockets = new Set();
  const sessions = new Map();
  const taken = new WeakMap(); // Files already restored in a partial undo.
  const requests = []; // what was asked for, for the tests
  let questions = 0;
  let connections = 0; // how often somebody began to listen

  const state = {
    version: "0.2.0",
    folder: "C:\\work\\vintervik",
    name: "vintervik",
    person: true,
    fence: true,
    profile: "plain",
    checks,
    budget: budget ?? { steps: 60, seconds: 1200, tokens: null, usd: 0.5 },
    model: "go",
    effort: "",
    models: models ?? offers(),
    models_note: note,
    ...more,
  };

  // ---- sessions ------------------------------------------------------------------------------------------------------

  const tell = (message) => {
    const line = `${JSON.stringify(message)}\n`;
    for (const res of listeners) {
      res.write(line);
      if (res.writableLength > BEHIND_MOST) res.destroy();
    }
  };

  function session(id, head = {}) {
    const s = {
      id,
      seq: 0,
      events: [],
      changes: [],
      live: { text: "", thinking: "" },
      question: null,
      reply: null,
      cancel: null,
      grants: new Set(),
      head: {
        id,
        number: sessions.size + 1,
        title: "",
        state: "working",
        checked: "no",
        ts: Date.now(),
        usd: 0,
        tokens: 0,
        requests: 0,
        model: "go",
        effort: "",
        copy: false,
        applied: false,
        here: true,
        question: null,
        limits_used: { steps: 0, seconds: 0, tokens: 0, usd: 0 },
        ...head,
      },
    };
    sessions.set(id, s);
    return s;
  }

  /** One more event. Some numbers are missing, because some kinds are left out for the page. */
  function log(s, kind, data = {}, ts = Date.now()) {
    s.seq += kind === "said" || kind === "step" ? 2 : 1;
    const event = { seq: s.seq, ts, kind, data: shorten(data) };
    s.events.push(event);
    const { limits_used: used } = s.head;
    if (kind === "step") used.steps++;
    if (kind === "said" && data.used) {
      used.tokens += data.used.input + data.used.output;
      used.usd = data.used.usd === null || used.usd === null ? null : used.usd + data.used.usd;
    }
    if (["message", "run.started", "said", "run.finished"].includes(kind))
      s.live = { text: "", thinking: "" };
    return event;
  }

  function change(s, head) {
    Object.assign(s.head, head);
    tell({ type: "head", head: s.head });
  }

  /** What a script can do. Everything stops with an error when the person stops the work. */
  function player(s) {
    const cancel = (s.cancel = { over: false, wake: () => {} });
    const alive = () => {
      if (cancel.over) throw new Stopped();
    };
    const began = Date.now();
    const me = {
      id: s.id,
      session: s,
      state,
      event(kind, data) {
        alive();
        const event = log(s, kind, data);
        tell({ type: "event", session: s.id, event });
        return event;
      },
      async wait(ms) {
        alive();
        await Promise.race([sleep(ms), new Promise((ok) => (cancel.wake = ok))]);
        alive();
      },
      live(piece) {
        alive();
        const at = s.live[piece.text === undefined ? "thinking" : "text"].length;
        for (const [key, text] of Object.entries(piece)) {
          if (key === "retry") s.live = { text: "", thinking: "" };
          else s.live[key] += text;
        }
        tell({ type: "live", session: s.id, after: s.seq, at: piece.retry === undefined ? at : undefined, ...piece });
      },
      async write(text, { size = 7 } = {}) {
        for (const piece of text.match(new RegExp(`[^]{1,${size}}`, "gu")) ?? []) {
          me.live({ text: piece });
          await me.wait(pace);
        }
      },
      /** Asks, unless an earlier yes covers it. */
      async ask(question) {
        const grant = question.covers;
        if (grant && s.grants.has(grant)) return { answer: "covered" };
        s.question = {
          id: `q${++questions}`,
          session: s.id,
          kind: "call",
          title: `${question.tool ?? ""} ${question.path ?? question.command ?? ""}`.trim(),
          path: null,
          command: null,
          file: null,
          args: [],
          why: "",
          covers: "",
          wider: "",
          needs: null,
          opens: [],
          since: Date.now(),
          ...question,
        };
        tell({ type: "question", question: s.question });
        change(s, { state: "waiting", question: s.question.id });
        const reply = await new Promise((ok) => {
          s.reply = ok;
          cancel.wake = () => ok(null);
        });
        const { id } = s.question;
        s.question = null;
        s.reply = null;
        tell({ type: "answered", session: s.id, question: id });
        change(s, { state: "working", question: null });
        if (!reply) throw new Stopped();
        if (reply.answer === "session" || reply.answer === "project") s.grants.add(grant);
        return reply;
      },
      changed(request, files, unsure = []) {
        const known = s.changes.find((c) => c.request === request);
        for (const c of s.changes) c.can = false;
        if (known) {
          known.files.push(...files);
          known.can = true;
        }
        else
          s.changes.unshift({ request, asked: s.asked, files: [...files], unsure, undone: false, can: true });
      },
      finish(data) {
        const { steps, usd, tokens } = s.head.limits_used;
        const seconds = Math.round((Date.now() - began) / 100) / 10;
        s.head.limits_used.seconds = seconds;
        const end = { status: "done", text: "", checked: "no", steps, seconds, usd, tokens, ...data };
        const event = log(s, "run.finished", end);
        tell({ type: "event", session: s.id, event });
        const states = { done: "done", budget: "budget", cancelled: "stopped", failed: "failed" };
        s.cancel = null;
        change(s, {
          state: states[end.status],
          checked: end.checked,
          usd: usd === null ? null : (s.head.usd ?? 0) + usd,
          tokens: s.head.tokens + tokens,
          ts: Date.now(),
        });
      },
    };
    return me;
  }

  async function play(s, script, check) {
    const me = player(s);
    try {
      await script(me, { check });
    } catch (error) {
      if (!(error instanceof Stopped)) throw error;
      s.cancel = null;
      s.question = null;
      player(s).finish({ status: "cancelled", text: "stopped by the person" });
    }
  }

  // ---- requests --------------------------------------------------------------------------------------------------------

  const known = (id) => {
    const s = sessions.get(id);
    if (!s) throw new No(404, "There is no such session.");
    return s;
  };
  const atWork = (s) => s.head.state === "working" || s.head.state === "waiting";

  function begin(s, { model, effort }) {
    if (model !== null && model !== undefined && !state.models.some((m) => m.name === model))
      throw new No(422, `There is no model \`${model}\`.`);
    const offer = state.models.find((m) => m.name === (model ?? s?.head.model ?? state.model));
    if (offer && !offer.ready)
      throw new No(422, `No key \`${offer.key}\` on this PC. In a terminal: harewire key ${offer.key}`);
    if (effort && offer && !offer.levels.includes(effort))
      throw new No(422, `${offer.title} has no level \`${effort}\`.`);
  }

  const POST = {
    "/api/say"({ session: id, text, model, effort, check }) {
      if (typeof text !== "string" || !text.trim()) throw new No(400, "There are no words in this message.");
      const old = id == null ? null : known(id);
      if (old && !old.head.here) throw new No(409, "Another program works on this session.");
      if (old && atWork(old))
        throw new No(409, "This session is at work. Wait until it is done, or stop it.");
      begin(old, { model, effort });
      if (check && !state.checks.length) throw new No(422, "this project has no `checks` in harewire.toml");
      const s =
        old ??
        session(`s${sessions.size + 1}-${randomBytes(3).toString("hex")}`, {
          title: text.split("\n")[0].slice(0, 200),
        });
      Object.assign(s.head, {
        state: "working",
        checked: "no",
        ts: Date.now(),
        limits_used: { steps: 0, seconds: 0, tokens: 0, usd: 0 },
        requests: s.head.requests + 1,
      });
      if (model !== null) s.head.model = model ?? s.head.model;
      if (effort !== null) s.head.effort = effort ?? s.head.effort;
      s.asked = text;
      const goal = old ? { from: "person", text, task: { goal: text } } : { run: s.id, task: { goal: text } };
      const event = log(s, old ? "message" : "run.created", goal);
      tell({ type: "head", head: s.head });
      tell({ type: "event", session: s.id, event });
      s.request = event.seq;
      play(s, choose(text), check === true);
      return { session: s.id };
    },
    "/api/resume"({ session: id, model, effort }) {
      const s = known(id);
      if (atWork(s)) throw new No(409, "This session is at work.");
      if (!["cutoff", "stopped", "failed"].includes(s.head.state))
        throw new No(422, "This session has nothing to go on with.");
      begin(s, { model, effort });
      change(s, { state: "working", checked: "no" });
      play(s, choose("resume"), false);
      return { session: s.id };
    },
    "/api/stop"({ session: id }) {
      const s = known(id);
      if (!s.head.here) throw new No(409, "Another program works on this session.");
      if (s.cancel) {
        s.cancel.over = true;
        s.cancel.wake();
      }
      return {};
    },
    "/api/answer"({ question: id, answer, instead }) {
      const s = [...sessions.values()].find((one) => one.question?.id === id);
      if (!s?.reply) throw new No(409, "That question is not open any more.");
      const q = s.question;
      const possible =
        q.kind === "tools"
          ? ["yes", "no"]
          : ["once", "no", ...(q.covers ? ["session", "project"] : []), ...(q.wider ? ["wider"] : [])];
      if (!possible.includes(answer)) throw new No(400, `\`${answer}\` is no answer to this question.`);
      s.reply({ answer, instead: instead ?? "" });
      return {};
    },
    "/api/undo"({ session: id, request, unsure }) {
      const s = known(id);
      if (atWork(s))
        throw new No(409, "This session is at work. Its changes can be taken back when it is done.");
      const c = s.changes.find((one) => one.can && !one.undone);
      if (request != null && c?.request !== request)
        throw new No(409, "Nothing was taken back. That request is no longer the last change.");
      if (!c) throw new No(409, "there are no file changes to take back in this session");
      if (c.shared && !unsure)
        throw new No(
          409,
          `nothing was taken back: somebody else changed ${c.shared} in the middle of the work, and that would be lost. To go back only to that version, say \`--unsure\``,
        );
      if (!c.files.length && !unsure)
        throw new No(
          409,
          `nothing was taken back: it is not certain who changed ${c.unsure.map((f) => f.path).join(", ")}.`,
        );
      const gone = unsure ? [...c.files, ...c.unsure] : [...c.files];
      if (unsure) c.unsure = [];
      c.undone = !c.unsure.length;
      if (c.undone) c.files = [...(taken.get(c) ?? []), ...gone];
      else {
        taken.set(c, gone);
        c.files = [];
      }
      c.can = !c.undone;
      const next = s.changes.find((one) => !one.undone);
      if (next) next.can = true;
      for (const [kind, data] of [
        [
          "undo.started",
          { request: c.request, changes: gone.map((f) => ({ path: f.path, before: null, after: null })) },
        ],
        ["undo.finished", { request: c.request, ok: true }],
      ]) {
        tell({ type: "event", session: s.id, event: log(s, kind, data) });
      }
      change(s, { checked: "no" });
      return { text: `Taken back: ${gone.map((f) => f.path).join(", ")}` };
    },
  };

  const GET = {
    "/api/state": () => ({ ...state, sessions: [...sessions.values()].map((s) => s.head) }),
    "/api/session"(query) {
      const s = known(query.get("id"));
      return { head: s.head, events: s.events, question: s.question, live: { ...s.live, after: s.seq } };
    },
    "/api/changes"(query) {
      const s = known(query.get("id"));
      return { requests: s.changes.map((c) => ({ ...c, can: c.can && !atWork(s) })) };
    },
  };

  async function body(req) {
    if (!/^application\/json\b/.test(req.headers["content-type"] ?? ""))
      throw new No(415, "A body has to be application/json.");
    const parts = [];
    let size = 0;
    for await (const part of req) {
      size += part.length;
      if (size > BODY_MOST) throw new No(413, "That is more than 1 MB.");
      parts.push(part);
    }
    try {
      return JSON.parse(Buffer.concat(parts).toString("utf8"));
    } catch {
      throw new No(400, "That is no JSON.");
    }
  }

  function listen(res) {
    res.writeHead(200, { ...SAFE, "Content-Type": "application/x-ndjson" });
    res.write(`${JSON.stringify({ type: "hello", state: GET["/api/state"]() })}\n`);
    listeners.add(res);
    connections++;
    const beat = setInterval(() => res.write("\n"), heartbeat);
    res.on("close", () => {
      clearInterval(beat);
      listeners.delete(res);
    });
  }

  const SAFE = {
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "no-referrer",
  };

  async function handle(req, res) {
    const json = (status, value) => {
      res.writeHead(status, { ...SAFE, "Content-Type": "application/json" });
      res.end(JSON.stringify(value));
    };
    try {
      const own = `127.0.0.1:${server.address().port}`;
      if (req.headers.host !== own) throw new No(421, "This is not the address of Harewire.");
      if (req.headers.origin !== undefined && req.headers.origin !== `http://${own}`)
        throw new No(403, "Another page may not talk to Harewire.");
      const url = new URL(req.url, `http://${own}`);
      const path = url.pathname;
      if (path === "/" && req.method === "GET") {
        res.writeHead(200, {
          ...SAFE,
          "Content-Type": "text/html; charset=utf-8",
          "Content-Security-Policy": page.header,
        });
        return res.end(page.html);
      }
      if (path === "/api/enter" && req.method === "POST") {
        const { ticket } = await body(req);
        if (!tickets.delete(ticket)) throw new No(401, "This address was used before.");
        const key = randomBytes(24).toString("base64url");
        keys.add(key);
        return json(200, { key });
      }
      if (!path.startsWith("/api/")) throw new No(404, "There is nothing here.");
      const key = /^Bearer (\S+)$/.exec(req.headers.authorization ?? "")?.[1];
      if (!keys.has(key)) throw new No(401, "This window is not let in.");
      if (path === "/api/news" && req.method === "GET") return listen(res);
      const table = { GET, POST }[req.method] ?? {};
      if (!Object.hasOwn(table, path))
        throw new No(
          Object.hasOwn(GET, path) || Object.hasOwn(POST, path) ? 405 : 404,
          "There is nothing here.",
        );
      const given = req.method === "POST" ? await body(req) : url.searchParams;
      requests.push({ path, body: req.method === "POST" ? given : null });
      if (fake.delay) await sleep(fake.delay);
      json(200, await table[path](given));
    } catch (error) {
      if (!(error instanceof No)) console.error(error);
      if (!res.headersSent) json(error.status ?? 500, { error: error.message });
      else res.destroy();
    }
  }

  const server = createServer(
    { maxHeaderSize: HEAD_MOST, headersTimeout: 10_000, requestTimeout: 10_000 },
    handle,
  );
  server.maxConnections = 64;
  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });
  const open = (at) => new Promise((ok, no) => server.once("error", no).listen(at, "127.0.0.1", ok));
  await open(port);
  const { port: at } = server.address();

  if (!first) for (const make of stored) make({ session, log });

  const fake = {
    port: at,
    state,
    sessions,
    requests,
    listeners,
    delay: 0,
    tell,
    change,
    log,
    session,
    /** An address with a ticket that works once. */
    address() {
      const ticket = randomBytes(18).toString("base64url");
      tickets.add(ticket);
      return `http://127.0.0.1:${at}/#${ticket}`;
    },
    connections: () => connections,
    asked: (path) => requests.filter((r) => r.path === path).map((r) => r.body),
    /** The news break off, and everything else goes on. */
    breakNews: () => [...listeners].forEach((res) => res.destroy()),
    forgetKeys: () => keys.clear(),
    /** The program is gone. With again() it is there again, on the same port and with the same keys. */
    async die() {
      const gone = new Promise((ok) => server.close(ok));
      for (const socket of sockets) socket.destroy();
      await gone;
    },
    again: () => open(at),
    async stop() {
      for (const s of sessions.values()) if (s.cancel) Object.assign(s.cancel, { over: true }).wake();
      if (server.listening) await fake.die();
    },
  };
  return fake;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const port = Number(process.argv[process.argv.indexOf("--port") + 1]) || 0;
  const fake = await start({
    port,
    first: process.argv.includes("--first"),
    pace: 25,
    note: "This is the fake of the tests. Nothing here is real.",
  });
  console.log(`The fake is at ${fake.address()}\nEnter gives another address. Ctrl+C ends it.`);
  process.stdin.on("data", () => console.log(fake.address()));
}
