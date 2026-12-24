// Keep approvals outside the project so a copied folder cannot bring its own.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { isPattern, requestKey } from "./words.mjs";

// Only trust the store that contains this run. The loop contract has no undo or final-result message.
export function history(run, file, conclude) {
  for (const name of file ? [file] : [".harewire/runs.db", ".harewire/log.db"]) {
    if (!existsSync(name)) continue;
    using db = new DatabaseSync(name, { readOnly: true, timeout: 1000 });
    const created = db.prepare("SELECT data FROM events WHERE run=? AND kind='run.created'").get(run);
    if (!created) continue;
    const { task } = JSON.parse(created.data);
    const current = db.prepare("SELECT seq,data FROM events WHERE run=? AND kind IN ('run.started','message') ORDER BY seq DESC LIMIT 1").get(run);
    const undo = db.prepare(`SELECT DISTINCT u.run, e.kind,
        CASE e.kind WHEN 'message' THEN json_extract(e.data,'$.text') ELSE json_extract(e.data,'$.task.goal') END AS goal
      FROM events u JOIN events e ON e.run=u.run AND e.seq=json_extract(u.data,'$.request')
      WHERE u.kind IN ('undo.started','undo.finished') AND e.kind IN ('run.created','message')`).all();
    const revoked = new Set(undo.filter((e) => e.kind === "run.created").map((e) => e.run));
    // Only the first boundary after this answer counts. A later retry or chat turn cannot certify it.
    const next = db.prepare(`SELECT kind,data FROM events WHERE run=? AND seq>?
      AND kind IN ('message','run.started','run.finished') ORDER BY seq LIMIT 1`);
    const result = (e) => {
      if (!e.at || revoked.has(e.id)) return "drop";
      const end = next.get(e.id, e.at);
      if (!end) return "wait";
      const { status, checked } = JSON.parse(end.data);
      return end.kind === "run.finished" && status === "done" && checked === (e.checks ? "passed" : "no") ? "pass" : "drop";
    };
    const memory = new Memory(), news = [];
    const { pass = [], wait = [] } = Object.groupBy(memory.pending, result);
    const removed = memory.without((e) => {
      const state = result(e);
      if (state === "wait") throw new Error("The log is missing a previously confirmed result");
      return state === "drop";
    });
    // A failed replay might get no repair turn. Check it here even after a restart.
    for (const h of memory.habits) {
      if (!h.replay || h.doubt || revoked.has(h.replay.id) || result(h.replay) !== "drop") continue;
      h.doubt = true;
      const why = h.replay.id === run ? "the check failed" : "the session failed";
      news.push(`${why} after I did "${h.text[0]}", so the model does the next one, too`);
    }
    if (removed || news.length || wait.length !== memory.pending.length) memory.change(() => {
      memory.pending = wait;
      for (const example of pass) {
        const messages = conclude(memory, example);
        if (example.checks) news.push(...messages);
      }
    });
    const attempt = { id: run, at: current.seq, checks: Boolean(task.checks?.length) };
    return { memory, news, attempt, undone: new Set(undo.map((e) => requestKey(e.goal))), from: JSON.parse(current.data).from };
  }
}

const MOST = 60; // requests that are no habit yet
const LARGEST = 2_000_000; // characters of them

/** Old or new, never half: a file is written next to it and then takes its place. */
function save(file, data) {
  mkdirSync(path.dirname(file), { recursive: true });
  const fresh = `${file}.${process.pid}.new`;
  try {
    writeFileSync(fresh, JSON.stringify(data));
    renameSync(fresh, file);
  } catch (e) {
    rmSync(fresh, { force: true });
    throw e;
  }
}

const isGone = (pid) => {
  try {
    return !process.kill(pid, 0); // only asks whether it is still running
  } catch (e) {
    return e.code === "ESRCH";
  }
};
/** Clears away what one of us had half written when it was killed. */
function sweep(file) {
  try {
    for (const name of readdirSync(path.dirname(file))) {
      const [, of, pid] = /^(.*)\.(\d+)\.new$/.exec(name) ?? [];
      if (of === path.basename(file) && isGone(Number(pid))) rmSync(path.join(path.dirname(file), name), { force: true });
    }
  } catch {} // no such folder yet, or it is held by somebody. Then the next one of us does it
}

/** What is in this file, or `none`. One that makes no sense is put aside. */
function load(file, none, good) {
  let text;
  try {
    text = readFileSync(file, "utf8");
  } catch (e) {
    if (e.code === "ENOENT") return none;
    throw e;
  }
  try {
    const data = JSON.parse(text);
    if (good(data)) return data;
  } catch {}
  renameSync(file, `${file}.broken`);
  console.error(`habit: ${file} makes no sense. It is now called ${path.basename(file)}.broken, and I begin again`);
  return none;
}

const isText = (x) => typeof x === "string";
const isStep = (s) => (isText(s.tool) ? s.args !== undefined : isText(s.file) && isText(s.after) && (s.before === null || isText(s.before)));
const isExample = (e) => isText(e.id) && isText(e.words) && /^\d{4}-\d\d-\d\d$/.test(e.day) && e.steps.length > 0 && e.steps.every(isStep);
const isHabit = (h) => [h.id, h.offered, h.used].every(Number.isInteger) && isPattern(h.pattern) && h.text.length > 1 && h.text.every(isText) && h.examples.length > 1 && h.examples.every(isExample);
const isMemory = (d) => (d.pending === undefined || d.pending.every(isExample)) && d.seen.every(isExample) && d.habits.every(isHabit) && d.never.every((n) => isPattern(n.pattern) && isText(n.words));
const isAgreements = (d) => Object.values(d).every((prints) => Array.isArray(prints) && prints.every(isText));

export class Memory {
  constructor(folder = process.cwd(), home = process.env.LOCALAPPDATA ?? path.join(homedir(), ".local", "share")) {
    this.place = path.join(folder, ".harewire", "habit");
    this.file = path.join(this.place, "habits.json");
    this.outside = path.join(home, "harewire", "habit.json");
    this.folder = path.resolve(folder).toLowerCase();
    [this.file, this.outside].forEach(sweep);
    const data = load(this.file, { pending: [] }, isMemory);
    // Older versions had no run IDs. Keep a copy before retiring those unverifiable examples.
    if (!data.pending) copyFileSync(this.file, this.file + ".previous");
    Object.assign(this, { pending: [], seen: [], habits: [], never: [] }, data);
    this.agreed = new Set(this.agreements()[this.folder]);
  }

  agreements() {
    return load(this.outside, {}, isAgreements);
  }
  print({ text, examples }) {
    return createHash("sha256").update(JSON.stringify([this.folder, text, examples])).digest("hex");
  }
  isAgreed(habit) {
    return this.agreed.has(this.print(habit));
  }
  /** Those of the habits as they are now, and `more`. */
  sign(more = []) {
    const now = new Set([...this.habits.filter((h) => this.isAgreed(h)).map((h) => this.print(h)), ...more]);
    if (now.symmetricDifference(this.agreed).size === 0) return;
    const { [this.folder]: _, ...others } = this.agreements();
    const all = now.size ? { ...others, [this.folder]: [...now] } : others;
    if (Object.keys(all).length) save(this.outside, all);
    else rmSync(this.outside, { force: true });
    this.agreed = now;
  }
  agree(habit) {
    this.sign([this.print(habit)]);
    this.save();
  }
  // Keep both fingerprints valid until the project file is replaced.
  change(f) {
    const agreed = this.habits.filter((h) => this.isAgreed(h));
    f();
    this.sign([...this.agreed, ...agreed.filter((h) => this.habits.includes(h)).map((h) => this.print(h))]);
    this.save();
    this.sign();
  }

  add(pattern, text, examples) {
    const habit = { id: 1 + Math.max(0, ...this.habits.map((h) => h.id)), pattern, text, examples, offered: 0, used: 0 };
    this.habits.push(habit);
    this.seen = this.seen.filter((e) => !examples.includes(e));
    return habit;
  }
  forget(habit) {
    this.habits = this.habits.filter((h) => h !== habit);
    this.save();
    this.sign();
  }
  // Remove invalid examples. A single survivor can still form a new habit.
  without(drop) {
    let changed = false;
    const keep = (e, h) => {
      if (!drop(e, h)) return true;
      changed = true;
      return false;
    };
    this.seen = this.seen.filter((e) => keep(e));
    this.habits = this.habits.filter((h) => {
      h.examples = h.examples.filter((e) => keep(e, h));
      if (h.examples.length > 1) return true;
      this.seen.push(...h.examples);
      return false;
    });
    return changed;
  }
  save() {
    const size = (e) => JSON.stringify(e).length;
    for (const group of [this.seen, this.pending]) {
      for (let all = group.reduce((n, e) => n + size(e), 0); all > LARGEST || group.length > MOST; ) all -= size(group.shift());
    }
    if (!existsSync(this.place)) {
      mkdirSync(this.place, { recursive: true });
      writeFileSync(path.join(this.place, ".gitignore"), "*\n"); // the same as harewire's own files
    }
    save(this.file, { pending: this.pending, seen: this.seen, habits: this.habits, never: this.never });
  }
  /** Nothing of this project is left, neither here nor outside. */
  clear() {
    this.habits = [];
    this.sign();
    rmSync(this.place, { recursive: true, force: true });
    try {
      rmdirSync(path.dirname(this.place)); // goes only if it is empty
    } catch {}
  }
}
