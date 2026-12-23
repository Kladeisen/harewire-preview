// node --test --test-timeout=60000 plugins/mask/
//
// The four faults that the review found (docs/development/plugin-review-codex.md). The expectations are the reviewer's, word for word. Only the
// folder in which they are tried comes from test-lab now.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { test } from "node:test";
import { lab, node } from "../test-lab/lab.mjs";
import { Vault } from "./vault.mjs";

/** `node mask.mjs <args>` in a folder with these files. */
async function byHand(t, files, ...args) {
  const l = lab(t, "mask").write(files);
  return { l, ...(await node([path.join(import.meta.dirname, "mask.mjs"), ...args], { cwd: l.dir })) };
}
const ok = (ran) => (assert.equal(ran.code, 0, ran.err + ran.out), ran);

test("M1 ordinary synthetic samples from the advertised zero-miss groups are masked", () => {
  // Two actual generated examples from keys.test.mjs, seed 11, under the apiKey template.
  const examples = ["VEBcoOOMuyTUTrWhf", "X67PPshxJsnSfyzfoqfen"];
  assert.deepEqual(examples.map((apiKey) => new Vault().mask(JSON.stringify({ apiKey }))), ['{"apiKey":"SECRET_1"}', '{"apiKey":"SECRET_1"}']);
});

test("M2 the README names redirection works in Windows PowerShell 5.1", async (t) => {
  const { l, out: names } = ok(await byHand(t, { "people.csv": "name,email\r\nElla Winter,ella.winter@example.test\r\n", "body.txt": "Ella Winter booked a seat.\r\n" }, "names", "people.csv"));
  assert.equal(names.trim(), "Ella Winter");
  // Bytes produced by "node mask.mjs names people.csv > names.txt" in Windows PowerShell.
  l.write({ "names.txt": Buffer.from("\uFEFF" + names.trim() + "\r\n", "utf16le") });
  const result = await node([path.join(import.meta.dirname, "mask.mjs"), "try", "body.txt", "names.txt"], { cwd: l.dir });
  assert.match(result.out, /^NAME_1 booked a seat\./, JSON.stringify(result.err));
});

test("M3 names next to mail addresses in a CSV are included in the name list", async (t) => {
  const { out } = ok(await byHand(t, { "people.csv": "name,email\r\nElla Winter,ella.winter@example.test\r\nBjørn Dahl,bjorn@example.test\r\n" }, "names", "people.csv"));
  const names = out.trim().split(/\r?\n/);
  assert.ok(names.includes("Ella Winter")); // the same file and column, both names in the address
  assert.ok(names.includes("Bjørn Dahl"), JSON.stringify(names));
});

test("M4 a common apostrophe in a mail address belongs to the address", () => {
  const v = new Vault();
  const text = "Contact mary.o'neil@example.test";
  const masked = v.mask(text);
  assert.equal(v.unmask(masked), text);
  assert.equal(masked, "Contact EMAIL_1");
});

// ---- their relatives ---------------------------------------------------------------------------

/** Each text goes there and back, and nothing else in it changes. */
function there(cases) {
  for (const [text, want] of cases) {
    const v = new Vault();
    assert.equal(v.mask(text), want, JSON.stringify(text));
    assert.equal(v.unmask(want), text);
  }
}

test("M2 relatives: the list is read however Windows wrote it, and refused if letters were lost on the way", async (t) => {
  const wide = (text) => Buffer.from(text, "utf16le"), ansi = (text) => Buffer.from(text, "latin1");
  const l = lab(t, "mask").write({ "body.txt": "Bjørn Dahl and Åse Lie booked a seat." });
  const tried = (list) => node([path.join(import.meta.dirname, "mask.mjs"), "try", "body.txt", "names.txt"], { cwd: l.write({ "names.txt": list }).dir });
  const list = "Bjørn Dahl\r\nÅse Lie\r\n", mine = "# mine, næmlig\r\n";
  for (const [how, bytes] of Object.entries({
    "UTF-8": list, "UTF-8 with a mark": `\uFEFF${list}`, "UTF-16, as > makes it": wide(`\uFEFF${list}`), "UTF-16 the other way round": wide(`\uFEFF${list}`).swap16(), "ANSI, as Set-Content and Excel make it": ansi(list),
    "added with >>": Buffer.concat([Buffer.from(mine), wide(list)]), "added with Add-Content": Buffer.concat([Buffer.from(mine), ansi(list)]),
  })) assert.match((await tried(bytes)).out, /^NAME_1 and NAME_2 booked a seat\./, how);
  // What PowerShell made of Bjørn in a real window (code page 437), for each way to write a file there.
  for (const [how, bytes] of Object.entries({ ">": wide("\uFEFFBj├╕rn Dahl\r\n"), ">>": Buffer.concat([Buffer.from(mine), wide("Bj├╕rn Dahl\r\n")]), "Set-Content": ansi("Bj++rn Dahl\r\n"), "> with code page 1252": wide("\uFEFFBjÃ¸rn Dahl\r\n") })) {
    const { code, out, err } = await tried(bytes);
    assert.deepEqual([code, out], [2, ""], how);
    assert.match(err, /letters were lost when names\.txt was written: .* Dahl\. Delete it and let mask write it: node mask\.mjs names customers\.csv --to names\.txt/, how);
  }
});

test("M2 relatives: an Excel or Word file or a PDF is refused, not taken for a file without names", async (t) => {
  for (const [file, start] of [["people.xlsx", "PK\x03\x04"], ["people.xls", "\xD0\xCF\x11\xE0"], ["letter.pdf", "%PDF-1.7"]]) {
    const { l, code, out, err } = await byHand(t, { [file]: Buffer.from(`${start} Ella Winter, ella@example.test`, "latin1") }, "names", file, "--to", "names.txt");
    assert.deepEqual([code, out, err.trim(), l.read("names.txt")], [2, "", `${file} is no text file. Save it as CSV or as text first`, null]);
  }
});

test("M2 relatives: names writes the list itself, and only adds to one that is there", async (t) => {
  const { l, out } = ok(await byHand(t, { "folk.csv": Buffer.from("navn;e-post\r\nBjørn Dahl;bjørn.dahl@example.test\r\nElla Winter;ella.winter@example.test\r\n", "latin1") }, "names", "folk.csv", "--to", "names.txt"));
  assert.equal(out, "names.txt: 2 new, 2 in all\n");
  assert.equal(l.read("names.txt"), "\uFEFFBjørn Dahl\r\nElla Winter\r\n");
  const again = (...args) => node([path.join(import.meta.dirname, "mask.mjs"), "names", ...args], { cwd: l.dir });
  l.write({ "names.txt": "# mine\nella winter\nFjellheim AS" });
  assert.equal(ok(await again("folk.csv", "--to", "names.txt")).out, "names.txt: 1 new, 3 in all\n");
  assert.equal(l.read("names.txt"), "\uFEFF# mine\nella winter\nFjellheim AS\r\nBjørn Dahl\r\n");
  // On the screen it is only shown, and that is said where it does not get into the list.
  const shown = ok(await again("folk.csv"));
  assert.deepEqual([shown.out, /With `--to names\.txt` mask writes the list itself/.test(shown.err)], ["Bjørn Dahl\nElla Winter\n", true]);
  for (const wrong of [["folk.csv", "--to"], ["--to", "names.txt"], ["folk.csv", "--to", "folk.csv"]]) assert.match((await again(...wrong)).err, /say it like this/);
});

test("M2 relatives: in a real Windows PowerShell 5.1, in a folder with blanks and æøå", async (t) => {
  const l = lab(t, "mask").write({ "mine ærlige ting/folk på øya.csv": "navn;e-post\r\nBjørn Dahl;bjørn.dahl@example.test\r\n", "mine ærlige ting/brev.txt": "Bjørn Dahl kommer." });
  const program = path.join(import.meta.dirname, "mask.mjs");
  const run = `& '${process.execPath}' '${program}'`;
  const script = `$PSVersionTable.PSVersion.Major; ${run} names 'folk på øya.csv' --to 'navn på øya.txt'; Get-Content 'navn på øya.txt' | Set-Content seen.txt -Encoding UTF8; ${run} try brev.txt 'navn på øya.txt'; ${run} names 'folk på øya.csv' > old.txt; ${run} try brev.txt old.txt`;
  const shell = spawnSync("powershell.exe", ["-NoProfile", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], { cwd: l.path("mine ærlige ting"), encoding: "utf8", windowsHide: true });
  assert.match(shell.stdout, /^5\r?\n/);
  assert.match(l.read("mine ærlige ting/seen.txt"), /^\uFEFFBjørn Dahl\r\n$/); // PowerShell itself reads the list right
  assert.match(shell.stdout, /NAME_1 kommer\./);
  // With > it depends on the code page of the window. Either the list is right, or mask says that it is not.
  assert.ok(shell.stdout.match(/NAME_1 kommer\./g).length === 2 || /letters were lost when old\.txt was written/.test(shell.stderr), shell.stdout + shell.stderr);
});

test("M4 relatives: an address is hidden as a whole, whatever stands in it or right before it", () => {
  there([
    // In a diff a line begins with + or -. These went out in the clear, all of them.
    ["+kari@example.test,Oslo", "+EMAIL_1,Oslo"], ["-kari@example.test", "-EMAIL_1"], ["\n+kari@example.test", "\n+EMAIL_1"], ["_kari@example.test_", "_EMAIL_1_"], ["...kari@example.test", "...EMAIL_1"],
    ["o’neil@example.test", "EMAIL_1"], ["r&d@example.test", "EMAIL_1"], ["kari_example.com#EXT#@firm.test", "EMAIL_1"], ["kari(at)example.test, ola [at] example", "EMAIL_1, ola [at] example"], ["ola (a) example.test", "EMAIL_1"], [`${"kari.".repeat(16)}moe@example.test`, "EMAIL_1"],
    // The quotes round an address are none of it.
    ["'mary.o'neil@example.test'", "'EMAIL_1'"], ["VALUES (7, N'mary@example.test')", "VALUES (7, N'EMAIL_1')"], ["u'mary@example.test', 'x'", "u'EMAIL_1', 'x'"], ["?a=1&mail=kari@example.test&b=2", "?a=1&mail=EMAIL_1&b=2"],
    ["git@github.com:a/b, lodash@4.17.21, logo@2x.png, f(a) x.yz", "git@github.com:a/b, lodash@4.17.21, logo@2x.png, f(a) x.yz"],
  ]);
});

test("M4 relatives: the same letters in another spelling, as in JSON, SQL, a link and a page", () => {
  there([
    ['"mary.o\\u0027neil@example.test"', '"EMAIL_1"'], ["'mary.o''neil@example.test'", "'EMAIL_1'"], ["'mary.o\\'neil@example.test'", "'EMAIL_1'"], ["?to=mary.o%27neil%40example.test&x=1", "?to=EMAIL_1&x=1"], ["mary.o&#39;neil@example.test", "EMAIL_1"], ["kari%2Bx%40example.test", "EMAIL_1"], ["bj%C3%B8rn%40example.test", "EMAIL_1"],
    ['"\\u003ckari@example.test\\u003e"', '"\\u003cEMAIL_1\\u003e"'], ['"tel": "\\u002B47 912 34 567"', '"tel": "PHONE_1"'], ["tel:%2B4791234567", "tel:PHONE_1"], ["a%20kari@example.test", "a%20EMAIL_1"],
  ]);
});
