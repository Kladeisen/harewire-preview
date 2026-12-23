// Keeps a stand-in for each private text: `EMAIL_1` for a mail address, `NAME_2` for a name. The same text always gets the same
// stand-in, and putting the text back gives every letter back.

import { BESIDE, KINDS, LOST, nameIn, Names, people, readings, shapes, swap } from "./find.mjs";
import { keys, strong } from "./keys.mjs";

const LETTER = /[A-Za-z0-9]/;
/** Behind one of these a word begins, though it ends in a letter: `\n`, `\u003c`, `%20`. */
const ESCAPE = "\\\\(?:[nrt]|u[\\da-fA-F]{4})|%[\\da-fA-F]{2}";
const AFTER_ESCAPE = new RegExp(`(?:${ESCAPE})$`);

/** `Bj├╕rn`, `BjÃ¸rn`, `Bj++rn`: what a `>` or `Set-Content` in PowerShell makes of Bjørn. Such a name is found nowhere. */
const SPOILT = /[\x01-\x08\x0E-\x1F\uFFFD\u2500-\u259F]|Ã[\u0080-\u00BF\u0152-\u2122]|\+[+\u0080-\uFFFF]/;

/** The settings under `config.mask`, checked. `read(file)` gives the text of the words file. */
export function settings({ words = [], words_file, patterns = {}, keep = [], off = [], ...rest } = {}, read) {
  const odd = Object.keys(rest)[0];
  if (odd) throw new Error(`mask has no setting \`${odd}\`. There are words, words_file, patterns, keep and off`);
  const texts = (value, name) => {
    if (!Array.isArray(value) || value.some((v) => typeof v !== "string" || !v.trim())) throw new Error(`\`${name}\` must be a list of texts, such as ["Kari Nordmann"]`);
    return value.map((v) => v.trim());
  };
  let all = texts(words, "words");
  if (words_file !== undefined) {
    if (typeof words_file !== "string") throw new Error("`words_file` must be the path of a text file with a name on each line");
    let text;
    try {
      text = read(words_file);
    } catch (e) {
      throw new Error(`cannot read the names in ${words_file}: ${e.message}`);
    }
    const lines = text.split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
    const spoilt = lines.find((l) => SPOILT.test(l));
    if (spoilt) throw new Error(`letters were lost when ${words_file} was written: ${spoilt}. Delete it and let mask write it: node mask.mjs names customers.csv --to ${words_file}`);
    all = [...all, ...lines];
  }
  const short = all.find((w) => (w.match(/[\p{L}\p{N}]/gu) ?? []).length < 2);
  if (short) throw new Error(`"${short}" is too short to look for`);
  const own = Object.entries(patterns).map(([kind, source]) => {
    if (!/^[A-Z]{2,12}$/.test(kind) || kind === "TEXT") throw new Error(`\`${kind}\` cannot be a kind. Use 2 to 12 capital letters, such as CUSTOMER`);
    if (typeof source !== "string") throw new Error(`the pattern for ${kind} must be a text, such as 'K-\\d{6}'`);
    let expression;
    try {
      expression = new RegExp(source, source.includes("\\p{") ? "gu" : "g");
    } catch (e) {
      throw new Error(`the pattern for ${kind} does not work: ${e.message}`);
    }
    if (new RegExp(expression.source, expression.flags).test("")) throw new Error(`the pattern for ${kind} also fits nothing at all`);
    return [kind, expression];
  });
  const unknown = texts(off, "off").find((k) => !KINDS.includes(k));
  if (unknown) throw new Error(`there is no kind \`${unknown}\` to switch off. There are ${KINDS.join(", ")}`);
  return { words: all, own, keep: texts(keep, "keep").map((k) => k.toLowerCase()), off };
}

export class Vault {
  byText = new Map();
  byLabel = new Map();
  /** Every `[label, text]`, in the order they were found. */
  found = [];
  numbers = new Map(); // kind → the last number
  alike = new Map(); // Kari Nordmann, KARI NORDMANN, "Nordmann, Kari": one number, and a letter for each spelling
  secrets = new Set();
  names = new Names();
  /** Every text that went to the model, to see later what was in it. */
  given = new Set();

  constructor({ words = [], own = [], keep = [], off = [] } = {}) {
    Object.assign(this, { own, keep, off });
    for (const w of words) this.names.add(w, /^"?\p{Lu}[\p{L}\p{N}]*"?$/u.test(w), !w.startsWith('"')); // "Blue Heron" in quotes counts only as a whole
    const kinds = [...new Set([...KINDS, "TEXT", ...own.map(([kind]) => kind)])].join("|");
    // Not in the middle of a word. The `\` is there because models write NAME\_1 in Markdown.
    this.label = new RegExp(`(?:(?<![A-Za-z0-9])|(?<=${ESCAPE}))(?:${kinds})\\\\?_\\d+[A-Z]?(?![A-Z0-9])`, "g");
  }

  /** Take over what an earlier process found. */
  learn(pairs) {
    for (const [label, text] of pairs) if (!this.byLabel.has(label)) this.keepPair(label, text);
  }
  keepPair(label, text) {
    const [, kind, n] = /^([A-Z]+)_(\d+)/.exec(label);
    this.numbers.set(kind, Math.max(this.numbers.get(kind) ?? 0, Number(n)));
    const same = this.same(kind, text);
    this.alike.set(same, { n: Number(n), spellings: (this.alike.get(same)?.spellings ?? 0) + 1 });
    if (!this.byText.has(text)) this.byText.set(text, label);
    this.byLabel.set(label, text);
    this.found.push([label, text]);
    if (kind === "SECRET" && strong(text)) this.secrets.add(text);
    this.teach(kind, text);
  }
  /** A full name that was found next to an address, or in one, is known from then on. */
  teach(kind, text) {
    if (kind === "EMAIL") this.names.add(nameIn(text), true, true);
    if (kind === "NAME" && / /.test(text)) this.names.add(text, true);
  }
  same(kind, text) {
    return `${kind} ${(kind === "NAME" ? this.names.whose(text) : text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "")) || text}`;
  }

  labelFor(kind, text) {
    const known = this.byText.get(text);
    if (known) return known;
    const { n, spellings } = this.alike.get(this.same(kind, text)) ?? { spellings: 0 };
    const label = spellings && spellings < 26 ? `${kind}_${n}${String.fromCharCode(65 + spellings)}` : `${kind}_${(this.numbers.get(kind) ?? 0) + 1}`;
    this.keepPair(label, text);
    return label;
  }

  /** What is private in a text, as `{ kind, from, to, right }`. In `right`, a name has the letters that Windows spoilt. */
  look(text, ours) {
    let hits = [];
    const free = []; // what is fine to send, also if there is something else in it
    const mended = new Map(); // where a word with spoilt letters begins → `[from, to, word]`
    const hit = (kind, from, to, right = text.slice(from, to)) => {
      const real = right.toLowerCase();
      if (this.keep.some((k) => real === k || (k.startsWith("@") && real.endsWith(k)))) return void free.push([from, to]);
      // Only whole words, or the stand-in would melt into the rest of the word and could not be found again.
      while (from > 0 && LETTER.test(text[from - 1]) && !AFTER_ESCAPE.test(text.slice(Math.max(0, from - 6), from))) from--;
      while (to < text.length && (kind === "NAME" ? /[A-Z0-9]/ : LETTER).test(text[to])) to++;
      hits.push({ kind, from, to });
      return true;
    };
    // What gave itself away once is known everywhere, also in the text before it.
    const secrets = new Set(this.secrets);
    for (const [from, to] of this.off.includes("SECRET") ? [] : keys(text)) if (hit("SECRET", from, to) && strong(text.slice(from, to))) secrets.add(text.slice(from, to));
    for (const secret of secrets) for (let at = -1; (at = text.indexOf(secret, at + 1)) >= 0; ) hit("SECRET", at, at + secret.length);
    for (const [reading, at] of readings(text)) {
      const mails = [];
      for (const [kind, from, to] of shapes(reading, this)) {
        if (!hit(kind, at(from), at(to))) continue;
        this.teach(kind, reading.slice(from, to));
        if (BESIDE.includes(kind)) mails.push([from, to]);
      }
      if (this.off.includes("NAME")) continue;
      for (const { from, to, name, sure } of people(reading, mails.sort((a, b) => a[0] - b[0]))) if (name && hit("NAME", at(from), at(to))) this.names.add(name, true, sure);
      for (const [from, to] of this.names.find(reading)) hit("NAME", at(from), at(to));
      const spoilt = this.names.spoiltIn(reading);
      if (!spoilt.length) continue;
      const [right, was] = swap(reading, spoilt), words = new Map(spoilt.map((s) => [s[0], s]));
      for (const [from, to] of this.names.find(right)) {
        const seen = reading.slice(was(from), was(to)), name = right.slice(from, to);
        if ((seen !== name && /^[ -~]{1,3}$/.test(seen)) || !hit("NAME", at(was(from)), at(was(to)), name)) continue; // `BA,` alone need not be Bø
        for (let i = from; i < to; i++) {
          const [a, b, word] = words.get(was(i)) ?? [];
          if (word && !LOST.test(reading.slice(a, b))) mended.set(at(a), [at(a), at(b), word]);
        }
      }
    }
    for (const m of text.matchAll(this.label)) {
      if (!(ours && this.byLabel.has(m[0]) && m[0].startsWith("SECRET"))) hit("TEXT", m.index, m.index + m[0].length);
    }
    hits = hits.filter((h) => !free.some(([from, to]) => h.from >= from && h.to <= to)).sort((a, b) => a.from - b.from || b.to - a.to);
    // Finds that overlap or touch get one stand-in together. If one of them is a key, all of it is.
    const whole = [];
    for (const h of hits) {
      const last = whole.at(-1);
      if (!last || h.from > last.to) {
        whole.push({ ...h, longest: h.to - h.from });
        continue;
      }
      if (h.kind === "SECRET" || (last.kind !== "SECRET" && h.to - h.from > last.longest)) [last.kind, last.longest] = [h.kind, h.to - h.from];
      last.to = Math.max(last.to, h.to);
    }
    const words = [...mended.values()].sort((a, b) => a[0] - b[0]);
    let next = 0;
    return whole.map(({ kind, from, to }) => {
      const its = [];
      for (; words[next]?.[0] < to; next++) if (words[next][0] >= from) its.push([words[next][0] - from, words[next][1] - from, words[next][2]]);
      return { kind, from, to, right: kind === "NAME" ? this.names.whole(swap(text.slice(from, to), its)[0]) : text.slice(from, to) };
    });
  }

  /** The text as the model gets it. `ours`: it was written by the model or to it, so a SECRET_1 in there is one of ours. `shown`: a command
   *  shows it. If the letters of a name are spoilt there, they are not in the file, and the stand-in stands for the right ones. */
  mask(text, ours = false, shown = false) {
    let out = "", done = 0;
    for (const { kind, from, to, right } of this.look(text, ours)) {
      out += text.slice(done, from) + this.labelFor(kind, shown ? right : text.slice(from, to));
      done = to;
    }
    out += text.slice(done);
    this.given.add(out);
    return out;
  }

  /** What the model already had when it became clear that it is private: `[kind, text]`. */
  late() {
    const all = new Map([...this.given].flatMap((text) => this.look(text, true).map((h) => [text.slice(h.from, h.to), h.kind])));
    // Behind `PASSWORD=` there is now a stand-in, and that is no key.
    return [...all].filter(([text, kind]) => kind !== "TEXT" && this.unmask(text) === text).map(([text, kind]) => [kind, text]);
  }

  /** The real text again. `change(real, label, at)` can alter it for the place it goes to. */
  unmask(text, change = (real) => real) {
    return text.replace(this.label, (written, at) => {
      const label = written.replace("\\", "");
      return this.byLabel.has(label) ? change(this.byLabel.get(label), label, at) : written;
    });
  }
  /** The path of a file in which the model wrote a name in small letters, `letter_name_1.txt`, with the stand-in as it should be. But if it
   *  has seen these very letters, in a list of files or in the request, it means them. */
  raised(path) {
    return path.replace(/(?<![A-Za-z0-9])name[_-](\d+[a-z]?)(?![A-Za-z0-9])/gi, (written, n) => {
      const label = `NAME_${n.toUpperCase()}`;
      return this.byLabel.has(label) && ![...this.given].some((text) => text.includes(written)) ? label : written;
    });
  }
  /** The same for a person's eyes and for the log. A key is not shown there. */
  show(text) {
    return this.unmask(text, (real, label) => (label.startsWith("SECRET") ? label : real));
  }
  /** Stand-ins in a text that stand for nothing. */
  unknown(text) {
    return [...text.matchAll(this.label)].map((m) => m[0].replace("\\", "")).filter((l) => !this.byLabel.has(l));
  }

  /** What was found from the `since`-th on, in words. */
  summary(since = 0) {
    const names = { EMAIL: "mail address", PHONE: "phone number", SECRET: "key or password", CARD: "card number", ACCOUNT: "bank account", SSN: "personal number", NAME: "name" };
    const many = { EMAIL: "mail addresses", SECRET: "keys or passwords" };
    const counts = Map.groupBy(this.found.slice(since).filter(([label, text]) => !label.startsWith("TEXT_") && label !== text), ([label]) => label.split("_")[0]);
    return [...counts].map(([kind, { length: n }]) => `${n} ${n === 1 ? (names[kind] ?? kind) : (many[kind] ?? (names[kind] ? `${names[kind]}s` : kind))}`).join(", ");
  }
}

/** Text that arrives in pieces. What could be the first half of a stand-in waits for the next piece. */
const HALF = new RegExp(`(?:(?<![A-Za-z0-9])|(?<=${ESCAPE}))[A-Z]{1,12}(?:\\\\?_\\d*[A-Z]?|\\\\)?$`);
export class Stream {
  held = "";
  /** Stands for the end of what was given out, because that decides whether a word can begin here. */
  last = "";
  constructor(vault) {
    this.vault = vault;
  }
  push(piece) {
    const text = this.last + this.held + piece;
    const half = HALF.exec(text)?.index ?? text.length;
    return this.upTo(half, text);
  }
  end() {
    const text = this.last + this.held;
    return this.upTo(text.length, text);
  }
  upTo(cut, text) {
    const shown = this.vault.show(text.slice(0, cut)).slice(this.last.length);
    this.last = /(?:\\(?:[nrt]|u[\da-fA-F]{0,4})?|%[\da-fA-F]{0,2})$/.exec(text.slice(0, cut))?.[0] ?? (/[A-Za-z0-9]$/.test(text.slice(0, cut)) ? "x" : "");
    this.held = text.slice(cut);
    return shown;
  }
}
