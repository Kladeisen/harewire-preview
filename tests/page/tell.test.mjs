// From the events of the log to what is shown. The same for a stored session and a live one, in any order, never twice.
import assert from "node:assert/strict";
import { test } from "node:test";
import { take } from "./parts.mjs";

const { TELL, LIVE } = take(["plain", "tell"], ["TELL", "LIVE"]);

let seq = 0;
const e = (kind, data = {}) => ({ seq: ++seq, ts: 1000 * seq, kind, data });
const begin = (goal, more = {}) => e("run.created", { task: { goal }, ...more });
const told = (...events) => {
  const story = TELL.create();
  TELL.add(story, events.flat());
  return story;
};
const kinds = (story) => story.items.map((i) => i.kind);
const file = (path, plus = 1, minus = 0) => ({
  path,
  how: "changed",
  plus,
  minus,
  lines: [["+", null, 1, "x"]],
  more: 0,
});
const call = (id, tool, args, out, more = {}) => [
  e("tool.intent", { call: id, tool, effect: "read", args, ...more }),
  e("tool.outcome", { call: id, tool, output: out, is_error: false, killed: false, ms: 5 }),
];

test("a normal session: words, a tool, an answer, the end", () => {
  const story = told(
    begin("What is here?"),
    e("run.started", { attempt: 1 }),
    e("step", { n: 1 }),
    e("said", { text: "", wants: 1, used: { input: 10, output: 5, usd: 0.001 } }),
    call("a", "file.read", { path: "a.txt" }, "hi\n[1 line, 1 word]"),
    e("step", { n: 2 }),
    e("said", { text: "It says hi.", wants: 0, used: { input: 20, output: 5, usd: 0.002 } }),
    e("run.finished", {
      status: "done",
      text: "It says hi.",
      checked: "no",
      steps: 2,
      seconds: 1.5,
      usd: 0.003,
      tokens: 40,
    }),
  );
  assert.deepEqual(kinds(story), ["you", "tool", "say", "end"]);
  assert.equal(story.items[0].text, "What is here?");
  assert.equal(story.items[1].state, "done");
  assert.equal(story.items[1].output, "hi\n[1 line, 1 word]");
  assert.equal(story.items[3].how, "unchecked");
  assert.equal(story.items[3].usd, 0.003);
  assert.deepEqual(story.spent, { steps: 2, tokens: 40, usd: 0.003, unpriced: false });
});

test("the same event twice changes nothing, and a late one lands in its place", () => {
  const events = [
    begin("x"),
    e("run.started", { attempt: 1 }),
    e("step"),
    e("said", { text: "one", wants: 1 }),
    ...call("a", "shell", { command: "dir" }, "ok"),
    e("said", { text: "two", wants: 0 }),
  ];
  const whole = told(events);
  const story = TELL.create();
  TELL.add(story, events.slice(0, 3));
  TELL.add(story, events.slice(0, 3));
  TELL.add(story, [events[6], events[4]]);
  TELL.add(story, [events[5], events[3], events[3]]);
  const plain = (s) => s.items.map(({ rev, ...item }) => item);
  assert.deepEqual(plain(story), plain(whole));
  const order = [3, 0, 6, 2, 5, 1, 4].map((i) => events[i]);
  const mixed = TELL.create();
  for (const one of order) TELL.add(mixed, [one]);
  assert.deepEqual(plain(mixed), plain(whole));
});

test("kinds nobody knows, and events that are broken, are no error", () => {
  const story = told(
    begin("x"),
    e("tool.sung", { a: 1 }),
    e("loop.saved"),
    { seq: ++seq, ts: 1, kind: "said" },
    { seq: ++seq, ts: 1, kind: "tool.outcome", data: null },
    e("files.changed", { changes: "?" }),
    e("constructor"),
    e("__proto__"),
  );
  assert.deepEqual(kinds(story), ["you", "tool"]);
});

test("a yes, a no with other words, and a refusal nobody was asked about", () => {
  const story = told(
    begin("x"),
    e("approval", {
      call: "a",
      tool: "shell",
      args: { command: "dir" },
      answer: "run",
      covers: "exactly this command",
    }),
    call("a", "shell", { command: "dir" }, "ok"),
    e("approval", { call: "b", tool: "file.edit", args: { path: "a" }, answer: "no", instead: "use b" }),
    e("tool.denied", {
      call: "b",
      tool: "file.edit",
      args: { path: "a" },
      by: "person",
      output: "denied: the person said no",
    }),
    e("tool.denied", {
      call: "c",
      tool: "shell",
      args: { command: "del x" },
      by: "policy",
      output: "denied: not granted",
    }),
  );
  const [, a, b, c] = story.items;
  assert.equal(a.answer, "run");
  assert.deepEqual([b.state, b.by, b.instead], ["denied", "person", "use b"]);
  assert.deepEqual([c.state, c.by, c.output], ["denied", "policy", "denied: not granted"]);
});

test("changed files stand with the call that changed them, and are counted until they are taken back", () => {
  const first = begin("fix it");
  const story = told(
    first,
    e("tool.intent", { call: "a", tool: "file.edit", effect: "write", args: { path: "a.py" }, file: "a.py" }),
    e("files.changed", { call: "a", changes: [], files: [file("a.py")] }),
    e("tool.outcome", { call: "a", tool: "file.edit", output: "ok", is_error: false }),
    e("files.changed", { changes: [], skipped: ["node_modules/", "big.bin is too big to be remembered"] }),
  );
  assert.equal(story.items[1].files[0].path, "a.py");
  assert.equal(TELL.changed(story), 1);
  assert.deepEqual(
    story.items.slice(2).map((i) => [i.kind, i.text]),
    [["note", "big.bin is too big to be remembered"]],
  );
  TELL.add(story, [
    e("undo.started", { request: first.seq, changes: [{ path: "a.py" }] }),
    e("undo.finished", { request: first.seq, ok: true }),
  ]);
  assert.equal(TELL.changed(story), 0);
  assert.deepEqual(
    [story.items.at(-1).kind, story.items.at(-1).files, story.items.at(-1).asked],
    ["undone", ["a.py"], "fix it"],
  );
});

test("checks: running, failed, sent back, passed", () => {
  const story = told(begin("x"), e("check.started", { n: 1, name: "python t.py", try: 1 }));
  assert.equal(story.items[1].state, "running");
  TELL.add(story, [
    e("check.finished", { n: 1, name: "python t.py", try: 1, passed: false, output: "boom" }),
    e("message", { from: "checks", text: "The work is not done" }),
    e("check.started", { n: 1, name: "python t.py", try: 2 }),
    e("check.finished", { n: 1, name: "python t.py", try: 2, passed: true, output: "" }),
    e("run.finished", { status: "done", text: "", checked: "passed" }),
  ]);
  assert.deepEqual(kinds(story), ["you", "check", "back", "check", "end"]);
  assert.deepEqual(
    story.items.filter((i) => i.kind === "check").map((i) => i.state),
    ["failed", "passed"],
  );
  assert.equal(story.items.at(-1).how, "passed");
  assert.equal(story.checked, "passed");
});

test("how it can end", () => {
  const end = (data) => told(begin("x"), e("run.finished", data)).items.at(-1);
  assert.equal(end({ status: "budget", text: "out of steps", limit: "steps" }).how, "budget");
  assert.equal(end({ status: "cancelled", text: "cancelled" }).how, "stopped");
  assert.equal(end({ status: "failed", text: "the check still fails", checked: "failed" }).how, "failed");
  const broken = end({ status: "failed", text: "HTTP 503", fault: "provider", checked: "no" });
  assert.deepEqual([broken.how, broken.text, broken.fault], ["broken", "HTTP 503", "provider"]);
});

test("nobody knows how it ended: killed, unknown, and what was running when all was over", () => {
  const story = told(
    begin("x"),
    e("tool.intent", { call: "a", tool: "shell", args: { command: "robocopy" } }),
    e("tool.unknown", { call: "a", tool: "shell", output: "outcome unknown: harewire stopped" }),
    e("tool.intent", { call: "b", tool: "shell", args: { command: "x" } }),
    e("tool.outcome", { call: "b", tool: "shell", output: "half", killed: true }),
    e("tool.intent", { call: "c", tool: "shell", args: { command: "y" } }),
    e("run.finished", { status: "cancelled", text: "" }),
  );
  assert.deepEqual(
    story.items.filter((i) => i.kind === "tool").map((i) => i.state),
    ["unknown", "unknown", "unknown"],
  );
});

test("a second request begins with new numbers, and says the words of the person only", () => {
  const story = told(
    begin("one"),
    e("step"),
    e("run.finished", { status: "done", text: "" }),
    e("message", {
      from: "person",
      text: "[The file changes were taken back.]\n\ntwo",
      task: { goal: "two" },
    }),
    e("run.started", { attempt: 2 }),
    e("step"),
  );
  assert.deepEqual(
    story.items.filter((i) => i.kind === "you").map((i) => i.text),
    ["one", "two"],
  );
  assert.equal(story.spent.steps, 1);
  assert.equal(story.over, false);
});

test("a session that was cut off and goes on says so once", () => {
  const story = told(begin("x"), e("run.started", { attempt: 1 }), e("step"));
  assert.equal(story.over, false);
  TELL.add(story, [e("run.started", { attempt: 2 }), e("step")]);
  assert.deepEqual(kinds(story), ["you", "went-on"]);
});

test("an answer that never came through `said` is not lost, and one that did is not shown twice", () => {
  const done = (text) => e("run.finished", { status: "done", text, checked: "no" });
  assert.deepEqual(kinds(told(begin("x"), done("The files were applied."))), ["you", "say", "end"]);
  assert.deepEqual(kinds(told(begin("x"), e("said", { text: "Hi.\n", wants: 0 }), done("Hi."))), [
    "you",
    "say",
    "end",
  ]);
});

test("an answer that broke off says why", () => {
  const story = told(
    begin("x"),
    e("said", { text: "half", incomplete: "length" }),
    e("said", { text: "", incomplete: "empty" }),
    e("message", { from: "harewire", text: "[Go on.]" }),
  );
  assert.deepEqual(kinds(story), ["you", "say", "say", "back"]);
  assert.equal(story.items[1].broke, "length");
});

test("tools that changed, and a plugin that is away", () => {
  const story = told(
    begin("x"),
    e("tool.changed", { plugin: "mail", new: ["mail/send"], changed: [], ok: true }),
    e("tool.changed", { plugin: "web", ok: false, why: "it fell over" }),
  );
  assert.deepEqual(
    story.items.slice(1).map((i) => [i.kind, i.plugin, i.ok, i.why]),
    [
      ["tools", "mail", true, ""],
      ["tools", "web", false, "it fell over"],
    ],
  );
});

test("5,000 events are read in a moment, one by one and at once", () => {
  const events = [begin("x")];
  for (let i = 0; i < 1666; i++)
    events.push(e("step"), ...call(`c${i}`, "file.read", { path: `f${i}` }, "y".repeat(2000)));
  let start = performance.now();
  told(events);
  assert.ok(performance.now() - start < 150, `at once: ${performance.now() - start}`);
  const story = TELL.create();
  start = performance.now();
  for (const one of events) TELL.add(story, [one]);
  assert.ok(performance.now() - start < 150, `one by one: ${performance.now() - start}`);
  assert.equal(story.items.length, 1667);
});

// ---- text that is still coming -----------------------------------------------------------------------------------

const heard = (...steps) => {
  const live = LIVE.create();
  for (const [what, value] of steps) LIVE[what](live, value);
  return LIVE.text(live);
};

test("live text grows, is void after a retry, and ends with `said`", () => {
  assert.equal(heard(["hear", "Hel"], ["hear", "lo"]), "Hello");
  assert.equal(heard(["hear", "Hel"], ["clear"], ["hear", "Hi"]), "Hi");
});

test("an answer that ended while the session was fetched is over in both", () => {
  assert.equal(heard(["clear"], ["hear", "old"], ["join", "new"], ["catchUp"], ["hear", "new"]), "new");
  assert.equal(heard(["hear", "old"], ["join", "new"], ["catchUp"], ["hear", " words"]), "new words");
});

test("who joins in the middle hears every word once", () => {
  assert.equal(heard(["hear", "lo "], ["hear", "wor"], ["join", "Hello wor"], ["hear", "ld"]), "Hello world");
  assert.equal(heard(["join", "Hello "], ["hear", "world"]), "Hello world");
  assert.equal(heard(["hear", "lo "], ["join", "Hel"]), "Hello ");
  // The answer was quicker than the news.
  assert.equal(
    heard(
      ["hear", "lo "],
      ["join", "Hello wonderful"],
      ["hear", "wonder"],
      ["hear", "ful"],
      ["hear", " day"],
    ),
    "Hello wonderful day",
  );
});

test("live offsets join a late snapshot even when every piece is the same", () => {
  const live = LIVE.create();
  LIVE.hear(live, "go ", 3, 8);
  LIVE.hear(live, "go ", 6, 8);
  LIVE.join(live, "go go ", 8);
  assert.equal(LIVE.text(live), "go go go ");
});

test("a short result does not remove the warning about cut tool arguments", () => {
  const story = told(
    begin("x"),
    e("tool.intent", { call: "a", tool: "shell", args: { command: "…" }, cut: true }),
    e("tool.outcome", { call: "a", tool: "shell", output: "ok" }),
  );
  assert.equal(story.items[1].cut, true);
});
