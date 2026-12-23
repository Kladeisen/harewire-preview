// What one tool call is about: the files it names, what it does with them, and the programs it starts. Where that cannot be told,
// `unclear` says why, and the rules leave it to the person. Nothing here runs anything or changes anything.

import { isUtf8 } from "node:buffer";
import { readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import vm from "node:vm";
import { braces, CannotTell, commands, does, filled, goesDown, GOES, hidden, isAim, lies, looksHere, makes, plain, skips, slash, sources, spelledOut, unsaid } from "./commands.mjs";

const set = (words) => new Set(words.split(" "));
const literal = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** `*` and `?` stay inside one folder, `**` does not. Many in a row are no more than one, or it would try for hours. */
export const glob = (text, dos = false) =>
  text
    .split(/((?:\*\*\/)+|[*?]+)/)
    .map((p, i) => {
      if (!(i % 2)) return literal(p);
      if (p.endsWith("/")) return "(?:.*/)?";
      const required = p.replaceAll("*", "").length;
      if (dos && !p.includes("*")) return "[^/]{0," + required + "}";
      return (dos ? "" : "[^/]".repeat(required)) + (p.includes("**") ? ".*" : p.includes("*") ? "[^/]*" : "");
    })
    .join("");
/** As in `.gitignore`: a bare name means that name at any depth, and a folder means all that is in it. */
export const like = (name) => new RegExp(`^${name.replace(/\/+$/, "").includes("/") ? "" : "(?:.*/)?"}${glob(name.replace(/^\/|\/+$/g, ""))}(?:/.*)?$`, "isu");

// ---- files -------------------------------------------------------------------------------------

/** The same folders that harewire's own search passes over. */
const SKIP = set(".git .harewire .hg .svn .toolchain .venv __pycache__ node_modules target venv");
const MOST = 20_000;
/** cmd.exe itself stops at 8191. */
const LONGEST = 10_000;

/** Like skills::is_home in Harewire, a plain folder named skills is not enough. */
export function hasSkills(root) {
  const file = (name) => statSync(path.join(root, name), { throwIfNoEntry: false })?.isFile();
  try {
    return file("harewire.toml") && readdirSync(path.join(root, "skills")).some(name => file(path.join("skills", name, "SKILL.md")));
  } catch {
    return false;
  }
}

/** The real place of a path, with links and short names seen through. Of a new file, the real place of its folder. */
function real(full) {
  try {
    return realpathSync.native(full);
  } catch {}
  let [at, ...parts] = full.split(path.sep);
  at += path.sep;
  while (parts.length) {
    try {
      at = realpathSync.native(path.join(at, parts[0]));
    } catch {
      break;
    }
    parts.shift();
  }
  return path.join(at, parts.join(path.sep));
}

const isIn = (dir, full) => {
  const way = path.relative(dir, full);
  return way !== ".." && !way.startsWith(`..${path.sep}`) && !path.isAbsolute(way);
};

/** Where a name leads: `{ file: "src/a.js" }` from the workspace, or the whole path if it is `outside`. */
function place(root, base, name) {
  const [, drive = "", rest] = /^([a-z]:)?([^:]*)/i.exec(slash(name).replace(/^\/\/[?.]\/(?=[a-z]:)/i, "")); // behind `:` is a part of the same file
  if (/(^|\/)(nul|con|prn|aux|com\d|lpt\d)$/i.test(rest) || rest === "/dev/null") return [];
  const tidy = rest.split("/").map((p) => (/^\.+$/.test(p) ? p : p.replace(/[. ]+$/, ""))).join("/"); // `x.` is `x` to Windows
  const named = path.resolve(base, drive + tidy);
  // Even asking whether `\\server\x` is there would call that server.
  if (named.startsWith("\\\\") && !isIn(root, named)) return [{ file: slash(named).replace(/^\/\/bash(?=\/)/, ""), outside: true }];
  const [full, home] = [real(named), real(root)];
  let stat;
  try {
    stat = statSync(full);
  } catch {}
  const about = { exists: Boolean(stat), dir: stat?.isDirectory() ?? false };
  if (isIn(home, full)) return [{ ...about, file: slash(path.relative(home, full)), outside: false }];
  const outside = { ...about, dir: false, file: slash(full), outside: true };
  // A folder around the workspace: that is about the workspace too.
  return isIn(full, home) ? [outside, { ...about, file: "", outside: false }] : [outside];
}

/** Everything under a folder of the workspace. Links are not followed, as in harewire's own tools. */
function* walk(root, from) {
  let seen = 0;
  for (const todo = [from]; todo.length; ) {
    const dir = todo.pop();
    let entries;
    try {
      entries = readdirSync(path.join(root, dir), { withFileTypes: true });
    } catch (e) {
      if (e.code === "ENOENT" || e.code === "ENOTDIR") continue;
      throw new CannotTell(`I may not look into \`${dir || "this folder"}\``);
    }
    for (const e of entries) {
      if (++seen > MOST) throw new CannotTell("there are too many files here to look through");
      const file = dir ? `${dir}/${e.name}` : e.name;
      yield { file, dir: e.isDirectory() };
      if (e.isDirectory() && !SKIP.has(e.name.toLowerCase())) todo.push(file);
    }
  }
}

/** The short names Windows may know a file by as well: `.env` is also `ENV~1`. */
function* shortNames(file) {
  const [, dir, name, ext = ""] = /^(.*\/)?\.*([^/]*?)(\.[^./]*)?$/.exec(file);
  for (const n of [1, 2, 3, 4]) yield `${dir ?? ""}${name.replace(/[. ]/g, "").slice(0, 6)}~${n}${ext.slice(0, 4)}`;
}

/** The files a name with `*` or `?` stands for. */
function expand(root, base, name, down) {
  const whole = slash(name);
  const cut = whole.slice(0, whole.search(/[*?]/)).lastIndexOf("/") + 1;
  const pattern = whole.slice(cut).replace(/\*\.\*$/, "*");
  const fits = new RegExp(`^${down ? "(?:.*/)?" : ""}${glob(pattern, true)}$`, "isu");
  return place(root, base, whole.slice(0, cut) || ".").flatMap((from) => {
    if (from.outside) return [{ ...from, file: `${from.file}/${pattern}` }];
    const found = [];
    for (const { file, dir } of down || pattern.includes("/") || pattern.includes("**") ? walk(root, from.file) : list(root, from.file)) {
      const rest = from.file ? file.slice(from.file.length + 1) : file;
      if (fits.test(rest) || [...shortNames(rest)].some((n) => fits.test(n))) found.push({ file, dir, outside: false, exists: true });
    }
    return found;
  });
}

/** Only what is directly in a folder. */
function* list(root, from) {
  for (const f of walk(root, from)) {
    if (!f.file.slice(from ? from.length + 1 : 0).includes("/")) yield f;
    else return; // the folder itself comes first
  }
}

// ---- one call ----------------------------------------------------------------------------------

/** Which files git leaves alone here: those its `.gitignore` names. Where that is not clear, it does see them. */
function ignored(root) {
  let text = "";
  try {
    text = readFileSync(path.join(root, ".gitignore"), "utf8");
  } catch {}
  const lines = text.split(/\r?\n/).filter(Boolean);
  const [out, back] = [false, true].map((not) => lines.filter((l) => l.startsWith("!") === not).map((l) => like(l.replace("!", ""))));
  return (file) => out.some((l) => l.test(file)) && !back.some((l) => l.test(file));
}

/** What a command is told to leave alone, as in `--exclude=.env`, `-Exclude *.pem,.env` and `--include=*.js`, and which of its words say so. */
function leftOut(args) {
  const without = new Set(), [names, only] = [[], []];
  args.forEach((a, i) => {
    const list = /^--?exclude/i.test(a) ? names : /^--include/i.test(a) ? only : null;
    if (!list) return;
    without.add(i);
    if (!a.includes("=")) without.add(i + 1);
    list.push(...(a.split("=")[1] ?? args[i + 1] ?? "").split(",").filter(Boolean).map(like));
  });
  return { without, spared: (file) => names.some((n) => n.test(file)) || (only.length > 0 && !only.some((n) => n.test(file))) };
}

const LISTED = /\b(?:powershell|pwsh)\b.*(?<![\w.\\/$-])(?:get-childitem|gci|ls|dir)\b(?!-)([^|;)}]*)/is;
const SHOWS = /^(select-string|sls|get-content|gc|cat|type)$/;
/** In PowerShell one part lists files and the next one opens them: `Get-ChildItem src -Recurse -Include *.js | Select-String KEY`. */
function* listed(line, found) {
  const [, words] = LISTED.exec(line) ?? [];
  const how = found.some((c) => c.how === "write") ? "write" : found.some((c) => c.script && SHOWS.test(c.program)) ? "take" : null;
  if (words === undefined || !how) return;
  const args = words.match(/[^\s'"@(]+/g) ?? [];
  const { spared } = leftOut(args);
  const said = args.filter((a, i) => !a.startsWith("-") && !/^-(dep|att|e)/i.test(args[i - 1])).flatMap((a) => a.split(","));
  const names = said.filter((w) => /[*?]/.test(w)), folders = said.filter((w) => !/[*?$]/.test(w));
  const down = args.some((a) => /^-r/i.test(a));
  // Without -Recurse, a folder in the list is not opened.
  for (const folder of folders.length ? folders : ["."]) for (const name of names.length ? names : ["*"]) yield [`${folder}/${name}`, how, { down, spared: (file, dir) => (dir && !down) || spared(file) }];
}

/**
 * The word itself, and what may hide in it: `--file=.env`, `@.env`, `open('.env')`. Not a web address. What is `changed` is named as it is.
 * In the text of a `whole` script, a `*` stands for files as it does outside.
 */
function namesIn(word, changed, whole, script) {
  word = word.replace(/(^|[\\/])\.\.\.$/, "$1."); // `./...`, as go calls all that is in a folder
  if (script && lies(word)) return new Set([word.replace(/\$(\{[^}]*\}|\(\)|\w+)?/g, "x")]);
  if (!/\s/.test(word) && word.includes("{")) {
    const each = braces(word);
    if (each.length > 1) return new Set(each.flatMap((w) => [...namesIn(w, changed)]));
  }
  word = word.replace(/^\/\w+:(?=.)/, ""); // `/c:"…"`
  if (/^[a-z]:[\\/]/i.test(word)) return new Set([word]); // one argument, including spaces and any volume suffix
  if (changed) {
    word = word.replace(/^-[\w-]+=/, "");
    return new Set([word, ...word.split(/[,;=]+/)].map((n) => plain(n.trim())).filter((n) => n && !/^(-|\.{3,}$|[/+]\w{1,3}$)/.test(n)));
  }
  const text = word.replace(/\b(?!file:)[a-z][\w+.-]*:\/\/[^\s"'<>]*|(?<=\s)\/(?=\s)/gi, " "); // `a / b` in code
  const parts = text.split(/[\s"'`=,;()[\]{}@+:<>|&$#]+/).filter((p) => !(/\s/.test(word) && (/^~$/.test(p) || (/[*?]/.test(p) && !whole)))); // in code, `*` is no wildcard
  return new Set([...(text === word ? [word] : []), ...parts].filter((n) => n.trim() && !/^(\/\w{1,3}|-+\w*|\.{3,})$/.test(n) && !(whole && /^[\\/]+$/.test(n))));
}

/** To PowerShell and bash `~` is the home folder. `%TEMP%` is what the environment says, or null if it says nothing. */
function meant(name) {
  const said = name.replace(/^~(?=[\\/]|$)/, () => homedir()).replace(/^%(\w+)%/, (same, x) => process.env[x] ?? same);
  return /^%\w+%/.test(said) ? null : said;
}

const isFolder = (p) => {
  try {
    return !p.startsWith("\\\\") && statSync(p).isDirectory();
  } catch {
    return false;
  }
};

const both = (a, b) => [...new Set([...a, ...b])].slice(0, 8);

/** The folders a `cd` leads to from there, or null if it is none. */
function leads(c, from) {
  const to = GOES.test(c.program) && c.args.findLast((a) => !a.startsWith("-"));
  return to && !/[*?]/.test(to) ? from.map((b) => path.resolve(b, (c.script && meant(to)) || to)) : null;
}

/** Where a command line is while it runs. Where nobody can say whether a `cd` got there, it may be in either folder. */
class Way {
  constructor(workspace) {
    this.start = [workspace];
    this.places = new Map();
  }

  /** For one text: `now`, where else (`or`) if what was chained with `&&` did not happen, and `all` where it has been. What stands in it begins where it is. */
  at(here) {
    if (!this.places.has(here)) {
      const now = here.up ? this.at(here.up).now : this.start;
      this.places.set(here, { now, or: [], all: now });
    }
    return this.places.get(here);
  }

  /** Where this command runs. */
  of(c) {
    const is = this.at(c.here);
    if (c.before !== "&&") Object.assign(is, { now: both(is.now, is.or), or: [] });
    if (/^(popd|pop-location)$/.test(c.program) || (c.program === "cd" && c.args[0] === "-")) is.now = both(is.now, is.all);
    return is.now;
  }

  /** This command was a `cd` that leads to `led`. */
  goes(c, led) {
    const is = this.at(c.here), from = is.now;
    const aside = c.when === "aside" || c.before === "|" || c.after === "|" || (c.script === "sh" && c.after === "&");
    const sure = !c.when && !/^(\|\||\()$/.test(c.before) && led.every(isFolder);
    // If it does not get there, what follows happens where it was, except what is chained to it.
    if (aside || (!sure && c.after !== "&&")) is.now = both(led, from);
    else Object.assign(is, { now: led, or: sure && c.before !== "&&" ? is.or : both(is.or, from) });
    is.all = both(is.all, is.now);
    for (let h = c.here; h.up && !h.own; h = h.up) this.at(h.up).now = both(this.at(h.up).now, is.now);
  }
}

/** What is said about a name whose file is changed for certain. */
const CHANGES = /^(change|both|into|fill)$/;

/**
 * `{ found: [{ file, outside, exists, dir, how, wide, down, spared }], commands, unclear }`. `wide`: not named itself, but fits a `*`.
 * `spared(file)`: whether the command leaves this one alone.
 */
export function facts(call) {
  const about = { found: [], commands: [], unclear: null };
  try {
    look(call, about);
  } catch (e) {
    if (!(e instanceof CannotTell)) throw e;
    about.unclear ??= e.message;
  }
  return about;
}

function look({ tool, effect, args, subject, workspace }, about) {
  const { found } = about;
  let bases = [workspace];
  /** Finds a name here, and wherever a `cd` may have led. Says whether there is something. */
  const add = (name, how, { down = false, spared, from = bases } = {}) => {
    let there = false;
    for (const base of from) {
      try {
        const wide = /[*?]/.test(name.replace(/^[\\/]{2}\?/, ""));
        const places = wide ? expand(workspace, base, name, down).filter((p) => !spared?.(p.file, p.dir)) : place(workspace, base, name);
        if (/^[\\/]\w+([\\/]|\s.*)?$/s.test(name) && !(name[0] === "\\" && CHANGES.test(how)) && !places.some((p) => p.exists)) continue; // `/query` is an option, and `\d users` a question
        there ||= places.some((p) => p.exists);
        for (const p of places) {
          // What is not there cannot be read, only made.
          const made = p.outside && p.exists === false ? { read: null, check: null, take: null, maybe: "rewrite", repair: "rewrite", write: "rewrite" }[how] : how;
          if (made !== null) found.push({ ...p, how: made ?? how, wide, down, spared });
        }
      } catch (e) {
        if (!(e instanceof CannotTell)) throw e;
        about.unclear ??= e.message;
      }
    }
    return there;
  };
  if (effect === "exec" && typeof subject === "string") {
    if (subject.length > LONGEST) throw new CannotTell("it is longer than cmd.exe takes");
    const line = spelledOut(subject, workspace);
    about.unclear = hidden(line);
    /** A name in a command. */
    const named = (word, how, { script }, more) => {
      const name = script ? meant(word) : word;
      if (name !== null) return add(name, how, more);
      about.unclear ??= "`$` in it stands for something else";
      return false;
    };
    /** Something is put there. In a folder this changes only what is called the same. */
    const into = (word, c) => {
      const name = c.script ? meant(word) : word;
      if (name === null) return named(word, "change", c);
      return bases.map((from) => {
        const [at] = place(workspace, from, name);
        if (at?.outside) return found.push({ ...at, how: "change", wide: false, down: false });
        if (!at?.dir) return add(name, "change", { from: [from] });
        const last = sources(c).map((s) => slash(s).replace(/\/+$/, "").split("/").pop());
        if (!last.length || last.some((s) => /[*?$:]|^\.*$/.test(s))) return add(name, "fill", { from: [from] });
        return last.map((s) => add(`${name}/${s}`, "change", { from: [from] }));
      });
    };
    /** Not there yet, but its folder is, or it ends like a file. */
    const isNew = (n) => /^[\w-]+\.[a-z\d]{1,5}$/.test(n) || (/[\\/]/.test(n) && bases.some((b) => isFolder(path.resolve(b, path.dirname(n)))));
    /** In a script, `tests/$f.txt` is a name of its own in `tests`, or perhaps one of those that are there. */
    const open = (word, how, c, more) => c.script && lies(word) && named(word.replace(/\$(\{[^}]*\}|\(\)|\w+)?/g, "*"), /^(read|take|check)$/.test(how) ? "take" : "repair", c, more);
    about.commands = commands(line).filter((c) => c.program || c.reads.length || c.writes.length);
    const way = new Way(workspace), seen = new Set();
    for (const [i, c] of about.commands.entries()) {
      bases = way.of(c);
      const same = JSON.stringify([{ ...c, here: 0, before: 0, after: 0, when: 0 }, bases]);
      if (seen.has(same) && !GOES.test(c.program)) continue; // but a second `cd src` leads there again
      seen.add(same);
      // A script is about the folder it goes to first.
      const next = about.commands[i + 1];
      const first = c.how && next?.here.up === c.here && next.before === "" && /^(&&|;)$/.test(next.after) && !next.when && leads(next, bases);
      if (first && first.every(isFolder)) bases = first;
      c.writes.forEach((w) => (c.script && w.startsWith("$")) || (named(w, "change", c), open(w, "change", c)));
      c.reads.forEach((w) => named(w, "read", c));
      if (/[.\\/]/.test(c.word)) named(c.word, "read", c);
      if (c.at) named(c.at, "read", c);
      for (const file of makes(c)) add(file, "rewrite");
      const whole = c.told ? null : unsaid(c);
      const { without, ...left } = leftOut(c.args);
      const leaves = skips(c);
      const unseen = leaves.ignored || (whole && c.program !== "git") ? ignored(workspace) : () => false;
      const spared = (file) => left.spared(file) || unseen(file) || (leaves.hidden && /(^|\/)\./.test(file));
      const tried = new Map(); // each name once
      let aimed = false;
      if (looksHere(c)) add(".", "read", { down: true, spared });
      c.args.forEach((a, i) => {
        const how = c.told || without.has(i) ? null : does(c, i);
        if (!how) return;
        if (c.program === "node" && /^-(e|p|-eval|-print)$/.test(c.args[i - 1]))
          a = a.replace(/(\.match(?:All)?\(\s*)\/\w+\/[a-z]*(?=\s*\))/gi, "$1"); // a regexp literal, not a rooted path
        open(a, how, c, { down: goesDown(c), spared });
        for (const n of namesIn(a, CHANGES.test(how), c.how, c.script)) {
          if (how === "into") into(n, c);
          else if (!tried.has(how + n)) tried.set(how + n, named(n, how, c, { down: goesDown(c), spared }));
          if (c.how ? tried.get(how + n) || /[*?]/.test(n) || isNew(n) : isAim(c, i) && (tried.get(how + n) || (c.program !== "git" && /[*\\/]|\.\w+$/.test(a)))) aimed = true;
        }
      });
      // A script means the folder it is in. Git and the like mean the project around it.
      if (whole && !aimed) for (const b of c.how ? bases : [workspace]) found.push({ ...place(workspace, workspace, b)[0], how: whole, wide: true, down: true, spared });
      const led = leads(c, bases);
      if (!led) continue;
      // To go there is to look there: `cd .. & dir` says no more about it.
      named(c.args.findLast((a) => !a.startsWith("-")), "read", c, { from: bases.slice(0, 1) });
      way.goes(c, led);
    }
    for (const [name, how, more] of listed(filled(line, "ps"), about.commands)) named(name, how, { script: "ps" }, more);
    return;
  }
  const how = { read: "read", write: "change" }[effect] ?? "maybe";
  if (tool.startsWith("file.")) {
    if (tool !== "file.search" && typeof args.path === "string") add(args.path, how);
    return;
  }
  // A tool from elsewhere. What it is given is a name if it looks like one, or is called one.
  const each = (value, key) => {
    if (value && typeof value === "object") return Object.entries(value).forEach(([k, v]) => each(v, Array.isArray(value) ? key : k));
    if (typeof value !== "string" || !value || value.length > 260 || /[\r\n]|^(?!file:)\w+:\/\//.test(value)) return;
    if (/[\\/.]/.test(value) || /path|file|dir|folder|uri|root/i.test(key)) add(value.replace(/^file:\/\/\/?/, ""), how);
  };
  each(args, "");
}

/** The first thing under a folder for which `wanted` is true. */
export function below(root, from, wanted) {
  for (const { file } of walk(root, from)) if (wanted(file)) return file;
  return null;
}

/** Check every file pattern in one walk. A missing name may be created later. */
export function warnings(root, rules) {
  const things = rules.flatMap(r => [...(r.things ?? []), ...(r.after?.things ?? [])]);
  const pending = new Set(things.filter(t => t.path));
  if (!pending.size) return [];
  try {
    for (const { file } of walk(root, "")) {
      for (const t of pending) if (t.path.test(file)) pending.delete(t);
      if (!pending.size) break;
    }
  } catch (e) {
    if (!(e instanceof CannotTell)) throw e;
    return [`House-rules could not check every name because ${e.message}. The rules still apply.`];
  }
  const missing = new Set([...pending].map(t => t.name));
  return [...missing].map(name => `House-rules found no match for ${JSON.stringify(name)} here. Check the spelling. The rule still applies.`);
}

// file.search tests decoded lines, with the encoding mark removed (crates/harewire/src/encoding.rs).
const UTF8_MARK = Buffer.from("\ufeff");
const BINARY = /[\x00-\x08\x0b\x0e-\x19\x1c-\x1f\x7f-\x9f]/;

function wide(data, big) {
  try {
    const text = new TextDecoder(big ? "utf-16be" : "utf-16le", { fatal: true }).decode(data);
    return BINARY.test(text) ? null : text;
  } catch (e) {
    if (e.code === "ERR_ENCODING_INVALID_ENCODED_DATA") return null;
    throw e;
  }
}

function searchText(data) {
  const mark = data.length >= 2 && data.readUInt16LE();
  if (mark === 0xfeff || mark === 0xfffe) return wide(data, mark === 0xfffe);
  if (data.subarray(0, 3).equals(UTF8_MARK)) return isUtf8(data) ? data.toString("utf8", 3) : null;
  if (data.includes(0) && data.length % 2 === 0) {
    // Without a mark, at least half the pairs must have a zero, always on the same side.
    const zeros = [0, 0];
    for (let i = 0; i < data.length; i++) if (data[i] === 0) zeros[i % 2]++;
    if (Math.min(...zeros) === 0 && Math.max(...zeros) * 4 >= data.length) {
      const text = wide(data, zeros[0] > 0);
      if (text !== null) return text;
    }
  }
  if (isUtf8(data)) return data.toString();
  const text = new TextDecoder("windows-1252").decode(data);
  return BINARY.test(text) ? null : text;
}

/** The first of the `wanted` files in which harewire's own search would find a line to show. */
export function shownBySearch({ args, workspace }, wanted) {
  const { pattern, files, ignore_case } = args;
  const [from] = place(workspace, workspace, String(args.path ?? "."));
  if (!from || from.outside) return null; // the tool refuses that itself
  let look;
  try {
    // Written for another engine. Where the two differ, it counts as one that finds something.
    if (!/\[\[|\\[pPzAZxhHvV<>]/.test(pattern)) look = new RegExp(pattern, ignore_case ? "iu" : "u");
  } catch {}
  const name = typeof files === "string" && new RegExp(`^${files.split(/([*?])/).map((p) => ({ "*": ".*", "?": "." })[p] ?? literal(p)).join("")}$`, "isu");
  for (const { file, dir } of from.dir ? walk(workspace, from.file) : [from]) {
    if (dir || !wanted(file) || (name && !name.test(files.includes("/") ? file : file.split("/").pop()))) continue;
    try {
      const disk = path.join(workspace, file);
      if (statSync(disk).size > 4 * 1024 * 1024) continue;
      const text = searchText(readFileSync(disk));
      if (!text) continue;
      const lines = text.split(/\r?\n/);
      if (!lines.at(-1)) lines.pop();
      // An expression that never ends counts as one that finds something, too.
      if (!look || vm.runInNewContext("lines.some((l) => look.test(l))", { lines, look }, { timeout: 200 })) return file;
    } catch (e) {
      if (e.code !== "ENOENT") return file;
    }
  }
  return null;
}
