// node plugins/habit/demo.mjs        writes evidence/, offline
//
// Somebody logs working hours and starts blog posts. A stand-in for a model does each chore twice. Then the provider is switched off, and
// the third time still works. Then something unusual, something taken back, and habit is taken out again.

import path from "node:path";
import { ASK, Lab, model, node, PI, provider, slash, slot, SNAPSHOT, STORE, TOOLS } from "../test-lab/lab.mjs";
import { Evidence, firstRequest, leftBehind } from "../test-lab/evidence.mjs";

const PROGRAM = slash(path.join(import.meta.dirname, "habit.mjs"));
const PLAIN = slot("loop", { use: "loop.pi", command: PI });
const HABIT = slot("loop", { use: "loop.habit", command: ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "--allow-fs-write=*", PROGRAM, "--", ...PI] });
const FILES = {
  "hours.csv": "date,minutes,customer\n2026-11-30,60,acme\n",
  "posts/index.md": "# Posts\n\n- [Hello](2026-11-02-hello.md)\n",
};

/** Does the two chores the way a model does: look, change, say so. It goes by what it is sent and by nothing else. */
function worker({ messages }) {
  const from = messages.findLastIndex((m) => m.role === "user");
  const goal = messages[from].content;
  const results = messages.slice(from + 1).filter((m) => m.role === "tool").map((m) => m.content);
  const day = /Today is (\S+)\./.exec(messages[0].content)[1];
  const [, amount, unit, customer] = /log (\S+) (minutes|hours) on (.+)/.exec(goal) ?? [];
  if (customer) {
    if (!results.length) return { calls: [["file_read", { path: "hours.csv" }]] };
    const last = results[0].split("\n").at(-2); // below it stands how many lines there are
    const minutes = unit === "hours" ? 60 * ["no", "one", "two"].indexOf(amount) : amount;
    if (results.length === 1) return { calls: [["file_edit", { path: "hours.csv", old: last, new: `${last}\n${day},${minutes},${customer}` }]] };
    return { text: `I have logged ${minutes} minutes for ${customer}.` };
  }
  const [, title] = /new post about (.+)/.exec(goal) ?? [];
  if (!title) return { text: "Hello." };
  const [name, headline] = [`${day}-${title.replaceAll(" ", "-")}`, title[0].toUpperCase() + title.slice(1)];
  if (!results.length) return { calls: [["file_list", { path: "posts" }], ["file_read", { path: "posts/index.md" }]] };
  if (results.length > 2) return { text: `The post about ${title} is there, and the index knows it.` };
  return {
    calls: [
      ["file_write", { path: `posts/${name}.md`, content: `---\ntitle: ${headline}\ndate: ${day}\ndraft: true\n---\n\n# ${headline}\n\n` }],
      ["file_edit", { path: "posts/index.md", old: "# Posts\n\n", new: `# Posts\n\n- [${headline}](${name}.md)\n` }],
    ],
  };
}

const evidence = new Evidence(import.meta.dirname);
const summary = [];
/** A project, with the place habit has outside of it in the project's own. */
const project = () => {
  const lab = new Lab("habit").write(FILES);
  lab.env.LOCALAPPDATA = lab.home;
  return lab;
};
const setUp = async (lab, loop) => {
  const p = await provider(null, worker);
  lab.config(TOOLS, model(p.url), loop, ASK, STORE, SNAPSHOT);
  return p;
};
const say = (lab, words) => lab.ask(words, "--allow", "file.*");
/** Requests, and tokens counted the way harewire guesses: four letters to a token. */
const sent = (seen) => `${seen.length} requests to the model, about ${(seen.reduce((n, s) => n + JSON.stringify(s.request).length, 0) / 4000).toFixed(1)}k tokens`;

const lab = project();
let p = await setUp(lab, HABIT);
const show = async (name, words, events) => {
  const ran = await say(lab, words);
  evidence.screen(name, lab, `harewire "${words}"`, ran);
  if (events) evidence.events(name, lab);
  return ran;
};
await show("1-first-time-by-the-model", "log 45 minutes on acme", true);
summary.push(`"log 45 minutes on acme", done by the model: ${sent(p.seen)}`);
await show("2-second-time-with-an-offer", "log 30 minutes on beta gmbh", true);
await show("3-the-yes", "habit yes 1");

// The same with a new file and an index.
for (const title of ["winter tires", "blue doors"]) await say(lab, `new post about ${title}`);
await say(lab, "habit yes 2");

const before = p.seen.length;
await p.close(); // from here on nobody is there to answer
const third = await show("4-third-time-provider-switched-off", "log 90 minutes on acme", true);
const post = await show("5-a-post-provider-switched-off", "new post about old bikes", true);
summary.push(`"log 90 minutes on acme" with the provider switched off: exit ${third.code}, ${p.seen.length - before} requests, the whole run took ${third.ms} ms`);
summary.push(`"new post about old bikes" with the provider switched off: exit ${post.code}, ${p.seen.length - before} requests, the whole run took ${post.ms} ms`);

p = await setUp(lab, HABIT);
await show("6-unusual-so-the-model-does-it", "log two hours on acme", true);
summary.push(`"log two hours on acme": habit is not sure and leaves it to the model: ${sent(p.seen)}`);

await say(lab, "log 15 minutes on acme");
const undo = await lab.harewire("undo", "last");
const again = await say(lab, "log 15 minutes on acme");
const block = (typed, { err, out }) => [`> ${typed}`, err.trimEnd(), out.trimEnd() && `--- the answer\n${out.trimEnd()}`].filter(Boolean).join("\n\n");
evidence.write("7-taken-back-so-the-model-does-it.txt", [block("harewire undo last", undo), block('harewire "log 15 minutes on acme"', again)].join("\n\n"), lab);
evidence.write("8-the-files.txt", [["hours.csv", lab.read("hours.csv")], ["posts/index.md", lab.read("posts/index.md")]].map(([name, text]) => `### ${name}\n${text}`).join("\n"), lab);
evidence.write("9-what-habit-keeps.json.txt", lab.read(".harewire/habit/habits.json"), lab);
await p.close();

// Ten times the same chore, with and without.
const ten = async (loop) => {
  const other = project();
  const q = await setUp(other, loop);
  for (let n = 1; n <= 10; n++) {
    await say(other, `log ${n * 5} minutes on acme`);
    if (n === 2 && loop === HABIT) await say(other, "habit yes 1");
  }
  await q.close();
  const [text, seen] = [other.read("hours.csv"), q.seen];
  other.close();
  return { text, seen };
};
const [with_, without] = await Promise.all([ten(HABIT), ten(PLAIN)]);
summary.push(
  "the same chore ten times:",
  `  without habit: ${sent(without.seen)}`,
  `  with habit: ${sent(with_.seen)}`,
  `  the file is ${with_.text === without.text ? "the same, byte for byte" : "NOT THE SAME"}`,
);

// What it adds to a request of the model, and to the time of a run.
const measure = async (loop) => {
  const other = project();
  const { raw } = await firstRequest(other, "say hello to me", (models) => other.config(TOOLS, models, loop, ASK, STORE, SNAPSHOT));
  const q = await setUp(other, loop);
  const times = [];
  for (let n = 0; n < 7; n++) times.push((await say(other, "say hello to me")).ms);
  await q.close();
  const body = raw.slice(raw.indexOf("\n") + 1).replaceAll(JSON.stringify(other.dir).slice(1, -1), "<project>");
  other.close();
  return { body, ms: times.sort((a, b) => a - b)[3] };
};
const [plain, more] = [await measure(PLAIN), await measure(HABIT)];
summary.push(
  `it adds ${Buffer.byteLength(more.body) - Buffer.byteLength(plain.body)} bytes to a request to the model${more.body === plain.body ? ", which is the same, byte for byte" : ""}`,
  `a short run that the model does takes ${more.ms} ms with it and ${plain.ms} ms without (middle one of seven)`,
);

// Removal: "habit forget all", then its lines go, and the next run is like any other. Next to it a project where the model did it all.
const forgotten = await say(lab, "habit forget all");
const never = project();
const last = [];
for (const [l, more] of [[lab, []], [never, ["winter tires", "blue doors", "old bikes"].map((title) => `new post about ${title}`)]]) {
  const q = await setUp(l, PLAIN);
  for (const words of [...more, "log 20 minutes on acme"]) last.push(await say(l, words));
  await q.close();
}
evidence.write("10-removed.txt", [block('harewire "habit forget all"', forgotten), "(the lines of habit are taken out of harewire.toml)", block('harewire "log 20 minutes on acme"', last[0])].join("\n\n"), lab);
summary.push('after "habit forget all", and after its lines were taken out:', ...leftBehind(lab, never).map((l) => `  ${l}`));

// How often it is right: made-up chores with a known result.
const chores = await node([path.join(import.meta.dirname, "chores.mjs"), "60000"]);
evidence.write("11-made-up-chores.txt", `> node plugins/habit/chores.mjs 60000\n\n${chores.out}`);
summary.push(`made-up chores, 120,000 requests: ${/^right .*%$/m.exec(chores.out)[0]}`);

evidence.write("summary.txt", summary.join("\n"), lab);
[lab, never].forEach((l) => l.close());
console.log(summary.join("\n"));
