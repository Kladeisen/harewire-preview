// What two requests have in common: "add milk to shopping.md" and "add eggs to shopping.md" make "add […] to shopping.md".

import { diff } from "node:util";

const BLANK = "\0";
const NUMBER = "\0#"; // a blank for one word with a digit in front, so that "3 apples" can be two things
const MOST = 4; // blanks
/** `shopping.md`, `1.4.0`, `user-card` and `08:30` are one word each. Quotes are none: they only say what belongs together. */
const WORD = /[\p{L}\p{N}](?:[\p{L}\p{M}\p{N}]|[._\-/\\@'’:#+&](?=[\p{L}\p{N}]))*|[^\s\p{L}\p{N}"“”„«»`]/gu;
const POLITE = /^(?:please|bitte)[\s,]+|[\s,]+(?:please|bitte)$/giu;

/** The same request, however carefully it was typed. */
export const tidy = (request) => request.normalize("NFC").trim().replace(/[\s.!?]+$/, "").replace(POLITE, "").replace(/\s+/g, " ");
const split = (request) => [...tidy(request).matchAll(WORD)].map((m) => ({ word: m[0].toLowerCase(), from: m.index, to: m.index + m[0].length }));

const tokens = (request) => split(request).map((w) => w.word);
export const requestKey = (request) => tokens(request).join(" ");

// Widen a one-sided gap ("milk", "oat milk") so each request supplies a value.
function common(a, b, side) {
  const out = [];
  let [mine, yours] = [false, false]; // which of the two has words in the gap we are in
  const widen = () => mine !== yours && out.pop() !== undefined && (mine = yours = true);
  const close = () => {
    if (mine) out.push(BLANK);
    mine = yours = false;
  };
  for (const [where, word] of diff(b, a)) {
    if (where < 0) mine = true;
    if (where > 0) yours = true;
    if (where) continue;
    if (side === "left") widen();
    if (mine !== yours) mine = yours = true;
    else {
      close();
      out.push(word);
    }
  }
  widen();
  close();
  return out;
}

export const isBlank = (word) => word[0] === BLANK;
/** Whether this could have come from `patterns`. With more blanks, `match` could take forever. */
export const isPattern = (p) => Array.isArray(p) && p.length > 0 && p.every((w) => typeof w === "string" && w !== "") && p.filter(isBlank).length <= MOST;

/** Every way to see these requests as one, the simplest first. It needs enough fixed words, or it would fit anything. */
export function patterns(requests) {
  const [first, ...more] = requests.map(tokens);
  const whole = ["right", "left"].map((side) => more.reduce((words, next) => common(words, next, side), first));
  const finer = whole.map((words) => {
    const blanks = requests.map((r) => match(words, r)?.map((b) => b.value));
    let n = -1;
    return words.flatMap((w) => (w === BLANK && ++n >= 0 && blanks.every((b) => /^\d\S*\s/.test(b?.[n])) ? [NUMBER, BLANK] : [w]));
  });
  // A number that was the same each time can still be another one next time.
  const all = [...whole, ...finer].flatMap((words) => [words.map((w) => (/^\d/.test(w) ? NUMBER : w)), words]);
  const good = all.filter((words) => {
    const fixed = words.filter((w) => /\p{L}/u.test(w)).length;
    const blanks = words.filter(isBlank).length;
    return words.length && blanks <= MOST && (!blanks || fixed > 1 || (fixed && words.includes(":")));
  });
  return good.filter((words, i) => good.findIndex((w) => w.join(" ") === words.join(" ")) === i);
}

/** What stands in the blanks of this request, `[{ value, from, to }]`, or null if it does not fit or fits in two ways. */
export function match(pattern, request) {
  const [text, words, found] = [tidy(request), split(request), []];
  const go = (i, w, blanks) => {
    if (found.length > 1) return;
    if (i === pattern.length) return void (w === words.length && found.push(blanks));
    if (!isBlank(pattern[i])) return void (words[w]?.word === pattern[i] && go(i + 1, w + 1, blanks));
    const most = pattern[i] === BLANK ? words.length : /^\d/.test(words[w]?.word) ? w + 1 : 0;
    for (let end = w + 1; end <= most; end++) {
      const [from, to] = [words[w].from, words[end - 1].to];
      go(i + 1, end, [...blanks, { value: text.slice(from, to), from, to }]);
    }
  };
  if (text.length <= 300) go(0, 0, []);
  return found.length === 1 ? found[0] : null;
}

/** The pattern the way the person said it: `log [1] minutes on [2]`. */
export function show(pattern, request) {
  const blanks = match(pattern, request);
  return blanks.reduceRight((text, b, i) => `${text.slice(0, b.from)}[${blanks.length > 1 ? i + 1 : "…"}]${text.slice(b.to)}`, tidy(request));
}

const KINDS = [/^\d+$/, /^\d+(?:[.,]\d+)?$/, /^\d{4}-\d\d-\d\d$/, /^v?\d+(?:\.\d+)+(?:-[\w.]+)?$/i, /^\S+\.[a-z]\w{0,7}$/i, /^[a-z]{1,9}[-_ ]?\d+$/i];
/** Words that make more than one thing of it, or the opposite, and words that point at something said before. In the languages people here are likely to use. */
const MORE = new Set(
  ("and or but not no without except instead then also both all every und oder aber nicht kein keine keinen ohne außer statt dann auch beide alle " +
    "et ou mais pas sans sauf puis y o pero sin ni también e ma senza anche og eller men ikke ingen uten uden også alle och inte utan också en of maar niet geen zonder ook")
    .split(" "),
);
const POINTING = new Set("it this that these those them das dies diese dieses diesen es ça cela ceci eso esto esta este questo questa quello det dette disse dem den detta dessa dit deze me us him her meg oss henne".split(" "));
/** Words about time, about doing it again and about not doing it, in English and Norwegian: "acme yesterday" is no customer. Written without `'`, and without the `s` some of them can have at the end. */
const CHANGING = new Set(
  ("yesterday today tomorrow tonight now later soon earlier early late latest ago already still yet before after since until till during while when last next previous past recent recently current currently " +
    "morning afternoon evening night noon midnight week weekend weekly fortnight day daily month monthly year yearly hour minute time oclock am pm january february march april may june july august september october november december " +
    "again twice thrice once more another repeat repeated double triple each usual usually always too back ditto everything everyone everybody " +
    "dont doesnt didnt wont cant cannot isnt never nothing none nobody non nor neither cancel cancelled canceled stop undo skip ignore forget unless if only else otherwise maybe perhaps actually rather wait sorry " +
    "går gårsdagen igår dag dagen idag dager dagene morgen morgenen morgendagen imorgen imorges formiddag formiddagen ettermiddag ettermiddagen kveld kvelden ikveld natt natten inatt forgårs overmorgen helg helgen helga " +
    "nå snart senere seinere seinare tidligere tidlegare tidlig tidleg allerede før etter siden sidan når inntil innen forrige førre neste sist siste uke uken uka uker veke veka måned måneden måneder månad månaden år året fjor " +
    "timen timer minutt minutter klokka klokken kl januar februar mars mai juni juli oktober desember " +
    "igjen gang gangen ganger nytt samme same hver hvert kvar kvart dobbelt mer meir flere fleire enda annen annet vanlig vanleg alltid tilbake alt " +
    "ikkje aldri ingenting intet inkje utan unntatt nei heller verken hverken stopp avbryt dropp glem hvis viss dersom bare kun egentlig eigentleg istedenfor istedet isteden stedet staden kanskje ellers beklager")
    .split(" "),
);
const WEEKDAY = /^(?:mon|tues|wednes|thurs|fri|satur|sun)day|^(?:man|mån|tirs|tys|ons|tors|fre|lør|laur|søn)dag|^(?:mon|tues?|wed|thu(?:rs?)?|fri|sat|sun|tir|ons|fre|lør|søn)$/;
/** 2026-12-22, 22.12, 10:30, 3pm, 22nd, 22 Dec. */
const DATE = /(?<![\p{L}\p{N}])(?:\d{1,4}[-./:]\d{1,2}(?:[-./:]\d{1,4})?|\d{1,2} ?(?:am|pm|st|nd|rd|th)|\d{1,2}\.? ?(?:jan|feb|mar|apr|jun|jul|aug|sept?|o[ck]t|nov|de[cs]))(?![\p{L}\p{N}])/iu;
const OTHER_DAY = new Set("yesterday tomorrow ago last next previous går igår forgårs morgen imorgen overmorgen forrige førre neste sist siste siden sidan".split(" "));
/** Whether a day is named that is another one tomorrow, and `text` has a date in it: that may be what the word stood for this time. */
export const isPassing = (pattern, text) => DATE.test(text) && pattern.some((word) => OTHER_DAY.has(word) || WEEKDAY.test(word));
const isChanging = (word) => WEEKDAY.test(word) || CHANGING.has(word) || CHANGING.has(word.replace(/s$/, ""));
const changing = (text) => [...(text.toLowerCase().replace(/['’]/g, "").match(/[\p{L}\p{M}\p{N}]+/gu) ?? []).filter(isChanging), ...(DATE.exec(text) ?? [])];

/** Why this value is of another kind than those before, or nothing. The habit was not made for it then. `known` if the same words stand in one of its files. */
export function strange(value, before, known = false) {
  const kinds = KINDS.filter((kind) => before.every((b) => kind.test(b)));
  if (kinds.length && !kinds.some((kind) => kind.test(value))) return `"${value}" is of another kind than "${before.at(-1)}"`;
  const ending = (text) => /\.[a-z]\w{0,7}$/i.exec(text)?.[0].toLowerCase();
  if (kinds.includes(KINDS[4]) && !before.some((b) => ending(b) === ending(value))) return `so far it was never a file like ${value}`;
  const sign = value.match(/[^\p{L}\p{M}\p{N}\s.'’-]/gu)?.find((c) => !before.some((b) => b.includes(c)));
  if (sign) return `"${value}" has a ${sign} in it`;
  const said = (text) => text.toLowerCase().split(" ");
  if (said(value).some((w) => MORE.has(w) && !before.some((b) => said(b).includes(w)))) return `"${value}" may be more than one thing`;
  if (POINTING.has(said(value)[0]) && !before.some((b) => said(b)[0] === said(value)[0])) return `"${value}" points at something I do not know`;
  if (value.length > 20 + 3 * Math.max(...before.map((b) => b.length))) return `"${value}" is much longer than usual`;
  if (kinds.length) return;
  const word = changing(value).find((w) => !before.some((b) => changing(b).includes(w) || (DATE.test(w) && DATE.test(b))));
  if (word) return `"${word}"${said(value).length > 1 ? ` in "${value}"` : ""} may change what is meant`;
  if (!known && said(value).length > Math.max(...before.map((b) => said(b).length))) return `"${value}" has more words than the examples had`;
}
