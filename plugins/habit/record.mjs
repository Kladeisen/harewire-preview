// Watches one request while the model works on it, and makes an example of it: what each file was before and is after, and which
// other calls were made. How the model got there does not matter.

import { randomUUID } from "node:crypto";
import { tidy } from "./words.mjs";

/** How harewire ends an answer that is not the whole file. */
const PARTLY = /\n?\[lines \d+ to \d+ of \d+(?:, \d+ of \d+ words?)?\.(?: Go on with start=\d+\.)?\]$/;
/** And one of a file that is not UTF-8. That is left to the model. */
export const ENCODED = /\n\[This file is in [^\n]+, not UTF-8\.[^\n]*\]$/;
/** How it ends an answer that is the whole file. */
const COUNTED = /\[(\d+) lines?, (\d+) words?\]$/;
/**
 * The text without the count at its end. A file can end with such a line itself, so the numbers have to be right. The count stands on a line
 * of its own, so the last line end can be harewire's. It is, if all others are those of Windows.
 */
function uncounted(output) {
  const count = COUNTED.exec(output);
  if (!count) return output; // a harewire that does not count
  const text = output.slice(0, count.index);
  const lines = text ? text.replace(/\n$/, "").split("\n").length : 0;
  const words = text.match(/\P{White_Space}+/gu)?.length ?? 0;
  if (lines !== Number(count[1]) || words !== Number(count[2])) return output;
  return text.includes("\r\n") && text.search(/(?<!\r)\n/) === text.length - 1 ? text.slice(0, -1) : text;
}
/** Files that keys are kept in are not remembered. */
const PRIVATE = /(?:^|\/)(?:\.env(?!\.(?:example|sample|template)$)[^/]*|[^/]*\.(?:pem|key|pfx|p12|kdbx)|id_[a-z0-9]+|\.npmrc|\.netrc|[^/]*(?:credential|secret|password)[^/]*)$/i;
/** Commands that only look. Whatever they found out is in what was changed afterwards, or it did not matter. */
const LOOKS = /^(?:cd|dir|type|more|tree|where|ver|vol|echo|findstr|find(?!.* -(?:delete|exec|ok|fprint))|ls|cat|head|tail|grep|rg|pwd|wc|date \/t|time \/t|git (?:status|log|diff|show|blame|ls-files|rev-parse|remote -v|branch(?: -[avr]+| --show-current| --list)?$|tag(?: -l| --list)?$)|\S+ --version)(?=\s|$)/i;
const onlyLooks = (command) => {
  const quiet = command.replace(/\d?>\s*nul\b|2>&1/gi, "");
  return !/--output|[<>^\n]/.test(quiet) && quiet.split(/&&|\|\||[|&]/).every((part) => LOOKS.test(part.trim()));
};

/** What `file.edit` makes of a text. Null if it would have refused. A file with the line ends of Windows keeps them. */
export function edited(text, { old, new: put, all }) {
  const every = text.includes("\r\n") && !/(?<!\r)\n/.test(text);
  if (every || (!text.includes(old) && text.includes("\r\n") && !old.includes("\r"))) {
    [old, put] = [old, put].map((s) => s.replaceAll("\r\n", "\n").replaceAll("\n", "\r\n"));
  }
  const parts = text.split(old);
  return parts.length === 2 || (all && parts.length > 2) ? parts.join(put) : null;
}

/** All of a file from an answer of `file.read`: its text, null if there is no such file, and undefined if we cannot know. */
export function whole({ output, is_error }) {
  if (is_error) return /\(os error [23]\)/.test(output) ? null : undefined;
  return PARTLY.test(output) || ENCODED.test(output) || output.includes("[redacted]") ? undefined : uncounted(output);
}

export class Record {
  /** `effects`: what each tool can do, by its id. `look(path)` reads a file and gives harewire's answer. */
  constructor(words, day, effects, look, id = randomUUID()) {
    Object.assign(this, { words: tidy(words), day, effects, look, files: new Map(), steps: [], id });
  }
  file(path) {
    const name = path.replaceAll("\\", "/").replace(/^(?:\.\/)+/, "");
    const key = name.toLowerCase();
    if (!this.files.has(key)) this.files.set(key, { name }); // `now` is what is in it, as far as we know
    return this.files.get(key);
  }
  /** Nothing can be learned from this request any more. */
  spoil(why) {
    this.why ??= why;
  }

  /** Before a call goes on its way: a change says nothing if we do not know what was there. */
  async before(tool, args) {
    if (this.why || !/^file\.(?:edit|write)$/.test(tool)) return;
    const file = this.file(args.path);
    if (PRIVATE.test(file.name)) return this.spoil(`${file.name} may hold keys`);
    if (tool === "file.edit" && file.now === undefined) file.now = whole(await this.look(args.path));
  }

  after(tool, args, reply) {
    if (this.why) return;
    const looks = this.effects.get(tool) === "read" || (tool === "shell" && onlyLooks(String(args?.command)));
    if (reply.is_error && /^denied: /.test(reply.output)) return this.spoil("something was not allowed");
    if (tool === "file.read") {
      const file = this.file(args.path);
      let now = whole(reply);
      if (now === undefined) return;
      // The count stands on a line of its own, so a file whose last line has no end looks as if it had one.
      if (typeof file.now === "string" && now === `${file.now}\n`) now = file.now;
      if (file.was !== undefined && file.now !== now) this.spoil(`${file.name} was changed by something else, too`);
      file.now = now;
    } else if (reply.is_error) {
      if (!tool.startsWith("file.") && !looks) this.spoil("a command failed");
    } else if (/^file\.(?:edit|write)$/.test(tool)) {
      const file = this.file(args.path);
      const before = file.now;
      if (tool === "file.edit") file.now = typeof before === "string" ? edited(before, args) : null;
      // The answer does not say if there was a file before, but then the model would most likely have read it.
      else file.now = args.content;
      if (typeof file.now !== "string") return this.spoil(`it is not known what was in ${file.name}`);
      if (file.was === undefined) file.was = before ?? null;
      const at = this.steps.findIndex((s) => s.file === file);
      if (at < 0) this.steps.push({ file });
      else if (this.steps.slice(at).some((s) => s.tool)) this.spoil(`${file.name} was changed before and after a command`);
    } else if (!looks) {
      this.steps.push({ tool, args });
    }
  }

  /** `{ id, words, day, steps }`, or null if this is nothing to learn from. */
  example() {
    if (this.why || this.words.length > 300) return null;
    const steps = this.steps.map((s) => (s.tool ? s : { file: s.file.name, before: s.file.was, after: s.file.now })).filter((s) => s.tool || s.before !== s.after);
    return steps.length && steps.length <= 8 && JSON.stringify(steps).length < 400_000 ? { id: this.id, words: this.words, day: this.day, steps } : null;
  }
}
