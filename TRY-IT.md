# Try Harewire in Windows PowerShell 5.1

Allow about ten minutes once you have the program and a model. Use **Windows 11**.
For a real job you need an API key for OpenCode Go or CommandCode, or a running
local model that supports tool calls. You can try every exercise offline, too.

Small jobs in the [test report](docs/test-report.md) cost about $0.002 to
$0.013 per try on one plan. Other jobs and plans can cost more. The initial
budget is $0.50 per request. A model call can take you over it. Setup and
`doctor` also ask the model for a short reply.

This is early software. Setup turns on a fence that keeps commands and checks in the
project folder, if your Windows 11 has the update of August 2026 or later. **Without
the fence, a command you allow can change or delete files anywhere you can**, even
from a copy. Undo covers some files in the project, never outside effects. Keep backups. A hosted model receives
your request, file contents it reads and command output. Use the sample data first.

## Get the program

Open Windows PowerShell in the folder containing this guide. Keep this window
open throughout. If you have the source, install [Rust](https://rustup.rs/)
with the Microsoft C++ build tools first. The initial download and build can
take extra time. The built-in loop needs neither Node nor Python.

```powershell
cargo build --release --locked
$hw = (Resolve-Path -LiteralPath .\target\release\harewire.exe).Path
```

If you already have a trusted build, skip both lines. Set `$hw` to the full
path of that executable instead. The `&` below runs it even if the path has spaces.

```powershell
& $hw --version
$repo = (Get-Location).Path
$work = Join-Path $env:TEMP ("Harewire æøå " + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
New-Item -ItemType Directory -Path "$work\demo","$work\job","$work\policy" | Out-Null
Copy-Item -LiteralPath .\examples\scripted.toml,.\examples\task.toml -Destination "$work\demo"
Set-Location -LiteralPath "$work\demo"
& $hw run .\task.toml --config .\scripted.toml
Get-Content -LiteralPath .\workspace\hello.txt
```

Look for `Hello from Harewire` and a `tool.denied` line for `whoami`.
The script has permission to write the file only. It uses no model.
The workspace is relative to the task file. This demo has no snapshot plugin,
so `undo` here would report that nothing was remembered.

## Turn a note into a packing list

```powershell
Set-Location -LiteralPath "$work\job"
Set-Content -LiteralPath .\notes.txt -Encoding ASCII -Value 'Bring a map and a torch. Leave the tent at home.'
```

**With a model**, run this in the new folder.

```powershell
& $hw init
```

Pick your plan. Paste a key only at the hidden prompt. Harewire saves it in
Windows Credential Manager. Expect `harewire.toml`, a `.harewire` history folder
and a short test of the connection. The local option expects `qwen3` at
`http://127.0.0.1:11434/v1`. If the model does not answer, start your server,
check the URL and model name under `[models.local]`, then run `& $hw doctor`.
Running `init` again leaves the existing config alone.

**Without a model**, skip `init` and run the next line in the empty project
with your note. If you already ran `init`, use a fresh job folder first.
The offline example always writes the same list. It cannot read your request
or fix a failed check.

```powershell
Copy-Item -LiteralPath "$repo\examples\packing.toml" -Destination .\harewire.toml
```

**For either setup**, give one tool permission to write one file for this session.
Omit `--allow $permit` to review the write yourself in an interactive terminal.
Press `y` once for the expected write or `n` to decline. Decline unrelated commands.

```powershell
$job = 'Read notes.txt. Write pack.txt with just the items to bring, one per line in lowercase. Use file.write. Do not run commands.'
$permit = 'file.write = pack.txt'
& $hw $job --allow $permit
& $hw diff
Get-Content -LiteralPath .\pack.txt
```

Expect a new file with `map` and `torch`, without the tent. A model can get
this wrong. Read the diff before you continue. If nothing was written, use
`& $hw show last` to see what happened. A terminal with redirected input
cannot answer approval questions.

## Seven things to try in order

### 1. Undo the last session

```powershell
& $hw undo
Test-Path -LiteralPath .\pack.txt
```

Expect `False`. Your original note remains. If you edited the list yourself,
undo can refuse to overwrite your changes.

### 2. Require a passing check

```powershell
$check = 'findstr /l map pack.txt && findstr /l torch pack.txt'
& $hw $job --allow $permit --check $check
& $hw show last
```

Look for `checks passed` and `check.finished`. The quoted command runs in
`cmd.exe`. Keep the `&&` inside the quotes in PowerShell 5.1. Both searches must
succeed. Extra items still pass, so read the list too. The built-in model loop
can try twice to fix a failed check. Undo the new list for the next exercise.

```powershell
& $hw undo
```

### 3. Work in a copy

```powershell
& $hw --copy $job --allow $permit --check $check
& $hw diff
Test-Path -LiteralPath .\pack.txt
```

The diff should show the list in the copy. The project should still say
`False`. If the diff looks right, bring the file back and then undo the import.

```powershell
& $hw apply
Get-Content -LiteralPath .\pack.txt
& $hw undo
& $hw copies
```

Expect the two items, then a removal. Copies stay on disk. To remove just
this copy, run `& $hw copies --remove ID` with the ID from the list.

### 4. Compare two setups

Comparisons run every try in the fence, so this one too needs Windows 11 with the update of
August 2026 or later. Keep `pack.txt` absent. Make a profile that takes away the writing tool.

```powershell
New-Item -ItemType Directory -Path .\profiles | Out-Null
@'
why = "Can the task succeed without a writing tool?"
drop = ["file.write"]
'@ | Set-Content -LiteralPath .\profiles\no-write.toml -Encoding ASCII
& $hw profiles
& $hw compare $job --profiles no-write --tries 1 --allow $permit --check $check
```

Review the budget and press `y` to start if asked. This runs two jobs in separate
copies. During each try, calls without prior permission are refused. Offline,
`plain` passes and `no-write` fails. One try each is too little to name a winner.
With the script it says "no limit in money", because no model is asked. A warning
about loop 1.0 is normal then, too. Use `& $hw compare 1 --forget`
to remove the first comparison's copies when you are done.

### 5. Swap the policy plugin

Run the original demo with a read-only policy in a fresh folder.

```powershell
Set-Location -LiteralPath "$work\policy"
Copy-Item -LiteralPath "$repo\examples\task.toml" -Destination .
$config = Get-Content -LiteralPath "$repo\examples\scripted.toml" -Raw -Encoding UTF8
$config.Replace('policy.grants', 'policy.readonly') | Set-Content -LiteralPath .\readonly.toml -Encoding UTF8
& $hw plugins --config .\readonly.toml
& $hw run .\task.toml --config .\readonly.toml
Test-Path -LiteralPath .\workspace\hello.txt
Set-Location -LiteralPath "$work\job"
```

Look for `policy.readonly`, two denied calls and `False`. The fixed script still
says it wrote the file. The trace and the missing file show what actually happened.

### 6. See the fence

Three fixed commands: read your note, look into your Documents folder, fetch a web page.
This needs no model, but Windows 11 with the update of August 2026 or later.

```powershell
New-Item -ItemType Directory -Path "$work\fence" | Out-Null
Set-Location -LiteralPath "$work\fence"
Set-Content -LiteralPath .\notes.txt -Encoding ASCII -Value 'Bring a map and a torch.'
Copy-Item -LiteralPath "$repo\examples\fence.toml" -Destination .\harewire.toml
& $hw 'Show what the fence does.' --trust
& $hw show last
Set-Location -LiteralPath "$work\job"
```

The first command prints the note. The second finds nothing, although your Documents folder
is there. The third cannot reach the network, and the message says that the fence refused it.
`--trust` says yes to the config that you just copied. Read a config from somebody else first.

### 7. Open the window

This one needs a model. After the offline script you can only look at the earlier sessions.

```powershell
Set-Location -LiteralPath "$work\job"
& $hw app
```

A window opens with your sessions on the left. Write `Add a warm hat to pack.txt` and press Enter.
Read the whole change in the question before you answer, then take it back under **Changed files**.
Ctrl+C in PowerShell ends the app. The window is new, so [tell me](FEEDBACK.md) where you got stuck.

Your temporary folder is in `$work`. Keep it if you want to inspect the sessions.
[Send feedback](FEEDBACK.md) or see the [user guide](docs/user-guide.md).
