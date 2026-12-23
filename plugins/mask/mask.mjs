// loop.mask: the model gets stand-ins such as EMAIL_1, while you and your files keep the real text. See README.md.
//
// As a plugin it stands in front of another loop program:  node mask.mjs -- node …/loop-pi.mjs
// By hand it shows what a model would get:                  node mask.mjs try letter.txt [names.txt]
// and it makes the list of names from what you have:        node mask.mjs names customers.csv --to names.txt

import { isUtf8 } from "node:buffer";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { between } from "../lib/between.mjs";
import { LOST, nameIn, people, perhaps } from "./find.mjs";
import { settings, Stream, Vault } from "./vault.mjs";

const HINT =
  "Private texts are replaced by stand-ins such as EMAIL_1 or NAME_2. Write a stand-in exactly as you got it: " +
  "in answers, files and commands the real text is put back. A SECRET_1 is put back in files only. NAME_2B is NAME_2 written in another way.";

/** The text of a file as Windows writes it: UTF-8, UTF-16 behind a `>` in PowerShell, ANSI from Excel, or one of them added to another. */
function read(file) {
  const bytes = readFileSync(file), decode = (kind, raw) => new TextDecoder(kind).decode(raw);
  if (/^(?:PK\x03|\xD0\xCF|%PDF)/.test(bytes.toString("latin1", 0, 4))) throw new Error(`${file} is no text file. Save it as CSV or as text first`);
  const wide = { fffe: "utf-16le", feff: "utf-16be" }[bytes.toString("hex", 0, 2)];
  if (wide || isUtf8(bytes)) return decode(wide, bytes).replaceAll("\0", "");
  const lines = bytes.toString("latin1").split(/(?<=\n)/).map((line) => Buffer.from(line, "latin1"));
  return lines.map((line) => decode(isUtf8(line) ? "utf-8" : "windows-1252", line)).join("").replaceAll("\0", "");
}

/** Every text in a value, whatever its shape, through `f(text, key)`. */
function deep(value, f, key) {
  if (typeof value === "string") return f(value, key);
  if (Array.isArray(value)) return value.map((v) => deep(v, f, key));
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [f(k), deep(v, f, k)]));
  // A card number can also be a number. The model then gets a text instead.
  return typeof value === "number" && f(String(value)) !== String(value) ? f(String(value)) : value;
}

/** The tools for files give a text as it stands in the file. What other programs show can have been spoilt on the way. */
const shows = (tool) => !tool.startsWith("file.");

/** Why this text cannot stand at this place of a command, or nothing. The model cannot know: it does not see the text. */
function notInCommand(real, label, command, at) {
  const quoted = (command.slice(0, at).split('"').length - 1) % 2 === 1;
  if (/["%!\r\n]/.test(real) || (!quoted && /[&|<>^()]/.test(real))) return `${label} holds characters that mean something in a command. Do it without a command.`;
  if (!quoted && /[\s,;=]/.test(real)) return `${label} holds a blank or the like. Put it in double quotes.`;
}

/** The text of every file that the request names. Often one says who somebody is: "Answer Ingrid Solheim, she wrote letter.txt". */
function filesIn(request) {
  const tried = (f) => { try { return f(); } catch { return []; } }; // it is no file, or none for us
  const here = tried(() => readdirSync(".")).filter((file) => request.includes(file)); // these can have blanks in their names
  const words = request.split(/[\s"'`<>|*?,;()]+/).map((word) => word.replace(/[.:!]+$/, "")).filter((word) => word.includes("."));
  return [...new Set([...here, ...words])].flatMap((file) => tried(() => (statSync(file).isFile() && statSync(file).size < 4e6 ? read(file) : [])));
}

function serve() {
  let config, vault, run, stored, effects;
  const insisted = new Set(), told = new Set();
  const streams = {};

  const mask = (value, ours, shown) => deep(value, (text) => vault.mask(text, ours, shown));
  const show = (value) => deep(value, (text) => vault.show(text));
  /** Hides everything but the fields harewire and the loop go by. */
  const hide = (object, asIs, ours) => Object.fromEntries(Object.entries(object).map(([k, v]) => [k, asIs.includes(k) ? v : mask(v, ours)]));
  const calls = (list) =>
    list.map((c) => ({ ...hide(c, ["call", "tool", "state", "args", "output"]), args: mask(c.args, true), output: c.state === "denied" ? mask(c.output, true) : mask(c.output, false, shows(c.tool)) }));
  const offer = (tools) => {
    effects = new Map(tools.map((t) => [t.id, t.effect]));
    return tools.map((t) => hide(t, ["id", "name", "effect"]));
  };

  const watch = (kind, piece) => {
    streams[kind] ??= new Stream(vault);
    const text = piece === undefined ? streams[kind].end() : streams[kind].push(piece);
    // An empty thought says: still busy.
    if (text || (piece !== undefined && kind === "thinking")) host.tell("live", { [kind]: text });
  };
  const caughtUp = () => ["thinking", "text"].forEach((kind) => watch(kind));

  const host = between({
    id: "loop.mask",
    hello({ mask: mine, ...rest }) {
      config = settings(mine, read);
      const mark = JSON.stringify([config.words, config.own.map(String), config.keep, config.off]);
      return { config: rest, mark: createHash("sha256").update(mark).digest("hex").slice(0, 12) };
    },

    /** The stand-ins that harewire has not yet kept for us in this place. */
    beside(where) {
      const fresh = vault.found.filter(([label]) => !stored[where].has(label));
      fresh.forEach(([label]) => stored[where].add(label));
      return fresh.length ? { mask: fresh } : {};
    },

    async run({ goal, message, instructions, tools, story, resume, ...rest }, inner, kept) {
      if (rest.run !== run || !vault) {
        run = rest.run;
        vault = new Vault(config);
        stored = { save: new Set(), said: new Set() };
      }
      for (const [where, entries] of Object.entries(kept)) {
        for (const { mask: pairs = [] } of entries) {
          vault.learn(pairs);
          pairs.forEach(([label]) => stored[where].add(label));
        }
      }
      filesIn(`${goal}\n${message ?? ""}`).forEach((text) => vault.look(text)); // so mask knows the names in there before anything is sent
      const rules = instructions && `${mask(instructions)}\n${HINT}`;
      const before = vault.found.length; // the path of the folder is in there, and that is no news
      const job = {
        ...hide(rest, ["run"]),
        instructions: rules,
        tools: offer(tools),
        goal: mask(goal, true),
        message: mask(message, true),
        story: story?.map((e) => ({ ...hide(e, ["role", "own", "calls"], true), ...(e.calls && { calls: calls(e.calls) }) })),
        resume: resume && { ...hide(resume, ["saved", "calls"]), saved: resume.saved, calls: calls(resume.calls) },
      };
      const said = job.message ?? (resume ? "" : job.goal); // a first request has its words in `goal` alone
      const open = config.words.length ? [] : [...new Set(perhaps(said))];
      if (open.length) host.tell("note", { text: `mask: there is no list of names, so this goes out as it stands: ${open.join(", ")}. If it is a name, make a list: node mask.mjs names letter.txt --to names.txt` });
      try {
        return show(await inner(job));
      } catch (e) {
        e.message = vault.show(e.message);
        throw e;
      } finally {
        caughtUp();
        const hidden = vault.summary(before);
        if (hidden) host.tell("note", { text: `mask: the model got stand-ins for ${hidden}` });
        const late = vault.late().map(([kind, text]) => (kind === "SECRET" ? "a key or password" : text)).filter((text) => !told.has(text));
        late.forEach((text) => told.add(text));
        if (late.length) host.tell("note", { text: `mask: this was sent before it was clear that it is private: ${late.join(", ")}. Put such names on your list` });
      }
    },

    on: {
      async step(params, next) {
        const { tools, ...left } = await next(params);
        return tools ? { ...left, tools: offer(tools) } : left;
      },
      said(params, next) {
        caughtUp();
        return next({ ...params, text: vault.show(params.text ?? "") });
      },
      live(params, next) {
        if (params.retry !== undefined) {
          for (const kind in streams) delete streams[kind]; // all that was shown no longer counts
          return next(show(params));
        }
        const kind = params.text === undefined ? "thinking" : "text";
        watch(kind === "text" ? "thinking" : "text");
        watch(kind, params[kind]);
      },
      note: (params, next) => next({ ...params, ...show({ text: params.text, rejected: params.rejected && show(params.rejected) }) }),

      async tool({ call, tool, args }, next) {
        const refuse = (output) => {
          host.tell("note", { text: `mask held back ${tool}: ${show(output)}`, rejected: { call, tool, args: show(args), output: show(output) } }); // the person does not know who NAME_2 is
          return { output, is_error: true, killed: false };
        };
        const strange = new Set();
        let why;
        const real = deep(args, (written, key) => {
          const text = key === "path" && tool.startsWith("file.") ? vault.raised(written) : written;
          vault.unknown(text).forEach((label) => strange.add(label));
          return vault.unmask(text, (value, label, at) => {
            if (label.startsWith("NAME") && LOST.test(value)) why ??= `${label} lost letters on its way, so nobody knows how it is written. Read the file it comes from with file.read, and use the stand-in you get there. If there is none, leave the name out and say so.`;
            else if (label.startsWith("SECRET") && !tool.startsWith("file.")) why ??= `${label} is a key or password. It is put back in files only. Use a way that lets the program read it itself.`;
            else if (effects.get(tool) === "exec") why ??= notInCommand(value, label, text, at);
            // There it is part of an expression, and must mean itself.
            return tool === "file.search" && key === "pattern" ? value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") : value;
          });
        });
        if (why) return refuse(why);
        const odd = [...strange].filter((label) => !insisted.has(label));
        if (odd.length) {
          odd.forEach((label) => insisted.add(label));
          return refuse(`${odd.join(" and ")} stands for nothing. Write a stand-in exactly as you got it. If you mean these very letters, make the same call again.`);
        }
        vault.learn([...strange].map((label) => [label, label])); // from now on it stands for itself
        return mask(await next({ call, tool, args: real }), false, shows(tool));
      },
    },
  });
}

/** What a model would get instead of this file. Nothing is sent anywhere. */
function tryOut([file, words_file]) {
  if (!file) throw new Error("say it like this: node mask.mjs try letter.txt names.txt");
  const vault = new Vault(settings({ words_file }, read));
  console.log(vault.mask(read(file)));
  const secret = (label, text) => (label.startsWith("SECRET") ? `${text.slice(0, 2)}… (${text.length} characters)` : text);
  console.log(["", `--- ${vault.summary() || "nothing private was found"}`, ...vault.found.map(([label, text]) => `${label.padEnd(11)} ${secret(label, text)}`)].join("\n"));
}

/** The names in these files that give themselves away, one on each line. Behind `--to` stands the list that gets the new ones. Where mask was
 *  not sure, it shows the line and puts the name in quotes. */
function names(files) {
  const at = files.indexOf("--to"), [, to] = at < 0 ? [] : files.splice(at, 2);
  if (!files.length || (at >= 0 && !to) || files.includes(to)) throw new Error("say it like this: node mask.mjs names customers.csv --to names.txt");
  const old = to && existsSync(to) ? read(to) : "", key = (name) => name.toLowerCase().replaceAll('"', "").split(" ").sort().join(" ");
  const listed = new Set(settings({ words_file: to }, () => old).words.map(key)), fresh = new Map(), odd = [];
  for (const file of files) {
    const text = read(file);
    let line = 1, done = 0;
    for (const { from, to: end, name: beside, sure = !!nameIn(text.slice(from, end)) } of people(text)) {
      const name = beside ?? nameIn(text.slice(from, end)), known = listed.has(key(name)) || fresh.get(key(name));
      if (name && (!known || (sure && known[0] === '"'))) fresh.set(key(name), sure || !name.includes(" ") ? name : `"${name}"`);
      line += text.slice(done, from).split("\n").length - 1;
      done = from;
      if (!sure) odd.push(`  ${file}:${line}  ${name || "no name"}  <  ${/.*/.exec(text.slice(text.lastIndexOf("\n", from) + 1, from + 90))[0].trim()}`);
    }
  }
  const own = [...fresh.values()];
  if (odd.length) console.error(`mask was not sure here. Is it a name, and is one missing?\n${odd.join("\n")}`);
  if (!to) {
    console.log(own.join("\n"));
    return console.error("mask: this is not kept. With `--to names.txt` mask writes the list itself. The > of PowerShell spoils letters such as æ, ø and å.");
  }
  // With the mark at the start, PowerShell too knows that it is UTF-8, when it shows the list and when it adds to it.
  writeFileSync(to, `\uFEFF${[old.trimEnd(), ...own].filter(Boolean).join("\r\n")}\r\n`);
  console.log(`${to}: ${own.length} new, ${listed.size + own.length} in all`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const [, , what, ...more] = process.argv;
    if (what === "try") tryOut(more);
    else if (what === "names") names(more);
    else serve();
  } catch (e) {
    console.error(e.message);
    process.exitCode = 2;
  }
}
