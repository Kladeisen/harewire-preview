import test from "node:test";
import assert from "node:assert/strict";
import { join } from "node:path";
import { linkSync, mkdirSync, readdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { scan } from "./signal.mjs";
import { lab } from "../test-lab/lab.mjs";
import { cut, rpc, workspace } from "./rpc.mjs";
import { compare, incident, trial } from "./demo.mjs";

const analyze = (text, from = 1) => scan(Buffer.from(text), from);
const file = "service.log";
const message = "2026-09-11 ERROR timeout user=zoe grant=file.write private-marker";

test("S6 only LF ends a JSON request, even with literal line and paragraph separators", t => {
  const dir = workspace(t);
  writeFileSync(join(dir, file), message);
  const calls = ["\u2028", "\u2029"].map(separator => ({ note: "a" + separator + "b" }));
  for (const reply of rpc(dir, file, calls)) assert.match(reply.result.output, /error timeout x1/);
});

test("find a new burst, count by line and keep data and instructions out", () => {
  const text = Array.from({ length: 200 }, (_, i) => {
    if ([105, 154, 155, 156].includes(i + 1)) return message.replace("zoe", "customer" + i);
    return i % 20 === 0 ? "WARN retry job " + i : "INFO ok";
  }).join("\r\n") + "\r\n";
  const result = analyze(text, 101);
  assert.match(result, /^200 lines.*9 flagged in 2 groups/);
  assert.match(result, /error timeout x4 \(0 before, new\), first 105, last 156, peak 3 at lines 154-200/);
  assert.match(result, /warn retry x5 \(5 before, flat\)/);
  assert.doesNotMatch(result, /marker|customer|zoe|2026|grant|file.write/);
});

test("unequal windows compare rates, with panic before errors and excess over volume", () => {
  const result = analyze([
    "ERROR dropped", "ERROR dropped", "WARN retry", "INFO ok",
    "ERROR dropped", "ERROR dropped", "ERROR dropped", "ERROR vanished",
    "PANIC aborted", "WARN retry", "WARN retry", "WARN retry",
  ].join("\n"), 5).split("\n");
  assert.match(result[1], /fatal x1/);
  assert.match(result[2], /error x1 .*new/);
  assert.match(result[3], /error x3 .*down/);
  assert.match(result[4], /warn retry x3 .*up/);
});

test("rare patterns, huge lines, empty and binary data have bounded replies", () => {
  const text = [..."abcdefghijklmnop"].map(c => "ERROR code " + c).join("\n");
  assert.equal(analyze(text).split("\n").length, 9);
  assert.match(analyze("INFO OK\n\n"), /2 lines.*0 flagged/);
  for (const data of [Buffer.from("a".repeat(16385)), Buffer.alloc(0), Buffer.from([0xfe]), Buffer.from("a\0b")])
    assert.throws(() => scan(data, 1));
  assert.throws(() => analyze(message, 2));
});

test("callers cannot name files, pass bad splits or turn a log into a grant", t => {
  const dir = workspace(t);
  writeFileSync(join(dir, file), message);
  const bad = [{ path: "x" }, { from: 0 }, { from: -1 }, { from: "2" }, { from: 1.5 }, null, []];
  const replies = rpc(dir, file, [...bad, {}].map(args => ({ args })));
  assert.ok(replies.slice(0, -1).every(r => r.result.is_error === true));
  assert.match(replies.at(-1).result.output, /error timeout x1/);
  assert.doesNotMatch(JSON.stringify(replies), /zoe|marker|grant|file\.write/);
  for (const invalid of ["../outside", "C:/outside", "x:stream", "a//b", "nul", "CON.txt", ".hidden/name"]) {
    assert.throws(() => rpc(dir, invalid, []), /Choose one relative log path/);
  }
});

test("missing file, directory, hard link or junction fail without showing file data", t => {
  const dir = workspace(t), folder = join(dir, "real");
  mkdirSync(folder);
  writeFileSync(join(folder, file), message);
  symlinkSync(folder, join(dir, "linked"), "junction");
  const read = path => rpc(dir, path)[0].result;
  assert.ok(read("linked/" + file).is_error);
  assert.ok(!read("real/" + file).is_error);
  linkSync(join(folder, file), join(dir, "hard.log"));
  for (const path of ["gone.log", "real", "hard.log", "real/" + file]) {
    const result = read(path);
    assert.ok(result.is_error);
    assert.doesNotMatch(result.output, /zoe|marker|grant/);
  }
});

for (const mode of ["crash", "stall"]) test("stop before output by " + mode + " then reopen", async t => {
  const dir = workspace(t);
  writeFileSync(join(dir, file), message);
  await cut(dir, file, mode);
  assert.equal(readFileSync(join(dir, file), "utf8"), message);
  assert.deepEqual(readdirSync(dir), [file]);
  const [{ result }] = rpc(dir, file);
  assert.ok(!result.is_error, result.output);
  assert.match(result.output, /error timeout x1/);
});

const project = t => incident(lab(t, "signal"));
const unknown = events => events.find(e => e.kind === "tool.unknown" && e.data.tool === "signal").data;

test("Harewire marks a crashed scan unknown", async t => {
  const { events } = await trial(project(t), "crash");
  const result = unknown(events);
  assert.equal(result.killed, false);
  assert.match(result.output, /scan complete/);
});

test("Harewire cancels a blocked scan on its time limit", async t => {
  const { events } = await trial(project(t), "stall");
  const result = unknown(events);
  assert.equal(result.killed, true);
  assert.match(result.output, /scan complete/);
  assert.equal(events.at(-1).data.limit, "time");
});

test("Harewire locates the incident, removes Signal and denies the old call", t => compare(project(t)));
