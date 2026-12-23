import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempDisposableSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { plugin } from "../../plugins/test-lab/lab.mjs";

// Set PLUGINS to run these checks against another copy of the plugins.
const source = resolve(process.env.PLUGINS ?? join(import.meta.dirname, "../../plugins"), "signal/signal.mjs");
const { scan } = await import(pathToFileURL(source));
const report = lines => scan(Buffer.from(lines.join("\n")), 1);

test("Signal: the worst lines of everyday logs are flagged", () => {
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

test("Signal: a time that ends in ,429 is not throttling", () => {
  const line = ms => `2026-12-14 08:12:01,${ms} INFO shop.web: GET /vare/12 200 14 ms`;
  assert.match(report([line(428)]), / 0 flagged/);
  assert.match(report([line(429)]), / 0 flagged/);
});

test("Signal: a fault that was there all November is not new on 1 December", () => {
  const fault = day => `${day} 08:00:01 web1 backup[812]: error: disk not mounted`;
  const lastDay = day => scan(Buffer.from([...Array(29).fill(fault("Nov 29")), fault(day)].join("\n")), 30);
  assert.match(lastDay("Nov 30"), /\(29 before/);
  assert.match(lastDay("Dec  1"), /\(29 before/);
});

test("Signal: a log with too many patterns gets advice that helps", () => {
  const word = n => String(n).replace(/\d/g, d => "abcdefghij"[d]);
  const lastLine = n => {
    const log = Buffer.from(Array.from({ length: n }, (_, i) => "error in " + word(i)).join("\n"));
    try { return scan(log, n); } catch (e) { return e.message; }
  };
  assert.match(lastLine(25_000), /1 flagged/);
  assert.doesNotMatch(lastLine(25_001), /Pick a shorter stretch/); // one line is as short as it gets
});

test("Signal: ordinary file names work, also Norwegian ones", async t => {
  using dir = mkdtempDisposableSync(join(tmpdir(), "signal-"));
  for (const name of ["referat fra mote.txt", "referat fra møte.txt", "referat (1).txt"]) {
    writeFileSync(join(dir.path, name), "topp\nmidt\nbunn\n");
    const signal = plugin(t, [process.execPath, source, name]);
    await signal.ask("hello", { contract: "tool", config: {} });
    const result = await signal.ask("call", { workspace: dir.path, tool: "", args: {} });
    assert.ok(!result.is_error, result.output);
    assert.match(result.output, /^3 lines\. From line 1, 0 flagged/, name);
  }
});

