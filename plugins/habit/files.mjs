// How a chore changes a file: which lines go where, which line changes, and which goes. Learned from the file before and after, however
// the model got there. If the examples allow several rules ("at the end", "below the last line like it"), all are kept and must agree.

import { diff } from "node:util";
import { beginning, read, shape, show, Unsure, write } from "./texts.mjs";

/** The examples have too little in common. */
export class NoHabit extends Unsure {}
const MOST = 8; // changes in one file

/** A file as lines. `ended`: its last line has an end, too. */
export function split(text) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  if (eol === "\r\n" && /(?<!\r)\n/.test(text)) throw new NoHabit("the file has two kinds of line ends");
  const lines = text.split(eol);
  const ended = lines.at(-1) === "";
  if (ended) lines.pop();
  return { lines, eol, ended };
}
export const join = ({ lines, eol, ended }) => lines.join(eol) + (ended && lines.length ? eol : "");

const WORDS = /\d+(?:[.\-:/]\d+)*|[\p{L}\p{N}_]+|\s+|[^\p{L}\p{N}_\s]/gu;
const words = (line) => line.match(WORDS) ?? [];

/** What differs between two lists, `[{ at, gone, put }]`, by the place in the first. */
function changes(before, after) {
  const found = [];
  let at = 0, open = null;
  for (const [side, item] of diff(after, before)) {
    if (!side) open = null;
    else if (!open) found.push((open = { at, gone: [], put: [] }));
    if (side < 0) open.gone.push(item);
    if (side > 0) open.put.push(item);
    if (side <= 0) at++;
  }
  return found;
}

/** The changed lines as single steps: lines that are new, one line that is different, or one that is gone. */
export function steps(before, after) {
  return changes(before, after).flatMap(({ at, gone, put }) => {
    if (gone.length > put.length && put.length) throw new NoHabit("several lines became fewer");
    if (!put.length) return gone.map((_, i) => ({ kind: "drop", at: at + i }));
    if (!gone.length) return [{ kind: "put", at, put }];
    // Some of the new lines are old ones with a change. They stay together, where they are most alike.
    const alike = (from) => gone.reduce((n, line, i) => n + words(line).filter((w) => /\S/.test(w) && words(put[from + i]).includes(w)).length, 0);
    const from = Array.from({ length: put.length - gone.length + 1 }, (_, i) => i).reduce((best, i) => (alike(i) > alike(best) ? i : best), 0);
    const turned = gone.map((_, i) => ({ kind: "turn", at: at + i, to: put[from + i] }));
    const added = (where, lines) => (lines.length ? [{ kind: "put", at: where, put: lines }] : []);
    return [...added(at, put.slice(0, from)), ...turned, ...added(at + gone.length, put.slice(from + gone.length))];
  });
}

const indexes = (lines, f) => lines.flatMap((line, i) => (f(line, i) ? [i] : []));

/** The rules `{ show, find(lines, context, learning) }` that find the right place, and only that one, in all examples. Null: it says nothing here. */
const fitting = (rules, cases) => rules.filter(({ find }) => cases.every((c) => {
  const found = find(c.lines, c.context, true);
  return found?.length === 1 && found[0] === c.at;
}));

/** Rules that go by the lines next to it, if those are always the same: as few as make the place clear. */
function neighbours(cases, sources, skip, like = () => false) {
  const rules = [];
  for (const [side, near] of [["below", (c, n) => c.lines.slice(Math.max(c.at - n, 0), c.at)], ["above", (c, n) => c.lines.slice(c.at + skip, c.at + skip + n)]]) {
    for (let n = 1; n <= 4; n++) {
      const texts = cases.map((c) => near(c, n));
      if (texts.some((t) => t.length < n)) break;
      const reading = read(texts.map((t) => t.join("\n")), sources);
      if (!reading) break;
      if (texts.some((t) => t.every((line) => !line.trim()))) continue;
      // Another entry of the list is no landmark, unless the request names it.
      if (texts.some((t) => t.some(like)) && !reading.some((place) => place.next.some((step) => step.source?.kind === "own"))) break;
      const find = (lines, context) => {
        const text = write(reading, context);
        return indexes(lines, (_, i) => i + n <= lines.length && lines.slice(i, i + n).join("\n") === text).map((i) => (side === "below" ? i + n : i - skip));
      };
      const name = show(reading).split("\n").find((line) => line.trim());
      const [rule] = fitting([{ show: `${side} ${quoted(name.trim())}`, find }], cases);
      if (rule) {
        rules.push(rule);
        break;
      }
    }
  }
  return rules;
}

/** A ticked entry is an entry, too. */
const unticked = (line) => line.replace(/\[x\]/i, "[ ]");
/** How an entry is written: the signs it begins with, and its columns. */
const style = (line) => [unticked(line).match(/^[^\p{L}\p{N}]*/u)[0], ...["|", ";", "\t", ","].map((sign) => line.split(sign).length - 1)];
/** What a line is made of: `2026-12-23,45,acme` is like `2026-11-02,120,beta gmbh`. */
const makeup = (line) => line.replace(/\p{L}[\p{L}\p{M}\s'’]*/gu, "a").replace(/\d+(?:\.\d+)*/g, "9");

/** Tells other entries of a list from the rest of the file, going by the new ones. */
function likeness(cases, reading) {
  const fixed = unticked(beginning(reading).split("\n")[0]);
  if (fixed.trim()) return (line = "") => unticked(line).startsWith(fixed);
  const [form, one] = [shape(reading), makeup(cases[0].put[0])];
  return (line = "") => Boolean(form?.test(line)) || makeup(line) === one;
}

/** Where new lines go: `rules`, and `check(lines, at, line)` for what no rule can know. */
function places(cases, reading, sources) {
  const like = likeness(cases, reading);

  // The list it goes into: below the same line each time, or else the first one in the file.
  const heads = cases.map(({ lines, at }) => lines.findLast((line, i) => i < at && line.trim() && !like(line) && !/^\s/.test(line)));
  const head = heads.every((h) => h !== undefined) ? read(heads, sources) : null;
  const list = (lines, context) => {
    let from = 0;
    if (head) {
      const text = write(head, context);
      const found = indexes(lines, (line) => line === text);
      if (found.length !== 1) return null;
      from = found[0] + 1;
    }
    const first = lines.findIndex((line, i) => i >= from && (head ? line.trim() : like(line)));
    if (!like(lines[first])) return lines[from] === "" ? [from + 1, from + 1] : [from, from];
    let to = first + 1;
    for (let i = to; i < lines.length && (like(lines[i]) || /^\s|^$/.test(lines[i])); i++) if (lines[i].trim()) to = i + 1;
    return [first, to];
  };
  const size = (c) => (list(c.lines, c.context) ?? [0, 0]).reduce((from, to) => to - from);
  // An example can be the first entry of a list. Only then an empty list is nothing new.
  const empty = cases.some((c) => !size(c));
  const under = head ? ` under ${quoted(show(head))}` : "";
  const lists = [["end", 1], ["top", 0]].map(([name, side]) => ({ show: `at the ${name} of the list${under}`, find: (lines, context) => {
    const range = list(lines, context);
    return range && (range[0] < range[1] || empty) ? [range[side]] : [];
  } }));
  const last = { show: "below the last line like it", find: (lines) => {
    const at = lines.findLastIndex(like) + 1;
    return at ? [at] : [];
  } };

  // In a list that is in order, the new line goes where it belongs. A single entry is always in order, so that counts only if a new one
  // went before another, or if there are more of them. Backwards only makes sense for dates and numbers.
  const order = cases.some((c) => like(c.lines[c.at])) || cases.every((c) => size(c) > 1);
  const sorted = [1, -1].flatMap((up) => [(a, b) => up * a.localeCompare(b, "en"), (a, b) => up * (a < b ? -1 : a > b ? 1 : 0)].map((by) => ({
    show: `in its place in the list${under}, which is in order`,
    find(lines, context, learning) {
      const range = list(lines, context);
      if (!range) return null;
      const [from, to] = range;
      const all = lines.slice(from, to).map(unticked);
      if (all.length < (learning || order ? 0 : 2)) return null;
      if (all.some((line, i) => (i && by(all[i - 1], line) > 0) || (up < 0 && !/^\W*\d/.test(line)))) return null;
      const line = unticked(write(reading, context).split("\n")[0]);
      const before = all.findIndex((other) => by(line, other) < 0);
      return [before < 0 ? to : from + before];
    },
  })));

  const rules = fitting([
    ...(cases.every((c) => c.put.length === 1) ? [...lists, ...sorted, last] : []),
    { show: "above the first line like it", find: (lines) => indexes(lines, like).slice(0, 1) },
    { show: "at the end", find: (lines) => [lines.length] },
    { show: "at the top", find: () => [0] },
  ], cases);
  rules.push(...neighbours(cases, sources, 0, like));
  if (!rules.length) throw new NoHabit("I cannot tell where the new lines go");
  const beside = (lines, at) => [lines[at - 1], lines[at]].filter((line) => line?.trim());
  const entry = (c) => beside(c.lines, c.at).find(like);
  const others = (c) => beside(c.lines, c.at).filter((line) => !like(line));
  // Somebody may write the list in another way now. What was always the same, in the entry next to it and in the new one, must still be.
  const near = cases.filter((c) => entry(c) !== undefined).map((c) => [entry(c), c.put[0]].map(style));
  const same = near.length ? near[0][0].map((sign, i) => (i === 0 || sign > 0) && near.every(([other, own]) => other[i] === own[i])) : [];
  const known = [...new Set(cases.flatMap(others))]; // a headline, for example
  return { rules, check: (lines, at, put) => {
    const other = entry({ lines, at });
    if (other === undefined ? near.length === cases.length : !near.length) throw new Unsure(`so far there was ${near.length ? "always" : "never"} an entry like it next to it`);
    const changed = other !== undefined && same.some((must, i) => must && style(other)[i] !== style(put)[i]);
    if (changed || (known.length < 2 && others({ lines, at }).some((line) => !known.includes(line)))) throw new Unsure("what is next to it looks different now");
  } };
}

// Prefer an exact match, then a value in context, a shared prefix or neighbours.
function picks(cases, sources) {
  const at = cases.map((c) => c.lines[c.at]);
  const reading = read(at, sources);
  if (reading) {
    const rules = fitting([{ show: `in the line ${quoted(show(reading))}`, find: (lines, context) => indexes(lines, (line) => line === write(reading, context)) }], cases);
    if (rules.length) return rules;
  }
  const edge = (text) => (text === "" ? "edge" : /[\p{L}\p{N}]/u.test(text) ? "word" : text);
  const around = (line, value, i) => [edge(line.slice(0, i).slice(-1)), edge(line.slice(i + value.length).slice(0, 1))];
  // With what stands next to it, so that 1042 in the first column is not found in a remark.
  const holds = sources.filter((s) => (s.kind === "own" || s.kind === "whole") && s.values.every((v, i) => at[i].includes(v))).flatMap((s) => {
    const sides = s.values.map((v, i) => around(at[i], v, at[i].indexOf(v)));
    const same = [0, 1].map((side) => (sides.every((x) => x[side] === sides[0][side]) ? sides[0][side] : null));
    if (same.includes("word")) return [];
    return [{ source: s, inside: (line, value) => {
      for (let i = -1; (i = line.indexOf(value, i + 1)) >= 0; ) if (around(line, value, i).every((x, side) => (same[side] === null ? x !== "word" : x === same[side]))) return true;
      return false;
    } }];
  });
  // Of the ways to write the same thing, the plainest counts.
  const shown = [...new Set(holds.map((h) => h.source.show))].map((name) => holds.filter((h) => h.source.show === name)).map((all) => all.filter((h) => h.source.rank === Math.min(...all.map((x) => x.source.rank))));
  if (shown.length) {
    const find = (lines, context) => indexes(lines, (line) => shown.every((all) => all.every(({ source, inside }) => inside(line, source.of(context) ?? "\0"))));
    const rules = fitting([{ show: `in the line with ${shown.map(([h]) => h.source.show).join(" and ")}`, find }], cases);
    if (rules.length) return rules;
  }
  const all = at.every((line) => line === at[0]);
  const same = shared(at.map(words)).join("");
  if (/[\p{L}\p{N}]/u.test(same)) {
    const rules = fitting([{ show: `in the line ${quoted(same.trim() + (all ? "" : "…"))}`, find: (lines) => indexes(lines, (line) => (all ? line === same : line.startsWith(same))) }], cases);
    if (rules.length) return rules;
  }
  // By its neighbours only if nothing the person said is in the line itself, and never to take a line out.
  const said = sources.some((s) => s.kind === "own" && s.values.some((v, i) => at[i].toLowerCase().includes(v.toLowerCase())));
  const rules = said || cases[0].kind === "drop" ? [] : neighbours(cases, sources, 1);
  if (!rules.length) throw new NoHabit("I cannot tell which line it is");
  return rules;
}

/** The one place that all rules agree on. */
function find(rules, lines, context) {
  const found = rules.map((rule) => ({ show: rule.show, at: rule.find(lines, context) })).filter((f) => f.at);
  if (!found.length) throw new Unsure(`the place ${rules[0].show} is not there`);
  const odd = found.find((f) => f.at.length !== 1);
  if (odd) throw new Unsure(`the place ${odd.show} is ${odd.at.length ? "there more than once" : "not there"}`);
  const other = found.find((f) => f.at[0] !== found[0].at[0]);
  if (other) throw new Unsure(`the examples do not say if it goes ${found[0].show} or ${other.show}`);
  return found[0].at[0];
}

/** The pieces of a line that change: `[{ from, to, put }]`. `whole`: as one piece, from the first difference to the last. */
function pieces(line, to, whole) {
  const old = words(line);
  const start = (n) => old.slice(0, n).join("").length;
  let found = changes(old, words(to)).map(({ at, gone, put }) => ({ from: start(at), to: start(at + gone.length), put: put.join("") }));
  // Words that change next to each other are one piece, or "acme gmbh" would be two and "beta" one.
  found = found.reduce((all, p) => {
    const last = all.at(-1);
    if (!last || (!whole && line.slice(last.to, p.from).trim())) return [...all, p];
    return [...all.slice(0, -1), { from: last.from, to: p.to, put: last.put + line.slice(last.to, p.from) + p.put }];
  }, []);
  return found;
}

/** How the pieces are found in another such line: by what always stands before and after them. */
function slots(cases, sources) {
  for (const whole of [false, true]) {
    const all = cases.map((c) => pieces(c.lines[c.at], c.to, whole));
    if (all.some((p) => p.length !== all[0].length)) continue;
    const found = all[0].map((_, n) => {
      const old = cases.map((c, i) => c.lines[c.at].slice(all[i][n].from, all[i][n].to));
      const [left, right] = [cases.map((c, i) => c.lines[c.at].slice(0, all[i][n].from)), cases.map((c, i) => c.lines[c.at].slice(all[i][n].to))];
      const [before, after] = [shared(left.map((t) => words(t).reverse())).reverse().join(""), shared(right.map(words)).join("")];
      const [first, last] = [left.every((t) => t === before), right.every((t) => t === after)];
      const reading = old.every(Boolean) ? read(old, sources, { around: cases.map(() => [before, after]) }) : null;
      // What was there before is not known, but it ends where the next sign of the line comes.
      const ends = [before.trimEnd().at(-1), after.trimStart()[0]].filter((c) => c && /[^\p{L}\p{N}]/u.test(c));
      const locate = (line, context) => {
        const was = reading ? write(reading, context) : old.every((o) => !o) ? "" : null;
        const found = Array.from({ length: line.length + 1 }, (_, i) => i).filter((i) => (first ? i === before.length && line.startsWith(before) : line.endsWith(before, i))).flatMap((i) => {
          const to = was !== null ? i + was.length : last ? line.length - after.length : after ? line.indexOf(after, i + 1) : -1;
          const text = to < i ? null : line.slice(i, to);
          const right = was !== null ? text === was : text && !ends.some((c) => text.includes(c));
          return right && (last ? line.slice(to) === after : line.startsWith(after, to)) ? [[i, to]] : [];
        });
        if (found.length !== 1) throw new Unsure(`the line "${line.trim().slice(0, 80)}" is not like those before`);
        return found[0];
      };
      return { locate, varies: !reading && old.some(Boolean), around: cases.map((_, i) => [left[i], right[i]]), put: all.map((p) => p[n].put) };
    });
    return found;
  }
  throw new NoHabit("the change in the line is not always the same");
}
function shared([first, ...more]) {
  const n = first.findIndex((w, i) => more.some((m) => m[i] !== w));
  return n < 0 ? first : first.slice(0, n);
}

/** The same change as `{ old, new }` for file.edit, each with just enough around it to be found. `end` is what may follow in the file. */
export function edits(before, after, end = "") {
  const now = before.split(/(?<=\n)/);
  const all = changes(now, after.split(/(?<=\n)/)).reverse();
  return all.map(({ at, gone, put }) => {
    let [from, to] = [at, at + gone.length];
    const text = () => now.slice(from, to).join("");
    const whole = now.join("") + end;
    while (!text() || whole.indexOf(text()) !== whole.lastIndexOf(text())) {
      if (from > 0) from--;
      if (to < now.length && (from === 0 || now[from].trim())) to++;
      if (from === 0 && to === now.length) break;
    }
    const old = text();
    now.splice(at, gone.length, ...put);
    return { old, new: now.slice(from, to - gone.length + put.length).join("") };
  });
}

// First locate the values that may be used across files, then learn the edits.
export function change(cases, sources) {
  const files = cases.map((c) => ({ before: split(c.before), after: split(c.after), context: c.context }));
  const all = files.map((f) => steps(f.before.lines, f.after.lines));
  if (!all[0].length || all.some((s) => s.length !== all[0].length || s.some((x, i) => x.kind !== all[0][i].kind))) throw new NoHabit("the file was changed in different ways");
  if (all[0].length > MOST) throw new NoHabit("more places were changed than a person would check");
  const ended = files.every((f) => f.after.ended === f.before.ended) ? (was) => was : () => true;

  const parts = all[0].map(({ kind }, n) => {
    const here = files.map((f, i) => ({ lines: f.before.lines, context: f.context, ...all[i][n] }));
    if (kind === "put") return { kind, here, rules: null };
    const rules = picks(here, sources);
    return { kind, here, rules, slots: kind === "turn" ? slots(here, sources) : [] };
  });

  /** What stands in the changing parts of this file now. */
  const look = (text, context) => {
    const { lines } = split(text);
    return parts.flatMap(({ rules, slots: some = [] }) => {
      if (!some.some((s) => s.varies)) return [];
      const line = lines[find(rules, lines, context)];
      return some.filter((s) => s.varies).map((s) => line.slice(...s.locate(line, context)));
    });
  };

  const learn = (more) => {
    const texts = parts.map((part) => {
      const need = (reading) => {
        if (!reading) throw new NoHabit("a part of the new text comes from somewhere I cannot see");
        return reading;
      };
      if (part.kind === "put") {
        const reading = need(read(part.here.map((c) => c.put.join("\n")), more));
        Object.assign(part, places(part.here, reading, more));
        return [reading];
      }
      return part.slots.map((slot) => (slot.put.every((p) => !p) ? null : need(read(slot.put, more, { around: slot.around }))));
    });
    const already = parts.some((p) => p.here.some((c) => p.kind === "put" && c.put.filter((l) => l.trim()).every((l) => c.lines.includes(l))));

    const apply = (text, context) => {
      const { lines, eol, ended: was } = split(text);
      const out = parts.map((part, n) => {
        const at = find(part.rules, lines, context);
        if (part.kind === "drop") return { at, gone: 1, put: [] };
        if (part.kind === "put") {
          const put = write(texts[n][0], context).split("\n");
          part.check(lines, at, put[0]);
          if (!already && put.filter((l) => l.trim()).every((l) => lines.includes(l))) throw new Unsure(`"${put.find((l) => l.trim()).trim()}" is there already`);
          return { at, gone: 0, put };
        }
        const line = part.slots.reduceRight((l, slot, i) => {
          const [from, to] = slot.locate(lines[at], context);
          return l.slice(0, from) + (texts[n][i] ? write(texts[n][i], context) : "") + l.slice(to);
        }, lines[at]);
        if (line === lines[at]) throw new Unsure(`"${line.trim()}" is there already`);
        return { at, gone: 1, put: [line] };
      });
      const taken = out.filter((o) => o.gone).map((o) => o.at);
      if (new Set(taken).size !== taken.length) throw new Unsure("two changes meet in one line");
      const result = lines.flatMap((line, i) => [...out.filter((o) => o.at === i && !o.gone).flatMap((o) => o.put), ...(taken.includes(i) ? out.find((o) => o.gone && o.at === i).put : [line])]);
      result.push(...out.filter((o) => o.at === lines.length).flatMap((o) => o.put));
      return join({ lines: result, eol, ended: ended(was) });
    };

    const say = parts.map((part, n) => {
      const where = part.rules[0].show;
      if (part.kind === "drop") return `takes out the line ${where.replace(/^in the line /, "")}`;
      if (part.kind === "put") return `puts ${quoted(show(texts[n][0]))} ${where}`;
      const old = part.slots.map((s, i) => (s.varies ? "what is there" : quoted(part.here[0].lines[part.here[0].at].slice(...s.locate(part.here[0].lines[part.here[0].at], part.here[0].context)))));
      const how = part.slots.map((_, i) => (!texts[n][i] ? `takes out ${old[i]}` : old[i] === '""' ? `adds ${quoted(show(texts[n][i]))}` : `turns ${old[i]} into ${quoted(show(texts[n][i]))}`));
      return `${where}, ${how.join(" and ")}`;
    });
    return { apply, show: say.join("; ") };
  };
  return { look, learn };
}
const quoted = JSON.stringify;
