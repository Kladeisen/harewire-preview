// From two examples of a chore to a habit, and from a habit to what has to be done this time.

import { change, edits, NoHabit } from "./files.mjs";
import { read, show, sources, Unsure, write } from "./texts.mjs";
import { isBlank, isPassing, match, patterns, show as called, strange } from "./words.mjs";

export { NoHabit, Unsure };

/** Something from a request may be a word in a command, and never more than that. */
function plain(piece, { kind }, before) {
  if (kind !== "own") return;
  const quoted = before.split('"').length % 2 === 0;
  if (/["%!\r\n]/.test(piece) || (!quoted && /[&|<>^()\s,;=]/.test(piece)) || (/^[-/]/.test(piece) && /(?:^|[\s"])$/.test(before))) throw new Unsure(`"${piece}" could mean something else in a command`);
}
/** Digits that cmd.exe takes for the number of an output: `echo a,45>>b.csv` writes 45 to the file, `echo a,5>>b.csv` writes nothing there. */
const outputs = (command) => String(command.match(/(?<![^\s(),;="&|<>])\d(?=[<>])/g));
function runnable(command, like) {
  if (outputs(command) !== outputs(like)) throw new Unsure("a digit by itself before an arrow means something else in a command");
  return command;
}

/** The arguments of a call, whatever their shape, as a function of the case. */
function argument(values, all, key) {
  const [one] = values;
  if (typeof one !== "string" && values.every((v) => v === one)) return { of: () => one, show: one };
  const number = typeof one === "number";
  if ((number || typeof one === "string") && values.every((v) => typeof v === typeof one)) {
    const reading = read(values.map(String), all);
    if (!reading) throw new NoHabit("a part of a command comes from somewhere I cannot see");
    const of = (c) => {
      if (!number && key === "command") return runnable(write(reading, c, plain), one);
      const value = write(reading, c);
      return number ? Number(value) : value;
    };
    return { of, show: show(reading) };
  }
  const keys = (v) => (v && typeof v === "object" ? `${Array.isArray(v)} ${Object.keys(v)}` : null);
  if (!keys(one) || values.some((v) => keys(v) !== keys(one))) throw new NoHabit("the calls were made in different ways");
  const inside = Object.keys(one).map((k) => [k, argument(values.map((v) => v[k]), all, k)]);
  const build = (f) => (Array.isArray(one) ? inside.map(([, a]) => f(a)) : Object.fromEntries(inside.map(([k, a]) => [k, f(a)])));
  return { of: (c) => build((a) => a.of(c)), show: build((a) => a.show) };
}

/** The steps of all examples side by side: `[[step of the first, step of the second], …]`. The order of files between two calls does not matter. */
function aligned(examples, contexts) {
  const files = examples.map((e) => e.steps.flatMap((s, i) => (s.file === undefined ? [] : [{ ...s, after_calls: e.steps.slice(0, i).filter((x) => x.tool).length }])));
  const calls = examples.map((e) => e.steps.filter((s) => s.tool));
  if (calls.some((c) => c.length !== calls[0].length || c.some((s, i) => s.tool !== calls[0][i].tool))) throw new NoHabit("it was done with different commands");
  if (files.some((f) => f.length !== files[0].length)) throw new NoHabit("not the same files were changed");
  let call = 0;
  return examples[0].steps.map((one) => {
    if (one.tool) {
      const n = call++;
      return calls.map((c) => c[n]);
    }
    return [one, ...files.slice(1).map((others, i) => {
      const other = others.find((o) => o.after_calls === call && (o.before === null) === (one.before === null)
        && read([one.file, o.file], sources([contexts[0], contexts[i + 1]]), { name: true }));
      if (!other) throw new NoHabit("I cannot tell which files belong together");
      return other;
    })];
  });
}

// Learn only if one pattern reproduces all examples.
export function learn(examples, required = true) {
  let why = "the requests have too little in common";
  for (const pattern of patterns(examples.map((e) => e.words))) {
    const blanks = examples.map((e) => match(pattern, e.words)?.map((b) => b.value));
    if (!blanks.every(Boolean)) continue;
    try {
      return habit(pattern, blanks, examples);
    } catch (e) {
      if (!(e instanceof Unsure)) throw e;
      why = e.message;
    }
  }
  if (required) throw new NoHabit(why);
  return null;
}

function habit(pattern, blanks, examples) {
  const contexts = examples.map((e, i) => ({ values: blanks[i], day: e.day, was: [] }));
  const rows = aligned(examples, contexts);
  // First where, and from that what stands there now. That can be a part of the new texts too, also in another file.
  const known = sources(contexts);
  const changes = rows.map((row) => (row[0].before == null ? null : change(row.map((s, i) => ({ before: s.before, after: s.after, context: contexts[i] })), known)));
  contexts.forEach((c, i) => (c.was = changes.flatMap((x, n) => x?.look(rows[n][i].before, c) ?? [])));
  const all = sources(contexts);

  const steps = rows.map((row, n) => {
    if (row[0].tool) {
      const args = argument(row.map((s) => s.args), all);
      return { tool: row[0].tool, args: args.of, show: row[0].tool === "shell" && typeof args.show.command === "string" && Object.keys(args.show).length === 1 ? `runs \`${args.show.command}\`` : `calls ${row[0].tool} with ${JSON.stringify(args.show)}` };
    }
    const path = read(row.map((s) => s.file), known, { name: true });
    if (!path) throw new NoHabit("I cannot tell which file it is");
    if (changes[n]) {
      const { apply, show: how } = changes[n].learn(all);
      return { path, look: changes[n].look, apply, show: `${show(path)}: ${how}` };
    }
    const text = read(row.map((s) => s.after), all);
    if (!text) throw new NoHabit("a part of the new file comes from somewhere I cannot see");
    return { path, make: (context) => write(text, context), show: `${show(path)}: creates a file containing ${JSON.stringify(show(text))}` };
  });

  if (steps.some((s) => isPassing(pattern, s.show))) throw new NoHabit("a date in it may be another day next time");

  /** For these values: the `files` to look at, `fresh` if there must be none yet, and `todo` with what is in them, by path, null for none. */
  const work = (values, day) => {
    const context = { values, day, was: [] };
    const paths = steps.map((s) => s.path && write(s.path, context));
    const named = paths.filter(Boolean).map((p) => p.toLowerCase());
    if (new Set(named).size !== named.length) throw new Unsure("two of the files are the same one this time");
    const todo = (contents) => {
      steps.forEach((s, i) => {
        const there = s.path && contents.get(paths[i]) !== null;
        if (s.look && !there) throw new Unsure(`there is no ${paths[i]}`);
        if (s.make && there) throw new Unsure(`${paths[i]} is there already`);
      });
      context.was = steps.flatMap((s, i) => s.look?.(contents.get(paths[i]), context) ?? []);
      return steps.map((s, i) => {
        if (s.tool) return { tool: s.tool, args: s.args(context) };
        const before = contents.get(paths[i]);
        return { file: paths[i], before, after: s.make ? s.make(context) : s.apply(before, context) };
      });
    };
    return { files: steps.flatMap((s, i) => (s.path ? [{ path: paths[i], fresh: Boolean(s.make) }] : [])), todo };
  };

  // What it cannot do again byte for byte, it has not understood. And everything the person said must matter.
  const told = (list) => JSON.stringify(list.map((s) => (s.tool ? [s.tool, s.args] : [s.file, s.after])));
  examples.forEach((e, i) => {
    const contents = (files) => new Map(rows.filter((r) => !r[0].tool).map((r, n) => [files[n].path, r[i].before]));
    const { files, todo } = work(blanks[i], e.day);
    const done = told(todo(contents(files)));
    if (done !== told(rows.map((r) => r[i]))) throw new NoHabit("I cannot do the examples again the way they were done");
    for (const b of blanks[i].keys()) {
      try {
        const other = work(blanks[i].with(b, `7${blanks[i][b]}`), e.day);
        if (told(other.todo(contents(other.files))) !== done) continue;
      } catch (error) {
        if (error instanceof Unsure) continue;
        throw error;
      }
      throw new NoHabit(`"${blanks[i][b]}" makes no difference to what was done`);
    }
  });

  return {
    pattern,
    words: called(pattern, examples.at(-1).words),
    steps: steps.map((s) => s.show),
    fits: (request) => match(pattern, request) !== null,
    /** `{ files, todo }` for this request, see above. `todo` gives the steps in the form of an example. */
    begin(request, day) {
      const values = match(pattern, request).map((b) => b.value);
      const check = (known, more) => values.forEach((value, i) => {
        const why = strange(value, blanks.map((b) => b[i]), known(value));
        if (why) throw Object.assign(new Unsure(why), more);
      });
      check(() => true);
      const { files, todo } = work(values, day);
      return {
        files,
        // More words than before are a name if they stand in a file: "tick off oat milk". If not, they may be a remark: "acme overtime".
        todo(contents) {
          const steps = todo(contents);
          const there = (value) => new RegExp(`(?<![\\p{L}\\p{N}])${RegExp.escape(value)}(?![\\p{L}\\p{N}])`, "iu");
          check((value) => [...contents.values()].some((text) => there(value).test(text ?? "")), { steps });
          return steps;
        },
      };
    },
  };
}

export const understood = (examples) => learn(examples, false);

/** Of these habits the one for this request: with the most words that are the same each time. Null if that is not clear. */
export function choose(habits, words) {
  const same = ({ pattern }) => pattern.filter((word) => !isBlank(word)).length;
  const [best, other] = habits.filter((h) => match(h.pattern, words)).sort((a, b) => same(b) - same(a));
  return best && (!other || same(best) > same(other)) ? best : null;
}

const EXAMPLES = 6; // are enough for a habit
// Try existing habits first. A broader trigger needs its own offer.
export function study({ habits, seen, never }, example) {
  const ways = [
    ...[...habits.filter((h) => match(h.pattern, example.words)), ...habits.filter((h) => !match(h.pattern, example.words) && !h.doubt)].map((h) => [[...h.examples.slice(1 - EXAMPLES), example], h]),
    ...seen.toReversed().map((older) => [[older, example]]),
  ];
  for (const [examples, known] of ways) {
    const learned = understood(examples);
    if (!learned || never.some((n) => String(n.pattern) === String(learned.pattern))) continue;
    return { learned, examples, [String(learned.pattern) === String(known?.pattern) ? "habit" : "from"]: known };
  }
  return null;
}

/**
 * The calls that do a step. A file is changed where it changes, so that a person who is asked sees only that. `open` if it is not known whether
 * the last line has an end: then no change may rest on it.
 */
export function calls(step, tools, open = false) {
  if (step.tool) return [step];
  const { file: path, before, after } = step;
  const end = (open && /\r?\n$/.exec(before ?? "")?.[0]) || "";
  const [from, to] = [before, after].map((text) => (end && text.endsWith(end) ? text.slice(0, -end.length) : text));
  if (from && tools.has("file.edit")) return edits(from, to, end).map((e) => ({ tool: "file.edit", args: { path, ...e } }));
  return [{ tool: "file.write", args: { path, content: after } }];
}
