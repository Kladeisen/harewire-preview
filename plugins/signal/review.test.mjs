import test from "node:test";
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { scan } from "./signal.mjs";
import { rpc, workspace } from "./rpc.mjs";

const report = lines => scan(Buffer.from(lines.join("\n")), 1);

test("S1 Signal: the worst lines of everyday logs are flagged", () => {
  const seen = line => !/ 0 flagged/.test(report([line]));
  assert.ok(seen("2026-12-14 08:12:01 ERROR shop.db: connection pool exhausted"));
  const missed = [
    "2026-12-14 08:12:01 CRITICAL shop.db: connection pool exhausted", // Python's highest level
    "ValueError: cart 8812 has no price",
    "TypeError: Cannot read properties of undefined (reading 'total')",
    "java.lang.NullPointerException: basket",
    "fail: Microsoft.AspNetCore.Server.Kestrel[13]", // how .NET writes an error on the console
  ].filter(line => !seen(line));
  assert.deepEqual(missed, []);
});

test("S2 Signal: a time that ends in ,429 is not throttling", () => {
  const line = ms => `2026-12-14 08:12:01,${ms} INFO shop.web: GET /vare/12 200 14 ms`;
  assert.match(report([line(428)]), / 0 flagged/);
  assert.match(report([line(429)]), / 0 flagged/);
});

test("S7 Signal finds the 39 server errors in an access log and ignores order 429", () => {
  const log = Array.from({ length: 1000 }, (_, i) =>
    `10.0.0.${i % 255} - - [20/Dec/2026:10:00:${String(i % 60).padStart(2, "0")} +0100] ` +
    `"GET /orders/${i} HTTP/1.1" ${i > 800 && i < 840 ? 500 : 200} 512`);
  assert.equal(report(log), "1000 lines. From line 1, 39 flagged in 1 group.\n" +
    "error x39, first 802, last 840, peak 39 at lines 802-851");
});

test("S8 Signal counts HTTP statuses in responses and status fields", () => {
  for (const format of [
    code => `"GET /orders/429 HTTP/2.0" ${code} 500 "-" "Browser"`,
    code => `HTTP/1.1" ${code}`,
    code => `HTTP/1.1 ${code} response`,
    code => `HTTP ${code}`,
    code => `request status=${code} bytes=429`,
    code => `{"order":429,"status": ${code},"size":500}`,
    code => `{"status":"${code}"}`,
  ]) {
    for (const code of [500, 502, 503, 599]) assert.match(report([format(code)]), /\nerror x1,/, format(code));
    assert.match(report([format(429)]), /\nwarn throttled x1,/, format(429));
    for (const code of [200, 404, 499, 600, 5000]) assert.match(report([format(code)]), / 0 flagged/, format(code));
  }
  assert.match(report(["ERROR status=504 timed out"]), /1 flagged.*\nerror timeout x1/);
  assert.match(report(["rate limited", "too many requests"]), /2 flagged/);
});

test("S9 Signal ignores numbers in orders, URLs, timestamps and byte counts", () => {
  assert.match(report([
    "INFO order 429 took 500 ms", "GET /orders/500?status=429 HTTP/1.1\" 200 503",
    "GET /orders/429 200", "10:00:00.429 500 bytes", '{"id":429,"amount":504}',
    "status=429.5", "status=500ms", "job_status=500", "amount=429", "429", "500",
  ]), / 0 flagged/);
});

test("S3 Signal: a fault that was there all November is not new on 1 December", () => {
  const fault = day => `${day} 08:00:01 web1 backup[812]: error: disk not mounted`;
  const lastDay = day => scan(Buffer.from([...Array(29).fill(fault("Nov 29")), fault(day)].join("\n")), 30);
  assert.match(lastDay("Nov 30"), /\(29 before/);
  assert.match(lastDay("Dec  1"), /\(29 before/);
});

test("S4 Signal: a log with too many patterns gets advice that helps", () => {
  const word = n => String(n).replace(/\d/g, d => "abcdefghij"[d]);
  const lastLine = n => {
    const log = Buffer.from(Array.from({ length: n }, (_, i) => "error in " + word(i)).join("\n"));
    try { return scan(log, n); } catch (e) { return e.message; }
  };
  assert.match(lastLine(25_000), /1 flagged/);
  assert.doesNotMatch(lastLine(25_001), /Pick a shorter stretch/); // one line is as short as it gets
});

test("S5 Signal: ordinary file names work, also Norwegian ones", t => {
  const dir = workspace(t);
  for (const name of ["referat fra mote.txt", "referat fra møte.txt", "referat (1).txt"]) {
    writeFileSync(join(dir, name), "topp\nmidt\nbunn\n");
    const [{ result }] = rpc(dir, name);
    assert.ok(!result.is_error, result.output);
    assert.match(result.output, /^3 lines\. From line 1, 0 flagged/, name);
  }
});

test("S10 Signal gives the same counts and line numbers for Windows logs", t => {
  const dir = workspace(t);
  const text = "ERROR timeout Bjørn 50 €\r\nready\r\nERROR timeout Bjørn 51 €\r\nready\r\n";
  const output = scan(Buffer.from(text), 2);
  assert.equal(output, "4 lines. From line 2, 1 flagged in 1 group.\n" +
    "error timeout x1 (1 before, down), first 3, last 3, peak 1 at lines 3-4");
  for (const [name, data] of [
    ["powershell.log", Buffer.from("\ufeff" + text, "utf16le")],
    ["big.log", Buffer.from("\ufeff" + text, "utf16le").swap16()],
    ["little.log", Buffer.from(text, "utf16le")],
    ["unmarked-big.log", Buffer.from(text, "utf16le").swap16()],
    ["legacy.log", Buffer.from(text.replaceAll("€", "\x80"), "latin1")],
    ["marked.log", Buffer.from("\ufeff" + text)],
  ]) {
    writeFileSync(join(dir, name), data);
    const [{ result }] = rpc(dir, name, [{ args: { from: 2 } }]);
    assert.deepEqual(result, { output }, name);
  }
});

test("S11 Signal keeps the byte limit per line and rejects damaged text", () => {
  for (const make of [
    n => Buffer.from("\ufeff" + "Ċ".repeat(n / 2), "utf16le"),
    n => Buffer.alloc(n, 0xf8),
    n => Buffer.from("ø".repeat(n / 2)),
  ]) {
    assert.match(scan(make(16384), 1), /^1 line\. From line 1, 0 flagged/);
    assert.throws(() => scan(make(16386), 1), /16 KiB/);
  }
  for (const data of [
    Buffer.from([0xff, 0xfe, 0x61]), Buffer.from([0xfe, 0xff, 0xd8, 0x3d]),
    Buffer.from("\ufeffERROR\0binary", "utf16le"), Buffer.from([0x89, 0x01, 0x02, 0xff]),
    Buffer.from("blåbær og brød").subarray(0, -2), Buffer.from([0xef, 0xbb, 0xbf, 0xf8]),
  ]) assert.throws(() => scan(data, 1), /UTF/);
});

test("S12 Signal limits decoded lines and checks file size before decoding", t => {
  const data = Buffer.from("\ufeff" + "\n".repeat(250001), "utf16le");
  assert.match(scan(data.subarray(0, -2), 250000), /^250000 lines\. From line 250000, 0 flagged/);
  assert.throws(() => scan(data, 1), /250000 lines/);
  const dir = workspace(t);
  writeFileSync(join(dir, "large.log"), Buffer.alloc(16 * 1024 * 1024 + 1));
  const [{ result }] = rpc(dir, "large.log");
  assert.ok(result.is_error);
  assert.match(result.output, /too big/);
  assert.throws(() => rpc(dir, "id_rsa", []), /sensitive files/);
});

test("S13 Signal still reads UTF-8 terminal logs with backspaces", () => {
  assert.match(report(["progress 1\b2\b3", "ERROR disconnected"]), /2 lines.*1 flagged.*\nerror connection x1/);
});

