import { isUtf8 } from "node:buffer";
import { plainPath, readLocal } from "../lib/files.mjs";
import { fields, need, readTool, Refusal } from "../lib/wire.mjs";

// Only these labels and counts can reach the model. The pattern used as the
// map key never leaves this process, even for a group with just one line.
const clues = [
  [/\b(timeout|timed out|deadline exceeded|etimedout)\b/i, "timeout"],
  [/\b(oom|out of memory|outofmemory(?:error|exception))\b/i, "memory"],
  [/\b(denied|forbidden|unauthorized|permission)\b/i, "access"],
  [/\b(too many requests|rate limit(?:ed)?)\b/i, "throttled"],
  [/\b(disconnected|refused|econnreset|econnrefused|broken pipe)\b/i, "connection"],
  [/\b(not found|missing|enoent)\b/i, "missing"],
  [/\b(retry|retrying)\b/i, "retry"],
];

// A response or access log puts the status after HTTP/1.1 (and possibly a quote).
// A field must start on its own, so a URL such as /orders/429?status=500 does not count.
const httpStatus = /(?:\bHTTP(?:\/\d+(?:\.\d+)?)?"?\s+|(?:^|[\s,{])(?:status|"status")\s*[:=]\s*"?)(429|5\d\d)(?="?(?:$|[\s,;}\]]))/i;

function pattern(line) {
  const status = httpStatus.exec(line)?.[1];
  const clue = status === "429" ? "throttled" : clues.find(([re]) => re.test(line))?.[1] ?? "";
  const level = /\b(fatal|panic|crash|crit(?:ical)?|emerg(?:ency)?|alert|segfault)\b/i.test(line) ? 3
    : status?.startsWith("5") || /\b(err|fail(?:ed|ure)?|traceback|severe|unhandled rejection|[\w$]*(?:error|exception)(?:group)?)\b/i.test(line) ? 2
    : /\b(warn|warning)\b/i.test(line) || clue ? 1 : 0;
  if (!level) return { level };
  const shape = line.toLowerCase()
    .replace(/\b(?:mon(?:day)?|tue(?:sday)?|wed(?:nesday)?|thu(?:rsday)?|fri(?:day)?|sat(?:urday)?|sun(?:day)?)\b(?=[, ]+\w)/g, "#")
    .replace(/\b(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\b(?=\s+\d|[\/-]\d)/g, "#")
    .replace(/\b[0-9a-f]{8}-[0-9a-f-]{27,}\b/g, "#")
    .replace(/\b[a-z_][\w.-]{0,63}=[^\s,]*/g, pair => pair.slice(0, pair.indexOf("=")) + "=#")
    .replace(/\b[0-9a-f]{8,}\b|\d+/g, "#").replace(/\s+/g, " ").trim();
  return { level, clue, shape };
}

const textOnly = "Use an intact UTF-8, UTF-16 or Windows-1252 text log.";

// Follow file.read (crates/harewire/src/encoding.rs). A mark takes precedence over any guess.
function encodingOf(data) {
  const mark = data.length >= 2 && data.readUInt16LE();
  if (mark === 0xfeff) return "utf-16le";
  if (mark === 0xfffe) return "utf-16be";
  if (data.subarray(0, 3).equals(Buffer.from("\ufeff"))) return "utf-8";
  if (data.includes(0)) {
    // Unmarked UTF-16 needs zeros on just one side of at least half the pairs.
    const zeros = [0, 0];
    for (let i = 0; i < data.length; i++) if (data[i] === 0) zeros[i % 2]++;
    need(Math.min(...zeros) === 0 && Math.max(...zeros) * 4 >= data.length, textOnly);
    return zeros[0] ? "utf-16be" : "utf-16le";
  }
  if (isUtf8(data)) return "utf-8";
  // Prefer refusing damaged UTF-8 to treating it as an old Windows file.
  let good = 0, bad = 0;
  for (const c of data.toString("utf8")) {
    if (c === "\ufffd") bad++;
    else if (c > "\x7f") good++;
  }
  need(data.length > 1 && good <= bad, textOnly);
  return "windows-1252";
}

export function scan(data, from) {
  const encoding = encodingOf(data);
  let text;
  try {
    text = new TextDecoder(encoding, { fatal: true }).decode(data);
  } catch {
    throw new Refusal(textOnly);
  }
  // Keep UTF-8 terminal controls. For the other encodings use file.read's check for binary data.
  const binary = encoding === "utf-8" ? /\0/ : /[\x00-\x08\x0b\x0e-\x19\x1c-\x1f\x7f-\x9f]/;
  need(!binary.test(text), textOnly);
  const unit = encoding.startsWith("utf-16") ? 2 : 1;
  const groups = new Map();
  let lines = 0, marked = 0;
  for (let start = 0; start < text.length;) {
    let end = text.indexOf("\n", start);
    if (end === -1) end = text.length;
    const line = text.slice(start, end);
    const bytes = encoding === "utf-8" ? Buffer.byteLength(line) : line.length * unit;
    need(++lines <= 250_000 && bytes <= 16384, "Use at most 250000 lines of up to 16 KiB each.");
    start = end + 1;
    const { level, clue, shape } = pattern(line);
    if (!level) continue;
    const key = level + "/" + clue + "/" + shape;
    if (!groups.has(key)) {
      need(groups.size < 25000, "Too many patterns. Use a smaller copy of the log.");
      groups.set(key, { level, clue, before: 0, hits: [] });
    }
    const group = groups.get(key);
    if (lines < from) group.before++;
    else {
      group.hits.push(lines);
      marked++;
    }
  }
  need(from <= lines, "Choose a first line inside a nonempty log.");
  const span = lines - from + 1;
  const ranked = [];
  for (const group of groups.values()) {
    const { before, hits } = group;
    if (!hits.length) continue;
    const expected = from > 1 ? before * span / (from - 1) : 0;
    ranked.push({ ...group, extra: hits.length - expected });
  }
  ranked.sort((a, b) => b.level - a.level || b.extra - a.extra || a.hits[0] - b.hits[0]);
  const result = [lines + (lines === 1 ? " line" : " lines") + ". From line " + from + ", " + marked
    + " flagged in " + ranked.length + (ranked.length === 1 ? " group." : " groups.")
    + (ranked.length > 8 ? " Showing 8 by severity then excess." : "")];
  for (const { level, clue, hits, before, extra } of ranked.slice(0, 8)) {
    let left = 0, peak = 0, at;
    for (let i = 0; i < hits.length; i++) {
      while (hits[i] - hits[left] >= 50) left++;
      if (i - left + 1 > peak) {
        peak = i - left + 1;
        at = hits[left];
      }
    }
    const label = ["", "warn", "error", "fatal"][level] + (clue ? " " + clue : "");
    const trend = !before ? "new" : extra > 0 ? "up" : extra < 0 ? "down" : "flat";
    const compare = from === 1 ? "" : " (" + before + " before, " + trend + ")";
    result.push(label + " x" + hits.length + compare + ", first " + hits[0] + ", last " + hits.at(-1)
      + ", peak " + peak + " at lines " + at + "-" + Math.min(at + 49, lines));
  }
  return result.join("\n");
}

if (import.meta.main) {
  const [file, ...extra] = process.argv.slice(2);
  readTool("signal", "Group faults in the chosen log. Compare with earlier lines using from. Returns counts and line numbers.",
    { type: "object", additionalProperties: false, properties: { from: { type: "integer", minimum: 1 } } }, () => {
      need(plainPath(file) && !extra.length, "Choose one relative log path using / and ordinary Windows file names. Hidden paths, links and sensitive files are excluded.");
      return (root, args) => {
        need(fields(args, "from") && (args.from === undefined || Number.isSafeInteger(args.from) && args.from > 0),
          "Use a positive line number for from.");
        return scan(readLocal(root, file, 16 * 1024 * 1024), args.from ?? 1);
      };
    });
}
