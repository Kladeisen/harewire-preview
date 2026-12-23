// Made-up chores, to see how often habit gets one right. In each a person asks for the same kind of thing four times, a model does it the
// same way each time, and in between the person works on the files, too. What is right is known, so it can be counted.
//
//   node plugins/habit/chores.mjs 60000        plays that many in six processes, and says what became of the third and the fourth request

import { fork } from "node:child_process";
import { pathToFileURL } from "node:url";
import { choose, study, Unsure } from "./learn.mjs";

/** The same seed gives the same chore. */
function dice(seed) {
  const next = () => ((seed = (Math.imul(seed ^ (seed >>> 15), 0x2c1b3c6d) + 0x9e3779b9) >>> 0), ((seed ^ (seed >>> 13)) >>> 0) / 4294967296);
  const roll = (n) => Math.floor(next() * n);
  return { roll, one: (list) => list[roll(list.length)], chance: (p) => next() < p, some: (n, f) => Array.from({ length: n }, f) };
}

const WORDS = "milk bread eggs butter coffee oat tea apples tires winter shoes summer hats report invoice garden Oslo Bergen NASA kettle Ångström café mørk paint wall door blue small box user card login page search filter export settings".split(" ");
const NAMES = ["acme", "beta gmbh", "Gamma AS", "delta", "Nordic Foods", "omega", "Øst & Vest", "zeta labs", "Kilo", "lima"];
const MONTHS = "January February March April May June July August September October November December".split(" ");
const iso = (n) => new Date(Date.UTC(2026, 10, 2) + n * 86_400_000).toISOString().slice(0, 10);
const parts = (d) => d.split("-").map(Number);
const DATES = [(d) => d, (d) => d.split("-").reverse().join("."), (d) => `${MONTHS[parts(d)[1] - 1]} ${parts(d)[2]}, ${parts(d)[0]}`, (d) => `${parts(d)[1]}/${parts(d)[2]}/${parts(d)[0]}`];
const first = (s) => s[0].toUpperCase() + s.slice(1);
const title = (s) => s.replace(/(^| )\S/g, (c) => c.toUpperCase());
const kebab = (s) => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replace(/ø/g, "o").replace(/æ/g, "ae").match(/[a-z0-9]+/g).join("-");
const pascal = (s) => s.match(/[\p{L}\p{N}]+/gu).map(first).join("");

/**
 * Each kind returns what one chore is like: `ask()` gives what the person has in mind this time, `say(it)` the request, `work(it, day)`
 * does it right and returns the text of each file before and after, and `live()` is what happens until the next time.
 */
const KINDS = {
  /** A list in a file that gets longer: at the end, at the top, in order, in a section. */
  list(r) {
    let bullet = r.one(["- ", "* ", "- [ ] ", "+ ", ""]);
    const day = r.one(DATES), form = r.one([(v) => v, (v) => v, first]);
    const line = r.one([(v) => form(v), (v) => form(v), (v, d) => `${form(v)} (${day(d)})`, (v, d) => `${day(d)}: ${form(v)}`, (v) => `**${form(v)}**`]);
    // Nobody keeps a list in the order of 31.12.2026.
    const where = r.one(["end", "end", "top", /^x/i.test(line("x", iso(1))) ? "order" : "end", "section", "before"]);
    const name = r.one(["shopping.md", "todo.md", "notes/ideas.txt"]);
    const say = r.one([(v) => `add ${v} to ${name}`, (v) => `put ${v} on the list`, (v) => `${name}: ${v}`, (v) => `remember to buy ${v} please`]);
    const thing = () => r.one(WORDS) + r.one(["", "", ` ${r.one(WORDS)}`]);
    const items = r.some(r.one([0, 1, 3, 5]), () => bullet + line(thing(), iso(r.roll(9))));
    if (where === "order") items.sort((a, b) => a.localeCompare(b, "en"));
    const head = r.one([["# Things", ""], ["# Things"], ["Some text first.", "", "## Open", ""], []]);
    const tail = where === "section" ? ["", "## Done", "", bullet + line("old things", iso(1)), ""] : where === "before" ? ["", "That is all."] : [];
    const eol = r.one(["\n", "\n", "\n", "\r\n"]);
    let ended = r.chance(0.9);
    const text = () => {
      const all = [...head, ...items, ...tail];
      return all.join(eol) + (ended && all.length ? eol : "");
    };
    return {
      ask: () => [thing()],
      say: ([v]) => say(v),
      work([v], d) {
        const [before, it] = [text(), bullet + line(v, d)];
        const at = where === "top" ? 0 : where === "order" ? items.findIndex((x) => it.localeCompare(x.replace("[x]", "[ ]"), "en") < 0) : -1;
        items.splice(at < 0 ? items.length : at, 0, it);
        if (before === "") ended = true;
        return [{ file: name, before, after: text() }];
      },
      live() {
        if (r.chance(0.5) && items.length) items.splice(r.roll(items.length), 1);
        if (r.chance(0.3) && where !== "order") items.splice(where === "top" ? 0 : items.length, 0, bullet + line(`${r.one(WORDS)} by hand`, iso(20)));
        if (r.chance(0.1)) head.unshift("A new first line", "");
        if (r.chance(0.1) && !tail.length) tail.push("", "## Notes", "", "- see the other list");
        if (bullet === "- [ ] " && items.length && r.chance(0.4)) items.push(...items.splice(r.roll(items.length)).map((x, i) => (i ? x : x.replace("[ ]", "[x]"))));
        if (r.chance(0.05) && bullet && items.length) {
          const other = r.one(["- ", "* ", "- [ ] ", "+ "]); // from now on the list is written like this
          items.forEach((x, i) => (items[i] = other + x.slice(bullet.length)));
          bullet = other;
        }
      },
    };
  },
  /** A line for each entry, with columns. */
  table(r) {
    const sep = r.one([",", ";", "\t", " | "]), day = r.one(DATES.slice(0, 2)), order = r.one([[0, 1, 2], [0, 2, 1], [2, 1, 0]]);
    let more = "";
    const row = (n, who, d) => order.map((i) => [day(d), n, who][i]).join(sep) + more;
    const rows = [r.one(["date;minutes;customer", "when,what,who"]), ...r.some(r.roll(4), () => row(String(5 + r.roll(90)), r.one(NAMES), iso(r.roll(9))))];
    const total = r.chance(0.2), name = r.one(["hours.csv", "log/2026.csv"]);
    let sum = 100;
    const text = () => `${rows.join("\n")}${total ? `\ntotal: ${sum}` : ""}\n`;
    return {
      ask: () => [String(5 + r.roll(90)), r.one(NAMES)],
      say: ([m, who]) => `log ${m} minutes on ${who}`,
      work([m, who], d) {
        const before = text();
        rows.push(row(m, who, d));
        if (total) sum += Number(m);
        return [{ file: name, before, after: text() }];
      },
      live() {
        if (r.chance(0.3)) rows.push(row("7", "by hand", iso(21)));
        if (r.chance(0.2) && rows.length > 2) rows.splice(1, 1);
        if (r.chance(0.05) && !more) {
          more = `${sep}yes`; // a new column
          rows.forEach((x, i) => (rows[i] = x + more));
        }
      },
    };
  },
  /** A new file each time, sometimes with an index that names it. */
  make(r) {
    const spell = r.one([kebab, kebab, (v) => kebab(v).replaceAll("-", "_"), pascal, (v) => v]);
    const dated = r.one(["", "", "in the name", "in the folder"]), ending = r.one([".md", ".txt", ".html"]);
    const named = r.one([first, first, (v) => v, title]), day = r.one(DATES);
    const index = r.chance(0.5) ? ["# Posts", "", "- [First](first.md)"] : null;
    const body = r.one([
      (t, d) => `# ${t}\n\n${day(d)}\n`,
      (t, d) => `---\ntitle: ${t}\ndate: ${d}\ndraft: true\n---\n\n`,
      (t) => `<h1>${t}</h1>\n`,
      (t, d) => `# ${t}\n\nBegun on ${day(d)}. (c) ${d.slice(0, 4)}\n\n## Notes\n\n- \n`,
    ]);
    return {
      ask: () => [r.one(WORDS) + r.one(["", ` ${r.one(WORDS)}`, ` ${r.one(WORDS)}`])],
      say: ([v]) => `new post about ${v}`,
      work([v], d) {
        const name = `${dated === "in the folder" ? `${d.slice(0, 4)}/${d.slice(5, 7)}/` : ""}${dated === "in the name" ? `${d}-` : ""}${spell(v)}${ending}`;
        const made = [{ file: `posts/${name}`, before: null, after: body(named(v), d) }];
        if (!index) return made;
        const before = `${index.join("\n")}\n`;
        index.splice(2, 0, `- [${named(v)}](${name})`);
        return [...made, { file: "posts/index.md", before, after: `${index.join("\n")}\n` }];
      },
      live() {
        if (index && r.chance(0.2)) index.splice(2, 1);
        if (index && r.chance(0.1)) index.push("", "More to come.");
      },
    };
  },
  /** One word changes in the line that the request names. */
  status(r) {
    const sep = r.one([",", ";", " | "]), dated = r.chance(0.3);
    const [from, to] = r.one([["open", "paid"], ["todo", "done"], ["no", "yes"]]);
    let id = 1000 + r.roll(50);
    const row = () => [String(id++), iso(r.roll(9)), r.one(NAMES), `${10 + r.roll(900)}.${r.one(["00", "50"])}`, from];
    const rows = r.some(6 + r.roll(5), row);
    const text = () => `number${sep}date${sep}customer${sep}amount${sep}status\n${rows.map((x) => `${x.join(sep)}\n`).join("")}`;
    return {
      ask: () => [r.one(rows.filter((x) => x[4] === from))[0]],
      say: ([v]) => `mark invoice ${v} as ${to}`,
      work([v], d) {
        const before = text();
        rows.find((x) => x[0] === v)[4] = to + (dated ? ` ${d}` : "");
        return [{ file: "invoices.csv", before, after: text() }];
      },
      live() {
        rows.push(row());
        if (r.chance(0.3)) r.one(rows)[2] = `see ${rows[0][0]}`;
      },
    };
  },
  /** A thing to do is ticked off, or moves to another list. */
  tick(r) {
    const form = r.one([(v) => v, first]), move = r.chance(0.2), dated = r.chance(0.3);
    const [from, to] = r.one([["- [ ] ", "- [x] "], ["TODO ", "DONE "]]);
    const all = [...new Set(r.some(14, () => `${r.one(["call", "mail", "book", "pay", "fix"])} ${r.one(WORDS)}`))].slice(0, 9).map((what) => ({ what, line: from + form(what) }));
    const done = [`${to}old`];
    const text = () => `${["# Open", "", ...all.map((x) => x.line), "", "# Done", "", ...done].join("\n")}\n`;
    return {
      ask: () => [r.one(all.filter((x) => x.line.startsWith(from))).what],
      say: ([v]) => `tick off ${v}`,
      work([v], d) {
        const [before, it] = [text(), all.find((x) => x.what === v && x.line.startsWith(from))];
        it.line = to + form(v) + (dated ? ` (${d})` : "");
        if (move) done.push(all.splice(all.indexOf(it), 1)[0].line);
        return [{ file: "todo.md", before, after: text() }];
      },
      live() {
        const what = `write to ${r.one(NAMES)}`;
        if (r.chance(0.3)) all.push({ what, line: from + form(what) });
      },
    };
  },
  /** A version that is named, or the next one. */
  version(r) {
    let now = [1, r.roll(9), r.roll(9)], next;
    const other = now.join("."), how = r.one(["asked", "patch", "minor"]), tag = r.chance(0.5);
    const text = () => `{\n  "name": "shop",\n  "version": "${now.join(".")}",\n  "needs": "${other}"\n}\n`;
    return {
      ask() {
        next = how === "patch" || (how === "asked" && r.chance(0.6)) ? [now[0], now[1], now[2] + 1] : [now[0], now[1] + 1, 0];
        return how === "asked" ? [next.join(".")] : [];
      },
      say: ([v]) => (v ? `set the version to ${v}` : `raise the ${how} version`),
      work() {
        const before = text();
        now = next;
        const command = { tool: "shell", args: { command: `git tag v${now.join(".")}` } };
        return [{ file: "package.json", before, after: text() }, ...(tag ? [command] : [])];
      },
      live() {},
    };
  },
  /** A number that goes up or down by what the request says. */
  stock(r) {
    const sep = r.one([",", ": ", " = "]), sign = r.one([1, -1]);
    const all = WORDS.slice(0, 12).map((what) => ({ what, n: 20 + r.roll(80) }));
    const text = () => all.map(({ what, n }) => `${what}${sep}${n}\n`).join("");
    return {
      ask: () => [String(1 + r.roll(9)), r.one(all).what],
      say: ([n, what]) => (sign > 0 ? `${n} ${what} came in today` : `take ${n} ${what} from the stock`),
      work([n, what]) {
        const before = text();
        all.find((x) => x.what === what).n += sign * Number(n);
        return [{ file: "stock.txt", before, after: text() }];
      },
      live() {
        if (r.chance(0.3)) r.one(all).n++;
      },
    };
  },
  /** A line goes. */
  remove(r) {
    const bullet = r.one(["- ", "* ", ""]);
    const all = [...new Set(r.some(12, () => r.one(WORDS) + r.one(["", ` ${r.one(WORDS)}`])))];
    const text = () => `${["# List", "", ...all.map((x) => bullet + x)].join("\n")}\n`;
    return {
      ask: () => [r.one(all)],
      say: ([v]) => `take ${v} off the list`,
      work([v]) {
        const before = text();
        all.splice(all.indexOf(v), 1);
        return [{ file: "list.md", before, after: text() }];
      },
      live() {},
    };
  },
};

const same = (list) => JSON.stringify(list.map((s) => [s.tool ?? s.file, s.tool ? s.args : s.after]).sort());

/**
 * One chore, asked for four times: `[{ kind, n, how, words, … }]` for the third and the fourth. `how` it went: `right`, `wrong`, `unsure`
 * (habit gave it to the model), or `model` (there was no habit for it). With `held`, habit had it worked out, right or wrong, and still gave
 * it to the model, because a value had more words than any before.
 */
export function play(seed) {
  const r = dice(seed);
  const kind = r.one(Object.keys(KINDS));
  const chore = KINDS[kind](r);
  const [known, out] = [{ habits: [], seen: [], never: [] }, []];
  let day = r.roll(300);
  for (let n = 1; n <= 4; n++) {
    const it = chore.ask();
    const [words, today] = [chore.say(it), iso(day)];
    const steps = chore.work(it, today).filter((s) => s.tool || s.before !== s.after);
    const one = { kind, seed, n, words, how: "model", steps };
    const habit = choose(known.habits, words);
    if (habit) {
      try {
        const { files, todo } = habit.learned.begin(words, today);
        one.done = todo(new Map(files.map(({ path }) => [path, steps.find((s) => s.file === path)?.before ?? null])));
        one.how = same(one.done) === same(steps) ? "right" : "wrong";
      } catch (e) {
        if (!(e instanceof Unsure)) throw e;
        Object.assign(one, e.steps ? { how: same(e.steps) === same(steps) ? "right" : "wrong", held: true, done: e.steps } : { how: "unsure" }, { why: e.message });
      }
    }
    if (one.how !== "right" || one.held) {
      // The model does it, and habit learns from that.
      const example = { words, day: today, steps };
      const found = study(known, example);
      if (found) {
        const { learned, examples } = found;
        known.habits = [...known.habits.filter((h) => h !== found.habit && h !== found.from), { pattern: learned.pattern, learned, examples }];
        known.seen = known.seen.filter((e) => !examples.includes(e));
      } else known.seen.push(example);
    }
    if (n > 2) out.push(one);
    day += r.one([0, 0, 1, 1, 7, 30]);
    chore.live();
  }
  return out;
}

/** What became of the chores with these seeds: `{ kind: { right, unsure, model, wrong } }`, the wrong ones, and how many were `held`. */
export function count(seeds) {
  const [table, wrong] = [{}, []];
  let held = 0;
  for (const seed of seeds) {
    for (const one of play(seed)) {
      table[one.kind] ??= { right: 0, unsure: 0, model: 0, wrong: 0 };
      table[one.kind][one.how]++;
      if (one.how === "wrong") wrong.push(one);
      if (one.held) held++;
    }
  }
  return { table, wrong, held };
}

const PROCESSES = 6;
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, me, many = "60000", part] = process.argv;
  if (part) process.send(count(Array.from({ length: Math.ceil(many / PROCESSES) }, (_, i) => i * PROCESSES + Number(part))));
  else {
    const all = { table: {}, wrong: [], held: 0 };
    await Promise.all(Array.from({ length: PROCESSES }, (_, i) => new Promise((done) => {
      fork(me, [many, String(i + 1)]).on("close", done).on("message", ({ table, wrong, held }) => {
        all.held += held;
        all.wrong.push(...wrong);
        for (const [kind, row] of Object.entries(table)) for (const how in row) (all.table[kind] ??= {})[how] = (all.table[kind][how] ?? 0) + row[how];
      });
    })));
    const rows = Object.values(all.table);
    const sum = Object.fromEntries(Object.keys(rows[0]).map((how) => [how, rows.reduce((n, row) => n + row[how], 0)]));
    const total = Object.values(sum).reduce((a, b) => a + b);
    console.table({ ...Object.fromEntries(Object.entries(all.table).sort()), all: sum });
    console.log(Object.entries(sum).map(([how, n]) => `${how} ${((n / total) * 100).toFixed(2)} %`).join(", "));
    console.log(`${all.held} of them (${((all.held / total) * 100).toFixed(2)} %) were worked out and still left to the model, because a value had more words than before.`);
    for (const { kind, seed, words, steps, done } of all.wrong.sort((a, b) => a.seed - b.seed).slice(0, 3)) console.log(`\n${kind} ${seed}: ${words}\nright: ${JSON.stringify(steps.map((s) => s.after))}\nhabit: ${JSON.stringify(done.map((s) => s.after))}`);
  }
}
