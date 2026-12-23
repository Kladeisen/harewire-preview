// What a text is made of. The results of a chore ("- milk" and "- bread") are read as fixed parts and parts that come from the request,
// the calendar or the file. Every way to read them is kept, and a new text is only written if all of them come to the same.

/** The examples do not say what to do here. Then it is the model's turn. */
export class Unsure extends Error {}

// ---- where a part can come from ----------------------------------------------------------------

const small = (s) => s.toLowerCase();
const large = (s) => s.toUpperCase();
const first = (s) => s.replace(/^\P{L}*\p{L}/u, large);
const plain = (s) => s.replace(/æ/g, "ae").replace(/Æ/g, "Ae").replace(/ø/g, "o").replace(/Ø/g, "O").replace(/ß/g, "ss").normalize("NFD").replace(/\p{M}/gu, "");
const SPELLED = { ä: "ae", ö: "oe", ü: "ue", ø: "oe", å: "aa", Ä: "Ae", Ö: "Oe", Ü: "Ue", Ø: "Oe", Å: "Aa" };
const spelled = (s) => plain(s.normalize("NFC").replace(/[äöüøåÄÖÜØÅ]/g, (c) => SPELLED[c]));
/** The last number in it, plus one: 41, v41, 1.3.9, 0007. */
const next = (s) => (/\d/.test(s) ? s.replace(/\d+(?=\D*$)/, (n) => String(BigInt(n) + 1n).padStart(n.length, "0")) : null);
const version = (raise) => (s) => {
  const [all, before, major, minor] = /^(\D*)(\d+)\.(\d+)\.\d+$/.exec(s) ?? [];
  return all ? before + raise(Number(major), Number(minor)) : null;
};
const sum = (a, b, sign) => {
  if (![a, b].every((n) => /^\d{1,12}(?:\.\d{1,6})?$/.test(n))) return null;
  const decimals = Math.max(...[a, b].map((n) => (n.split(".")[1] ?? "").length));
  return (Number(a) + sign * Number(b)).toFixed(decimals);
};

/** How words are written as one: `winter-tires`, `Winter_Tires`, `winterTires` … The first word may differ from the others. */
const joined = [(s) => s, plain, spelled].flatMap((letters) =>
  ["-", "_", ""].flatMap((sign) =>
    [[(w) => w, (w) => w], [small, small], [large, large], [first, first], [(w) => first(small(w)), (w) => first(small(w))], [small, (w) => first(small(w))], [(w) => first(small(w)), small]].map(
      ([one, rest]) => (s) => letters(s).match(/[\p{L}\p{N}]+/gu)?.map((w, i) => (i ? rest(w) : one(w))).join(sign))));

/** Forms of something from the request, the usual ones first. If all examples began with a capital anyway, they do not say if a heading makes one. */
const FORMS = [
  [(s) => s, first, (s) => s.replace(/(?<=^|\s)\S+/g, first)],
  [small, large],
  joined,
];

/** With the way to write a date in them. */
const LANGUAGES = {
  en: ["M D, Y", "D M Y"], de: ["D. M Y"], nb: ["D. M Y"], da: ["D. M Y"], fi: ["D. M Y"], sv: ["D M Y"], nl: ["D M Y"], fr: ["D M Y"], it: ["D M Y"], pl: ["D M Y"],
  es: ["D de M de Y", "D M Y"], pt: ["D de M de Y", "D M Y"],
};
const formats = new Map();
/** The names a day and its month have in some language, as they stand in a date. */
function called(day, language, length) {
  const key = `${language} ${length}`;
  if (!formats.has(key)) formats.set(key, new Intl.DateTimeFormat(language, { weekday: length, day: "numeric", month: length, year: "numeric", timeZone: "UTC" }));
  const parts = Object.fromEntries(formats.get(key).formatToParts(new Date(`${day}T00:00:00Z`)).map((p) => [p.type, p.value]));
  return [parts.weekday, parts.month].map((name) => (/\p{L}/u.test(name) ? [name, name.replace(/\.$/, ""), first(name)] : ["", "", ""]));
}
const written = new Map();
/**
 * All ways to write a day, `[kind, text, language]`, each at the same place in the list for every day. Treat `whole` dates and ISO weeks as units.
 * Otherwise a fixed calendar year and a separate W50 can compete with the week year.
 */
function dates(day) {
  if (written.has(day)) return written.get(day);
  const [y, m, d] = day.split("-");
  const { yearOfWeek, weekOfYear } = Temporal.PlainDate.from(day);
  const [M, D, W] = [String(Number(m)), String(Number(d)), String(weekOfYear)];
  const as = (kind, ...texts) => texts.map((text) => [kind, text]);
  const all = [
    ...as("whole", day, `${yearOfWeek}-W${W.padStart(2, "0")}`, `${d}.${m}.${y}`, `${D}.${M}.${y}`, `${m}/${d}/${y}`, `${M}/${D}/${y}`, `${d}/${m}/${y}`, `${D}/${M}/${y}`, `${d}-${m}-${y}`, `${y}/${m}/${d}`, `${y}_${m}_${d}`, `${y}${m}${d}`, `${d}.${m}.${y.slice(2)}`),
    ...as("part", y, `${y}-${m}`, `${y}/${m}`, `${y}\\${m}`, `${y}_${m}`, `${y}${m}`, `${m}-${d}`, `${d}.${m}.`),
    // By itself a week is only a number, so the word goes with it.
    ..."Week week W KW Woche Uke uke Uge uge Vecka vecka Semaine semaine Semana semana".split(" ").flatMap((word) => as("part", `${word} ${W}`, `${word}${W}`)),
    ...as("number", m, M, d, D),
  ];
  for (const [language, orders] of Object.entries(LANGUAGES)) {
    for (const length of ["long", "short"]) {
      const [weekdays, months] = called(day, language, length);
      for (const month of months.slice(0, 2)) for (const order of orders) all.push(["whole", month && order.replace(/[DMY]/g, (c) => ({ D, M: month, Y: y })[c]), language]);
      for (const name of [...weekdays, ...months]) all.push(["part", name, language]);
    }
  }
  written.set(day, all);
  return all;
}

/**
 * Everything a part could come from. A context is what is known in one case: `{ values, day, was }`, the blanks of the request, the date,
 * and what stood in the file where something is replaced. `contexts` are those of the examples.
 */
export function sources(contexts) {
  const all = [];
  const add = (kind, show, rank, of, language) => all.push({ kind, show, rank, of, language, values: contexts.map(of) });
  const [{ values, was = {} }] = contexts;
  for (const b of values.keys()) FORMS.forEach((forms, rank) => forms.forEach((form) => add("own", `[${values.length > 1 ? b + 1 : "…"}]`, rank, (c) => form(c.values[b]))));
  for (const k of Object.keys(was)) {
    [(s) => s, next, version((x, y) => `${x}.${y + 1}.0`), version((x) => `${x + 1}.0.0`)].forEach((form, i) => add("was", i ? "[the next one]" : "[what it was]", 0, (c) => form(c.was[k])));
    for (const b of values.keys()) for (const sign of [1, -1]) add("was", `[what it was ${sign < 0 ? "-" : "+"} ${values.length > 1 ? b + 1 : "…"}]`, 0, (c) => sum(c.was[k], c.values[b], sign));
  }
  dates(contexts[0].day).forEach(([kind, , language], i) => add(kind, kind === "whole" ? "[date]" : "[part of the date]", 0, (c) => dates(c.day)[i][1], language));
  return all.filter((s) => s.values.every(Boolean));
}

// ---- reading -----------------------------------------------------------------------------------

/** Text that stands on its own, such as an entry in a list. In `a/tires.md` it does not: there it is a part of a name. */
const alone = (before, after) => /^$|[\s>*,;|([]$/.test(before) && /^(?:$|[\s<*,;|)\]!?:]|\.(?:\s|$))/.test(after);
const digits = (a, b) => /\d\d/.test(a + b);
const letters = (a, b) => /\p{L}\p{L}/u.test(a + b);
/** Whether both sides of a text at this place hold against `f`: `4` is no part of `43`. */
const cut = (f) => (before, after, text) => !f(before.slice(-1), text[0]) && !f(text.at(-1), after[0] ?? "");

/**
 * Every way to read these texts as the same fixed parts and sources: the places one can be at in all of them at once, in order, each with
 * the steps that lead on. Null if there is no way. `name`: this is the name of a file. `around`: what stands before and after each text.
 */
export function read(texts, all, options = {}) {
  const weak = (s) => s.kind === "was" || (s.kind === "number" && !options.name);
  // Small numbers fit by accident. They only count if what the person said, and the date, are not enough.
  return ways(texts, all.filter((s) => !weak(s)), options) ?? ways(texts, all, options);
}

function ways(texts, all, { around = [] }) {
  const near = all.filter((s) => s.values.every((v, i) => texts[i].includes(v)));
  const begins = new Set();
  for (const { values: [v] } of near) for (let i = -1; (i = texts[0].indexOf(v, i + 1)) >= 0; ) begins.add(i);

  const places = new Map();
  const place = (at) => {
    const key = at.join();
    if (!places.has(key)) places.set(key, { at, next: [], far: at.reduce((a, b) => a + b) });
    return places.get(key);
  };

  /** The sources that can stand here, and whether a fixed part can too. */
  const here = (at) => {
    const found = near.filter((s) => s.values.every((v, i) => texts[i].startsWith(v, at[i])));
    if (!found.length) return [found, true];
    const before = (i) => (at[i] ? texts[i][at[i] - 1] : (around[i]?.[0] ?? "").slice(-1));
    const after = (s, i) => (texts[i].slice(at[i] + s.values[i].length) + (around[i]?.[1] ?? "")).slice(0, 2);
    const every = (s, f) => texts.every((_, i) => f(before(i), after(s, i), s.values[i], i));
    // What a person wrote is taken as it is, if it stands on its own. As a part of a name, every spelling is possible.
    const own = found.filter((s) => (s.kind === "own" || s.kind === "was") && every(s, cut(digits)));
    const free = own.filter((s) => every(s, alone));
    const least = Math.min(...free.map((s) => s.rank));
    // A date is not a piece of a longer number or word.
    const calendar = found.filter((s) => /whole|part|number/.test(s.kind) && every(s, cut(digits)) && every(s, cut(letters)));
    const whole = calendar.filter((s) => s.kind === "whole");
    // Today's date in a result is no accident, and neither is the name of the day next to it.
    const line = (i) => texts[i].slice(texts[i].lastIndexOf("\n", at[i] - 1) + 1).split("\n", 1)[0];
    const sure = whole.length || (calendar.some((s) => s.language) && all.some((s) => s.kind === "whole" && s.values.every((v, i) => line(i).includes(v))));
    return [[...own.filter((s) => !free.includes(s) || s.rank === least), ...(whole.length ? whole : calendar)], !sure];
  };

  const queue = [place(texts.map(() => 0))];
  const seen = new Set(queue);
  for (const from of queue) {
    if (queue.length > 20_000) return null;
    const { at, next } = from;
    const [some, fixed] = here(at);
    for (const source of some) next.push({ source, to: place(at.map((p, i) => p + source.values[i].length)) });
    let n = 0;
    while (fixed && at[0] + n < texts[0].length && texts.every((t, i) => t[at[i] + n] === texts[0][at[0] + n]) && (!n || !begins.has(at[0] + n))) n++;
    if (n) next.push({ text: texts[0].slice(at[0], at[0] + n), to: place(at.map((p) => p + n)) });
    for (const { to } of next) if (!seen.has(to)) queue.push(to) && seen.add(to);
  }

  const end = places.get(texts.map((t) => t.length).join());
  const inOrder = [...places.values()].sort((a, b) => a.far - b.far);
  for (const p of inOrder.toReversed()) {
    p.next = p.next.filter((step) => step.to.leads);
    p.leads = p === end || p.next.length > 0;
  }
  return queue[0].leads ? inOrder.filter((p) => p.leads) : null;
}

/** The text for a new case. `look(piece, source, before)` sees each part that is not fixed. */
export function write(reading, context, look) {
  const at = new Map([[reading[0], 0]]);
  const said = new Map(); // from where on: what
  let out = "";
  for (const place of reading) {
    const from = at.get(place);
    for (const { source, text, to } of place.next) {
      const piece = text ?? source.of(context);
      if (!piece) throw new Unsure("a part of it cannot be worked out");
      if (source) look?.(piece, source, out.slice(0, from));
      const end = from + piece.length;
      if (end > out.length && piece.startsWith(out.slice(from))) out += piece.slice(out.length - from);
      if (out.slice(from, end) !== piece || (at.get(to) ?? end) !== end) throw new Unsure(`the examples do not say if it is "${said.get(from) ?? out.slice(from, end)}" or "${piece}"`);
      if (!said.has(from)) said.set(from, piece);
      at.set(to, end);
    }
  }
  return out;
}

/** What it always begins with. */
export function beginning(reading) {
  let text = "";
  for (let [place] = reading; place.next.length === 1 && place.next[0].text; place = place.next[0].to) text += place.next[0].text;
  return text;
}

/** The most likely of all ways to read it. */
function likely(reading) {
  const order = ["whole", "own", "was", undefined, "part", "number"];
  const steps = [];
  for (let [place] = reading; place.next.length; place = steps.at(-1).to) steps.push(place.next.toSorted((a, b) => order.indexOf(a.source?.kind) - order.indexOf(b.source?.kind))[0]);
  return steps;
}

/** For a person: `- […]`, `[date],[1],[2]`. */
export const show = (reading) => likely(reading).map((step) => step.text ?? step.source.show).join("");

/** What the first line of other texts of this kind looks like, as an expression. Null if nothing in it is fixed. */
export function shape(reading) {
  const steps = likely(reading);
  if (!steps.some((s) => s.text?.trim() || s.source?.kind === "whole")) return null;
  const parts = steps.map(({ text, source }) => {
    if (text) return RegExp.escape(text);
    if (source.kind === "own" || source.kind === "was") return ".+";
    return source.values[0].replace(/\d+|\p{L}+|[^\d\p{L}]/gu, (c) => (/\d/.test(c) ? "\\d+" : /\p{L}/u.test(c) ? "\\p{L}+" : RegExp.escape(c)));
  });
  return new RegExp(`^${parts.join("").split("\\n")[0]}$`, "u");
}
