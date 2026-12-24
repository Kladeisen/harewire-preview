# Harewire

Harewire is a local agent for Windows 11. It works in the terminal and, new and
early, in a window. Give a language model a job in a folder, such as turning
meeting notes into a list of actions. Review the files it changes, run a check
of your own and undo the edits if needed.

![The window of Harewire: a model wants to change a file, and the question shows the whole change](docs/app.jpg)

You can also give two setups the same job in separate copies. For example,
try a coding task with and without a shell tool. Use the same test command
to judge both results before you bring any changes back.

**Use it if** you want to test two setups on the same job and let your own check
decide, or if you want to undo what a model did, including file changes made by
commands. It is early, Windows only and measured with one model. For daily coding
a mature tool is the safer choice.

**[Try your first job](TRY-IT.md)** in Windows PowerShell 5.1. The walkthrough
works with your own model or a fixed script. [Tell me how it went](FEEDBACK.md).
If you have an older version, please update. [What changed](CHANGES.md) says why.

## Before you start

This is an early version. The [test report](docs/test-report.md) covers small
jobs on Windows and describes where the results are uncertain.

- The default setup lets the model read project files. It asks before writes
  and commands unless you have already allowed them.
- **Commands stay in the project folder and have no network,** on Windows 11 with the
  update of August 2026 or later. Setup turns this fence on. Without it, a command that
  you allow can do whatever you can, also from a copy.
- MCP servers and plugins from others are programs or web services that you add. The fence does not hold them.
- A hosted model receives your request, the files it reads and command output.
  Try a folder without private material. Keep a backup. Undo skips some files,
  including very large files and Git history.

## Build and run a script

Install [Rust](https://rustup.rs/) with the Microsoft C++ build tools. Open
PowerShell in the repository root. The build needs access to the dependencies.
The example itself runs offline without an API key, Node or Python.

```powershell
cargo build --release --locked
$hw = (Resolve-Path -LiteralPath .\target\release\harewire.exe).Path
& $hw --help
& $hw run .\examples\task.toml --config .\examples\scripted.toml
Get-Content -LiteralPath .\examples\workspace\hello.txt
```

Expect `Hello from Harewire`. The trace shows the file write and a refused
`whoami` command. The task grants permission only for the write.

## Use a model

Keep the same PowerShell window. Start in a new folder. Choose OpenCode Go
or CommandCode with an API key, or a local server with a tool-capable model.
Setup makes a test request and stores any key you enter in Windows Credential Manager.

```powershell
$project = Join-Path $env:TEMP ("Harewire " + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $project | Out-Null
Set-Location -LiteralPath $project
& $hw init
& $hw "Write a haiku about hares in hares.txt"
& $hw diff
```

Check the proposed write before pressing `y`. Run `& $hw undo` to take it back.
Use `& $hw doctor` if the model cannot answer. The [walkthrough](TRY-IT.md)
explains the cost, the local model settings and how to work offline.

## In a window

```powershell
& $hw app
```

This opens a window for the folder you are in, with its sessions on the left and the talk in
the middle. You choose the model and how hard it thinks, answer its questions with the whole
command or the whole change in front of you, and take changes back. It is the same program with
the same sessions, so you can go on in the terminal. Comparing setups and practice are only in the terminal.

The window came with 0.2.0. Programs have tested it a lot, and people hardly at all. It is a page that
Harewire serves on this PC only, shown by Edge. The [user guide](docs/user-guide.md#in-a-window) says who can get in and what Edge does on its own.

## The fence

Without a fence, "may I run this command?" is a hard question, because a command can do anything.
With `fence = true` in `harewire.toml`, commands, checks and scripts can use the project folder,
read installed programs, and nothing else. So you can say yes once to all commands that stay
inside. A command that needs the internet or another folder has to ask for it, and you decide.

In one of our tests the answers lay one folder above the project. Without the fence a model
looked them up in 8 of 12 tries. With it, [0 of 12](docs/test-report.md#the-fence). The [user guide](docs/user-guide.md#the-fence)
says what the fence does not cover. The main thing: what a command writes in the project can still
run outside later, when you start it yourself.

## Practice

When your check says that a job went wrong, `harewire practice last` tries on copies what would
have helped: another setting first, such as letting the model think, then notes that a model
writes. Your check decides, not a model, and nothing is used until you switch it on.

On made-up jobs in the same form, 48 of 48 were right with notes and 14 of 72 without. When the same
rules were worded differently, notes were right in 1 of 14 tries in one test and 31 of 48 in another.
Letting the model think first, without notes, was right in 16 of 16 and cost less. So try that first,
and keep using your check. The [test report](docs/test-report.md) has the details.

## Plugins

Four plugins come with Harewire, and none is on until you add it. They need Node 26. Mask and Habit
also need the [pi loop](adapters/pi/), because they do not work with the built-in one yet.

| Plugin | What it does |
|---|---|
| [Mask](plugins/mask/README.md) | The model gets `NAME_1` and `SECRET_2` instead of the names on your list, mail addresses and passwords. Your files get the real text back. |
| [Habit](plugins/habit/README.md) | A small job that you asked for twice is done without a model the third time, if you say yes. |
| [House-rules](plugins/house-rules/README.md) | Your own rules in plain words, such as "never touch .env", checked before every tool call. |
| [Signal](plugins/signal/README.md) | Finds where to start reading in a long log, without showing the lines to the model. |

**Make a list of names before you rely on Mask.** In our test letters it missed about seven of ten
names without a list, and none when the list also had every first name and initial. Street addresses
and birth dates are always sent. To write a plugin of your own, see the
[plugin API](docs/plugin-api.md).

## Explore the project

- The [user guide](docs/user-guide.md) covers permissions, session history, copies,
  comparisons and MCP servers.
- The [plugin API](docs/plugin-api.md) describes how to replace a tool, policy,
  loop, store or snapshot plugin. See the [word counter](examples/third-party/word-count.mjs)
  for a small external tool.
- `crates/harewire/` contains the commands, built-in plugins and integration tests.
  The window's page is in `crates/harewire/page/`, in plain JavaScript, and
  [this agreement](docs/development/app-contract.md) says how it talks to the program.
  `crates/harewire-core/` manages sessions and defines the plugin contracts.
- `adapters/pi/` provides the optional pi loop. The [test instructions](docs/test-report.md#repeat-the-offline-tests)
  include its Node setup and the offline tasks in `evals/`.

Harewire uses the [MIT license](LICENSE). See [third-party software](THIRD-PARTY.md)
for dependency versions and licenses.
