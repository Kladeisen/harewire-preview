import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { ASK, lab, model, provider, REPO, slash, SNAPSHOT, STORE, TOOLS } from "../test-lab/lab.mjs";

const README = readFileSync(new URL("README.md", import.meta.url), "utf8").replaceAll("\r\n", "\n");
/** Does what it is asked for, the way a model would. */
function worker({ messages }) {
  const from = messages.findLastIndex((m) => m.role === "user");
  const results = messages.slice(from + 1).filter((m) => m.role === "tool").map((m) => m.content);
  const [, minutes, who] = /^log (\d+) minutes on (\w+)$/.exec(messages[from].content) ?? [];
  if (!who || results.length > 1) return { text: who ? "Saved." : "Hello." };
  const last = results[0]?.split("\n").at(-2); // below it stands how many lines there are
  if (!last) return { calls: [["file_read", { path: "hours.csv" }]] };
  return { calls: [["file_edit", { path: "hours.csv", old: last, new: `${last}\n${/Today is (\S+)\./.exec(messages[0].content)[1]},${minutes},${who}` }]] };
}

test("README setup: with these lines and commands your own model does a job twice, and the third time Habit does it", async (t) => {
  const blocks = [...README.split("## Everyday use")[0].matchAll(/^```(\w*)\n([\s\S]+?)^```$/gm)];
  const csv = "date,minutes,customer\n2026-12-18,30,beta\n2026-12-01,15,omega\n";
  const l = lab(t, "habit").write({ "hours.csv": csv });
  const p = await provider(t, worker);
  const [[, , lines]] = blocks.filter(([, kind]) => kind === "toml");
  // The rest is what `harewire init` writes, with files allowed, because nobody is at the keyboard here.
  l.config(`model = "m"\nallow = ["file.*"]\n${TOOLS}`, lines.replaceAll("C:/path/to", slash(REPO)), ASK, STORE, SNAPSHOT, model(p.url));
  const hello = await l.ask("say hello to me");
  assert.deepEqual([hello.code, hello.out.trim(), p.seen.length], [0, "Hello.", 1], hello.err);

  const commands = blocks.filter(([, kind]) => !kind).map(([, , text]) => text).join("");
  assert.match(commands, /^Set-Alias harewire "C:\\path\\to\\target\\release\\harewire\.exe"\n/);
  l.write({ "setup.ps1": `\ufeff${commands.replace("C:\\path\\to", REPO)}` });
  const shell = spawn("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", l.path("setup.ps1")], { cwd: l.dir, env: l.env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
  let screen = "";
  for (const stream of [shell.stdout, shell.stderr]) stream.setEncoding("utf8").on("data", (d) => (screen += d));
  assert.equal(await new Promise((done) => shell.on("close", done)), 0, screen);
  const today = /^(\S+),45,acme$/m.exec(l.read("hours.csv"))?.[1];
  assert.equal(l.read("hours.csv"), `${csv}${today},45,acme\n${today},20,beta\n${today},60,acme\n`, screen);
  assert.match(screen, /Saved\.[\s\S]*If you want that: harewire "habit yes 1"[\s\S]*Saved\.[\s\S]*From now on this needs no model[\s\S]*Done without a model/);
  assert.equal(p.seen.length, 1 + 3 + 3, screen); // hello, and the first two jobs
});

test("README in Windows PowerShell 5.1: teach, accept, replay, undo, interrupt, resume and remove", (t) => {
  const l = lab(t, "walkthrough");
  const tour = README.split("## Verify changes")[0];
  const script = [...tour.matchAll(/```powershell\n([\s\S]+?)```/g)].map((m) => m[1]).join("\n");
  // Give Ctrl+C its own console. Use the command in the README and wait for the second tool.
  const press = String.raw`
$env:LAB_LINE = '"$1"'
$helper = Join-Path $root 'plugins\test-lab\ctrl-c.ps1'
$sign = Join-Path $work 'waiting'
$line = '-NoProfile -ExecutionPolicy Bypass -File "{0}" -Exe "{1}" -Dir "{2}" -Sign "{3}"' -f $helper,$hw,$work,$sign
$report = Join-Path $trial 'interrupt.txt'
Start-Process -FilePath powershell.exe -ArgumentList $line -WindowStyle Hidden -Wait -RedirectStandardOutput $report
Get-Content -LiteralPath $report
`;
  const ps = String.raw`$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
if ($PSVersionTable.PSVersion.ToString(2) -ne '5.1') { throw 'Use Windows PowerShell 5.1' }
` + script.replace(/& \$hw '(open class for birch)'/, press);
  l.write({ "tour.ps1": "\ufeff" + ps });
  const { status, stdout, stderr, error } = spawnSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", l.path("tour.ps1")],
    { cwd: REPO, windowsHide: true, encoding: "utf8", timeout: 55000, env: { ...l.env, TEMP: l.dir } });
  if (error) throw error;
  const output = stdout.replaceAll("\r\n", "\n");
  const screen = output + stderr;
  assert.equal(status, 0, screen);
  assert.match(output, /Venue: Room 3[\s\S]*From now on[\s\S]*Done without a model[\s\S]*# maple\nVenue: Room 3/, screen);
  assert.match(output, /exit 1[\s\S]*stopped[\s\S]*Pi resumed[\s\S]*# birch\nVenue: Room 3[\s\S]*Pi answered/, screen);
  assert.match(output, /Forgotten: [\s\S]*No habits yet[\s\S]*Forgotten, all of it[\s\S]*Habit removed/, screen);
  assert.equal(output.match(/^False$/gm)?.length, 4, screen);
  const trial = output.trim().split("\n").at(-1);
  assert.ok(trial.startsWith(join(l.dir, "Habit æøå ")), screen);
  const work = join(trial, "Class notes");
  const page = (name) => readFileSync(join(work, name + ".md"), "utf8");
  for (const name of ["willow", "oak", "birch"]) assert.equal(page(name), `# ${name}\r\nVenue: Room 3\r\n`);
  using db = new DatabaseSync(join(work, ".harewire/runs.db"), { readOnly: true });
  const results = db.prepare("SELECT json_extract(data,'$.status') AS status FROM events WHERE kind='run.finished'").all();
  assert.deepEqual(results.map((e) => e.status).filter((s) => s !== "done"), ["cancelled"], screen);
  const birch = db.prepare("SELECT run FROM events WHERE kind='run.created' AND json_extract(data,'$.task.goal')='open class for birch'").get();
  const events = db.prepare("SELECT kind,data FROM events WHERE run=? ORDER BY seq").all(birch.run);
  const values = (kind, key) => events.filter((e) => e.kind === kind).map((e) => JSON.parse(e.data)[key]);
  assert.deepEqual(values("run.finished", "status"), ["cancelled", "done"]);
  assert.deepEqual(values("tool.intent", "tool"), ["file.list", "file.write", "shell"]);
});
