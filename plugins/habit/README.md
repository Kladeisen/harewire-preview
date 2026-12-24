# Habit

Habit is a Harewire loop plugin for small, repeatable jobs. After two matching examples it can offer a shortcut. Review the proposed edits and commands, then decide whether to let Habit handle future requests with Harewire's tools. Until you agree, the inner loop still handles the work.

## Set it up

You need

- Harewire, [built from this clone](../../docs/user-guide.md), and a project in which it already works with your model. `init` makes the `harewire.toml` for that.
- Node 26, and a loop that is a program of its own. pi comes with Harewire: run `npm ci --ignore-scripts` in `adapters\pi` once. Habit cannot stand in front of the built-in loop.

Write the folder of your clone in place of `C:/path/to`. The commands are for PowerShell, in the folder of your project.

**1. Make `harewire` a command.** A build only makes `target\release\harewire.exe`. This line holds until you close the window:

```
Set-Alias harewire "C:\path\to\target\release\harewire.exe"
```

**2. Put Habit in front of the loop.** In `harewire.toml`, replace the `[loop]` part with these lines. Everything else stays, also your model and its key.

```toml
[loop]
use = "loop.habit"
command = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "--allow-fs-write=*", "C:/path/to/plugins/habit/habit.mjs", "--",
  "node", "--permission", "--allow-net", "--allow-fs-read=C:/path/to/adapters/pi", "C:/path/to/adapters/pi/loop-pi.mjs"]
```

The part behind the `"--"` is your loop. If it had settings of its own, such as `env = […]` or `provider` in `[loop.config]`, keep them. The first time, Harewire asks if it may start these programs. In a script, add `--trust` once.

**3. Ask for a small job, and then for another one of the kind.** Take one that you really have. This one adds lines to a list `hours.csv`:

```
harewire "log 45 minutes on acme"
harewire "log 20 minutes on beta"
```

If your model did both the same way, Habit shows what it would do from now on. Say yes, and the next one needs no model:

```
harewire "habit yes 1"
harewire "log 60 minutes on acme"
```

Habit reads Harewire's log to see how a job ended. It looks in `.harewire/runs.db`, where `init` puts it, and in `.harewire/log.db`. If your `[store]` has another `path`, write the same path as `habit_log` under `[loop.config]`. If Habit cannot read the log, the model does everything, as without Habit.

## Everyday use

| Request | Effect |
| --- | --- |
| `harewire "habit list"` | See proposals, accepted habits and declined patterns. |
| `harewire "habit yes 1"` | Accept the displayed proposal for this folder. |
| `harewire "habit no 1"` | Decline this pattern and suppress future offers for it. |
| `harewire "habit forget 1"` | Remove one habit. It can be learned again. |
| `harewire "habit forget all"` | Clear the project's examples, habits, declines and approvals. |

Use a separate session for each demonstration. Habit considers only the first single-line request of up to 300 characters in the configuration folder. It can learn list and table edits, moves, new files and commands. A broader pattern that includes other files needs another yes. In chat you can still type `habit list` or `habit yes 1` later.

**Habit only learns from files in UTF-8.** Others stay with the model, however often you ask, and you get no offer. The usual case is a table with letters such as æ, ø and å that Excel saved as `CSV (Comma delimited)`: that one is in Windows-1252. Save it as `CSV UTF-8`, and Habit can learn from it.

Harewire runs checks after the loop returns. Habit keeps an example pending until a later invocation can verify `run.finished`. A session qualifies only if it finished with `done` and passed any required checks.

- With checks, run `habit list` after the second success to see the offer.
- Without checks, you may see a preview immediately. A cancelled or failed attempt cannot turn that preview into an accepted habit.
- If a replay fails its checks, the inner loop handles the next match. A successful demonstration can restore automatic replay.

Harewire applies its normal tool policy. Habit defers to the inner loop if a match is ambiguous, the file no longer fits the pattern or a tool call is denied. If a command of a habit runs and then fails, Habit says that it has run, and the model goes on from there.

### When the model does it after all

After your yes, Habit compares each request with the examples it learned from. It leaves the request to the inner loop, and says why, if a value in it

- has more words than any example had. After `log 45 minutes on acme` and `log 20 minutes on beta`, the request `log 60 minutes on acme overtime` goes to the model. Words that already stand in a file of this habit are fine.
- has a word about time, repeating or refusing that no example had, in English or Norwegian: `acme yesterday`, `acme again`, `acme ikke fakturert`.
- is of another kind, such as `two` where there was always a number, or `acme and beta`.

What the model then does counts as one more example if it is the usual thing. After `add oat milk to shopping.md`, a name with two words is nothing unusual any more. The lists of words cannot be complete, so look at what was written.

### After an undo

After `harewire undo last`, the same request goes back to the inner loop, even for a command-only habit. The inner loop can still choose to do the work. Undo can restore tracked files. It cannot reverse arbitrary command effects.

## Try it offline in Windows PowerShell 5.1

Start a new PowerShell session at the root of this clone with Node on PATH, `target\release\harewire.exe` built and pi's packages in `adapters\pi\node_modules`. Run the blocks in order. The example creates a temporary project and a separate profile. It grants file tools and one specific command for this exercise. No model and no key is needed: pi plays the answers that stand in the config (`provider = "faux"`).

```powershell
$root = (Get-Location).Path
$env:HAREWIRE_HOME = Join-Path $root '.home'
$hw = Join-Path $root 'target\release\harewire.exe'
$repo = $root.Replace('\','/')
$trial = Join-Path $env:TEMP ("Habit æøå " + [guid]::NewGuid())
$work = Join-Path $trial 'Class notes'
$oldLocal = $env:LOCALAPPDATA
$env:LOCALAPPDATA = Join-Path $trial 'Profile'
New-Item -ItemType Directory -Path $work,$env:LOCALAPPDATA | Out-Null
Push-Location -LiteralPath $work
$utf8 = New-Object Text.UTF8Encoding($false)
$cfg = Join-Path $work 'harewire.toml'
$finish = @'
import fs from "node:fs";
if (fs.existsSync("pause")) {
  fs.writeFileSync("waiting", "ready");
  setTimeout(() => {}, 60000);
}
'@
[IO.File]::WriteAllText((Join-Path $work 'finish.mjs'), $finish, $utf8)

function Set-HabitExample([string]$Name) {
    $script = '[{say="Pi answered"}, {say="Pi resumed"}]'
    if ($Name) {
        $script = @"
[{calls=[{tool="file_write",args={path="$Name.md",content="# $Name\r\nVenue: Room 3\r\n"}},{tool="shell",args={command="node finish.mjs"}}]}, {say="Saved by pi"}]
"@
    }
    $config = @"
tools = ["file.read","file.list","file.write","shell"]
allow = ["file.*","shell = node finish.mjs"]
[loop]
use = "loop.habit"
command = [
  "node","--permission","--allow-child-process","--allow-fs-read=*","--allow-fs-write=*",
  "$repo/plugins/habit/habit.mjs","--",
  "node","--permission","--allow-fs-read=$repo/adapters/pi","$repo/adapters/pi/loop-pi.mjs"
]
[loop.config]
provider = "faux"
script = $script
[policy]
use = "policy.ask"
[store]
use = "store.sqlite"
config = {path=".harewire/runs.db"}
[snapshot]
use = "snapshot.local"
config = {path=".harewire/files.db"}
"@
    [IO.File]::WriteAllText($cfg, $config, $utf8)
}
```

### Teach, review and replay

Each call starts a fresh Harewire session. The two named calls to `Set-HabitExample` give pi its examples. Calling `Set-HabitExample` without a name then removes all scripted tool calls. Only Habit can create the third page.

```powershell
Set-HabitExample willow
& $hw 'open class for willow' --trust
Set-HabitExample oak
& $hw 'open class for oak'
Set-HabitExample
& $hw 'habit list'
```

Check the filename, the heading, `Venue: Room 3` and `node finish.mjs` in the offer. The marker `[…]` represents a value from the request. The preview escapes line breaks as `\r\n` or `\n`. For a long template, read the complete proposal with `habit list`. If you say yes before viewing it, Habit shows the proposal first and waits for a second yes.

```powershell
& $hw 'habit yes 1'
& $hw 'open class for maple'
Get-Content -LiteralPath 'maple.md' -Encoding UTF8
& $hw undo last
Test-Path -LiteralPath 'maple.md'
```

Expect `Done without a model`, a page headed `# maple`, then `False`. A replay can show one budget step. The integration test verifies zero tokens and zero pi replies for a successful replay.

### Interrupt and resume

The next session writes `birch.md` and waits in `finish.mjs`. Press **Ctrl+C** once after the file write appears. Wait for Harewire to stop. Keep the same configuration for the resume.

```powershell
New-Item -ItemType File -Path 'pause' | Out-Null
& $hw 'open class for birch'
```

```powershell
& $hw resume last
Get-Content -LiteralPath 'birch.md' -Encoding UTF8
& $hw 'open class for maple'
Test-Path -LiteralPath 'maple.md'
```

Pi takes over the interrupted session with the recorded tool calls. Inspect the files before retrying interrupted work. The earlier undo still applies to maple. This time expect `Pi answered` and `False`.

### Forget and remove

In an existing project, use `harewire "habit forget all"` before restoring the previous loop configuration. In this example, switch to the built-in scripted loop to verify removal.

```powershell
& $hw 'habit forget 1'
& $hw 'habit list'
& $hw 'habit forget all'
Test-Path -LiteralPath '.harewire\habit'
Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'harewire\habit.json')
$plain = @'
tools = ["file.read"]
[loop]
use = "loop.scripted"
config = {steps=[{say="Habit removed"}]}
[policy]
use = "policy.ask"
[store]
use = "store.sqlite"
config = {path=".harewire/runs.db"}
'@
[IO.File]::WriteAllText($cfg, $plain, $utf8)
& $hw 'open class for spruce'
Pop-Location
$env:LOCALAPPDATA = $oldLocal
$trial
```

Both path checks should print `False`. The last request should print `Habit removed`. The temporary folder printed at the end still contains the example files and Harewire history. Forgetting a habit does not erase logs, snapshots or Harewire's trust records.

## Limits and storage

Review fixed text carefully. Two examples can repeat a room, address or other value by coincidence. Habit cannot tell when it should change. A command can have effects that the plugin cannot inspect. Use it for jobs whose results you can check.

Habit stores requests, file contents before and after changes, and tool arguments in plain text under `.harewire/habit/`. It keeps up to 60 pending examples, 60 unmatched examples and six examples per habit. Large examples can reduce these counts. It stores approval fingerprints in `%LOCALAPPDATA%\harewire\habit.json`.

Older examples without session references cannot be verified. Habit keeps their original file as `habits.json.previous` and requires fresh demonstrations. Treat project history and Habit data as private.

## Verify changes

From the clone root in Windows PowerShell, run the tests serially. The suite uses pi's `faux` provider, simulated loop messages and generated examples. It exercises the real executable, approval and denial, undo, interrupted sessions, recovery and removal.

```powershell
$env:HAREWIRE_HOME = Join-Path (Get-Location) '.home'
node.exe --test --test-concurrency=1 --test-timeout=60000 plugins/habit/
```

See [NOTES.md](NOTES.md) for the log dependency and remaining limitations.
