// Reading house rules, and holding one tool call against them. No model, no guessing: a sentence this file does not
// understand is refused at the start, and a call it cannot see through goes to the person.

import { CannotTell, programOf } from "./commands.mjs";
import { below, facts, glob, hasSkills, like, shownBySearch } from "./names.mjs";

// ---- sentences ---------------------------------------------------------------------------------

export const FORMS = `  never read|change|touch|run|use <things>
  never read|change|touch|run|use <things> without asking
  ask before reading|changing|touching|running|using <things>
  only read|change|run|use <things>
  after reading|changing|touching|running|using <things>, never … / ask before …
  read|change|touch|run|use <things> at most <n> times
  never read|change|touch|run|use <things> more than <n> times
  never repeat a call more than <n> times`;

const DOING = { reading: "read", changing: "change", touching: "touch", running: "run", using: "use" };
const DO = "read|change|touch|run|use";
const ING = Object.keys(DOING).join("|");

/** One sentence as something code can check. Throws, in words, if it is not one of FORMS. */
export function readRule(text) {
  const rule = String(text).trim().replace(/\s+/g, " ").replace(/[!?]+$/, "").replace(/(?<!\.)\.$/, "").trimEnd();
  const say = (why) => new Error(`house rule "${rule}": ${why}`);
  const act = (verb, names, here) => ({ verb, things: things(names, verb, say, here) });
  const fits = (pattern) => new RegExp(`^${pattern}$`, "i").exec(rule);
  const low = (word) => word.toLowerCase();
  let m;
  if (/^(allow|always|free|may)\b/i.test(rule)) {
    throw say("a house rule can only make things stricter. What may run without asking belongs in `allow` in harewire.toml, where harewire shows it to you before it trusts a folder");
  }
  if ((m = fits("never repeat (?:a|the same) call more than (.+)"))) return { rule, kind: "repeat", times: times(m[1], say) };
  if ((m = fits(`after (${ING}) (.+), never (${DO}) (.+)`))) {
    return { rule, kind: "never", after: act(DOING[low(m[1])], m[2]), ...act(low(m[3]), m[4]) };
  }
  if ((m = fits(`after (${ING}) (.+), ask before (${ING}) (.+)`))) {
    return { rule, kind: "ask", after: act(DOING[low(m[1])], m[2]), ...act(DOING[low(m[3])], m[4]) };
  }
  if ((m = fits(`never (${DO}) (.+) without asking(?: me)?(?: first)?`))) return { rule, kind: "ask", ...act(low(m[1]), m[2]) };
  if ((m = fits(`never (${DO}) (.+) more than (.+)`))) return { rule, kind: "most", times: times(m[3], say), ...act(low(m[1]), m[2]) };
  if ((m = fits(`never (${DO}) (.+)`))) return { rule, kind: "never", ...act(low(m[1]), m[2]) };
  if ((m = fits(`ask before (${ING}) (.+)`))) return { rule, kind: "ask", ...act(DOING[low(m[1])], m[2]) };
  if ((m = fits("only (read|change|run|use) (.+)"))) return { rule, kind: "only", ...act(low(m[1]), m[2], true) };
  if ((m = fits(`(${DO}) (.+) at most (.+)`))) return { rule, kind: "most", times: times(m[3], say), ...act(low(m[1]), m[2]) };
  throw say(`I do not understand it. A rule looks like one of these:\n${FORMS}`);
}

function times(text, say) {
  const n = { once: 1, twice: 2 }[text.toLowerCase()] ?? Number(/^(\d{1,5}) times?$/i.exec(text)?.[1]);
  if (!(n >= 1)) throw say(`"${text}" is not a number of times`);
  return n;
}

function things(text, verb, say, here) {
  const quoted = [];
  const safe = text.replace(/"([^"]+)"/g, (_, inner) => `\u0000${quoted.push(inner) - 1}\u0000`);
  if (safe.includes('"')) throw say("a quote is not closed");
  // Better no rule than one that sounds right and never says a word.
  const odd = /(?:^|\s)(before|after|until|unless|except|without|when|while|if|but|than|most|the|my|all|every)(?=\s|$)/i.exec(safe)?.[1].trim();
  if (odd) throw say(`I do not know what to do with the word "${odd}". Name things as they are called, or put quotes around them`);
  const names = safe
    .split(/\s*,\s*(?:(?:or|and)\s+)?|\s+(?:or|and)\s+/i)
    .map((n) => (verb === "read" || verb === "change" || verb === "touch" ? spaced(n, say) : n).replace(/\u0000(\d+)\u0000/g, (_, i) => quoted[i]).trim());
  if (names.some((n) => !n)) throw say("there is a comma with nothing next to it");
  const make = verb === "run" ? commandThing : verb === "use" ? toolThing : fileThing;
  return names.map((name) => make(name, say, here));
}

const ANYTHING = /^(anything|any files?|files)$/i;
const OUTSIDE = /^((anything|any files?|files) )?outside( this folder)?$/i;

function spaced(name, say) {
  if (!/\S\s+\S/.test(name) || ANYTHING.test(name) || OUTSIDE.test(name)) return name;
  throw say(`I do not know a file "${name}". Put quotes around a name that has spaces in it, and a comma between two names`);
}

/** `never change src/` means every `src`, and `only change src/` just the one right `here`. Whoever thought otherwise will notice. */
function fileThing(name, say, here) {
  if (ANYTHING.test(name)) return { name, any: true };
  if (OUTSIDE.test(name)) return { name, outside: true };
  const bare = name.replaceAll("\\", "/").replace(/^(\.\/)+/, "").replace(/\/+$/, "");
  if (!bare || /^[\\/~]|[<>|:]/.test(name) || /(^|\/)\.\.?(\/|$)/.test(bare)) {
    throw say(`"${name}" is not a file or folder in this folder`);
  }
  return { name, path: like(here && !/[*?]/.test(bare) ? `/${bare}` : bare) };
}

function toolThing(name, say) {
  if (/^(anything|any tool)$/i.test(name)) return { name, any: true };
  if (!/^[\w.\-/*]+$/.test(name)) throw say(`"${name}" is not a tool. A tool is called something like shell, file.write or docs/*`);
  return { name, tool: new RegExp(`^${glob(name.replaceAll("*", "**"))}$`, "i") };
}

function commandThing(name, say) {
  if (/^(anything|any commands?|commands)$/i.test(name)) return { name, any: true };
  if (/^(anything|any|commands)\s/i.test(name)) throw say(`I do not know a program called "${name.split(" ")[0]}"`);
  if (/[&|<>^%!]/.test(name)) throw say(`"${name}" is more than one command. Name the program, and the words after it if they matter`);
  const [program, ...words] = name.toLowerCase().split(" ");
  return { name, program: programOf(program), words };
}

/** A general restriction includes versioned launchers. Keep explicit versions and "only run" lists exact. */
function matchesProgram(name, program) {
  return name === program || (name === "pip" && /^pip\d+(?:\.\d+)*$/.test(program))
    || (name === "python" && /^(?:py|python\d+(?:\.\d+)*)$/.test(program));
}

// ---- grants, exactly as the built-in policies read them (crates/harewire/src/plugins/policies.rs) ------

const grantName = (tool, needs) => needs ? `${tool} with ${needs}` : tool;
const fenced = (tool) => `${tool} in the fence`;

/** Outside the fence only an exact grant may name Harewire's own files or a project's skills. */
function protectedCommand(subject, workspace) {
  const flat = subject.toLowerCase().replace(/[\\/]+/g, "/");
  if (flat.includes(".harewire")) return true;
  if (/(?:cd (?:\/d )?|pushd )skills/.test(flat)) return hasSkills(workspace);
  for (const { index } of flat.matchAll(/skills\//g)) {
    let at = index;
    while (flat.endsWith("./", at)) at -= 2;
    if (!/[\p{Alphabetic}\p{N}_.-]$/u.test(flat.slice(0, at))) return hasSkills(workspace);
  }
  return false;
}

export function covers(grant, { tool, effect, subject, needs, workspace }) {
  if (needs === "" && grant === fenced(tool)) return true;
  const name = grantName(tool, needs);
  const cut = (mark) => (grant.includes(mark) ? [grant.slice(0, grant.indexOf(mark)), grant.slice(grant.indexOf(mark) + mark.length)] : null);
  const exact = cut(" = ");
  if (exact) return exact[0] === name && subject === exact[1];
  if (needs !== "" && effect === "exec" && subject && protectedCommand(subject, workspace)) return false;
  const pattern = cut(": ");
  if (pattern) {
    if (pattern[0] !== name || subject == null) return false;
    if (!pattern[1].endsWith("*")) return pattern[1] === subject;
    const start = pattern[1].slice(0, -1);
    const leaves = /[\\/]/.test(start) && subject.slice(start.length).includes("..");
    return start !== "" && subject.startsWith(start) && !leaves && !(effect === "exec" && /[&|<>^%!`\r\n]/.test(subject));
  }
  if (!grant.endsWith("*")) return grant === name;
  const start = grant.slice(0, -1);
  return !needs && start.length > 1 && /[./]$/.test(start) && tool.startsWith(start);
}

/** What "this session" or "this project" would cover: no more than what the person just looked at makes clear. */
export function offer({ tool, effect, subject, file, needs, args }) {
  if (needs && needs !== "internet") return { grants: [], covers: "" };
  const name = grantName(tool, needs);
  const family = tool.includes("/") || !tool.includes(".") ? null : tool.slice(0, tool.lastIndexOf("."));
  if (family && file) return { grants: [`${family}.*`], covers: "any change to files in this folder with these tools" };
  if (subject != null && effect === "exec") {
    if (!subject || /[\r\n]/.test(subject)) return { grants: [], covers: "" };
    const values = args && typeof args === "object" && !Array.isArray(args) ? Object.values(args) : [];
    const only = !tool.includes("/") && values.filter(v => needs == null || v !== needs).length < 2;
    const covers = only ? "exactly this command" + (needs ? `, with ${needs}` : "") : `${name} for ${subject}, whatever else it is told`;
    const answer = { grants: [`${name} = ${subject}`], covers };
    if (only && needs === "") answer.wider = { grants: [fenced(tool)], covers: "any command, as long as it stays in the fence" };
    return answer;
  }
  return { grants: [name], covers: `every call of ${tool}` };
}

// ---- holding a call against the rules ----------------------------------------------------------

/** How sure it is that a call reads or changes a thing: 2 for certain, 1 perhaps. First if it is named, then if it only fits a `*` or lies in a folder. */
const SURE = {
  read: { read: [2, 2], change: [0, 0] },
  change: { read: [0, 0], change: [2, 2] },
  both: { read: [2, 2], change: [2, 2] },
  maybe: { read: [2, 1], change: [1, 1] },
  repair: { read: [2, 1], change: [1, 1] },
  write: { read: [2, 1], change: [1, 1] },
  check: { read: [2, 0], change: [0, 0] },
  take: { read: [2, 1], change: [0, 0] },
  rewrite: { read: [0, 0], change: [1, 1] },
  fill: { read: [0, 0], change: [2, 1] },
};
const sure = (verb, how, wide) => Math.max(...(verb === "touch" ? ["read", "change"] : [verb]).map((v) => SURE[how][v][wide ? 1 : 0]));

export class House {
  constructor(rules) {
    this.rules = rules.map(readRule);
    this.woken = new Set(); // rules whose "after …" has happened
    this.counts = new Map();
    this.past = [];
  }

  /**
   * `{ allow }`, `{ allow: false, reason }` or `{ allow: false, reason, ask }`, as the contract wants it.
   * Refusing beats asking, and a rule beats every yes that was given before.
   */
  decide(ask) {
    const call = { ...ask, args: ask.args ?? {} };
    call.facts = facts(call);
    const objections = this.rules.map((r) => this.object(r, call)).filter(Boolean);
    const no = objections.find((o) => o.never);
    this.remember(call, Boolean(no));
    if (no) return { allow: false, reason: no.reason };

    const granted = ask.grants.some((g) => covers(g, ask));
    const rests = (o) => `house rule rests: ${o.rule}`;
    // Somebody who wrote down or was shown just this command outweighs a suspicion. A plain `shell` does not.
    const exact = ask.grants.some((g) => /^[^:=]+( = |: )/.test(g) && covers(g, ask));
    const open = objections.filter((o) => !ask.grants.includes(rests(o)) && !(exact && !o.sure));
    if (!open.length) return granted ? { allow: true } : { allow: false, reason: `\`${ask.tool}\` needs a person's OK`, ask: offer(ask) };

    // A question about a rule never offers the wider yes for the whole fence.
    const usual = offer(ask);
    const memorable = usual.grants.length > 0;
    const lifts = memorable ? open.filter((o) => o.sure || !usual.grants[0].includes(" = ")) : [];
    const needsUsual = !granted || lifts.length < open.length;
    return {
      allow: false,
      reason: open[0].reason,
      ask: {
        grants: [...lifts.map(rests), ...(needsUsual ? usual.grants : [])],
        covers: [...lifts.map((o) => `your rule "${o.rule}" rests`), ...(needsUsual ? [usual.covers] : [])].join(", and "),
      },
    };
  }

  /** What this rule has against the call: `{ never, sure, rule, reason }`, or nothing. */
  object(r, call) {
    if (r.after && !this.woken.has(r)) return null;
    const says = `the person has a house rule: "${r.rule}"`;
    const never = (why) => ({ never: true, sure: true, rule: r.rule, reason: `${says}. ${why}` });
    if (r.kind === "repeat") {
      if (!this.circles(call, r.times)) return null;
      return never(`This same call was just made ${r.times} times and will not go differently now. Try something else, or stop and say where you are stuck.`);
    }
    const used = this.counts.get(r) ?? 0;
    if (r.kind === "most") return used >= r.times && this.about(r, call) ? never(`That has been done ${used} times. Go on without it.`) : null;
    const hit = r.kind === "only" ? this.beyond(r, call) : this.about(r, call);
    if (!hit) return null;
    const about = hit.unclear ? `I cannot see through this call: ${hit.unclear}` : `This call is about ${hit.what}`;
    if (r.kind === "ask" || !hit.sure) return { sure: hit.sure, rule: r.rule, reason: `${says}. ${about}` };
    return never(`${about}. Do not look for another way to it. Go on without it and say what was not done.`);
  }

  /** Is the call about what the rule names? `{ sure, what }`, `{ sure: false, unclear }` or null. */
  about(r, call) {
    const { verb, things } = r;
    if (verb === "use") return things.some((t) => t.any || t.tool.test(call.tool)) ? { sure: true, what: `\`${call.tool}\`` } : null;
    const { found, commands, unclear } = call.facts;
    const cloudy = unclear && { sure: false, unclear };
    if (verb === "run") {
      if (call.effect !== "exec") return null;
      if (things.some((t) => t.any)) return { sure: true, what: "running something" };
      const hit = things.find((t) => commands.some((c) => matchesProgram(t.program, c.program) && inOrder(t.words, c.args)));
      return hit ? { sure: true, what: `running \`${hit.name}\`` } : cloudy;
    }
    const inHere = (file) => things.some((t) => t.any || t.path?.test(file));
    const wanted = ({ file, outside }) => (outside ? things.some((t) => t.any || t.outside || t.path.test(file)) : inHere(file));
    let perhaps = null;
    try {
      for (const f of found) {
        const itself = wanted(f);
        const how = sure(verb, f.how, f.wide || !itself);
        if (!how) continue;
        const file = itself ? f.file : f.dir && (f.how !== "read" || f.down) ? below(call.workspace, f.file, (x) => inHere(x) && !f.spared?.(x)) : null;
        if (file === null) continue;
        const folder = f.file ? `\`${f.file}\`` : "this whole folder";
        const hit = { sure: how === 2, what: itself ? `\`${file || "this folder"}\`` : `${folder}, with \`${file}\` in it` };
        if (hit.sure) return hit;
        perhaps ??= hit;
      }
      if (call.tool === "file.search" && verb !== "change") {
        const file = shownBySearch(call, inHere);
        if (file) return shows(file);
      }
    } catch (e) {
      if (!(e instanceof CannotTell)) throw e;
      return { sure: false, unclear: e.message };
    }
    return perhaps ?? cloudy;
  }

  /** For "only …": what the call does beyond it. */
  beyond(r, call) {
    const { verb, things } = r;
    if (verb === "use") return things.some((t) => t.any || t.tool.test(call.tool)) ? null : { sure: true, what: `\`${call.tool}\`` };
    const { found, commands, unclear } = call.facts;
    const cloudy = unclear && { sure: false, unclear };
    if (verb === "run") {
      if (call.effect !== "exec") return null;
      const starts = (t, c) => t.any || (t.program === c.program && t.words.every((w, i) => c.args[i]?.toLowerCase() === w));
      // What stands in brackets need not be a command, as in `where { $_.Length -gt 1 }`.
      const other = commands.find((c) => c.program && !(c.inner && !/^[a-z][\w-]*$/.test(c.program)) && !things.some((t) => starts(t, c)));
      return other ? { sure: true, what: `running \`${other.program}\`` } : cloudy;
    }
    const inHere = (file) => things.some((t) => t.any || t.path?.test(file));
    // A word that is no file here may be anything. In code that writes, one with a `/` in it is most likely a new file, but not `s/a/b/`.
    const meant = (f) => f.exists || !/^(maybe|repair|write)$/.test(f.how) || (f.how === "write" && /^(?!s\/.*\/\w*$)[^\s'"()[\]{}=;,|&$]+\/[^\s'"()[\]{}=;,|&$]+$/.test(f.file));
    const other = found.filter((f) => meant(f) && !(f.outside ? things.some((t) => t.outside) : inHere(f.file)));
    const certain = other.find((f) => sure(verb, f.how, f.wide) === 2);
    if (certain) return { sure: true, what: `\`${certain.file || "this folder"}\`` };
    // A file that a program is only given is most likely just read. A whole folder, or being told to change it, is another matter.
    const perhaps = other.find((f) => (f.dir || (verb === "change" && f.how !== "maybe")) && sure(verb, f.how, f.wide));
    if (perhaps) return { sure: false, what: perhaps.file ? `\`${perhaps.file}\`` : "this whole folder" };
    try {
      const file = verb === "read" && call.tool === "file.search" && shownBySearch(call, (f) => !inHere(f));
      return file ? shows(file) : cloudy;
    } catch (e) {
      if (!(e instanceof CannotTell)) throw e;
      return { sure: false, unclear: e.message };
    }
  }

  /** The same call, or the same two or three in turn, `n` times in a row already? */
  circles(call, n) {
    const now = key(call);
    return [1, 2, 3].some((p) => {
      const last = [...this.past.slice(-p * n), now];
      return last.length > p * n && last.every((k, i) => i < p || k === last[i - p]);
    });
  }

  remember(call, refused) {
    this.past = [...this.past, key(call)].slice(-300);
    if (refused) return;
    // Allowed or asked about: from here on it may have happened. What came of it is never told to a policy.
    for (const r of this.rules) {
      if (r.after && !this.woken.has(r) && this.about(r.after, call)) this.woken.add(r);
      if (r.kind === "most" && this.about(r, call)) this.counts.set(r, (this.counts.get(r) ?? 0) + 1);
    }
  }
}

const shows = (file) => ({ sure: true, what: `\`${file}\`, which this search would show. Narrow it with \`path\` or \`files\`` });
const key = ({ tool, args }) => JSON.stringify([tool, args]);

/** Every word of the rule is there, in that order, whatever stands between. */
function inOrder(words, args) {
  let i = 0;
  for (const a of args) if (i < words.length && a.toLowerCase() === words[i]) i++;
  return i === words.length;
}
