// node --test --test-timeout=60000 plugins/
//
// The lines that stand in the READMEs, taken out of them and used as they are. And all four plugins at work in one project.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { ASK, PLUGINS, lab, model, PI, provider, REPO, sideBySide, slash, slot, SNAPSHOT, STORE, TOOLS } from "./test-lab/lab.mjs";
import { leftBehind } from "./test-lab/evidence.mjs";

const { test, play } = sideBySide("together");
const PLAIN = slot("loop", { use: "loop.pi", command: PI });

/** The config lines in a README, with the folders of this PC in them and a test command that this project has. */
const linesIn = (file) =>
  [...readFileSync(path.join(PLUGINS, file), "utf8").matchAll(/```toml\r?\n([\s\S]*?)```/g)].map(([, text]) => text.replaceAll("C:/path/to", slash(REPO)).replaceAll('"plugins/', `"${slash(PLUGINS)}/`).replaceAll("npm test", "node check.mjs"));
/** A whole config around these lines. */
const complete = (lines, url) => [TOOLS, lines, /^\[loop\]/m.test(lines) ? "" : PLAIN, /^\[policy\]/m.test(lines) ? "" : ASK, model(url), STORE, SNAPSHOT];

const KEY = "Tr0ub4dor-and-3";
const FILES = {
  "names.txt": "Ingrid Solheim\nJonas Berg\nEva Lund\n",
  "customers.csv": "name\nIngrid Solheim\nJonas Berg\n",
  "hours.csv": "date,minutes,customer\n2026-11-30,60,Jonas Berg\n",
  ".env": `MAIL_PASSWORD=${KEY}\n`,
  "service.log": "10:00 ready\n10:01 ERROR mail to Jonas Berg timed out\n10:02 ERROR mail to Eva Lund timed out\n",
  // The test of this project: hours are only for people who are customers.
  "check.mjs": `import { readFileSync } from "node:fs";
const lines = (name) => readFileSync(name, "utf8").trim().split("\\n").slice(1);
const odd = lines("hours.csv").map((l) => l.split(",")[2]).filter((who) => !lines("customers.csv").includes(who));
console.log(odd.length ? "not a customer: " + odd.join() : "fine");
process.exitCode = odd.length ? 1 : 0;
`,
};
const project = (t) => {
  const l = lab(t, "together").write(FILES);
  l.env.LOCALAPPDATA = l.home; // where habit keeps what somebody agreed to
  return l;
};

for (const file of ["README.md", "mask/README.md", "habit/README.md", "house-rules/README.md", "signal/README.md"]) {
  test(`the lines in ${file} work as they stand there`, async (t) => {
    const blocks = linesIn(file);
    assert.ok(blocks.length > 0);
    for (const lines of blocks) {
      const l = project(t);
      const p = await provider(t, () => ({ text: "Hello." }));
      l.config(...complete(lines, p.url));
      const ran = await l.ask("say hello to me");
      const scripted = /say = "(.+?)"/.exec(lines)?.[1]; // an example that brings its own answers
      assert.deepEqual([ran.code, ran.out.trim()], [0, scripted ?? "Hello."], `${lines}\n${ran.err}`);
      const plugins = l.events().find((e) => e.kind === "run.started").data.plugins.join();
      for (const [, use] of lines.matchAll(/^use = "(.+)"$/gm)) assert.ok(plugins.includes(use), `${use} is not in ${plugins}`);
      if (lines.includes("checks")) assert.equal(l.events().at(-1).data.checked, "passed");
    }
  });
}

/** Does what it is asked for with what it is sent. It never sees a name, only its stand-in. */
function worker({ messages }) {
  const from = messages.findLastIndex((m) => m.role === "user");
  const [goal, results] = [messages[from].content, messages.slice(from + 1).filter((m) => m.role === "tool").map((m) => m.content)];
  const append = (file, line) => {
    if (!results.length) return { calls: [["file_read", { path: file }]] };
    const last = results[0].split("\n").at(-2); // below it stands how many lines there are
    return results.length > 1 ? { text: "Done." } : { calls: [["file_edit", { path: file, old: last, new: `${last}\n${line}` }]] };
  };
  const [, minutes, who] = /^log (\d+) minutes for (\S+)$/.exec(goal) ?? [];
  if (who) return append("hours.csv", `${/Today is (\S+)\./.exec(messages[0].content)[1]},${minutes},${who}`);
  const [, odd] = /not a customer: (\w+)/.exec(goal) ?? [];
  if (odd) return append("customers.csv", odd);
  if (/log file/.test(goal)) return results.length ? { text: results[0] } : { calls: [["signal", {}]] };
  if (!results.length) return { calls: [["file_read", { path: ".env" }], ["shell", { command: "type .env" }]] };
  return { text: results.every((r) => /house rule/.test(r)) ? "I may not look at that." : `It is ${results.join()}` };
}

test("all four in one project: each does its part, and none is in another's way", async (t) => {
  const l = project(t);
  const p = await provider(t, worker);
  l.config(...complete(linesIn("README.md").at(-1), p.url));
  const say = async (words) => {
    const before = p.seen.length;
    const ran = await l.ask(words, "--allow", "file.*", "--allow", "shell");
    assert.equal(ran.code, 0, `${words}\n${ran.err}`);
    return { ...ran, asked: p.seen.length - before, checked: l.events().at(-1).data.checked };
  };

  // The model does it twice, with stand-ins. The check passes, and habit makes its offer afterwards, with the real names.
  assert.deepEqual([(await say("log 45 minutes for Ingrid Solheim")).asked, (await say("log 30 minutes for Jonas Berg")).checked], [3, "passed"]);
  assert.match((await say("habit list")).out, /habit yes 1/);
  const { text } = JSON.parse(l.read(".harewire/habit/habits.json")).habits[0];
  assert.equal(text[0], "log [1] minutes for [2]");
  await say("habit yes 1");
  // Now without a model, and the check still runs.
  const third = await say("log 90 minutes for Ingrid Solheim");
  assert.deepEqual([third.asked, third.checked], [0, "passed"]);
  assert.match(third.out, /\+ \S+,90,Ingrid Solheim/);
  assert.match(l.read("hours.csv"), /,45,Ingrid Solheim\n\S+,30,Jonas Berg\n\S+,90,Ingrid Solheim\n$/);

  // The key stays where it is, although everything was allowed.
  const key = await say("what is the password for the mail?");
  assert.equal(key.out.trim(), "I may not look at that.");
  assert.deepEqual(l.outcomes().map(([tool, how]) => [tool, how]), [["file.read", "denied"], ["shell", "denied"]]);

  // signal counts what is in the log. The names in it stay here.
  const log = await say("where do I start in the log file?");
  assert.match(log.out, /error timeout x\d/);

  // habit does something that breaks the test. The model hears what the test said, and repairs it.
  const fourth = await say("log 5 minutes for Eva Lund");
  assert.deepEqual([fourth.asked, fourth.checked], [3, "passed"]);
  assert.match(fourth.err, /habit: the check failed after I did/);
  assert.match(JSON.stringify(p.seen.at(-3).request.messages.findLast((m) => m.role === "user")), /The work is not done[\s\S]*not a customer: NAME_\d/);
  assert.equal(l.read("customers.csv"), "name\nIngrid Solheim\nJonas Berg\nEva Lund\n");

  for (const text of ["Ingrid", "Solheim", "Jonas", "Berg", "Eva", "Lund", KEY]) assert.ok(!p.sent().includes(text), `${text} was sent`);

  // All four taken out again.
  assert.equal((await l.ask("habit forget all")).code, 0);
  const never = project(t);
  for (const other of [l, never]) {
    other.config(...complete("", p.url));
    assert.equal((await other.ask("log 10 minutes for nobody", "--allow", "file.*")).code, 0);
  }
  assert.deepEqual(leftBehind(l, never).slice(0, 2), ["files in the project that would not be there without it: none", "files outside the project: none"]);
});

play();
