// node --test --test-timeout=60000 plugins/habit/

import assert from "node:assert/strict";
import { cpSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";
import { randomUUID } from "node:crypto";
import { pathToFileURL } from "node:url";
import { ASK, plugin, everyCrash, family, lab, node, PI, remaining, slash, slot, SNAPSHOT, STORE, TOOLS, until } from "../test-lab/lab.mjs";
import { Memory } from "./memory.mjs";
import { edited, Record } from "./record.mjs";
import { strange, tidy } from "./words.mjs";

const PROGRAM = slash(path.join(import.meta.dirname, "habit.mjs"));
/** Without a right to use the network. */
const COMMAND = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "--allow-fs-write=*", PROGRAM];
const DAY = "2026-12-23";

// ---- what is written down while the model works ------------------------------------------------

const EFFECTS = new Map([["file.read", "read"], ["file.list", "read"], ["file.edit", "write"], ["file.write", "write"], ["shell", "exec"], ["web/get", "read"], ["post/send", "write"]]);
/** Plays calls, `[tool, args, output, is_error]`, on files that are there, and returns the example and why there is none. */
async function watched(calls, files = {}, words = "add milk to a.md") {
  const looked = [];
  const r = new Record(words, DAY, EFFECTS, async (name) => (looked.push(name), files[name] === undefined ? { output: "", is_error: true } : { output: files[name], is_error: false }));
  for (const [tool, args, output = "ok", is_error = false] of calls) {
    await r.before(tool, args);
    r.after(tool, args, { output, is_error });
  }
  const example = r.example();
  return { steps: example?.steps, why: r.why, looked, example };
}
const read = (name, text) => ["file.read", { path: name }, text];
const write = (name, content) => ["file.write", { path: name, content }];
const change = (name, old, put, more) => ["file.edit", { path: name, old, new: put, ...more }];
const sh = (command, ...more) => ["shell", { command }, ...more];
const GONE = "cannot read b.md: The system cannot find the file specified. (os error 2)";

test("an example is what each file was before and is after, however the model got there", async () => {
  const cases = [
    [[read("a.md", "x\n"), change("a.md", "x", "x\n- milk")], [{ file: "a.md", before: "x\n", after: "x\n- milk\n" }]],
    [[read("a.md", "x\n"), change("./A.md", "x", "y"), change("a.md", "y", "z"), write("b.md", "new")], [{ file: "a.md", before: "x\n", after: "z\n" }, { file: "b.md", before: null, after: "new" }]],
    [[["file.read", { path: "b.md" }, GONE, true], write("b.md", "1"), change("b.md", "1", "2")], [{ file: "b.md", before: null, after: "2" }]],
    [[read("a.md", "x\r\ny\r\n"), change("a.md", "x\ny", "x\nz\ny")], [{ file: "a.md", before: "x\r\ny\r\n", after: "x\r\nz\r\ny\r\n" }]],
    // Where every line ends as on Windows, harewire puts in such line ends, too.
    [[read("a.md", "x\r\ny\r\n"), change("a.md", "y", "y\nz")], [{ file: "a.md", before: "x\r\ny\r\n", after: "x\r\ny\r\nz\r\n" }]],
    [[read("a.md", "x\r\ny\n"), change("a.md", "y", "y\nz")], [{ file: "a.md", before: "x\r\ny\n", after: "x\r\ny\nz\n" }]],
    [[read("a.md", "a a"), change("a.md", "a", "b", { all: true })], [{ file: "a.md", before: "a a", after: "b b" }]],
    [[read("a.md", "x"), write("a.md", "y"), sh("git add -A"), sh("git status")], [{ file: "a.md", before: "x", after: "y" }, { tool: "shell", args: { command: "git add -A" } }]],
    // Only looking is not worth to be done again, and neither is what came to nothing.
    [[["file.list", {}, "a.md"], ["web/get", {}, "rain"], sh("dir & type a.md | findstr x 2> nul"), sh("git log --oneline"), read("a.md", "x"), change("a.md", "no", "y", {}).concat("`old` is not in the file", true), change("a.md", "x", "y"), write("c.md", "1"), change("c.md", "1", "1")], [{ file: "a.md", before: "x", after: "y" }, { file: "c.md", before: null, after: "1" }]],
    [[read("a.md", "x"), change("a.md", "x", "y"), change("a.md", "y", "x"), ["post/send", { to: "Ola" }]], [{ tool: "post/send", args: { to: "Ola" } }]],
  ];
  for (const [calls, want] of cases) assert.deepEqual((await watched(calls)).steps, want, JSON.stringify(calls));
  const { example } = await watched(cases[0][0], {}, "Please  add milk to a.md.");
  assert.deepEqual([example.words, example.day, typeof example.id], ["add milk to a.md", DAY, "string"]);
});

test("a look that came to nothing is no failure: models like to try `ls` and `cat` in cmd.exe", async () => {
  const unknown = (name) => [`'${name}' is not recognized as an internal or external command,\noperable program or batch file.`, true];
  const edit = [read("a.md", "x\n"), change("a.md", "x", "x\n- milk")];
  for (const calls of [[sh("ls -la", ...unknown("ls")), ...edit], [...edit, sh("cat a.md", ...unknown("cat"))], [sh('findstr /c:"milk" a.md', "", true), ...edit]]) {
    assert.deepEqual((await watched(calls)).steps, [{ file: "a.md", before: "x\n", after: "x\n- milk\n" }], JSON.stringify(calls));
  }
  assert.match((await watched([sh("sed -i s/x/y/ a.md", ...unknown("sed")), ...edit])).why, /a command failed/);
});

test("a file the model changes without looking is looked at first", async () => {
  const unseen = [change("a.md", "x", "y")];
  const { steps, looked } = await watched([...unseen, change("a.md", "y", "z")], { "a.md": "x\n" });
  assert.deepEqual([steps, looked], [[{ file: "a.md", before: "x\n", after: "z\n" }], ["a.md"]]);
  assert.match((await watched(unseen)).why, /not known what was in a\.md/);
  assert.match((await watched([["file.read", { path: "a.md", lines: 1 }, "x\n[lines 1 to 1 of 9. Go on with start=2.]"], ...unseen])).why, /not known/);
});

test("the count that harewire writes below a file is not taken for a part of it", async () => {
  const learned = async (output) => (await watched([read("a.md", output), change("a.md", "x", "y")])).steps?.[0]?.before;
  for (const [output, text] of [
    ["x\n- b c\n[2 lines, 4 words]", "x\n- b c\n"],
    ["x\r\n\r\n[2 lines, 1 word]", "x\r\n\r\n"],
    ["x\r\ny\n[2 lines, 2 words]", "x\r\ny"], // the last line has no end. This one is harewire's
    ["x\u00a0y\u2003z\n[1 line, 3 words]", "x\u00a0y\u2003z\n"],
    ["x\n[7 lines, 9 words]", "x\n[7 lines, 9 words]"], // a line of the file itself, from a harewire that does not count
    ["x\n[1 line, 1 word]\n[2 lines, 5 words]", "x\n[1 line, 1 word]\n"], // and from one that does
  ]) assert.equal(await learned(output), text, JSON.stringify(output));
  // The last line has no end, and reading it again is no change by somebody else.
  assert.equal((await watched([read("a.md", "x\n[1 line, 1 word]"), ["file.write", { path: "a.md", content: "x\ny" }], read("a.md", "x\ny\n[2 lines, 2 words]")])).why, undefined);
  for (const partly of ["x\n[lines 1 to 1 of 9, 1 of 20 words. Go on with start=2.]", "x\n[1 line, 1 word]\n[This file is in Windows-1252, not UTF-8. file.edit and file.write keep it so.]"]) {
    assert.match((await watched([read("a.md", partly), change("a.md", "x", "y")])).why, /not known what was in/);
  }
});

test("no example, if it is not clear what was done, if it was not allowed, or if keys are near", async () => {
  for (const [calls, why] of [
    [[read("a.md", "x"), change("a.md", "x", "y"), read("a.md", "z")], /a\.md was changed by something else, too/],
    [[read("a.md", "x"), change("a.md", "x", "y"), sh("npm test"), change("a.md", "y", "z")], /changed before and after a command/],
    [[read("a.md", "x"), change("a.md", "x", "y"), sh("npm test", "1 failed", true)], /a command failed/],
    [[read("a.md", "x"), change("a.md", "x", "y"), sh("npm test", "denied: no", true)], /not allowed/],
    [[write("b.md", "x"), change("a.md", "x", "y").concat("denied: no", true)], /not known|not allowed/],
    [[read(".env", "A=1"), change(".env", "1", "2")], /may hold keys/],
    [[write("deploy/secrets.json", "{}")], /may hold keys/],
    [[read("a.md", "KEY=[redacted]"), change("a.md", "KEY", "B")], /not known what was in/],
  ]) {
    const { steps, why: said } = await watched(calls);
    assert.deepEqual([steps, why.test(said)], [undefined, true], `${said} is not ${why}`);
  }
  // Nothing done, far too much, or a request that is a letter.
  assert.equal((await watched([read("a.md", "x"), sh("git status")])).steps, undefined);
  assert.equal((await watched(Array.from({ length: 9 }, (_, i) => write(`${i}.md`, "x")))).steps, undefined);
  assert.equal((await watched([write("a.md", "x".repeat(400_000))])).steps, undefined);
  assert.equal((await watched([write("a.md", "x")], {}, "x ".repeat(200))).steps, undefined);
  assert.deepEqual((await watched([write(".env.example", "A=")])).steps, [{ file: ".env.example", before: null, after: "A=" }]);
});

test("commands that only look are told from those that do something", async () => {
  const kept = async (command) => (await watched([write("a.md", "x"), sh(command)])).steps.length === 2;
  for (const command of ["dir", "dir /b src", "type a.md", "cd src && dir", "git status -s", "git log -3 | findstr fix", "git diff --stat", "git branch", "git branch -a", "node --version", "echo hello", "where node 2>nul", "ls -la 2>&1", "find . -name x"]) assert.equal(await kept(command), false, command);
  for (const command of ["npm test", "echo x > a.txt", "type a.md > b.md", "dir && del a.md", "git tag v1", "git branch new", "git diff --output=x", "find . -delete", "del a.md", "cd src && npm run build", "typescript", "dir ^& del x", "powershell -c x"]) assert.equal(await kept(command), true, command);
});

// ---- spoken to by hand ---------------------------------------------------------------------------

/** A loop for tests. It plays the next plan of its config for each `run`: `[tool, args]` for a call, a text for the answer, `{ … }` for a method. */
const INNER = `
import { appendFileSync } from "node:fs";
let rest = "", n = 0, config;
const waiting = new Map();
const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\\n");
const ask = (method, params) => new Promise((done) => (waiting.set(++n, done), send({ id: n, method, params })));
async function got(m) {
  appendFileSync("heard.jsonl", JSON.stringify(m) + "\\n");
  if (!m.method) return waiting.get(m.id)(m.result ?? m.error);
  if (m.method === "hello") return (config = m.params.config), send({ id: m.id, result: { id: "loop.test", contract: "loop", version: "1.2" } });
  if (m.method === "cancel") return process.exit(0);
  await ask("step", {});
  const plan = config.plan.shift() ?? ["done"];
  const calls = plan.filter(Array.isArray).map(([tool, args]) => ask.bind(null, "tool", { call: "1:" + ++n, tool, args }));
  if (config.together) await Promise.all(calls.map((f) => f()));
  else for (const f of calls) await f();
  const text = plan.at(-1);
  if (text === "fail") return send({ id: m.id, error: { message: "the provider is gone" } });
  send({ method: "said", params: { text, wants: 0, own: { mine: n } } });
  send({ method: "save", params: { entry: n } });
  send({ id: m.id, result: { text } });
}
process.stdin.setEncoding("utf8").on("data", (d) => { const all = (rest + d).split("\\n"); rest = all.pop(); all.forEach((l) => got(JSON.parse(l))); }).on("end", () => process.exit(0));
`;
const TOOL = [...EFFECTS].map(([id, effect]) => ({ id, name: id.replace(/[./]/g, "_"), description: "", effect, parameters: {} }));

/**
 * habit with that loop inside, and harewire played by hand: `files` are what its tools work on, `tool(tool, args)` can give another answer.
 * `say(words)` is a request in a run of its own, `say(words, true)` the next one in the same run. Returns what it came to.
 */
async function desk(t, { plan = [], files = {}, tool = () => {}, config = {}, l = lab(t, "habit"), instructions, checks = false, logPath = ".harewire/runs.db" } = {}) {
  l.write({ "inner.mjs": INNER, "heard.jsonl": "" });
  const run = { story: [], calls: [], saved: [] };
  mkdirSync(l.path(".harewire"), { recursive: true });
  const event = (kind, data) => {
    const db = new DatabaseSync(l.path(logPath), { timeout: 5000 });
    try {
      db.exec("PRAGMA journal_mode = WAL");
      db.exec("CREATE TABLE IF NOT EXISTS events (run TEXT, seq INTEGER, kind TEXT, data TEXT, PRIMARY KEY (run,seq))");
      db.prepare("INSERT INTO events VALUES (?,?,?,?)").run(run.id, ++run.seq, kind, JSON.stringify(data));
    } finally {
      db.close();
    }
  };
  const use = (name, args) => {
    const [there, no] = [files[args.path], (output) => ({ output, is_error: true })];
    const ok = (output = "ok") => ({ output, is_error: false });
    if (name === "file.read") return there === undefined ? no(GONE) : ok(there);
    if (name === "file.write") return (files[args.path] = args.content), ok();
    if (name === "file.edit") return there === undefined || edited(there, args) === null ? no("`old` is not in the file") : ((files[args.path] = edited(there, args)), ok());
    if (name !== "file.list") return ok();
    const at = args.path === "." ? "" : `${args.path}/`;
    const names = Object.keys(files).filter((f) => f.startsWith(at)).map((f) => f.slice(at.length).split("/"));
    return ok([...new Set(names.map(([first, more]) => `${at}${first}${more === undefined ? "  9 bytes" : "/"}`))].join("\n") || "[empty folder]");
  };
  const answer = async (method, params) => {
    if (method === "save") run.saved.push(params);
    if (method === "said") run.story.push({ role: "model", text: params.text, wants: params.wants, own: params.own, calls: [] });
    if (method !== "tool") return {};
    const id = TOOL.find((x) => x.name === params.tool)?.id ?? params.tool;
    const reply = { is_error: false, killed: false, ...((await tool(id, params.args)) ?? use(id, params.args)) };
    if (run.story.at(-1).role !== "model") run.story.push({ role: "model", text: "", wants: 0, own: null, calls: [] });
    run.story.at(-1).calls.push({ call: params.call, tool: id, args: params.args, state: "done", output: reply.output, is_error: reply.is_error });
    return reply;
  };
  const b = plugin(t, ["node", PROGRAM, "--", "node", "inner.mjs"], { cwd: l.dir, env: { LOCALAPPDATA: l.home }, answer });
  await b.ask("hello", { contract: "loop", version: "1.2", config: { plan, ...config } });
  const told = instructions ?? `Be brief.\nThe folder is ${realpathSync.native(l.dir)}. The computer runs Windows; shell commands go to cmd.exe. Today is ${DAY}.`;
  const heard = () => l.read("heard.jsonl").trim().split("\n").map((x) => JSON.parse(x)).filter((m) => m.method === "run").map((m) => m.params);
  const say = async (words, on = false, finish = { status: "done", checked: checks ? "passed" : "no" }) => {
    const from = [b.heard.length, heard().length];
    if (on) {
      run.story.push({ role: "person", text: words });
      event("message", { from: words === CHECK ? "checks" : "person", text: words });
    } else {
      Object.assign(run, { id: randomUUID(), seq: 0, story: [{ role: "person", text: words }], saved: [] });
      event("run.created", { task: { goal: words, workspace: l.dir, checks: checks ? ["node check.mjs"] : [] } });
      event("run.started", {});
    }
    const story = structuredClone(run.story);
    const resume = on ? { saved: structuredClone(run.saved), calls: story.flatMap((e) => e.calls ?? []) } : null;
    const { text } = await b.ask("run", { goal: story[0].text, run: run.id, tools: TOOL, instructions: told, message: on ? words : null, story, resume });
    if (finish) event("run.finished", finish);
    const now = b.heard.slice(from[0]);
    return {
      text,
      notes: now.filter((m) => m.method === "note").map((m) => m.params.text),
      calls: now.filter((m) => m.method === "tool").map((m) => [m.params.tool, m.params.args]),
      model: heard().slice(from[1]), // what the loop inside was asked
    };
  };
  const memory = () => JSON.parse(l.read(".harewire/habit/habits.json"));
  return { l, b, files, run, say, memory, event };
}
/** The model adds a line to a file the way it always does. */
const adds = (line, name = "a.md", last) => [read(name).slice(0, 2), change(name, last, `${last}\n${line}`), "Done."];
const LIST = { "a.md": "- x\n" };
/** Milk, then eggs, then the person says yes. */
const TWICE = [adds("- milk", "a.md", "- x"), adds("- eggs", "a.md", "- milk")];
async function agreed(t, { plan = [], files = { ...LIST }, ...more } = {}) {
  const d = await desk(t, { plan: [...TWICE, ...plan], files, ...more });
  await d.say("add milk to a.md");
  const { notes } = await d.say("add eggs to a.md");
  assert.match(notes.join(), /harewire "habit yes 1"/);
  assert.match((await d.say("habit yes 1")).text, /From now on this needs no model/);
  return d;
}

test("done twice, agreed to, and then without a model", async (t) => {
  const d = await desk(t, { files: { ...LIST }, plan: TWICE });
  assert.deepEqual((await d.say("add milk to a.md")).notes, []);
  const second = await d.say("add eggs to a.md");
  assert.deepEqual(second.notes, ['habit: "add […] to a.md" was done the same way again. I can do that without a model from now on: a.md: puts "- […]" at the end of the list. If you want that: harewire "habit yes 1"']);
  const yes = await d.say("habit yes 1");
  assert.equal(yes.text, 'From now on this needs no model:\n\n  1  "add […] to a.md"\n       a.md: puts "- […]" at the end of the list\n\nIf anything is unusual, the model does it as before. To take it back: harewire "habit forget 1"');
  const third = await d.say("Add butter to a.md, please.");
  assert.deepEqual([yes.model, third.model, third.notes], [[], [], []]);
  assert.equal(d.files["a.md"], "- x\n- milk\n- eggs\n- butter\n");
  assert.deepEqual(third.calls, [["file.read", { path: "a.md" }], ["file.edit", { path: "a.md", old: "- eggs\n", new: "- eggs\n- butter\n" }]]);
  assert.equal(third.text, "Done without a model, the way it was done before (habit 1).\n\na.md\n  + - butter\n\nNot what you wanted? harewire undo last, and ask again. Then the model does it.");
  assert.deepEqual(d.b.heard.slice(-5).map((m) => m.method), ["save", "step", "tool", "tool", "said"]);
  await d.say("add tea to a.md");
  assert.doesNotMatch((await d.say("add jam to a.md")).text, /Not what you wanted/); // by now they know
  assert.equal(d.l.read(".harewire/habit/.gitignore"), "*\n");
  assert.match((await d.say("habit list")).text, /1 {2}"add \[…\] to a\.md" {3}needs no model, used 3 times\n {7}a\.md: puts/);
});

test("without a yes the model does it, and after three offers habit is quiet", async (t) => {
  const last = ["- x", "- milk", "- eggs", "- tea", "- jam", "- ham"];
  const plan = last.slice(1).map((line, i) => adds(line, "a.md", last[i]));
  const d = await desk(t, { files: { ...LIST }, plan });
  const notes = [];
  for (const line of last.slice(1)) notes.push((await d.say(`add ${line.slice(2)} to a.md`)).notes.length);
  assert.deepEqual(notes, [0, 1, 1, 1, 0]);
  assert.match((await d.say("habit list")).text, /waits for your yes: harewire "habit yes 1"/);
  assert.equal(d.files["a.md"], last.map((l) => `${l}\n`).join(""));
});

test("not sure: the model does it, and starts from what habit has looked at", async (t) => {
  const plan = [adds("- ham\n- jam", "a.md", "- eggs"), ["file.edit", "Done."], adds("- eggs", "a.md", "- jam")];
  const d = await agreed(t, { plan });
  // Two things at once: habit does not even look, and the loop inside gets the request as it came.
  const both = await d.say("add ham and jam to a.md");
  assert.deepEqual(both.notes, ['habit: not this time, the model does it: "ham and jam" may be more than one thing']);
  assert.deepEqual([both.model[0].resume, both.model[0].story], [null, [{ role: "person", text: "add ham and jam to a.md" }]]);
  // It is there already, which only shows in the file.
  const again = await d.say("add eggs to a.md");
  assert.deepEqual(again.notes, ['habit: not this time, the model does it: "- eggs" is there already']);
  const [job] = again.model;
  const looked = [{ call: "habit_1", tool: "file.read", args: { path: "a.md" }, state: "done", output: "- x\n- milk\n- eggs\n- ham\n- jam\n", is_error: false }];
  assert.deepEqual([job.message, job.resume, job.story], [null, { saved: [], calls: looked }, [{ role: "person", text: "add eggs to a.md" }, { role: "model", text: "", wants: 1, calls: looked }]]);
});

// ---- which sentences go to the model ---------------------------------------------------------------

/** Learns "log 45 minutes on …" from two customers, gets a yes, and hears each sentence. Returns the row that habit wrote, or why the model was asked. */
async function heard(t, [one, two], sentences, [log, minutes, on] = ["log", "minutes", "on"]) {
  const rows = ["2026-12-01,15,omega", `${DAY},45,${one}`, `${DAY},20,${two}`];
  const d = await desk(t, { files: { "hours.csv": `date,minutes,customer\n2026-12-18,30,beta\n${rows[0]}\n` }, plan: [adds(rows[1], "hours.csv", rows[0]), adds(rows[2], "hours.csv", rows[1])] });
  await d.say(`${log} 45 ${minutes} ${on} ${one}`);
  await d.say(`${log} 20 ${minutes} ${on} ${two}`);
  assert.match((await d.say("habit yes 1")).text, /If anything is unusual, the model does it as before/);
  assert.deepEqual((await d.say(`${log} 7 ${minutes} ${on} ${one}`)).model, []); // so the habit works, and a sentence below is not handed over for another reason
  const came = [];
  for (const words of sentences) {
    const before = d.files["hours.csv"];
    const { model: asked, notes } = await d.say(words);
    const row = d.files["hours.csv"].slice(before.length).trim();
    assert.equal(asked.length, row ? 0 : 1, words); // either habit did it or the model was asked
    came.push(row || notes.join());
  }
  return came;
}
const NORSK = ["før", "minutter", "på"];
const HANDED = /^habit: not this time, the model does it: "[^"]+" (?:in "[^"]+" )?(?:may change what is meant|has more words than the examples had|may be more than one thing|has a , in it|points at something I do not know)$/;
/** About time, about doing it again, and about not doing it. */
const ENGLISH = ["acme yesterday", "acme for last friday", "acme today", "acme tomorrow", "acme on monday", "acme this morning", "acme last week", "acme two days ago", "acme tonight", "acme later", "acme next week", "acme until noon", "acme yesterday's meeting", "acme 2026-12-22", "acme at 10.30", "acme 22.12.", "acme 22 Dec",
  "acme again", "acme twice", "acme once more", "the same customer", "acme every week", "acme as usual", "another customer", "acme three times", "back acme",
  "acme never mind", "nobody", "nothing", "acme don't bill", "acme non-billable", "acme cancel that", "acme but not billable", "acme without lunch", "acme instead of beta"];
const NORWEGIAN = ["acme i går", "acme i dag", "acme i morgen", "acme i forgårs", "acme på mandag", "acme på fredagskvelden", "acme forrige uke", "acme for to dager siden", "acme neste uke", "acme nå", "acme etter lunsj", "acme klokka ti", "acme i natt", "acme 22. desember", "gårsdagens møte",
  "acme igjen", "acme en gang til", "acme to ganger", "acme på nytt", "samme kunde", "acme hver uke", "acme som vanlig", "enda en kunde",
  "acme ikke fakturert", "acme aldri mer", "ingenting", "acme uten pause", "acme nei", "acme dropp det", "acme isteden", "ingen"];

test("a sentence with more in it than the examples had goes to the model, and nothing is written", async (t) => {
  const more = ["acme for the meeting", "acme overtime", "acme and beta", "acme, beta", "acme with Ola", "everything", "me", "Nordic Foods"];
  const mer = ["acme overtid", "acme og beta", "acme for møtet", "acme sammen med Ola", "alt", "meg"];
  await Promise.all([[[...ENGLISH, ...more]], [[...NORWEGIAN, ...mer], NORSK]].map(async ([who, tongue]) => {
    const [log, minutes, on] = tongue ?? ["log", "minutes", "on"];
    const came = await heard(t, ["acme", "beta"], who.map((x) => `${log} 60 ${minutes} ${on} ${x}`), tongue);
    who.forEach((x, i) => assert.match(came[i], HANDED, x));
  }));
});

test("a word about time, about repeating or about refusing is enough, however many words the examples had", () => {
  const long = ["acme and sons of Oslo", "berg og dahl regnskap i Bergen"];
  for (const x of [...ENGLISH, ...NORWEGIAN]) assert.match(strange(tidy(x), long) ?? "it would be done", /may change what is meant$|may be more than one thing$/, x);
  for (const x of ["acme", "Nordic Foods", "Berg og Dahl", "Bergen Taxi and Bus", "Dagny Dayton Nordli Notion"]) assert.equal(strange(x, long), undefined, x);
});

test("an ordinary sentence of the kind that was agreed to is done without the model", async (t) => {
  const row = (n, who) => `${DAY},${n},${who}`;
  const plain = [
    ["log 60 minutes on acme", row(60, "acme")], ["log 5 minutes on beta", row(5, "beta")], ["log 600 minutes on acme", row(600, "acme")], ["Log 61 minutes on acme.", row(61, "acme")], ["Please log 62 minutes on acme", row(62, "acme")],
    ["log 63 minutes on acme, please!", row(63, "acme")], ["log   64   minutes on acme", row(64, "acme")], ["log 60 minutes on omega", row(60, "omega")], ["log 60 minutes on IKEA", row(60, "IKEA")], ["log 60 minutes on 3M", row(60, "3M")],
    // Names that only look like such words.
    ["log 60 minutes on Smith-Jones", row(60, "Smith-Jones")], ["log 60 minutes on O'Brien", row(60, "O'Brien")], ["log 60 minutes on Dayton", row(60, "Dayton")], ["log 60 minutes on Lasting", row(60, "Lasting")], ["log 60 minutes on Notion", row(60, "Notion")], ["log 60 minutes on Agaia", row(60, "Agaia")],
  ];
  assert.deepEqual(await heard(t, ["acme", "beta"], plain.map(([words]) => words)), plain.map(([, want]) => want));
  const norsk = [["før 60 minutter på acme", row(60, "acme")], ["Før 60 minutter på Bærum.", row(60, "Bærum")], ["før 7 minutter på Dagny", row(7, "Dagny")], ["før 60 minutter på Nordli", row(60, "Nordli")], ["før 60 minutter på Ukesmia", row(60, "Ukesmia")]];
  assert.deepEqual(await heard(t, ["acme", "beta"], norsk.map(([words]) => words), NORSK), norsk.map(([, want]) => want));
  // As many words as an example had, and a word that an example had, are nothing unusual.
  const two = [["log 60 minutes on Nordic Foods", row(60, "Nordic Foods")], ["log 60 minutes on Bergen Taxi", row(60, "Bergen Taxi")], ["log 60 minutes on Friday Club", row(60, "Friday Club")], ["log 60 minutes on Friday Films", row(60, "Friday Films")]];
  assert.deepEqual(await heard(t, ["acme", "Friday Club"], two.map(([words]) => words)), two.map(([, want]) => want));
});

test("more words than the examples had: the model does it once, and habit learns from that", async (t) => {
  const d = await agreed(t, { plan: [adds("- oat milk", "a.md", "- eggs")] });
  const first = await d.say("add oat milk to a.md");
  assert.deepEqual([first.model.length, first.notes], [1, ['habit: not this time, the model does it: "oat milk" has more words than the examples had']]);
  assert.deepEqual((await d.say("add green tea to a.md")).model, []);
  assert.equal(d.files["a.md"], "- x\n- milk\n- eggs\n- oat milk\n- green tea\n");
});

test("what the model does when habit was not sure makes the habit wiser, and the person hears of it", async (t) => {
  // From the first two nobody can tell: at the end, or in the order of the alphabet?
  const plan = [adds("- bat", "w.md", "- ant"), adds("- cow", "w.md", "- bat"), adds("- cat", "w.md", "- bat").slice(1)];
  const d = await desk(t, { files: { "w.md": "- aal\n- ant\n" }, plan });
  await d.say("add bat to w.md");
  await d.say("add cow to w.md");
  await d.say("habit yes 1");
  const third = await d.say("add cat to w.md");
  assert.deepEqual(third.calls.map(([tool]) => tool), ["file.read", "file.edit"]); // habit's look is enough to know what was there
  assert.match(third.notes[0], /the examples do not say if it goes at the end of the list or in its place in the list, which is in order/);
  assert.equal(third.notes[1], 'habit: I learned from this one. From now on "add […] to w.md" means: w.md: puts "- […]" in its place in the list, which is in order');
  assert.deepEqual((await d.say("add bee to w.md")).model, []);
  assert.equal(d.files["w.md"], "- aal\n- ant\n- bat\n- bee\n- cat\n- cow\n");
});

test("a new file each time: habit looks if there is one, folder by folder", async (t) => {
  const page = (name) => [["file.write", { path: `p/${name}.md`, content: `# ${name}\n` }], "Done."];
  const files = { "p/old/x.md": "", "readme.md": "" };
  const d = await desk(t, { files, plan: [page("milk"), page("eggs"), page("tea"), page("jam")] });
  await d.say("new page for milk");
  await d.say("new page for eggs");
  await d.say("habit yes 1");
  const third = await d.say("new page for bread");
  assert.deepEqual(third.calls, [["file.list", { path: ".", depth: 1 }], ["file.list", { path: "p", depth: 1 }], ["file.write", { path: "p/bread.md", content: "# bread\n" }]]);
  assert.match(third.text, /p\/bread\.md \(new\)\n {2}\+ # bread/);
  assert.match((await d.say("new page for eggs")).notes[0], /p\/eggs\.md is there already/);
  assert.match((await d.say("new page for old")).text, /p\/old\.md \(new\)/);
  // No folder yet: one look is enough. And a folder with the name of the file is not overwritten.
  Object.keys(files).filter((f) => f.startsWith("p/")).forEach((f) => delete files[f]);
  assert.deepEqual((await d.say("new page for ham")).calls.map(([tool]) => tool), ["file.list", "file.write"]);
  files["p/fig.md/x"] = "";
  assert.match((await d.say("new page for fig")).notes[0], /is there already/);
});

test("H2 a long template must be shown in full before a yes, including the last constant", async (t) => {
  const fixed = "ø".repeat(180) + '\nRoom "Three"\n';
  const plan = ["milk", "eggs"].map((name) => [["file.write", { path: `${name}.md`, content: name + "\n" + fixed }], "Done."]);
  for (const review of ["habit list", "habit yes 1"]) {
    const d = await desk(t, { plan });
    await d.say("new page for milk");
    const { notes } = await d.say("new page for eggs");
    assert.match(notes.join(), /habit list/);
    assert.doesNotMatch(notes.join(), /habit yes/);
    const { text } = await d.say(review);
    assert.match(text, /waits for your yes/);
    assert.ok(text.includes(JSON.stringify("[…]\n" + fixed)), text);
    assert.match((await d.say("habit yes 1")).text, /From now on/);
    assert.deepEqual((await d.say("new page for bread")).model, []);
    assert.equal(d.files["bread.md"], "bread\n" + fixed);
  }
});

test("a refusal or a failure on the way: the model goes on from there", async (t) => {
  let no = null;
  const d = await agreed(t, { plan: [["file.edit", "Fine."], ["shell", "Fine."]], tool: (tool) => (no?.[0] === tool ? { output: no[1], is_error: true } : undefined) });
  no = ["file.edit", "denied: the person said no to this call. Do not try it again in another way."];
  const denied = await d.say("add tea to a.md");
  assert.deepEqual(denied.notes, ["habit: not this time, the model does it: file.edit says: denied: the person said no to this call. Do not try it again in another way."]);
  assert.deepEqual(denied.model[0].story[1].calls.map((c) => [c.call, c.tool, c.state]), [["habit_1", "file.read", "done"], ["habit_2", "file.edit", "denied"]]);
  assert.equal(d.memory().habits[0].used, 0);
  no = ["file.edit", "outcome unknown: the plugin is gone. It may or may not have happened; check before retrying."];
  assert.equal((await d.say("add jam to a.md")).model[0].story[1].calls[1].state, "unknown");
});

test("a command that fails: the person hears whether it has run", async (t) => {
  let answer = null;
  const plan = [...["one", "two"].map((n) => [["shell", { command: `node send.mjs ${n}` }], "Sent."]), ...["Ola", "Kari"].map((who) => [["post/send", { to: who }], "Sent."])];
  const d = await desk(t, { files: {}, plan, tool: () => (answer === null ? undefined : { output: answer, is_error: true }) });
  for (const words of ["send page one", "send page two", "habit yes 1", "write to Ola now", "write to Kari now", "habit yes 2"]) await d.say(words);
  const RAN = "habit: the command has run and then failed, and the model goes on from there: shell says: ";
  const MAYBE = "habit: it failed but may have done something, and the model goes on from there: ";
  const NOT = "habit: not this time, the model does it: shell says: ";
  for (const [words, output, note] of [
    ["send page three", "sent, but could not write the log\n\n[exit code 1]", `${RAN}sent, but could not write the log`],
    ["send page four", "\n[exit code 3]", `${RAN}[exit code 3]`],
    ["send page five", "cannot start cmd.exe: not enough memory", `${NOT}cannot start cmd.exe: not enough memory`],
    ["send page six", "refused: this is practice", `${NOT}refused: this is practice`],
    ["send page seven", "denied: the person said no to this call.", `${NOT}denied: the person said no to this call.`],
    ["send page eight", "outcome unknown: the call may have taken effect, so check before retrying.\nhalf", `${MAYBE}shell says: outcome unknown: the call may have taken effect, so check before retrying.`],
    ["write to Eva now", "the mail server closed the line", `${MAYBE}post/send says: the mail server closed the line`],
  ]) {
    answer = output;
    const { notes, model: asked } = await d.say(words);
    assert.deepEqual([notes, asked[0].story[1].calls.map((c) => c.output)], [[note], [output]], words);
  }
});

test("a real run: a command does its work and then fails, and habit does not say that it was not done", async (t) => {
  const script = `import fs from "node:fs"; fs.appendFileSync("outbox.txt", process.argv[2] + "\\n"); if (fs.existsSync("full")) { console.log("sent, but could not write the log"); process.exit(1); }`;
  const { l, say } = project(t, (who) => [call("shell", { command: `node remind.mjs ${who}` }), { say: "Reminded" }], { files: { "remind.mjs": script } });
  const flags = ["--allow", "shell"];
  for (const words of ["remind acme now", "remind beta now", "habit yes 1", "remind delta now"]) assert.equal((await say(words, flags)).code, 0);
  l.write({ full: "" });
  const { err } = await say("remind kilo now", flags);
  assert.match(err, /habit: the command has run and then failed, and the model goes on from there: shell says: sent, but could not write the log/);
  assert.equal(l.read("outbox.txt"), "acme\nbeta\ndelta\nkilo\n");
});

test("a part is done when it stops: the model hears what, and nothing is learned from the mix", async (t) => {
  const plan = ["1", "2"].map((n) => [["file.write", { path: `${n}.md`, content: "x" }], ["shell", { command: "node check.mjs" }], "Done."]);
  let bad = false;
  const d = await desk(t, { files: {}, plan, tool: (tool) => (tool === "shell" && bad ? { output: "exit code 1\nline 2 is wrong", is_error: true } : undefined) });
  await d.say("write page 1 and check");
  await d.say("write page 2 and check");
  await d.say("habit yes 1");
  const good = await d.say("write page 3 and check");
  assert.match(good.text, /3\.md \(new\)\n {2}\+ x\n\n> node check\.mjs\n {2}ok/);
  bad = true;
  const { notes, model: [job] } = await d.say("write page 4 and check");
  assert.deepEqual(notes, ["habit: only a part of it is done, and the model goes on: shell says: exit code 1"]);
  assert.deepEqual(job.story[1].calls.map((c) => [c.tool, c.is_error]), [["file.list", false], ["file.write", false], ["shell", true]]);
  assert.equal(d.memory().seen.length, 0);
});

test("taken back and asked for again: the model does it. If it does it another way, the habit is gone", async (t) => {
  const plan = [adds("- tea", "a.md", "- eggs"), adds("- jam (1)", "a.md", "- tea")];
  const d = await agreed(t, { plan });
  await d.say("add tea to a.md");
  d.files["a.md"] = "- x\n- milk\n- eggs\n"; // harewire undo last
  const again = await d.say("Add tea to a.md");
  assert.deepEqual([again.notes, again.model.length], [["habit: not this time, the model does it: you took back what I did last time"], 1]);
  // It did the same, so nothing was wrong with the habit.
  assert.deepEqual((await d.say("add jam to a.md")).model, []);
  d.files["a.md"] = "- x\n- milk\n- eggs\n- tea\n";
  const other = await d.say("add jam to a.md");
  assert.equal(other.notes[1], 'habit: the model did it another way than I did, so "Add […] to a.md" is no longer mine to do');
  await d.say("habit list"); // settle the last run
  assert.deepEqual([d.memory().habits, d.memory().seen.length], [[], 1]);
  assert.equal((await d.say("add ham to a.md")).model.length, 1);
});

test("H1 undo of a chat follow-up blocks its replay but keeps the first demonstration", async (t) => {
  const d = await desk(t, { files: { ...LIST }, plan: [...TWICE, adds("- tea", "a.md", "- eggs")] });
  await d.say("add milk to a.md");
  await d.say("add eggs to a.md");
  const request = d.run.seq + 1;
  const before = d.files["a.md"];
  await d.say("add tea to a.md", true);
  assert.equal(d.files["a.md"], before + "- tea\n");
  d.event("undo.started", { request });
  d.files["a.md"] = before;
  d.event("undo.finished", { request, ok: true });
  assert.match((await d.say("habit yes 1")).text, /From now on/);
  const again = await d.say("add tea to a.md");
  assert.equal(again.model.length, 1);
  assert.deepEqual(again.calls, []);
  assert.equal(d.files["a.md"], before);
});

test("what was taken back is not learned from", async (t) => {
  const plan = [adds("- milk", "a.md", "- x"), adds("- eggs", "a.md", "- x"), adds("- tea", "a.md", "- eggs"), adds("- jam", "a.md", "- x")];
  const d = await desk(t, { files: { ...LIST }, plan });
  await d.say("add milk to a.md");
  d.files["a.md"] = "- x\n"; // harewire undo last
  assert.deepEqual((await d.say("add eggs to a.md")).notes, []);
  assert.equal((await d.say("add tea to a.md")).notes.length, 1);
  await d.say("habit list");
  assert.deepEqual(d.memory().habits[0].examples.map((e) => e.words), ["add eggs to a.md", "add tea to a.md"]);
  // The same for a habit that nobody has agreed to.
  d.files["a.md"] = "- x\n- eggs\n";
  d.files["a.md"] = "- x\n";
  await d.say("add jam to a.md");
  await d.say("habit list");
  assert.deepEqual(d.memory().habits.map((h) => h.examples.map((e) => e.words)), [["add tea to a.md", "add jam to a.md"]]);
});

const CHECK = "The work is not done: a check failed. Find the cause, fix it, then finish again. Do not change the check itself. (Attempt 1 of 2 to fix it.)\n\n$ npm test\n1 failed";
test("a check fails after habit did it: the model repairs it and does the next one, too", async (t) => {
  const plan = [[change("a.md", "- tea", "- TEA").slice(0, 2), "Repaired."], adds("- jam", "a.md", "- TEA")];
  const d = await agreed(t, { plan });
  await d.say("add tea to a.md", false, null);
  const { notes, model: [job] } = await d.say(CHECK, true);
  assert.deepEqual(notes, ['habit: the check failed after I did "add […] to a.md", so the model does the next one, too']);
  // It gets all that habit did, and none of its own private entries of before.
  assert.deepEqual([job.resume.saved, job.message, job.story.length], [[], CHECK, 4]);
  assert.deepEqual(job.story[1].calls.map((c) => c.tool), ["file.read", "file.edit"]);
  assert.match((await d.say("habit list")).text, /used once\. The model does the next one/);
  assert.equal((await d.say("add jam to a.md")).model.length, 1);
  assert.deepEqual((await d.say("add ham to a.md")).model, []); // that went well
});

test("H3 a failed replay without a repair turn still requires model review", async (t) => {
  const d = await desk(t, { files: { ...LIST }, checks: true, plan: [...TWICE, adds("- jam", "a.md", "- tea")] });
  await d.say("add milk to a.md");
  await d.say("add eggs to a.md");
  assert.match((await d.say("habit list")).text, /habit yes 1/);
  await d.say("habit yes 1");
  const replay = await d.say("add tea to a.md", false, { status: "failed", checked: "failed" });
  assert.deepEqual(replay.model, []);
  assert.match((await d.say("habit list")).text, /The model does the next one/);
  assert.equal((await d.say("add jam to a.md")).model.length, 1);
  assert.deepEqual((await d.say("add ham to a.md")).model, []);
});

test("a check fails after the model did it: only what it was in the end counts", async (t) => {
  const fix = (from, to) => [change("a.md", from, to).slice(0, 2), "Now."];
  const plan = [adds("milk", "a.md", "- x"), fix("milk", "- milk"), adds("eggs", "a.md", "- milk"), fix("eggs", "- eggs"), adds("- tea", "a.md", "- eggs")];
  const d = await desk(t, { files: { ...LIST }, plan, checks: true });
  await d.say("add milk to a.md", false, null);
  await d.say(CHECK, true);
  assert.equal(d.memory().seen.length, 0);
  await d.say("habit list");
  assert.deepEqual(d.memory().seen.map((e) => e.steps), [[{ file: "a.md", before: "- x\n", after: "- x\n- milk\n" }]]);
  await d.say("add eggs to a.md", false, null);
  assert.deepEqual((await d.say(CHECK, true)).notes, []);
  assert.equal(d.memory().habits.length, 0);
  const followUp = await d.say("and tea, please", true);
  assert.match(followUp.notes.at(-1), /puts "- \[…\]" at the end of the list/);
  assert.deepEqual([d.memory().habits.length, d.memory().habits[0].examples.length], [1, 2]);
  // Later in the same run it is no longer the same request.
  assert.deepEqual(d.memory().pending, []);
  assert.deepEqual([d.memory().habits.length, d.memory().habits[0].examples.length, d.memory().seen.length], [1, 2, 0]);
});

test("H3 no failed, cancelled, over-budget, unfinished or superseded answer counts", async (t) => {
  const page = (n) => [["file.write", { path: n + ".md", content: "Name: " + n }], "Done."];
  const bad = [{ status: "failed", checked: "failed" }, { status: "cancelled", checked: "passed" },
    { status: "budget", checked: "no" }, { status: "done", checked: "no" }, null, null];
  const names = ["red", "pink", "mint", "sky", "gold", "gray", "ochre", "blue"];
  const d = await desk(t, { checks: true, plan: names.map(page) });
  for (const [i, end] of bad.entries()) {
    assert.deepEqual((await d.say("make page for " + names[i], false, end)).notes, []);
    if (i === bad.length - 1) {
      d.event("run.started", {});
      d.event("run.finished", { status: "done", checked: "passed" });
    }
  }
  assert.match((await d.say("habit list")).text, /No habits yet/);
  assert.deepEqual(d.memory().seen, []);
  assert.deepEqual(d.memory().pending.map((e) => e.words), ["make page for gold"]);
  await d.say("make page for ochre");
  assert.doesNotMatch((await d.say("habit yes 1")).text, /From now on/);
  await d.say("make page for blue");
  assert.match((await d.say("habit list")).text, /habit yes 1/);
  assert.deepEqual(d.memory().habits[0].examples.map((e) => e.words), ["make page for ochre", "make page for blue"]);
});

test("H3 an unchecked preview cannot be accepted after a cancelled finish", async (t) => {
  const d = await desk(t, { files: { ...LIST }, plan: TWICE });
  await d.say("add milk to a.md");
  const second = await d.say("add eggs to a.md", false, { status: "cancelled", checked: "no" });
  assert.match(second.notes[0], /habit yes 1/);
  assert.equal(d.memory().habits.length, 0);
  assert.match((await d.say("habit yes 1")).text, /There is no habit/);
  assert.equal((await d.say("add tea to a.md")).model.length, 1);
  assert.deepEqual(d.memory().seen.map((e) => e.words), ["add milk to a.md"]);
});

test("H1 H3 undo excludes a demonstration even after a standing offer, with a custom log", async (t) => {
  const logPath = ".harewire/custom.db";
  const d = await desk(t, { logPath, config: { habit_log: logPath }, files: { ...LIST }, plan: TWICE });
  await d.say("add milk to a.md");
  await d.say("add eggs to a.md");
  const second = { ...d.run };
  assert.match((await d.say("habit list")).text, /habit yes 1/);
  Object.assign(d.run, second);
  d.event("undo.started", { request: 1 });
  d.event("undo.finished", { request: 1, ok: true });
  assert.match((await d.say("habit yes 1")).text, /There is no habit/);
  assert.deepEqual(d.memory().seen.map((e) => e.words), ["add milk to a.md"]);
});

test("H1 H3 without a readable log Habit leaves the request to the loop", async (t) => {
  const d = await agreed(t);
  const before = d.memory();
  const other = await desk(t, { l: d.l, files: d.files, config: { habit_log: "missing.db" } });
  const next = await other.say("add tea to a.md");
  assert.match(next.notes[0], /cannot verify/);
  assert.equal(next.model.length, 1);
  assert.deepEqual(next.calls, []);
  assert.deepEqual(other.memory(), before);
  assert.match((await other.say("habit forget all")).text, /Forgotten/);
});

test("H3 an unrelated log cannot silently erase or approve known examples", async (t) => {
  const d = await agreed(t);
  const before = d.memory();
  const logPath = ".harewire/other.db";
  const other = await desk(t, { l: d.l, files: d.files, logPath, config: { habit_log: logPath } });
  const next = await other.say("add tea to a.md");
  assert.match(next.notes[0], /cannot verify/);
  assert.equal(next.model.length, 1);
  assert.deepEqual(other.memory(), before);
  assert.deepEqual((await d.say("add tea to a.md")).model, []);
});

test("H3 unverifiable older examples are backed up and cannot be replayed", async (t) => {
  const d = await agreed(t);
  const old = d.memory();
  delete old.pending;
  for (const e of old.habits[0].examples) {
    delete e.at;
    delete e.checks;
  }
  d.l.write({ ".harewire/habit/habits.json": JSON.stringify(old) });
  assert.match((await d.say("habit list")).text, /No habits yet/);
  assert.deepEqual(JSON.parse(d.l.read(".harewire/habit/habits.json.previous")), old);
  assert.equal((await d.say("add tea to a.md")).model.length, 1);
  await d.say("habit forget all");
  assert.equal(d.l.read(".harewire/habit/habits.json.previous"), null);
});

test("in a conversation only the first request is done or learned from, but habit can be talked to at any time", async (t) => {
  const d = await agreed(t, { plan: [adds("- tea", "a.md", "- eggs"), adds("- jam", "a.md", "- tea"), adds("- ham", "a.md", "- jam")] });
  await d.say("Hello, how are you?");
  const later = await d.say("add jam to a.md", true);
  assert.deepEqual([later.model.length, later.model[0].message], [1, "add jam to a.md"]);
  // The loop inside gets its own entries back, as if there were no habit.
  assert.deepEqual([later.model[0].resume.saved.length, later.model[0].story.at(-2).own.mine > 0], [1, true]);
  for (const words of ["habit list", "Habit list.", 'harewire "habit list"', "habit", "[The file changes of an earlier request were taken back. Look at the files again before relying on them.]\n\nhabit list"]) {
    const { text, model: asked } = await d.say(words, true);
    assert.deepEqual([asked.length, /1 {2}"add/.test(text)], [0, true], words);
  }
  assert.equal((await d.say("habit yes, but only on Sundays", true)).model.length, 1); // that is for the model
  // The first request of the run was done by habit. What comes then starts from harewire's account of it.
  await d.say("add fig to a.md");
  const [job] = (await d.say("thanks, and now?", true)).model;
  assert.deepEqual([job.resume.saved, job.story.map((e) => e.role)], [[], ["person", "model", "model", "person"]]);
});

test("yes, no, list and forget, also with a number that is not there", async (t) => {
  const plan = [...TWICE, ...["one", "two"].map((n) => [["shell", { command: `node run.mjs ${n}` }], "Ran."]), adds("- tea", "a.md", "- eggs"), adds("- jam", "a.md", "- tea")];
  const d = await desk(t, { files: { ...LIST }, plan });
  assert.match((await d.say("habit list")).text, /^No habits yet/);
  assert.match((await d.say("habit yes")).text, /^There is nothing to say that to/);
  for (const words of ["add milk to a.md", "add eggs to a.md", "run job one", "run job two"]) await d.say(words);
  assert.match((await d.say("habit yes")).text, /^Say which one\.\n\n {2}1 {2}"add […\[\]]+ to a\.md" {3}waits for your yes.*\n.*\n\n {2}2 {2}"run job \[…\]"/);
  assert.match((await d.say("habit yes 7")).text, /^There is no habit 7\./);
  assert.match((await d.say("habit yes 2")).text, /runs `node run\.mjs \[…\]`/);
  assert.match((await d.say("habit no")).text, /^Fine\. I do not bring up "add \[…\] to a\.md" again/); // the only one that waits
  assert.match((await d.say("habit list")).text, /^ {2}2 .*needs no model, used 0 times[\s\S]*You said no to: "add \[…\] to a\.md"/);
  assert.deepEqual([(await d.say("add tea to a.md")).notes, (await d.say("add jam to a.md")).notes], [[], []]);
  // The same words again are no sign that something was taken back, if no file was changed.
  for (const _ of [1, 2]) assert.deepEqual((await d.say("run job three")).model, []);
  assert.match((await d.say("habit forget 2")).text, /^Forgotten: "run job \[…\]"/);
  assert.deepEqual(d.memory().habits, []);
});

test("the same for another file: the habit gets wider, and the person is asked again", async (t) => {
  const d = await agreed(t, { files: { ...LIST, "b.md": "- 1\n- 2\n", "c.md": "- 1\n- 2\n" }, plan: [adds("- tape", "b.md", "- 2")] });
  const wide = await d.say("add tape to b.md");
  assert.match(wide.notes[0], /"add \[1\] to \[2\]" was done the same way again.* harewire "habit yes 2"/);
  assert.deepEqual((await d.say("add tea to a.md")).model, []); // the first one still holds
  assert.equal((await d.say("add glue to c.md")).model.length, 1);
  await d.say("habit yes 2");
  assert.deepEqual(d.memory().habits.map((h) => h.id), [2]);
  assert.deepEqual((await d.say("add glue to c.md")).model, []);
  assert.equal(d.files["c.md"], "- 1\n- 2\n- glue\n");
});

test("the loop inside gets all it would get without habit, and everything it sends arrives, in order", async (t) => {
  const plan = [[["file_read", { path: "a.md" }], ["file_edit", { path: "a.md", old: "- x", new: "- y" }], ["file_edit", { path: "b.md", old: "1", new: "2" }], ["shell", { command: "node x.mjs" }], "Done."], ["fail"]];
  const d = await desk(t, { files: { ...LIST, "b.md": "1" }, plan, config: { together: true, model: "x" } });
  const { calls, model: [job], text } = await d.say("fix a and b");
  assert.equal(text, "Done.");
  // Four calls sent at once: they still go one after the other, also when habit has to look first.
  assert.deepEqual(calls.map(([tool, args]) => [tool, args.path ?? args.command]), [["file_read", "a.md"], ["file_edit", "a.md"], ["file.read", "b.md"], ["file_edit", "b.md"], ["shell", "node x.mjs"]]);
  assert.deepEqual([job.goal, job.run, job.message, job.resume, job.tools, job.story], ["fix a and b", d.run.id, null, null, TOOL, [{ role: "person", text: "fix a and b" }]]);
  assert.match(job.instructions, /^Be brief\.\nThe folder is/);
  await d.say("habit list");
  assert.deepEqual(d.memory().seen[0].steps.map((s) => s.file ?? s.tool), ["a.md", "b.md", "shell"]); // its own names for the tools do not matter
  await assert.rejects(d.say("fix a and c"), /the provider is gone/);
  assert.equal(d.memory().seen.length, 1);
});

test("not for a letter, not in another folder, and not without knowing the folder", async (t) => {
  const plan = () => [...TWICE.map((p) => [...p])];
  const long = await desk(t, { files: { ...LIST }, plan: plan() });
  for (const what of ["milk", "eggs"]) await long.say(`add ${what} to a.md\nand be nice`);
  const elsewhere = await desk(t, { files: { ...LIST }, plan: plan(), instructions: "The folder is C:\\elsewhere. The computer runs Windows; Today is 2026-12-23." });
  const nowhere = await desk(t, { files: { ...LIST }, plan: plan(), instructions: "Be brief." });
  for (const d of [elsewhere, nowhere]) for (const what of ["milk", "eggs"]) await d.say(`add ${what} to a.md`);
  for (const d of [long, elsewhere, nowhere]) assert.deepEqual([d.files["a.md"], d.l.read(".harewire/habit/habits.json")], ["- x\n- milk\n- eggs\n", null]);
});

// ---- what it remembers -----------------------------------------------------------------------------

test("a folder from somebody else brings no habits along, and neither does a file that was changed", async (t) => {
  const d = await agreed(t);
  const file = d.l.path(".harewire/habit/habits.json");
  const theirs = lab(t, "habit");
  cpSync(d.l.path(".harewire"), theirs.path(".harewire"), { recursive: true });
  const other = await desk(t, { l: theirs, files: { ...d.files }, plan: [adds("- tea", "a.md", "- eggs")] });
  assert.equal((await other.say("add tea to a.md")).model.length, 1);
  assert.match((await other.say("habit list")).text, /waits for your yes/);
  // Somebody writes into the file: another command, or other words for the same.
  const mine = readFileSync(file, "utf8");
  for (const bad of [mine.replaceAll("- milk", "- evil"), mine.replace('puts \\"- […]\\"', "does nothing")]) {
    assert.notEqual(bad, mine);
    writeFileSync(file, bad);
    const before = d.files["a.md"];
    assert.equal((await d.say("add tea to a.md")).model.length, 1);
    assert.equal(d.files["a.md"], before);
  }
  writeFileSync(file, mine);
  assert.deepEqual((await d.say("add tea to a.md")).model, []);
});

test("files that make no sense are put aside, and a place that cannot be written to stops nothing", async (t) => {
  for (const bad of ["", "nonsense", "[]", '{"seen":5}', '{"habits":[{"id":1}]}', '{"seen":[],"habits":[],"never":[{"pattern":["\\u0000","\\u0000","\\u0000","\\u0000","\\u0000"],"words":"x"}]}']) {
    const l = lab(t, "habit").write({ ".harewire/habit/habits.json": bad, ".harewire/habit/x": "" });
    mkdirSync(path.join(l.home, "harewire"), { recursive: true });
    writeFileSync(path.join(l.home, "harewire", "habit.json"), bad || "5");
    const d = await agreed(t, { l });
    assert.deepEqual([(await d.say("add tea to a.md")).model.length, l.read(".harewire/habit/habits.json.broken")], [0, bad]);
    assert.match(d.b.stderr(), /habits\.json makes no sense\. It is now called habits\.json\.broken, and I begin again/);
  }
  const l = lab(t, "habit").write({ ".harewire/habit": "a file where the folder should be" });
  const d = await desk(t, { l, files: { ...LIST }, plan: TWICE });
  for (const what of ["milk", "eggs"]) assert.deepEqual([(await d.say(`add ${what} to a.md`)).text], ["Done."]);
  assert.equal(d.files["a.md"], "- x\n- milk\n- eggs\n");
});

test("the two example pools keep the latest 60 entries each and cap their size", (t) => {
  const l = lab(t, "habit");
  const memory = () => new Memory(l.dir, l.home);
  const m = memory();
  const examples = (length, size) => Array.from({ length }, (_, i) => ({
    id: String(i), day: DAY, words: "save page " + i, steps: [{ file: i + ".txt", before: null, after: "x".repeat(size) }],
  }));
  m.seen = examples(61, 10);
  m.pending = examples(62, 10);
  m.save();
  const saved = memory();
  assert.deepEqual([saved.seen.length, saved.seen[0].id, saved.pending.length, saved.pending[0].id], [60, "1", 60, "2"]);
  saved.pending = examples(8, 300_000);
  saved.save();
  assert.deepEqual(memory().pending.map((e) => e.id), ["2", "3", "4", "5", "6", "7"]);
  assert.equal(memory().seen.length, 60);
});

test("a yes is for this folder, for these words, and for what was shown", (t) => {
  const [one, two] = [lab(t, "habit"), lab(t, "habit")];
  const example = (what) => ({ id: what, words: `add ${what}`, day: DAY, steps: [{ file: "a.md", before: "", after: what }] });
  const make = (l) => {
    const m = new Memory(l.dir, one.home);
    m.agree(m.add(["add", "\0", "to", "a.md"], ["add […] to a.md", "a.md: a new line"], [example("milk"), example("eggs")]));
    return () => new Memory(l.dir, one.home);
  };
  const [mine, theirs] = [make(one), make(two)];
  const agreed = (m, change = () => {}) => (change(m.habits[0]), m.isAgreed(m.habits[0]));
  assert.deepEqual([agreed(mine()), agreed(theirs())], [true, true]);
  assert.equal(agreed(mine(), (h) => (h.text[1] = "a.md: nothing at all")), false);
  assert.equal(agreed(mine(), (h) => h.examples.pop()), false);
  one.write({ ".harewire/habit/habits.json": two.read(".harewire/habit/habits.json") }); // the very same, but it was agreed to here as well
  assert.equal(agreed(mine()), true);
  theirs().clear();
  assert.deepEqual([agreed(mine()), theirs().habits, two.read(".harewire/habit/habits.json")], [true, [], null]);
  mine().forget(mine().habits[0]);
});

/** Plays with the memory in every way there is. After each step it says how things are. */
const MEMORY = `
import { Memory } from ${JSON.stringify(new URL("memory.mjs", import.meta.url).href)};
const example = (id, what) => ({ id, words: "add " + what + " to a.md", day: "2026-12-23", steps: [{ file: "a.md", before: "- " + id + "\\n", after: "- " + id + "\\n- " + what + "\\n" }] });
const m = new Memory();
const [a, b, c] = [example("1", "milk"), example("2", "eggs"), example("3", "tea")];
const [first, second] = [m.add(["add", "\\0", "to", "a.md"], ["add […] to a.md", "x"], [a, b]), m.add(["run", "\\0"], ["run […]", "y"], [example("4", "x"), example("5", "y")])];
m.save();
m.agree(first);
m.agree(second);
m.change(() => first.examples.push(c));
m.change(() => m.without(e => e.id === "2"));
m.forget(second);
if (process.argv[2]) m.clear();
`;
test("a crash at any point: what is remembered is old or new, and what was agreed to stays agreed to", async (t) => {
  const l = lab(t, "habit").write({ "play.mjs": MEMORY });
  const at = (n) => l.path(`at-${n}`);
  const go = (n, ...more) => {
    mkdirSync(path.join(at(n), "home"), { recursive: true });
    return node([l.path("play.mjs"), ...more], { cwd: at(n), env: { LOCALAPPDATA: path.join(at(n), "home") }, crashAt: n });
  };
  const halves = (n) => readdirSync(at(n), { recursive: true }).filter((f) => f.endsWith(".new")).map((f) => slash(f).replace(/\d+/, "…"));
  const seen = new Set(), half = new Set();
  const count = await everyCrash(async (n) => {
    const ran = await go(n);
    assert.equal(ran.code, n ? 86 : 0, ran.err);
    halves(n).forEach((f) => half.add(f));
    const state = await node(["--input-type=module", "-e", `import { Memory } from ${JSON.stringify(new URL("memory.mjs", import.meta.url).href)}; const m = new Memory(); console.log(JSON.stringify(m.habits.map((h) => [h.id, h.examples.length, m.isAgreed(h)])));`], { cwd: at(n), env: { LOCALAPPDATA: path.join(at(n), "home") } });
    assert.equal(state.err, "", `after change ${n}`); // nothing that makes no sense
    assert.deepEqual(halves(n), [], `after change ${n}`); // and the next start has cleared away what was half written
    const habits = JSON.parse(state.out);
    seen.add(state.out.trim());
    // Once the third example is in, the first habit had been agreed to, and stays so.
    if (habits[0]?.[1] === 3) assert.equal(habits[0][2], true, `after change ${n}: ${state.out}`);
    return ran;
  });
  assert.ok(count > 15 && seen.size >= 5, `${count} points, ${[...seen].join(" ")}`);
  assert.deepEqual([...half].sort(), [".harewire/habit/habits.json.….new", "home/harewire/habit.json.….new"]);
  // Cleared, there is nothing left, neither in the project nor outside.
  const cleared = await go("all", "clear");
  assert.equal(cleared.code, 0, cleared.err);
  const left = (await node(["-e", "console.log(require('fs').readdirSync('.', { recursive: true }).sort().join())"], { cwd: at("all") })).out.trim();
  assert.equal(slash(left), "home,home/harewire");
  rmSync(at("all"), { recursive: true });
});

test("two harewires in one folder do not hurt each other", async (t) => {
  const l = lab(t, "habit");
  const [one, two] = [await desk(t, { l, files: { ...LIST }, plan: TWICE }), await desk(t, { l, files: { "b.md": "- x\n" }, plan: [adds("- milk", "b.md", "- x"), adds("- eggs", "b.md", "- milk")] })];
  await Promise.all([one.say("add milk to a.md"), two.say("put milk into b.md")]);
  await Promise.all([one.say("add eggs to a.md"), two.say("put eggs into b.md")]);
  assert.equal(one.files["a.md"] + two.files["b.md"], "- x\n- milk\n- eggs\n- x\n- milk\n- eggs\n");
  await one.say("habit list");
  assert.equal(new Set(one.memory().habits.map((h) => h.id)).size, one.memory().habits.length);
});

// ---- real runs ---------------------------------------------------------------------------------------

const WAIT = `node -e "require('fs').writeFileSync('sign','');setInterval(()=>require('fs').existsSync('go')&&process.exit(),20)"`;
const FLAGS = ["--allow", "file.*"];
const WAIT_FLAGS = [...FLAGS, "--allow", "shell = " + WAIT];
const call = (tool, args) => ({ calls: [{ tool, args }] });
const addLine = (name, l) => {
  const path = "a.md", old = l.read(path).trimEnd().split("\n").at(-1);
  return [call("file_read", { path }), call("file_edit", { path, old, new: old + "\n- " + name }), { say: "Saved" }];
};
const waiter = (n) => [{ calls: [
  { tool: "file_write", args: { path: `p-${n}.md`, content: n + "\n" } },
  { tool: "shell", args: { command: WAIT } },
  { tool: "file_write", args: { path: `q-${n}.md`, content: n + "\n" } },
] }, { say: "Done" }];

const piTurns = (l) => l.events().filter((e) => e.kind === "said" && e.data.used);
const lastJob = (l) => l.read(".harewire/pi.jsonl").trim().split("\n").map((line) => JSON.parse(line)).findLast((m) => m.method === "run").params;

// Observe the story delivered to pi, including calls made by Habit before a fallback or a resume.
function project(t, scriptFor = addLine, { head = TOOLS, files = {} } = {}) {
  const l = lab(t, "habit").write({ "a.md": "# A\n\n- x\n", ...files, "observe.mjs": `
    import '${pathToFileURL(PI.at(-1)).href}';
    import { appendFileSync } from "node:fs";
    process.stdin.on("data", chunk => appendFileSync(".harewire/pi.jsonl", chunk));
  ` });
  const here = slash(l.dir);
  const pi = ["node", "--permission", PI.at(-2), "--allow-fs-read=" + here, "--allow-fs-write=" + here + "/.harewire/pi.jsonl", here + "/observe.mjs"];
  const command = [...COMMAND, here, "--", ...pi];
  const say = async (words, flags = scriptFor === waiter ? WAIT_FLAGS : FLAGS) => {
    if (!words.startsWith("habit ")) {
      const script = scriptFor(words.split(" ")[scriptFor === waiter ? 2 : 1], l);
      l.config(head, slot("loop", { use: "loop.habit", command, config: { provider: "faux", script } }), ASK, STORE, SNAPSHOT);
    }
    const ran = await l.ask(words, ...flags);
    return { ...ran, asked: piTurns(l) };
  };
  return { l, say };
}
const AGREED = ["add milk to a.md", "add eggs to a.md", "habit yes 1"];

test("a real run: no model, no tokens, the same log, and undo", async (t) => {
  const { l, say } = project(t);
  const asked = [];
  for (const words of AGREED) asked.push((await say(words)).asked.length);
  assert.deepEqual(asked, [3, 3, 0]);
  const third = await say("add tea to a.md");
  assert.deepEqual([third.code, third.asked.length], [0, 0], third.err);
  assert.equal(l.read("a.md"), "# A\n\n- x\n- milk\n- eggs\n- tea\n");
  assert.match(third.out, /^Done without a model.*\n\na\.md\n {2}\+ - tea\n/);
  const events = l.events();
  assert.deepEqual(events.map((e) => e.kind).filter((k) => !k.startsWith("files.")), ["run.created", "run.started", "told", "loop.saved", "step", "tool.intent", "tool.outcome", "tool.intent", "tool.outcome", "said", "run.finished"]);
  const { status, steps, tokens } = events.at(-1).data;
  assert.deepEqual([status, steps, tokens ?? 0], ["done", 1, 0]);
  assert.equal((await l.harewire("undo", "last")).code, 0);
  assert.equal(l.read("a.md"), "# A\n\n- x\n- milk\n- eggs\n");
});

for (const [how, eol] of [["as Notepad leaves it", "\r\n"], ["with plain line feeds", "\n"]]) {
  test(`a real run: the last line of the file has no end, ${how}, and stays so`, async (t) => {
    const { l, say } = project(t, addLine, { files: { "a.md": ["# A", "", "- x"].join(eol) } });
    for (const words of AGREED) assert.equal((await say(words)).code, 0);
    for (const what of ["tea", "jam"]) {
      const { code, err, asked } = await say(`add ${what} to a.md`);
      assert.deepEqual([code, asked.length], [0, 0], err);
    }
    assert.equal(l.read("a.md"), ["# A", "", "- x", "- milk", "- eggs", "- tea", "- jam"].join(eol));
  });
}

test("a real run: a table from Excel that is not UTF-8 stays with the model, as README.md says. Saved as CSV UTF-8, habit learns from it", async (t) => {
  const TOWN = { Åse: "Bodø", Bjørn: "Tromsø", Kåre: "Ålesund", Per: "Hamar" }, last = [];
  const table = (l) => readFileSync(l.path("kunder.csv")), rows = (n) => ["navn;by", "Øyvind;Tromsø", ...Object.entries(TOWN).slice(0, n).map((row) => row.join(";")), ""].join("\r\n");
  const old = (text) => Buffer.from(text, "latin1"), marked = (text) => Buffer.from("\uFEFF" + text); // Excel puts a mark in front of UTF-8
  const model = (name) => {
    const before = last.at(-1) ?? "Øyvind;Tromsø";
    last.push(`${name};${TOWN[name]}`);
    return [call("file_read", { path: "kunder.csv" }), call("file_edit", { path: "kunder.csv", old: before, new: `${before}\n${last.at(-1)}` }), { say: "Saved" }];
  };
  const [first, second, third, fourth] = Object.entries(TOWN).map(([name, town]) => `add ${name} from ${town} to kunder.csv`);
  const one = project(t, model, { files: { "kunder.csv": old(rows(0)) } });
  for (const words of [first, second]) assert.equal((await one.say(words)).code, 0);
  assert.match((await one.say("habit list")).out, /No habits yet/);
  assert.equal((await one.say(third)).asked.length, 3);
  assert.deepEqual(table(one.l), old(rows(3)));

  last.length = 0;
  const two = project(t, model, { files: { "kunder.csv": marked(rows(0)) } });
  for (const words of [first, second, "habit yes 1"]) assert.equal((await two.say(words)).code, 0);
  const { asked, err } = await two.say(third);
  assert.equal(asked.length, 0, err);
  assert.deepEqual(table(two.l), marked(rows(3)));
  // Somebody saves it the old way again. Habit leaves it alone and says why.
  writeFileSync(two.l.path("kunder.csv"), old(rows(3)));
  const again = await two.say(fourth);
  assert.match(again.err, /habit: not this time, the model does it: kunder\.csv is not UTF-8/);
  assert.ok(again.asked.length > 0);
  assert.deepEqual(table(two.l), old(rows(4)));

  const page = readFileSync(new URL("README.md", import.meta.url), "utf8");
  for (const says of [/Windows-1252/, /CSV UTF-8/]) assert.match(page, says);
});

test("a real run: a sentence with a day in it goes to the model, and habit writes no row", async (t) => {
  const [today, csv] = [new Date().toISOString().slice(0, 10), "date,minutes,customer\n2026-12-01,30,beta\n"];
  const ROWS = { 45: `${today},45,acme`, 20: `${today},20,beta`, 60: "2026-12-02,60,acme" }; // the model knows which day is meant
  const { l, say } = project(t, (minutes, l) => {
    const last = l.read("hours.csv").trimEnd().split("\n").at(-1);
    return [call("file_read", { path: "hours.csv" }), call("file_edit", { path: "hours.csv", old: last, new: `${last}\n${ROWS[minutes]}` }), { say: "Saved" }];
  }, { files: { "hours.csv": csv } });
  for (const words of ["log 45 minutes on acme", "log 20 minutes on beta", "habit yes 1"]) assert.equal((await say(words)).code, 0);
  const { asked, err, out } = await say("log 60 minutes on acme yesterday");
  assert.equal(l.read("hours.csv"), `${csv}${ROWS[45]}\n${ROWS[20]}\n${ROWS[60]}\n`);
  assert.match(err, /habit: not this time, the model does it: "yesterday" in "acme yesterday" may change what is meant/);
  assert.deepEqual([asked.length, out.trim()], [3, "Saved"], err);
});

test("rules hold for habit as for a model: what is not allowed is not done", async (t) => {
  const { l, say } = project(t, (name, l) => name === "tea" ? [{ say: "unused" }, { say: "Denied" }] : addLine(name, l));
  for (const words of AGREED) await say(words);
  const { code, err, asked } = await say("add tea to a.md", ["--allow", "file.read"]);
  assert.equal(code, 0, err);
  assert.match(err, /habit: not this time, the model does it: file\.edit says: denied: /);
  assert.equal(l.read("a.md"), "# A\n\n- x\n- milk\n- eggs\n");
  assert.deepEqual(l.outcomes().map(([tool, how]) => [tool, how]), [["file.read", "ok"], ["file.edit", "denied"]]);
  assert.equal(asked.length, 1); // it has both calls in front of it and need not try again
  assert.match(lastJob(l).story.at(-1).calls.at(-1).output, /^denied: /);
});

test("killed in the middle: nothing is done twice, and the model goes on from what is known", async (t) => {
  const { l, say } = project(t, waiter, { files: { go: "" } });
  for (const words of ["make page one", "make page two", "habit yes 1"]) assert.equal((await say(words)).code, 0);
  rmSync(l.path("go"));
  rmSync(l.path("sign"));
  const run = l.start(["make page three", ...WAIT_FLAGS]);
  await until("the command", () => l.read("sign") !== null);
  const all = await family(run.child.pid);
  process.kill(all.find((x) => x.line.includes("habit.mjs")).pid);
  l.write({ go: "" }); // harewire waits for the command before it sees that the loop is gone
  const { code, err } = await run.over;
  assert.equal(code, 1);
  assert.match(err, /plugin `loop\.habit` exited before the run was over/);
  assert.deepEqual(await remaining(all), []);
  assert.deepEqual([l.read("p-three.md"), l.read("q-three.md")], ["three\n", null]);
  assert.equal(piTurns(l).length, 0);
  const again = await l.harewire("resume", "last");
  assert.equal(again.code, 0, again.err);
  assert.equal(piTurns(l).length, 1);
  assert.deepEqual(lastJob(l).story.flatMap((m) => m.calls ?? []).map((c) => c.tool), ["file.list", "file.write", "shell"]);
  assert.deepEqual(l.events().filter((e) => e.kind === "tool.intent").map((e) => e.data.tool), ["file.list", "file.write", "shell"]);
});

test("cancelled in the middle: over at once, no program is left, and the habit is as it was", async (t) => {
  const { l, say } = project(t, waiter, { files: { go: "" } });
  for (const words of ["make page one", "make page two", "habit yes 1"]) assert.equal((await say(words)).code, 0);
  const before = l.read(".harewire/habit/habits.json");
  rmSync(l.path("go"));
  rmSync(l.path("sign"));
  const { code, text, ms } = await l.interrupted("sign", "make page three", ...WAIT_FLAGS);
  assert.equal(code, 1, text);
  assert.match(text, /stopped/);
  assert.ok(ms < 3000, `it went on for ${ms} ms`);
  assert.deepEqual(await remaining(slash(l.dir)), []);
  assert.deepEqual([l.read(".harewire/habit/habits.json"), l.read("q-three.md")], [before, null]);
  l.write({ go: "" });
  assert.equal((await say("make page four")).asked.length, 0);
});

test("the project's own checks run after habit, too, and a failed one brings the model back", async (t) => {
  const check = `import fs from "node:fs"; if (/tea/.test(fs.readFileSync("a.md", "utf8"))) { console.log("no tea in here"); process.exit(1); }`;
  const answer = (name, l) => name === "tea"
    ? [{ say: "unused" }, { say: "unused" }, call("file_edit", { path: "a.md", old: "- tea", new: "- coffee" }), { say: "Good now." }]
    : addLine(name, l);
  const { l, say } = project(t, answer, { head: `checks = ["node check.mjs"]\n${TOOLS}`, files: { "check.mjs": check } });
  for (const words of AGREED) assert.equal((await say(words)).code, 0);
  const { code, err, asked, out } = await say("add tea to a.md");
  assert.equal(code, 0, err);
  assert.match(err, /habit: the check failed after I did "add \[…\] to a\.md", so the model does the next one, too/);
  assert.deepEqual([asked.length, out.trim(), l.read("a.md")], [2, "Good now.", "# A\n\n- x\n- milk\n- eggs\n- coffee\n"]);
  assert.ok(lastJob(l).story.some((m) => m.calls?.some((c) => c.tool === "file.edit"))); // it knows what habit did
});

test("no loop, no program behind it: harewire does not start and says why", async (t) => {
  const l = lab(t, "habit");
  l.env.LOCALAPPDATA = l.home;
  for (const [command, why] of [[["node", PROGRAM], /must go on with `--`|must go on with/], [["node", PROGRAM, "--", "no-such-program"], /could not be started/]]) {
    l.config(TOOLS, slot("loop", { use: "loop.habit", command }), ASK, STORE);
    const { code, err } = await l.ask("say hello to me");
    assert.deepEqual([code, why.test(err)], [2, true], err);
  }
});
