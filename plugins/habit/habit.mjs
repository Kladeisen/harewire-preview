import { createHash } from "node:crypto";
import { realpathSync } from "node:fs";
import { diff, isDeepStrictEqual as equal } from "node:util";
import { between } from "../lib/between.mjs";
import { calls, choose, study, understood, Unsure } from "./learn.mjs";
import { history, Memory } from "./memory.mjs";
import { ENCODED, Record, whole } from "./record.mjs";
import { match, requestKey, tidy } from "./words.mjs";

const OFFERS = 3; // then it is quiet about it
const COMMAND = /^(?:harewire\s+)?"?habit(?:\s+(yes|no|list|forget))?(?:\s+(\d+|all))?"?[\s.!]*$/i;

/** Harewire says stop: cancelled, out of budget. */
class Halt extends Error {}
const ask = (method, params) => host.ask(method, params).catch((e) => Promise.reject(new Halt(e.message)));
const note = (text) => host.tell("note", { text: `habit: ${text}` });

/** Whatever goes wrong in here must not be the reason that a request fails. */
async function quietly(f) {
  try {
    return await f();
  } catch (e) {
    if (e instanceof Halt) throw e;
    console.error(`habit: ${e.stack}`);
  }
}
const inWords = (learned) => [learned.words, ...learned.steps];

function lastSaid({ story, goal }) {
  const { role, text } = story?.at(-1) ?? { role: "person", text: goal };
  return role === "person" ? text.replace(/^\[The file changes of an earlier request were taken back\.[^\]]*\]\s*/, "") : "";
}
/** Habits are for the folder we run in. A task file can name another one, and then we keep out of it. */
function atHome(instructions = "") {
  const folder = /^The folder is (.+?)\. The computer runs/m.exec(instructions)?.[1];
  return folder?.toLowerCase() === realpathSync.native(process.cwd()).toLowerCase();
}
const today = (instructions) => /\bToday is (\d{4}-\d\d-\d\d)\./.exec(instructions)?.[1] ?? new Date().toISOString().slice(0, 10);

const entry = (h, state) => [`${String(h.id).padStart(3)}  "${h.text[0]}"${state}`, ...h.text.slice(1).map((step) => `       ${step}`)].join("\n");

function list(memory) {
  if (!memory.habits.length && !memory.never.length) return "No habits yet. When you ask for the same kind of thing a second time, I say so.";
  if (memory.habits.some((h) => h.review)) {
    for (const h of memory.habits) delete h.review;
    memory.save();
  }
  const state = (h) => {
    if (!memory.isAgreed(h)) return `   waits for your yes: harewire "habit yes ${h.id}"`;
    return `   needs no model, ${h.used === 1 ? "used once" : `used ${h.used} times`}${h.doubt ? ". The model does the next one" : ""}`;
  };
  const never = memory.never.length ? [`You said no to: ${memory.never.map((n) => `"${n.words}"`).join(", ")}`] : [];
  return [...memory.habits.map((h) => entry(h, state(h))), ...never, 'To take one back: harewire "habit forget 1". To forget everything: harewire "habit forget all"'].join("\n\n");
}

function command(memory, verb = "list", which) {
  if (verb === "list") return list(memory);
  if (which === "all" && verb === "forget") {
    memory.clear();
    return "Forgotten, all of it. Nothing of this project is kept any more.";
  }
  const waiting = memory.habits.filter((h) => verb === "forget" || !memory.isAgreed(h));
  const habit = which ? memory.habits.find((h) => h.id === Number(which)) : waiting.length === 1 && waiting[0];
  if (!habit) return `${which ? `There is no habit ${which}` : waiting.length ? "Say which one" : "There is nothing to say that to"}.\n\n${list(memory)}`;
  if (verb === "no" || verb === "forget") {
    if (verb === "no") memory.never.push({ pattern: habit.pattern, words: habit.text[0] });
    memory.forget(habit);
    return verb === "no" ? `Fine. I do not bring up "${habit.text[0]}" again.` : `Forgotten: "${habit.text[0]}". The model does it again.`;
  }
  const learned = understood(habit.examples);
  if (!learned) return `I cannot make sense of "${habit.text[0]}" any more. Say: harewire "habit forget ${habit.id}"`;
  if (habit.review || !equal(habit.text, inWords(learned))) {
    habit.review = true;
    habit.text = inWords(learned);
    return `Review the full description before you agree.\n\n${list(memory)}`;
  }
  // It takes the place of those that say less.
  memory.habits = memory.habits.filter((h) => h === habit || !(equal(h.pattern, habit.pattern) || h.examples.every((e) => habit.examples.some((x) => x.id === e.id))));
  memory.agree(habit);
  return `From now on this needs no model:\n\n${entry(habit, "")}\n\nIf anything is unusual, the model does it as before. To take it back: harewire "habit forget ${habit.id}"`;
}

const print = (text) => (text === null ? "none" : createHash("sha256").update(text).digest("hex").slice(0, 16));
const short = (lines, most = 8) => (lines.length > most + 1 ? [...lines.slice(0, most), `… and ${lines.length - most} more lines`] : lines).map((line) => (line.length > 200 ? `${line.slice(0, 200)}…` : line));
const stateOf = ({ output, is_error }) => (!is_error ? "done" : output.startsWith("denied: ") ? "denied" : output.startsWith("outcome unknown: ") ? "unknown" : "done");

/** What a call that failed has done all the same: a command can send a mail and then fail. Nothing to say if it was not even tried. */
function done({ tool, state, output }) {
  if (state === "denied" || (tool.startsWith("file.") && state !== "unknown")) return;
  if (tool === "shell" && state !== "unknown") return /^\[exit code \S+\]$/m.test(output) ? "the command has run and then failed" : undefined;
  return "it failed but may have done something";
}

/** What a step did, so that a person can check it at a glance. */
function shown({ tool, args, file, before, after }, output) {
  if (tool) return [`> ${typeof args?.command === "string" ? args.command : `${tool} ${JSON.stringify(args)}`}`, ...short(output.trim().split(/\r?\n/).filter(Boolean)).map((line) => `  ${line}`)];
  const lines = (text) => (text ?? "").replace(/\r?\n$/, "").split(/\r?\n/);
  const changed = before === null ? lines(after).map((line) => `+ ${line}`) : diff(lines(after), lines(before)).flatMap(([side, line]) => (side ? [`${side > 0 ? "+" : "-"} ${line}`] : []));
  return [`${file}${before === null ? " (new)" : ""}`, ...short(changed).map((line) => `  ${line}`)];
}

// Keep tool results for the inner loop if a replay stops partway through.
async function act({ id, used, last }, learned, words, day, undone) {
  const made = [];
  let changed = false, partly; // what a failed call has done
  const call = async (tool, args) => {
    if (!effects.has(tool)) throw new Unsure(`there is no ${tool} here`);
    const one = { call: `habit_${made.length + 1}`, tool, args };
    const { output, is_error, killed } = await ask("tool", one);
    if (killed) throw new Halt("stopped");
    made.push({ ...one, state: stateOf({ output, is_error }), output, is_error });
    return made.at(-1);
  };
  const open = new Set(); // files with harewire's count below them. The end of their last line may be harewire's, too
  const read = async (path) => {
    const reply = await call("file.read", { path });
    const text = whole(reply);
    if (text === undefined) throw new Unsure(ENCODED.test(reply.output) ? `${path} is not UTF-8` : `I cannot see all of ${path}`);
    if (text !== null && text !== reply.output) open.add(path);
    return text;
  };
  const folders = new Map();
  /** Whether there is something with this name. Folder by folder, because reading a file that is not there looks like a mistake. */
  const taken = async (path) => {
    const parts = path.split("/");
    for (const i of parts.keys()) {
      const folder = parts.slice(0, i).join("/") || ".";
      if (!folders.has(folder)) folders.set(folder, await call("file.list", { path: folder, depth: 1 }));
      const { output, is_error } = folders.get(folder);
      if (is_error || /^\[only the first /m.test(output)) return (await read(path)) !== null;
      const names = output.toLowerCase().split("\n").map((line) => line.replace(/ {2}(?:\d+ bytes|\[not looked into\])$/, ""));
      const name = parts.slice(0, i + 1).join("/").toLowerCase();
      if (i === parts.length - 1 || !names.includes(`${name}/`)) return names.includes(name) || names.includes(`${name}/`);
    }
  };

  let about;
  try {
    if (undone.has(requestKey(words))) {
      about = { doubt: true };
      throw new Unsure("you took back this request");
    }
    const { files, todo } = learned.begin(words, day);
    // The model that may come after us then starts from harewire's account of it all, not from its own.
    await ask("save", { by: "loop.habit" });
    await ask("step", {});
    const contents = new Map();
    for (const { path, fresh } of files) contents.set(path, fresh && effects.has("file.list") ? ((await taken(path)) ? "" : null) : await read(path));
    const before = { words: requestKey(words), files: files.map(({ path }) => [path, print(contents.get(path))]) };
    if (files.length && equal(last, before)) {
      about = { doubt: true };
      throw new Unsure("you took back what I did last time");
    }
    const report = [];
    for (const step of todo(contents)) {
      let output = "";
      for (const { tool, args } of calls(step, effects, open.has(step.file))) {
        const reply = await call(tool, args);
        if (reply.is_error) {
          partly = done(reply);
          throw new Unsure(`${tool} says: ${reply.output.split("\n").find((line) => line.trim()) ?? "nothing"}`);
        }
        changed = true;
        output = reply.output;
      }
      report.push(shown(step, output).join("\n"));
    }
    if (used < 2) report.push("Not what you wanted? harewire undo last, and ask again. Then the model does it.");
    return { text: [`Done without a model, the way it was done before (habit ${id}).`, ...report].join("\n\n"), about: { used: used + 1, last: before } };
  } catch (e) {
    if (e instanceof Halt) throw e;
    if (!(e instanceof Unsure)) console.error(`habit: ${e.stack}`);
    const why = e instanceof Unsure ? e.message : "something went wrong in habit";
    const what = changed ? "only a part of it is done, and the model goes on" : partly ? `${partly}, and the model goes on from there` : "not this time, the model does it";
    return { why: `${what}: ${why}`, made, changed: changed || Boolean(partly), about };
  }
}

async function byMyself(words, day, { memory, undone, attempt }) {
  const habit = choose(memory.habits.filter((h) => memory.isAgreed(h)), words);
  if (!habit || habit.doubt) return;
  const learned = understood(habit.examples);
  if (!learned?.fits(words) || !equal(inWords(learned), habit.text)) return;
  const done = await act(habit, learned, words, day, undone);
  if (done.text) done.about.replay = attempt;
  if (done.why) note(done.why);
  if (done.about) await quietly(() => remember(habit.id, done.about));
  return done;
}

/** Writes down something about a habit. In the memory as it is by now: a command can take long, and somebody else may have been here. */
function remember(id, about) {
  const memory = new Memory();
  const habit = memory.habits.find((h) => h.id === id);
  if (!habit) return;
  Object.assign(habit, about);
  memory.save();
}

function offer(habit) {
  if (++habit.offered > OFFERS) return [];
  const begin = `"${habit.text[0]}" was done the same way again. I can do that without a model from now on`;
  const end = `If you want that: harewire "habit yes ${habit.id}"`;
  const all = `${begin}: ${habit.text.slice(1).join("; ")}. ${end}`;
  if (Buffer.byteLength(all) < 390) return [all]; // Harewire clips notes at 400 bytes.
  habit.review = true;
  return [`Review all steps of habit ${habit.id} with harewire "habit list" before you agree.`];
}

/** The older one was taken back, or this one could not start from the very same file. */
const undone = (older, example) => older.steps.some((s) => s.before != null && example.steps.some((x) => x.file === s.file && x.before === s.before));

/** The model did it. Is that a habit, or does it say more about one? */
function conclude(memory, example) {
  const agreed = memory.habits.filter((h) => memory.isAgreed(h));
  memory.without((e, h) => !agreed.includes(h) && undone(e, example));
  const news = [];
  const found = study(memory, example);
  for (const habit of memory.habits.filter((h) => h.doubt && h !== found?.habit && match(h.pattern, example.words))) {
    memory.habits = memory.habits.filter((h) => h !== habit);
    news.push(`the model did it another way than I did, so "${habit.text[0]}" is no longer mine to do`);
  }
  if (!found) memory.seen.push(example);
  else if (found.habit) {
    const { habit, learned, examples } = found;
    const more = !equal(learned.steps, habit.text.slice(1));
    Object.assign(habit, { examples, text: inWords(learned), doubt: undefined, last: undefined, replay: undefined });
    if (!agreed.includes(habit)) news.push(...offer(habit));
    else if (more) news.push(`I learned from this one. From now on "${habit.text[0]}" means: ${learned.steps.join("; ")}`);
  } else {
    const { from, learned, examples } = found;
    news.push(...offer(memory.add(learned.pattern, inWords(learned), examples)));
    if (from && !agreed.includes(from)) memory.habits = memory.habits.filter((h) => h !== from);
  }
  return news;
}

// Store only the observation. A preview for an unchecked task may be shown now, but is never saved.
function stage(example, { attempt }) {
  const memory = new Memory();
  memory.pending.push({ ...example, ...attempt });
  memory.save();
  if (!attempt.checks) conclude(memory, example).forEach(note);
}

let effects, ids, request, logFile;
const offered = (tools) => {
  effects = new Map(tools.map((t) => [t.id, t.effect]));
  ids = new Map(tools.map((t) => [t.name, t.id]));
};
let turn = Promise.resolve(); // calls go one after the other while we watch

/** Does a request, or gets everything ready to learn from it. Returns the answer, or the job for the loop inside. */
async function first(job, words, log) {
  const day = today(job.instructions);
  const { text, made = [], changed } = (await quietly(() => byMyself(words, day, log))) ?? {};
  if (text) return { text };
  if (!changed) {
    let n = 0;
    const look = (path) => (effects.has("file.read") ? ask("tool", { call: `habit_look_${++n}`, tool: "file.read", args: { path } }) : { output: "", is_error: true });
    const record = new Record(words, day, effects, look, job.run);
    for (const { tool, args, ...reply } of made) record.after(tool, args, reply);
    request = record;
  }
  return { job: made.length ? { ...job, message: null, resume: { saved: [], calls: made }, story: [...job.story, { role: "model", text: "", wants: made.length, calls: made }] } : job };
}

const host = between({
  id: "loop.habit",
  hello({ habit_log, ...config }) {
    logFile = habit_log;
    return { config };
  },

  async run(job, inner) {
    offered(job.tools);
    const said = lastSaid(job);
    const answer = async (text) => (await ask("said", { text, wants: 0 }), { text });
    const [mine, verb, which] = COMMAND.exec(said.toLowerCase()) ?? [];
    const log = await quietly(() => history(job.run, logFile, conclude));
    if (!log) {
      request = null;
      if (verb === "forget") return answer(command(new Memory(), verb, which));
      const why = "I cannot verify this session in the project log.";
      if (mine) return answer(why);
      note(why + " The model will handle it.");
      return inner(job);
    }
    log.news.forEach(note);
    if (request?.id !== job.run || !["checks", "harewire"].includes(log.from)) request = null;
    if (mine) return answer(command(log.memory, verb, which));

    // Only the first request of a run is sure to stand by itself: a later one can lean on what was said before. And a letter is no chore.
    if (job.resume == null && !said.trim().includes("\n") && said.length <= 300 && (await quietly(() => atHome(job.instructions)))) {
      const done = await first(job, tidy(said), log);
      if (done.text) return answer(done.text);
      job = done.job;
    }
    const result = await inner(job);
    const example = request?.example();
    if (example) await quietly(() => stage(example, log));
    return result;
  },

  on: {
    async step(params, next) {
      const reply = await next(params);
      if (reply.tools) offered(reply.tools);
      return reply;
    },
    tool(params, next) {
      const record = request;
      if (!record) return next(params);
      const tool = ids.get(params.tool) ?? params.tool;
      const watch = async (f) => (await quietly(async () => (await f(), true))) ?? record.spoil("habit could not follow");
      const mine = turn.then(async () => {
        await watch(() => record.before(tool, params.args));
        const reply = await next(params);
        await watch(() => record.after(tool, params.args, reply));
        return reply;
      });
      turn = mine.catch(() => {});
      return mine;
    },
  },
});
