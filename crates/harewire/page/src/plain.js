// Text that comes from a model, a tool, a file or a server, made fit to be judged by a person. The same rules as in
// src/term.rs: letters nobody can see, that turn text around, or that some programs take for a new line, are shown as
// codes. tests/page/plain.test.mjs reads term.rs and says so when the two are not the same any more.

const SLY =
  "\\u{ad}\\u{34f}\\u{61c}\\u{115f}\\u{1160}\\u{17b4}\\u{17b5}\\u{180b}-\\u{180f}\\u{200b}-\\u{200f}\\u{2028}-\\u{202e}" +
  "\\u{2060}-\\u{206f}\\u{3164}\\u{fe00}-\\u{fe0e}\\u{feff}\\u{ffa0}\\u{fff0}-\\u{fffb}\\u{1bca0}-\\u{1bca3}" +
  "\\u{1d173}-\\u{1d17a}\\u{e0000}-\\u{e0fff}";
/** Everything of the control letters but the new line and the tab. */
const CONTROL = "\\u{0}-\\u{8}\\u{b}-\\u{1f}\\u{7f}-\\u{9f}";
const ANY_SLY = new RegExp(`[${SLY}]`, "u");
const TO_SHOW = new RegExp(`[${SLY}${CONTROL}\\p{Cs}]`, "gu");

const isSly = (letter) => ANY_SLY.test(letter);
const codeOf = (letter) => (letter === "\r" ? "\\r" : `\\u{${letter.codePointAt(0).toString(16)}}`);
const lineEnds = (text) => String(text ?? "").replaceAll("\r\n", "\n");

/** For everything a person has to judge: commands, paths, changes, what a tool said. */
const safe = (text) => lineEnds(text).replace(TO_SHOW, codeOf);

/** The same in one line, for names and titles. */
const oneLine = (text) => safe(text).replaceAll("\n", "\\n");

/** For the words of an answer. Emoji and some scripts are joined by two letters nobody sees, so those two stay. */
const calm = (text) =>
  lineEnds(text).replace(TO_SHOW, (c) => (c === "\u200c" || c === "\u200d" ? c : codeOf(c)));

/** As `safe`, but the codes stand apart, so that they can look different from the same letters in a file. */
function pieces(text) {
  const all = [];
  const clean = lineEnds(text);
  let from = 0;
  for (const found of clean.matchAll(TO_SHOW)) {
    if (found.index > from) all.push(clean.slice(from, found.index));
    all.push({ code: codeOf(found[0]) });
    from = found.index + found[0].length;
  }
  if (from < clean.length) all.push(clean.slice(from));
  return all;
}

/** At most `max` letters, and a sign that there were more. */
function clip(text, max) {
  if (text.length <= max) return text;
  const letters = [...text.slice(0, max * 2 + 1)];
  return letters.length <= max ? text : `${letters.slice(0, max).join("")}…`;
}

/** The lines of a text, without an empty one at the end. */
const linesOf = (text) => lineEnds(text).replace(/\n$/, "").split("\n");
