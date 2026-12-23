// Writes down what a demo did, so that anybody can read it later: what was on the screen, every event of the run,
// what is left when the plugin is gone, and what the plugin adds to a request. Paths of this PC are left out.

import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import path from "node:path";
import { model, provider, REPO, slash } from "./lab.mjs";

export class Evidence {
  constructor(plugin) {
    this.dir = path.join(plugin, "evidence");
    rmSync(this.dir, { recursive: true, force: true });
    mkdirSync(this.dir);
  }
  /** Without the names of folders and people on this PC. */
  clean(text, lab) {
    const places = [[lab?.dir, "<project>"], [lab?.home, "<harewire home>"], [REPO, "<repo>"], [homedir(), "<home>"]];
    for (const [place, name] of places.filter(([p]) => p)) {
      for (const form of [place.replaceAll("\\", "\\\\"), place, slash(place)]) text = text.replaceAll(form, name);
    }
    return text.replaceAll(userInfo().username, "<user>");
  }
  write(name, text, lab) {
    writeFileSync(path.join(this.dir, name), `${this.clean(text, lab).replace(/\r\n/g, "\n").trimEnd()}\n`);
  }
  /** What was typed and what came back. */
  screen(name, lab, typed, { code, out, err }) {
    const parts = [`> ${typed}`, err.trimEnd(), out.trimEnd() && `--- the answer\n${out.trimEnd()}`, `--- exit ${code}`];
    this.write(`${name}.txt`, parts.filter(Boolean).join("\n\n"), lab);
  }
  /** Every event of a run, one to a line, as harewire kept it. */
  events(name, lab, run) {
    this.write(`${name}.events.jsonl`, lab.events(run).map((e) => JSON.stringify(e)).join("\n"), lab);
  }
}

/** Every file in a folder, by its path in there. */
export function filesIn(dir) {
  if (!existsSync(dir)) return [];
  const all = readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile());
  return all.map((e) => slash(path.relative(dir, path.join(e.parentPath, e.name)))).sort();
}

/** What a project that had a plugin still has, and one that never had it does not. In plain lines. */
export function leftBehind(had, never) {
  const extra = (a, b) => filesIn(a).filter((f) => !filesIn(b).includes(f));
  const trust = path.join(had.home, "trusted.json");
  const agreed = existsSync(trust) ? Object.values(JSON.parse(readFileSync(trust, "utf8"))).flat() : [];
  return [
    `files in the project that would not be there without it: ${extra(had.dir, never.dir).join(", ") || "none"}`,
    `files outside the project: ${extra(had.home, never.home).filter((f) => f !== "trusted.json").join(", ") || "none"}`,
    `in harewire's own list of what you agreed to: ${agreed.filter((l) => l.startsWith("starts the program")).join("; ") || "nothing"}`,
  ];
}

/** The size in bytes of the first request that a config sends for `goal`. `write(url)` gets the config ready. */
export async function firstRequest(lab, goal, write) {
  const p = await provider(null, () => ({ text: "Nothing to do." }));
  write(model(p.url));
  const ran = await lab.ask(goal);
  await p.close();
  if (ran.code !== 0) throw new Error(ran.err);
  const { raw, request } = p.seen[0];
  return { bytes: Buffer.byteLength(JSON.stringify(request)), request, raw };
}
