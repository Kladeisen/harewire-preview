// The fake keeps to the contract, refusals included. Otherwise the tests of the page would be worth nothing.
import assert from "node:assert/strict";
import { request } from "node:http";
import { after, before, test } from "node:test";
import { start } from "./fake.mjs";
import { assemble, parts, read } from "./parts.mjs";

let fake;
let key;
before(async () => {
  fake = await start({ pace: 0 });
});
after(() => fake.stop());

const url = (path) => `http://127.0.0.1:${fake.port}${path}`;
const post = (path, body, headers = {}) =>
  fetch(url(path), {
    method: "POST",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${key}`, ...headers },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
const get = (path) => fetch(url(path), { headers: { Authorization: `Bearer ${key}` } });
/** fetch does not let anybody choose these headers. */
const raw = (headers) =>
  new Promise((ok, no) =>
    request(
      { port: fake.port, host: "127.0.0.1", path: "/", headers },
      (res) => (res.resume(), ok(res.statusCode)),
    )
      .on("error", no)
      .end(),
  );

test("a ticket works once and gives a key", async () => {
  const ticket = new URL(fake.address()).hash.slice(1);
  const first = await post("/api/enter", { ticket });
  key = (await first.json()).key;
  assert.equal(first.status, 200);
  assert.equal((await post("/api/enter", { ticket })).status, 401);
  assert.equal((await get("/api/state")).status, 200);
  assert.equal((await fetch(url("/api/state"))).status, 401);
});

test("only this address, only this page, only JSON, and not too much of it", async () => {
  assert.equal(await raw({ Host: `localhost:${fake.port}` }), 421);
  assert.equal(await raw({ Origin: "https://evil.example" }), 403);
  assert.equal(await raw({ Origin: `http://127.0.0.1:${fake.port}` }), 200);
  assert.equal(
    (await post("/api/say", "text=1", { "Content-Type": "application/x-www-form-urlencoded" })).status,
    415,
  );
  assert.equal((await post("/api/stop", { session: "x".repeat(1_100_000) })).status, 413);
  assert.equal((await post("/api/stop", "{")).status, 400);
});

test("no is said with a number and with words", async () => {
  const no = await post("/api/answer", { question: "q99", answer: "once" });
  assert.equal(no.status, 409);
  assert.match((await no.json()).error, /not open any more/);
  assert.equal(
    (await post("/api/say", { session: "terminal", text: "x", model: null, effort: null, check: false }))
      .status,
    409,
  );
  assert.equal(
    (await post("/api/say", { session: null, text: "x", model: "work", effort: null, check: false })).status,
    422,
  );
  assert.equal((await get("/api/session?id=nobody")).status, 404);
  assert.equal((await post("/api/say", { text: "try", model: "missing" })).status, 422);
  assert.equal((await post("/api/resume", { session: "english" })).status, 422);
  assert.equal((await post("/api/resume", { session: "terminal" })).status, 409);
  const checks = fake.state.checks;
  fake.state.checks = [];
  try {
    assert.equal((await post("/api/say", { text: "try", check: true })).status, 422);
  } finally {
    fake.state.checks = checks;
  }
});

test("the page is sent with its rules, and nothing keeps it", async () => {
  const page = await fetch(url("/"));
  const { headers } = page;
  assert.match(headers.get("content-security-policy"), /default-src 'none'.*frame-ancestors 'none'/);
  assert.equal(headers.get("cache-control"), "no-store");
  assert.equal(headers.get("x-content-type-options"), "nosniff");
  assert.equal(headers.get("access-control-allow-origin"), null);
});

test("a very long text loses its middle and says so", async () => {
  const { events } = await (await get("/api/session?id=huge")).json();
  const { data } = events.find((e) => e.kind === "tool.outcome");
  assert.ok(data.cut && data.output.length < 60_200);
});

test("the page's files can be put together by joining them", () => {
  const list = parts();
  assert.ok(list.every(([, file]) => !read(file).startsWith("\ufeff")));
  assert.equal(new Set(list.map(([, file]) => file)).size, list.length);
  const { html, css, scene, app } = assemble();
  assert.ok(!/%(CSP|CSS|SCENE|APP)%/.test(html), "no placeholder is left, and no source holds one");
  assert.ok(!/\sstyle=/.test(read("page.html")));
  assert.ok(!/@import|url\(/.test(css), "the style loads nothing");
  assert.ok(
    !/innerHTML|outerHTML|insertAdjacentHTML|document\.write|\beval\(|new Function/.test(app + scene),
  );
});

test("live news and snapshots carry the log position and count UTF-16 units like the hub", async () => {
  const news = await get("/api/news");
  const reader = news.body.pipeThrough(new TextDecoderStream()).getReader();
  let rest = "";
  async function next() {
    while (!rest.includes("\n")) rest += (await reader.read()).value;
    const [line, ...more] = rest.split("\n");
    rest = more.join("\n");
    return JSON.parse(line);
  }
  try {
    await next();
    const { session } = await (await post("/api/say", { session: null, text: "🐇 and words" })).json();
    let after, text = "";
    while (text.length < 14) {
      const m = await next();
      if (m.session !== session) continue;
      if (m.type === "event") after = m.event.seq;
      if (m.type !== "live") continue;
      assert.equal(m.after, after);
      assert.equal(m.at, text.length);
      text += m.text;
    }
    const snap = await (await get("/api/session?id=" + session)).json();
    assert.equal(snap.live.after, snap.events.at(-1).seq);
  } finally {
    await reader.cancel();
  }
});

test("a plain undo leaves only the uncertain files for a second undo", async () => {
  const undo = (unsure) => post("/api/undo", { session: "pdf", unsure });
  const latest = async () => (await (await get("/api/changes?id=pdf")).json()).requests[0];
  assert.equal((await undo(false)).status, 200);
  const left = await latest();
  assert.deepEqual(left.files, []);
  assert.deepEqual(left.unsure.map((f) => f.path), ["notes.txt"]);
  assert.equal((await undo(false)).status, 409);
  assert.equal((await undo(true)).status, 200);
  assert.deepEqual((await latest()).files.map((f) => f.path), ["pdf.py", "notes.txt"]);
  assert.deepEqual(fake.sessions.get("pdf").events.at(-2).data.changes.map((f) => f.path), ["notes.txt"]);
});

test("the changes endpoint offers no undo until the worker releases the session", async () => {
  const s = fake.sessions.get("english");
  s.head.state = "working";
  const can = async () => (await (await get("/api/changes?id=english")).json()).requests[0].can;
  assert.equal(await can(), false);
  s.head.state = "done";
  assert.equal(await can(), true);
});

test("the fake cuts nested event text by Unicode character and removes task instructions", () => {
  const s = fake.session("letters");
  const goal = "🐇".repeat(40000);
  const data = fake.log(s, "message", {
    task: { goal, instructions: "internal" },
    args: { parts: ["a".repeat(60001)] },
  }).data;
  assert.equal("instructions" in data.task, false);
  assert.equal(data.task.goal.length, 80000);
  assert.ok(data.cut);
  assert.match(data.args.parts[0], /1 letters not shown/);
});

test("undo refuses a different or missing target, and accepts a legacy request", async () => {
  const session = "english";
  const [row] = fake.sessions.get(session).changes;
  const undo = (request) => post("/api/undo", { session, request, unsure: true });
  assert.equal((await undo(row.request + 1)).status, 409);
  assert.equal(row.undone, false);
  assert.equal((await undo()).status, 200);
  assert.equal(row.undone, true);
  assert.equal((await undo(row.request)).status, 409);
});
