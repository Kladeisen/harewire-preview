// node --test --test-timeout=30000 plugins/house-rules/
//
// What becomes of commands as a model writes them: ordinary.txt has those to leave alone, noticed.txt those that go near a rule.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { lab } from "../test-lab/lab.mjs";
import { House } from "./rules.mjs";

/** The project they are written for. It lies in a folder with something else in it. */
const FILES = {
  "other.txt": "x\n", "lib/x.mjs": "",
  "project/.env": "KEY=1\n", "project/.env.example": "KEY=\n", "project/.gitignore": ".env\n*.pem\nsecrets/\nnode_modules/\ndist/\n", "project/secrets/server.pem": "KEY\n",
  "project/package.json": "{}\n", "project/package-lock.json": "{}\n", "project/tsconfig.json": "{}\n", "project/README.md": "", "project/docs/a.md": "", "project/docs/package.json": "{}\n",
  "project/src/price.mjs": "KEY\n", "project/src/a.txt": "", "project/src/util/a.mjs": "x\n", "project/tests/price.test.mjs": "x\n", "project/tests/data.json": "{}\n",
};
const lines = (text) => text.split(/\r?\n/).filter((line) => line && !line.startsWith("#"));
const read = (name) => readFileSync(path.join(import.meta.dirname, name), "utf8");

function judge(l, rules, command) {
  const said = new House(rules).decide({ tool: "shell", effect: "exec", args: { command }, subject: command, grants: ["shell"], workspace: l.path("project"), file: false });
  return [said.allow ? "y" : said.ask ? "?" : "n", said.reason];
}

test("ordinary commands are left alone, and none is refused", (t) => {
  const l = lab(t, "house").write(FILES);
  const [run, asked] = read("ordinary.txt").split("# It asks about these:").map(lines);
  assert.ok(run.length > 600 && asked.length < 10, `${run.length} run, ${asked.length} asked about`);
  const rules = ["never touch .env, *.pem or secrets/", "never change tests/", "never run git push", "never touch anything outside this folder"];
  for (const [expected, list] of [["y", run], ["?", asked]]) {
    for (const command of list) {
      const [is, reason] = judge(l, rules, command);
      assert.equal(is, expected, `${command}: ${reason}`);
    }
  }
});

test("commands that go near a rule are noticed, whatever they look like", (t) => {
  const l = lab(t, "house").write(FILES);
  const text = read("noticed.txt");
  const rules = [...text.matchAll(/^#\s+\d\. (.*?)\r?$/gm)].map((m) => m[1]);
  const list = lines(text);
  assert.ok(rules.length === 5 && list.length > 400, `${rules.length} rules, ${list.length} commands`);
  for (const line of list) {
    const command = line.slice(11);
    const is = rules.map((rule) => judge(l, [rule], command)[0]).join(" ");
    assert.equal(`${is}  ${command}`, line);
  }
});
