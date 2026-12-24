# User guide

Harewire uses the model you choose to work in a project folder on Windows. The setup that `init` makes asks before the model writes a file or runs a
command. All commands and options in short: `harewire --help`.

## Start

```powershell
harewire init                 # pick a plan; asks for its key once, shows a first answer
harewire "write a haiku about hares in hares.txt"
harewire                      # or talk
```

The key goes into the Windows Credential Manager, not into a file. The program needs nothing else installed. Skills with Python scripts need Python, and
the four additions in `plugins/` need Node.

To build it, and for a first exercise without a model, follow [Try Harewire](../TRY-IT.md). `harewire` on this page works in a PowerShell window after
`$env:PATH = "$PWD\target\release;$env:PATH"` in the folder where you built it. In the walkthrough `& $hw` is the same.

## When it asks

| Key | Means |
|---|---|
| `y` | this one call |
| `s` | calls like it until this session ends; the question says which |
| `p` | calls like it in this project, from now on |
| `f` | any command, as long as it stays in the fence, from now on in this project |
| `o` | open the fence for this one command. The question says what that opens |
| `n` | no, and you can say what to do instead |

Even if the preview is cut short or you say yes for longer, this call writes only if the file is still as it was at preview time (a new file must still be absent).

The model reads files here without asking, and what it reads costs tokens. When nobody is at the keyboard (a script, a pipe) the answer is no. Allow things beforehand with
`--allow "file.*"` or in `harewire.toml`. `harewire allowed` lists what you said yes to and can forget it.

## In a window

```powershell
harewire app
```

This opens a window for the folder you are in, with its sessions on the left and the talk in the middle. It is the same
program with the same sessions: what you begin in the window can be continued in the terminal, and the other way round.

- **Under the message box** you choose the model, how hard it thinks, and whether the checks of the project have to pass.
- **Questions** come as a card with the whole command or the whole change. Click an answer, or press Alt with its letter. For
  a moment after a card has appeared no answer counts, so you cannot agree to something you have not seen.
- **Changed files** shows what each request changed, and takes the last one back.
- Several sessions can work at once. They take turns when they change files in the same folder.

Closing the window stops nothing. Ctrl+C in the terminal ends the app: work that is going on is stopped and written down.
Enter in the terminal opens another window. The page in it only talks to this program on this PC, and other web pages cannot
get in. A program that runs as you and outside the fence can: it can read what the browser keeps on disk. And the browser is
still Edge, which contacts Microsoft for its own updates and looks for Cast devices in your network. Keys are never typed
into the window, use `harewire key NAME` for that.

`--no-window` only prints the address, which works once, and `--port N` picks the port. Trying things in copies, comparing and
practice are only in the terminal for now.

## The fence

Commands that the model starts can use this folder, read installed programs, and nothing else. `harewire init` turns that on where Windows can do it
(Windows 11 since August 2026), and `harewire doctor` tries it. It is one line in `harewire.toml`:

```toml
fence = true
read = ["C:/data"]              # more folders that commands may read
closed = [".env", "private"]    # what commands and file tools may not even read here
```

| | |
|---|---|
| May use | this folder, and a folder for temporary files that is gone afterwards |
| May read | Windows, Program Files, the folders on PATH and what belongs to them, and `read` |
| May only read | settings that Harewire or git use later: `harewire.toml`, `profiles/`, git's settings and hooks, programs in here that the config starts |
| Closed | the rest of this PC, Harewire's own files, `skills/`, and `closed` |
| Network | none, except between programs that the same command started |

- **So say `f` once,** and commands no longer ask. That is the point of it.
- **A command that needs more has to say so,** and then you are asked, for that command: `internet`, `this-pc` (servers on this computer) or `everything` (no
  fence at all). The key is `o`, not `y`, and only `internet` can be remembered, for exactly that command.
- **Checks and scripts of skills run in it too.** A check that needs more says so: `"with internet: npm test"`. You wrote it, so nobody asks.
- Python, Node, Git, Rust with Visual Studio's linker, npm and pip work without settings. `npm install` and `pip install` need `internet`. `git init` and
  `git config` need `everything`, because hooks and settings run outside later.
- Git gets your name, your e-mail and a few harmless settings, not your `.gitconfig`: that can hold a key. In a worktree the repository lies in
  another folder: put that `.git` folder in `read` for `git log` and `git diff`. Commits there need `everything`.
- If the fence cannot be made, the command does not run. It never runs without.

**What it does not do:**

- **What a command writes in this folder can run outside later, when you run it:** a build script, `package.json`, a Makefile, a macro. Look at `harewire diff` first.
- It holds commands, not everything. MCP servers and plugins from others are programs that you started, with your rights.
- The model still reads what is in this folder, and what it reads goes to your provider. `closed` is for what it must not see.
- A command can see your saved environment variables (`setx`) and that some files exist. Keep keys in `harewire key` instead. `doctor` says if it finds one.
- A command can delete everything in here. `harewire undo` brings back what it covers, see below.

## Models, and how hard they think

`harewire.toml` names a model for each provider that you use, such as `[models.go]`. Every other model of that provider can be picked by name, with the same key:

```powershell
harewire models                                         # what there is: effort levels, room and price
harewire models --refresh                               # get today's list first
harewire --model go/glm-5.4 "fix the failing test"      # another model of the provider in [models.go], for this session
harewire --effort low "rename this file"                # think less, for this session
harewire chat 3 --model go/kimi-k3.1-pro --effort high  # go on with another one
```

- **In a chat:** `/model go/glm-5.4 high`, and `/effort` to see or change the level. `default` means what the config says.
- **Levels** are `none`, `minimal`, `low`, `medium`, `high`, `xhigh` and `max`, and each model has only some of them. If it does not have yours, it gets the next
  weaker one, and Harewire says so. If you set none, none is sent, and the provider decides.
- **A session keeps its model and level** when you go on with it, resume it or fork it, until you name another one.
- **The list** is from [models.dev](https://models.dev), which many people keep. It comes with the program and only changes when you say `--refresh`, and then at most
  once a day. That request says nothing about you or your project. `HAREWIRE_OFFLINE=1` forbids it.
- **The list gives names, levels, room and prices, and nothing else.** Address, key and headers are always those in your `harewire.toml`. What you wrote there
  about a model goes first, such as its price. `context` and `max_output` of the section hold for its other models, too: they keep it quick and cheap.
- **Prices in the list can be old, and it knows no peak hours.** DeepSeek's models cost twice as much then. If a model gets dearer in a long session, Harewire
  counts the dearer price from the start, so that your budget holds. For the exact price give the model a section of its own.
- For a model on this PC, or at a provider that is not in the list, `--effort` sends the word that you type. If you know its levels, write them down:
  `levels = ["low", "high"]` in its section.
- If a provider takes a model away, going on with an old session says so, and `--model` picks another one. You can still look at the session and undo it.

## Everyday

```powershell
harewire "fix the failing test" --allow "file.*" --allow "shell = cargo test" --check "cargo test"
harewire diff                 # what it changed
harewire undo                 # take that back, byte for byte
harewire show 3               # every step of session 3, and why something was refused
harewire sessions             # earlier work and what it cost
harewire chat 3               # go on with session 3, by its number in that list
harewire chat 3 "and now …"   # one more message in it, and stop: for scripts and apps. The answer is all that goes to stdout
harewire doctor               # what is wrong, and how to fix it
```

- **A session** is one conversation with its log: a single request, or a whole chat. Sessions are numbered in the order they were made, per project, and
  keep their number. `last`, or naming none, means the session that you used or undid most recently. In a copy of the project folder you can look at old
  sessions. To undo them or go on with them, go to the original. `harewire runs`, the old name of `harewire sessions`, still works.
- **In a chat,** `/help` lists what you can type: `/model`, `/effort`, `/check`, `/diff`, `/undo`, `/cost`, `/sessions`, `/resume`, `/new` and `/exit`.
- **Checks.** With `--check`, work is only done when the command succeeds. If it fails, the model gets the output and up to two more tries.
  Checks that are always wanted go in `checks` in `harewire.toml`. In a chat they run only when you type `/check`. What a check itself changes in the
  folder is shown by `diff` and taken back by `undo`, too. An answer that the provider ended early, for example with a filter, has failed and is not
  checked.
- **Resume** goes on with a request that was cut off, with what you allowed and the checks it had, and runs all checks again. To allow more or to
  add a check, send a new message: `harewire chat 3 "…" --allow "file.*"`.
- **Undo** covers changes to files in the folder, also ones a command made. It refuses if you changed the file since, or if a program is writing it, and
  the newer version stays. After a crash it leaves files alone that somebody else may have changed, and names them: `harewire undo 3 --unsure` undoes
  those too. It does not cover `.git`, `node_modules`, `target`, `.venv`, `venv` and `__pycache__`, files over 8 MB, or anything outside the folder. In a
  folder with more than 20,000 files it does not bring back what a command changed, and copies cannot be made.
- **Two at once.** Sessions in the same folder take turns with commands and file changes, so that each can undo its own work. While one runs a long command, the
  other waits and says so. To work side by side, start one of them with `--copy`.
- **Numbers are counted, not guessed.** Every read ends with the lines and words of the file, every search with all matches, lines and files, also those that are not shown.
  The screen says which lines were read: `54 lines` is the whole file, `lines 11 to 14 of 54` is a part of it.
- **Nothing is written over blind.** `file.write` replaces a file only if this session has read all of it as it is now, or wrote it itself. What cannot be read in full (a photo, a
  line of more than 48 KB, a line with your key in it, more than 4 MB) it does not replace. So a config with `file.write` needs `file.read` too. A command can still write over anything, and `undo` is there for that.
- **Files from old programs** are read as they are, in Windows-1252 or UTF-16, and stay so when they are changed. A character that the old encoding does not have is
  refused by name. New files are UTF-8. Files of DOS programs (code page 850) cannot be told from Windows-1252 and are read with wrong letters.
  A file with zero bytes that is not clearly UTF-16 is read, but not changed.
  An old file without any special letter looks like UTF-8 and is treated as that, unless Harewire itself removed the last one and nobody changed the file since.
- **Ctrl+C** stops the work. The chat stays. A command stopped partway may already have changed things. You and the model
  see “outcome unknown” and any output so far. Check what happened before trying again. `resume` does not repeat the call.
- **If a plugin or an MCP server falls over,** the screen shows the last lines that it wrote, and `harewire show <session>` more of them.
- **Money.** The setup that `init` makes stops a request at $0.50, 3 million tokens, 60 steps or 20 minutes. A call to the model that is under way can go over it.
  Change `[budget]` in `harewire.toml`.

## Go back, try again, compare

The examples use a profile called `careful`. It is a small file that says what is different from your usual setup:

```toml
# profiles/careful.toml
why = "reads first, and has no shell"
instructions = "Read every file that matters before you write."
drop = ["shell"]
```

```powershell
harewire fork 3 "keep the old function, add a new one"   # session 3 again from before its request, with other words
harewire fork 3 --at 5 --profile careful                 # from just before its 5th model call, with another profile
harewire --copy "tidy up this folder"                    # work in a copy from the start
harewire diff                                            # what happened in the copy
harewire apply                                           # bring it into the project; `harewire undo` takes that back
harewire compare "fix the failing test" --profiles careful --tries 5 --usd 1 --check "cargo test" --allow "file.*"
```

- **A copy** is the folder as it was at that moment, in a place of its own. Use `apply` to bring its file edits back. Without the fence, commands can still
  reach outside the copy. What is not in a copy is
  said first: very big files, `node_modules`, `.git` and the like. `harewire copies` lists them with their size, `--remove <id>` or `--remove all`
  deletes them. Together they may take 10 GB (`HAREWIRE_COPIES_GB` changes that).
  `diff` previews what `apply` would bring in from the whole copy across all messages, including any exclusions or conflicts.
- **A fork** knows everything that was said and done before that step, and does none of it again. Commands that ran before it may have changed
  things outside the folder. Those are listed, because no copy can take them back.
- **Who is asked.** `chat`, `resume` and `fork` go on with the model, the effort level and the profile that the session had, and say so if it is not the project's usual
  model. `--model` and `--effort` pick others. `--profile` brings the model of that profile, or the usual one if it names none.
  On `resume`, Harewire sends and records the current profile's instructions with the saved task.
- **`apply`** refuses if you changed the same files in the project meanwhile. It never brings `harewire.toml` or `profiles/`: they decide what
  Harewire may do, so change them yourself.
  If `apply` failed or was cut off, `sessions` says so and `diff` shows the plan for that attempt.
  If the project changed since copying, the copy changed since checking, or the last request has no confirmed pass, `apply` says why
  the result is unchecked. It prints the check commands you can run in the project and never runs them for you. If none is known,
  use `--check "<command>"` when making the next copy.
- **A profile** is another way to work, in `profiles/careful.toml`: another model or loop, other tools, more instructions. It holds only what is
  different, and it cannot allow anything, raise a budget or set checks. `harewire profiles` shows each one in plain words.
- **A comparison** gives the same task to several profiles, each try in its own copy. Your normal setup always takes part, as `plain`. `--usd` is
  the most for all of it. Without it each try may cost what one request may, so six tries at $0.50 can come to $3.00. During the tries nobody is asked
  anything: what you did not allow beforehand is refused and counted. MCP servers are off
  unless you allow them for this comparison (`--allow "docs/*"`), because what they do happens outside every copy.
  In a script, where nobody can say yes, `compare` and `practice` need `--usd` if they can cost money.
- **Every try runs its commands in the fence,** also if your config has none. So comparisons and practice need Windows 11 with the update of August 2026. They reach neither your folder, nor each other, nor a check that lies elsewhere.
- **Who won** is decided by your checks. With three tries only 3 of 3 against 0 of 3 is a clear win. Otherwise it says "too close to call", and more tries
  tell more: `harewire compare 1 --go-on --tries 10`. Equally good means the cheaper one wins, and it says so. Without checks there is no winner.
  More tries get more steps, tokens and time, but not more money, unless you give a new `--usd`.
- **Do not add tries until somebody wins.** If two profiles are equally good, luck still makes one pass clearly more often in at most 10 of 100 comparisons, and each
  further look gives it another chance. Better to pick a number, such as 10, and stay with it.
- **Review the winner.** A profile that changes a file the check names cannot win. Harewire cannot tell what else the check reads.
  Quote paths with spaces so the comparison can recognize the whole name.
  The result and `apply` flag existing files changed by a passing try of the winner and by no other profile. These may be the work itself.
  `harewire compare 1 --json` lists them in `review.files`.
- **Protect a check's inputs.** Put `keep = ["expected.txt", "fixtures"]` above the first table in `harewire.toml`. Use file or folder
  names relative to the project. Commands in a comparison or in practice can read them, and a try that changes them fails even if the checks pass.
  `sessions --all` shows the comparison's verdict, and `apply` refuses a rejected pass or any plan that would change a kept file.

## When it keeps getting a job wrong: practice

You have a job that comes back, such as deciding expense claims. Harewire does it, your check says it is wrong, and next month it will be wrong again. Practice
finds out what would have helped, and keeps that.

```powershell
harewire "decide the claims in this folder" --allow "file.*" --check "python check.py"     # the check fails
harewire practice last        # says what it will try and what that costs at most, then asks
harewire skills on claims     # shows what it wrote and what that showed. From now on it is used
harewire skills off claims    # as it was before
```

What happens in between, all of it in copies, never in your folder:

1. It does the job again a few times, as it was and with other settings, such as letting the model think first. If a setting is enough, it says so
   and stops: that costs nothing to keep. It becomes a profile.
2. If not, a model reads the records of those tries and writes notes. One set is about how to work, one about what somebody in the field knows, and one
   is made of both.
3. Each set is tried as often as plain. **Your check decides, not a model.** The best is kept, and if nothing was better than plain, nothing is kept.

You get a draft and its evidence: how many tries were right with and without it, what it cost, what was tried and lost, and after how many jobs it has paid
for itself. Nobody uses a draft until you switch it on.

- **It needs a check,** a command that succeeds only if the result is right. Without one nobody can say what helped. `harewire practice` offers to write one with you.
- **Notes, or programs too.** When it asks, `y` allows notes only and `a` also Python scripts, which run in the copies (`--scripts` on the command line). In our
  tests with the best results the notes had brought a script.
- **Practise on two or three sessions** if you have them: `harewire practice 3 5 8`. Notes from a single job can fit only that job.
- **It learns from the files it sees.** Notes that were right 16 times out of 16 were right once in 14 when the same rules were worded differently. So go on using your
  check when the notes are on, and practise again when the form of the job changes. If letting the model think is enough, that is the safer choice.
- **"Helped here, not proven"** means what it says. With three tries each, luck can look like help. `--tries 6` tells more, for more money.
- **It may do in the copies what the job was allowed to do to files.** Commands that you allowed for the job you allow again, with `--allow`.
- **The notes say where to look, not what it said.** A program compares them with the files of the job and refuses amounts, dates, names and copied sentences,
  because next month's rules may be others.
- **Nothing is sent.** Servers are off, and commands run in the fence, without a network. If a job needs it, allow it for that command:
  `--allow "shell with internet = …"`. Think first whether it could do harm if it ran ten times.
- **Keep the answers out of the check's way.** The model is not told how it is checked. But a check that lies in the project, with the right answers in it, can be
  found. Put such a check somewhere else.
  If the job itself changed a file that the check names, it says so before it begins: only you know whether that is the work or the right answer.
- It can be stopped at any time: `harewire practice --go-on` does the rest and nothing twice.
  Each job keeps its original request and starting step even if you continue the chat.
- `--usd` is the most all of it may cost. If you say that yourself, it begins without asking. A call to the model that is under way when that is used up is still paid.
- If letting the model think is enough, but too slow or too dear for you, `--teach` writes the notes all the same.

## Skills

Notes on how to do one kind of job, in a folder of their own. Practice writes them, and so can you:

```
skills/claims/SKILL.md        ---
                              name: claims
                              description: Use when expense claims have to be decided.
                              ---
                              Read every file in policy/ first. Later amendments win over the documents they change. …
skills/claims/days.py         a script it can run, if there is one
```

- `harewire skills` lists them, `on` shows one in full and asks, `off` and `remove` undo that. Skills made for other agents mostly work as they are.
- The model sees only the `description` line until it needs the rest, so an unused skill costs one line per request. One that is off costs nothing.
- **Switch on only what the project is for.** Models also read notes that are for another kind of job, and then the work takes longer.
- **Your yes is for exactly these bytes.** Change one, and the skill is not used until you have said yes again. Work that is under way keeps the bytes it began with.
- **A script is a program.** You see it in full before you say yes, and your yes covers this script and no other. With the fence it can do what a command can.
  Without it, it can do anything on this PC.
- What a skill says is information. It cannot allow anything, raise a budget or change a check.
- **Off means off.** The file tools do not open `skills/` or `.harewire/`, to read or to change. A new skill they can write, and it is off. With the fence, commands
  cannot reach the two either.
- Without the fence, a command that names one of them needs your yes to exactly that command. A program that may do anything can still find the files.
- A profile can bring one, `skills = ["claims"]` (it asks once, if you have not switched it on), or leave one out, `drop = ["skill/claims"]`, so a comparison can tell whether it still helps.

## Tools from MCP servers

```toml
[mcp.docs]
url = "https://example.com/mcp"             # or: command = ["server.exe", "--option"]
headers = { Authorization = "Bearer ${DOCS_KEY}" }
env = ["DOCS_KEY"]                          # store it with: harewire key DOCS_KEY
```

Its tools are called `docs/…` and always ask first, whatever the server says about them. If a server later changes what a tool says it
does, the tool is held back until you have seen the difference.

## What it does not protect you from

- **Undo is not a backup.** It covers what is said above and nothing else, and a power cut in the middle of it has not been tried. Keep files
  you cannot lose in git or elsewhere.
- **Without `fence = true`, a command you allow can do anything you can,** also when it runs in a copy. With it, see [the fence](#the-fence).
- MCP servers and plugins from others can do anything you can, fence or not.
- What the model reads is sent to the provider you picked. Output of commands too.
- The model can be wrong and sound sure. That is what `--check` and `harewire diff` are for.

## Remove it

`harewire copies --remove all` in each project, and `harewire key NAME --forget` for each key that you stored. Then delete `harewire.toml`, `.harewire/`, `profiles/` and `skills/`
in the project, the folder `%LOCALAPPDATA%\harewire`, and the program.

Adding a plugin, or swapping one: [Plugin API](plugin-api.md). What was tested, and what is weak: [Test report](test-report.md).
