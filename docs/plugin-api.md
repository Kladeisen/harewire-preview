# Plugin API

Five kinds of plugin, each behind one small contract. The Rust form is `crates/harewire-core/src/contract.rs`; the form for any other
language is below. Both say the same thing.

**A run is what people see as a session:** one conversation with its log. Fields, methods and event kinds call it `run`, and so does this page.

| Contract | Now | How many | Its job | What it must answer |
|---|---|---|---|---|
| `loop` | 1.3 | one | drive the model until there is an answer | `run` |
| `tool` | 1.1 | one or more | do things | `spec` or `tools`, and `call` |
| `policy` | 1.2 | one | say yes, no or "ask the person" to each tool call | `decide` |
| `store` | 1.2 | one | keep an append-only log per run | `append`, `events`, `runs`, `heads` |
| `snapshot` | 1.2 | one or none | remember files, so changes can be taken back and the folder can be written again as it was | `take`, `put_back`, `text`, `restore` |

**Version rule.** `MAJOR.MINOR`. A plugin fits if MAJOR is the same and MINOR is at least what is needed. New
optional fields raise MINOR; anything that breaks a plugin raises MAJOR. A misfit is refused at start, by name.

**Older plugins still work.** The core needs 1.0 and uses more when a plugin says it speaks more. What an older plugin cannot do
is refused by name when you ask for it, never quietly skipped:

| Plugin | Speaks | Cannot |
|---|---|---|
| `loop` | 1.0 | chat, take up a fork, get failed checks back, or be held to a token or money budget |
| `loop` | below 1.3 | say whose fault a failure was. In a comparison that counts against its profile, and the comparison says so before it starts |
| `tool` | 1.0 | hold more than one tool |
| `policy` | 1.0 | ask the person; it only allows or denies |
| `store` | 1.0 | list past runs. Forks and comparisons work, but runs have ids there and no numbers |
| `snapshot` | below 1.2 | write a copy, so no `fork`, `--copy` or `compare`. Undo works |

**Manifest.** Every plugin declares `id`, `contract`, `version` and `needs` (other contracts it cannot do without).

**What the core does, so no plugin has to:** budgets, asking the policy and the person, remembering the answers, committing
`tool.intent` before a tool runs and `tool.outcome` or `tool.unknown` after, never running a call id twice, snapshots
around calls that change things, running a task's checks, holding back tools whose description changed, cancel, killing
process trees, and keeping keys out of everything it writes.

## Config

```toml
[loop]                       # also [policy], [store] and [snapshot]; repeat [[tool]] per tool plugin
use = "loop.pi"              # the plugin's id
command = ["node", "x.mjs"]  # its program; leave out for a built-in plugin
env = ["SOME_KEY"]           # keys and variables only this plugin gets, by name
name = "docs"                # tool plugins: what its tools are called here; default is the id
[loop.config]                # handed to the plugin unread
model = "…"

[[tool]]                     # one of these for each tool plugin
use = "acme.word-count"
command = ["node", "C:/tools/word-count.mjs"]
timeout_seconds = 30         # for one call; 120 if you leave it out
[tool.config]
max = 5000
```

Plugin programs start in the config file's directory. They get a short allow-list of system variables plus `env`.
Values named in `env` are replaced by `[redacted]` in everything that is stored, shown or sent to a model.
`harewire.toml` has shortcuts on top of this (`model`, `models`, `tools`, `mcp`, `allow`, `checks`, `budget`, `fence`, `read`, `closed`, `keep`). They are
turned into the form above before the core sees them; `harewire plugins` shows the result.

**The fence** (`fence = true`, see [the user guide](user-guide.md#the-fence)) is around what the built-in `shell` and `skill` start, checks included. Your plugin's program is not
in it: it was started by the person's config, with the person's rights. So a plugin cannot say that a call of its own stays in the fence.

**A config is agreed to once per PC.** It can start programs, hand out keys and allow calls, and it can come with a folder from
somewhere else. So the first time, and whenever it can do more than before, harewire lists what is new and asks (`--trust` says yes on the
command line). Nothing in it is started before that, not even its store. What was agreed to is kept outside the folder, in
`%LOCALAPPDATA%\harewire\trusted.json` (or in `HAREWIRE_HOME`). A new plugin needs nothing extra for this: its program, keys, address
and outside files are read from the fields above.

- **A program that lies in the project is agreed to with its bytes.** If the file changes, the next start asks again, and in the middle of a run it is not started
  again. This is about the files that a command line names, not about what those load in turn. A log or a database named there does not count as a program.
- **What the config keeps is remembered too:** if `fence` or something in `closed` is taken out, that is asked about like something new.

## Profiles

A profile is another way to work, in `profiles/<name>.toml` beside `harewire.toml`. It is written as a **difference** from it:

```toml
why = "think less, and no shell"         # needed: one line that says what it is for
model = "other"                          # another of the config's [models], or "go/glm-5.4"
extra = { reasoning_effort = "low" }     # how the model is asked; only fields that cannot change model or price
instructions = "Read before you write."  # told to the model after the usual text
drop = ["shell"]                         # tools the model does not get. The checks still have `shell`
tools = ["file.search"]                  # tools to add; also [[tool]], [mcp.<name>] and [loop], as in the config
```

A profile says how work is done. What may be done, what it may cost and what counts as done belong to the person, so a profile is **refused by
name** if it brings a budget, checks, grants, a policy, a store, a snapshot plugin, a model or price of its own, another file to read, any of
these inside a plugin's `config`, a fence or a hole in it, a plugin named `shell` (that one runs the checks), or a plugin that something was already allowed for. Not
even a built-in tool: `file.*` may have been said when there were only tools that read.

A profile is agreed to like the config: what it can do more than before is shown and asked about. A program that it brings can still lie, as any
program can. So nothing a loop says about itself decides a comparison, only the task's checks do.

## Tool names

A tool's id is its plugin's name, or `name/tool` for a plugin with several tools: `shell`, `docs/search`. Plugin names are unique
and cannot contain `/`, so no server can take the name of another plugin's tool. Loops also get a `name` for each tool that is
safe to send to a model (`A-Z a-z 0-9 _ -`, at most 64 long, unique in the run). A tool whose own name has other letters than
`A-Z a-z 0-9 _ . -` is left out: they could mean something in a grant.

## Grants

A grant is one line of text. It means the same in `allow`, on the command line, in a task file, and when a person says "this session"
or "this project". What a grant covers is the policy plugin's decision. The built-in policies read them like this:

| Grant | Covers |
|---|---|
| `file.edit`, `docs/search` | that tool |
| `file.*`, `docs/*` | every tool whose id starts that way |
| `shell = cargo test` | that exact command (or path: whatever the tool names as its subject) |
| `shell: cargo *` | commands that start that way and contain none of ``& \| < > ^ % ! ` `` |
| `shell in the fence` | any command, as long as it stays in the fence |
| `shell with internet = npm ci` | that exact command with that hole in the fence. Also `with this-pc` and `with everything`, and the other two forms |

A grant without `with …` never covers a call that wants a hole in the fence.

The last form is as wide as the program it names: `cargo`, `git`, `npm` and `python` can all be told to run anything. Prefer the exact form.

`*` alone covers nothing. Text from a model, a tool, a server or a file is never read as a grant.

## How to add a plugin

**In any language, without touching this repo.** Write a program that reads one JSON object per line on stdin and
writes one per line on stdout (JSON-RPC 2.0 shape; log to stderr only). **A line ends at `\n` and nowhere else:** many line readers, Node's `readline`
too, also stop at U+2028 and U+2029, which JSON allows inside a text. Harewire escapes those two, but read by `\n` all the same. Answer `hello` first, then your contract's
methods. `examples/third-party/word-count.mjs` is a complete tool in 35 lines. A tool conversation:

```
-> {"jsonrpc":"2.0","id":1,"method":"hello","params":{"contract":"tool","config":{}}}
<- {"jsonrpc":"2.0","id":1,"result":{"id":"acme.word-count","contract":"tool","version":"1.0"}}
-> {"jsonrpc":"2.0","id":2,"method":"spec","params":{}}
<- {"jsonrpc":"2.0","id":2,"result":{"description":"Count words.","effect":"read","parameters":{"type":"object"}}}
-> {"jsonrpc":"2.0","id":3,"method":"call","params":{"args":{"text":"a b"},"workspace":"C:\\ws"}}
<- {"jsonrpc":"2.0","id":3,"result":{"output":"2"}}
```

- **In Python,** start it with `command = ["python", "-X", "utf8", "-u", "C:/tools/my_tool.py"]`. Without `-u` Python keeps its answers back and `hello` runs into its 30 seconds.
  Without `-X utf8` it reads and writes letters such as `å` wrongly, because Harewire speaks UTF-8.
- `version` in the answer to `hello` is the version of the contract that you speak, not of your program.
- What you write to stderr is shown when your program dies, and not before. A bare `print` for debugging breaks the conversation, because stdout belongs to it.

Point `use` and `command` at it, check with `harewire plugins --config <file>`, and grant the tool in the task.

**In Rust, built in.** Implement the trait in a new file in `crates/harewire/src/plugins/`, add one line to `registry()` in
`crates/harewire/src/plugins/mod.rs`. The core crate does not change.

## Methods

Requests go from harewire to the plugin unless marked. A failure is `{"id":…,"error":{"message":"…"}}`.
**(1.1)**, **(1.2)** and **(1.3)** mark what came with that version. Everything marked is optional for the side that reads it.

### tool

- `spec {}` → `{description, effect: "read"|"write"|"exec", parameters: <JSON Schema>, …}` for a plugin that is one tool.
- **(1.1)** `tools {}` → `[{name, description, effect, parameters, …}]` for a plugin with several. Asked instead of `spec` when the
  plugin says 1.1. A single unnamed tool (`name: ""`) is called by the plugin's own name. Send a `changed` notification when the
  list is different; it is asked for again before the next step.
- `call {args, workspace}` → `{output, is_error?}`. **(1.1)** also gets `tool`, the name from the list.

Optional fields of a tool **(1.1)**:

| Field | Means |
|---|---|
| `subject` | the argument that says what a call is about, such as `command` or `path`; grants can be narrowed to its value |
| `file` | the argument naming the one workspace file a call can change; only that file is then remembered for undo |
| `pin` | this text comes from somewhere else: if it changes later, hold the tool back until a person agrees |

Check your own arguments. A tool that fails answers with `is_error`. An `error` reply to `call` means that nobody knows what
happened, and is written down as `unknown`. If it dies or is stopped mid-call, its outcome is
`unknown`. The loop gets a warning and any partial output, also on resume. A stop before dispatch is a denial.

Each call to a tool plugin run as a program has 120 seconds by default. To change it, put e.g. `timeout_seconds = 30`
beside `command` in `[[tool]]`. Use a whole number of seconds of at least 1. The core keeps this setting out of the
plugin's `config`. The earlier of the call and run deadlines wins, even during notifications. On cancel or timeout
the process tree is killed. If only the call timed out, the loop can still use other tools.

### policy

- `decide {tool, effect, args, grants, workspace, subject, file}` → `{allow: true}` or `{allow: false, reason}`. `file` is true or false: does this call change just one
  file, which it names?
- **Your policy decides alone.** It takes the place of the built-in one, so everything that you answer with `allow: true` runs without a question. If you want to forbid only one
  thing, answer the rest with `ask` (below), or people are not asked about anything any more.
- **(1.1)** To let the person decide: `{allow: false, reason, ask: {grants: ["file.*"], covers: "any change to files here"}}`. `grants` is what
  is remembered if the person says "this session" or "this project", `covers` is that in words. "Once" remembers nothing. With empty
  `grants` the person can only answer for this one call. `subject` is empty when the call leaves that argument out.
  `reason` is shown to the person, below the question.
- **(1.2)** `needs` says what a call wants besides the workspace: `""` nothing, it stays in the fence; `"internet"`, `"this-pc"` or `"everything"`. Not there: it does
  not run in a fence. Take care that a yes to one is not a yes to the others.
- **(1.2)** `ask` can also hold `wider: {grants, covers}`, an answer that covers more, for the whole project. Offer it only where somebody can say it in passing
  and nothing bad comes of it.

`grants` are the task's own plus the remembered ones. They mean what your policy says they mean. An error, a crash or
10 s of silence denies. When nobody is there to ask, the answer is no.

### store

- `append {run, ts, kind, data}` → the event's `seq` (1, 2, 3 … per run), only once it is as safe as you can make it.
- `events {run}` → `[{seq, ts, kind, data}]` in order, `[]` for a run you do not know.
- **(1.1)** `runs {}` → `["run id", …]`, the one written to last comes first.
- **(1.2)** `heads {kinds}` → `[{run, ts, events}]` in the order of `runs`. For every run its newest event of each of these kinds, in `seq`
  order, and in `ts` when it was last written to. Enough for a list of runs without reading them all. Without it the core reads everything.

The run called `project` is the project's own log: remembered grants, pinned tool descriptions, the numbers of runs, and comparisons.

### snapshot

- `take {workspace, file}` → `{at, changes: [{path, before, after}], skipped: ["why"]}`. Look at the workspace, or only at `file` when it is not null,
  remember every byte that is new to you, and say what differs from the last time you looked. `before` and `after` are content ids,
  null when there was no file. A path that ends in `/` is a folder. `at` grows and names this state for later.
  **(1.1)** `take` may also get `since`, an earlier `at`. Report the net changes in the requested scope from that state through the
  current scan. Without it, compare with the last scan as before. It is used after every call that changes things, because somebody else can
  have looked at the folder in between, and after a crash. A 1.0 snapshot gets an ordinary scan, and recovery reports that it cannot
  verify the whole interval.
- **(1.2)** `restore {workspace, at, into}` → `{files, bytes, missing: ["path (why)"]}`. Write `workspace` as it was at `at`, the answer of a
  `take` of the whole folder, into the empty folder `into`. `workspace` may be gone by now. With `into` null write nothing and say what it
  would be. Everything that was there and cannot be brought back must be in `missing`, by path: people are shown it.
- `put_back {workspace, changes}` → `{}`. Bring back `before` for every change, or change nothing and fail, naming each file that is
  now neither `after` nor `before`.
- `text {id}` → `{text}`, null if that content is not text. For showing a diff.

### loop

- `run {goal, tools: [{id, name, description, effect, parameters}], resume, run, instructions, story, message}` → `{text}` when finished.

`name`, `run` (the run's id), `instructions`, `story` and `message` are **(1.1)**. The conversation so far is `story`, rebuilt by the core from the log, so any
loop can take over from any other:

```
[{"role":"person","text":"…"},
 {"role":"model","text":"…","wants":1,"own":{…},"calls":[{"call","tool","args","state","output","is_error"}]}, …]
```

Check feedback shares the `person` role on the wire. The built-in trimmer keeps the current human request and its latest feedback separately.

**(1.3)** If `run` fails, the error can say whose doing it was: `{message, data: {fault: "provider"}}`. One of `provider` (away, busy, broke
off), `model` (nothing in its answer could be used), `setup` (a key, an address: a person has to act), `work`, `plugin`. In a comparison a
`provider` or `setup` fault does not count against the profile, but the profile cannot win before that try was run again.

`story` is all a loop needs, and in a fork all it gets. A loop that keeps its own entries with `save` can use those instead: they come back
in `resume.saved`, but only if this loop did all the work so far and the run is no fork. `message` is what the person said that the loop has
not saved yet; it is also the last entry of `story`. `resume` is null on a first attempt, else
`{saved: [entries], calls: [{call, tool, state: "done"|"denied"|"unknown", output, is_error}]}`.

While running, the loop sends its own requests to harewire:

- `step {}` before every model call. An error means stop. **(1.1)** The answer can hold `tokens_left`, `usd_left` and, when the
  tools changed, the new `tools`.
- **(1.1)** `said {text, wants, used, own}` after every model call, before its tools. `wants` is how many tool calls follow; 0 means this is the
  answer. `used` is `{model, input, cached, output, usd, estimated}`: `input` includes `cached`, `usd` is null when the price is
  not known. `input` and `output` together are at least the total that the provider reports. `estimated` is true if any of
  it is a guess. `own` is anything the loop wants back in `story`; no other loop gets it.
  **(1.2)** For an output limit or an empty answer add `incomplete: "length"|"empty"` and return from `run`.
  Include the partial text and usage. Do not save that reply or run any of its tools. It stays in the log,
  outside the conversation. The core asks again once, on a new budgeted step, with a `message` that says why.
  If the stream breaks after usage arrives, record it with `incomplete: "interrupted"` before handling the error.
  Do the same if the provider ended the reply before the model did, such as with a filter. That is an error with `fault: "provider"`, not an answer.
  Every retry needs another `step`.
  If the bill crosses a limit the core keeps a complete final answer and allows checks. No tools or further turns follow.
- `tool {call, tool, args}` → `{output, is_error, killed}`. `call` is any id unique in the run. A denial comes back as `is_error`.
- `save {…}` keeps an opaque entry for a resume. `note {text, …}` adds a line to the trace.
  **(1.2)** A loop that rejects a call locally can include `rejected: {call, tool, args, output}` in its note.
  The core records a `tool.denied` with that unique call id and result for the next loop. Nothing is dispatched.
  **(1.3)** A note about trying again can include `retry: {n, of, wait_ms, why}`: which try the next one is, of how many.
- **(1.1)** `live {text}`, `{thinking}` or `{retry}` for a person watching. Never stored. Empty `thinking` means: still busy. `retry` says why everything streamed since the last
  `said` no longer counts.

`said`, `save`, `note` and `live` can be notifications (no `id`). `cancel` arrives as a notification; the loop has 2 s to end before its
process tree is killed. A loop can get `run` again after it answered: the next message in a chat, or checks that failed.

## The log

Everything above is events in the store. These are the kinds a reader (a UI, a fork, a report) can rely on:

| Kind | When |
|---|---|
| `run.created`, `message` | a request begins: the first one, a later one (`from`: `person`). Or the model is told something in the middle of one (`from`: `checks` or `harewire`) |
| `history` | only in a fork, right after `run.created`: the parent's events up to the cut. Story, never run again |
| `run.started`, `run.finished` | an attempt begins with these plugins; it ended with `status`, `checked` and any budget `overrun` |
| `told` | the instructions and tools the model got, in full. Written again only when they are different |
| `step`, `said` | a model call was allowed; what came back and what it used |
| `question` | a person is being asked, now. If nothing follows, the question is open |
| `approval` | what the person was asked, answered, and how long it took |
| `tool.intent`, `tool.outcome` | committed before a tool runs, and when it returns a known result |
| `tool.denied`, `tool.unknown`, `tool.repeat` | it did not run; nobody knows; that call id was used before |
| `tool.changed` | a tool's description changed, and whether it is still offered |
| `files.changed` | what a call or check did to files. `unsure`: other hands are possible, because of a crash or because nobody looked just before |
| `check.started`, `check.finished` | a task's check and its result. A resumed attempt runs the checks again. An `unavailable` check gives no repair feedback |
| `check.unknown` | an earlier start had no recorded result. Resume retries the command |
| `undo.started`, `undo.finished` | file changes were taken back |
| `loop.saved`, `loop.note` | what a loop kept for itself; what it wanted noted |

In the project's own log: `comparison.started` (the whole plan), `comparison.try` (one try, when it ends), `comparison.finished` (winner, why, the table),
`comparison.went_on`, `comparison.forgotten`. A comparison that has neither `comparison.finished` after its last `comparison.went_on` nor anybody holding its lock was cut off.
`file.known`: a `saw` with an `own`, see below, for later runs.

Fields worth knowing, all of them possibly missing in older logs:

| Field | Says |
|---|---|
| `run.created.project` | the folder of the project's config, which can differ from `task.workspace` for a task or a copy |
| `run.created.from` | a fork: `run`, `step`, how many `events` it took over, and what was `said` instead |
| `run.created.copy`, `.comparison`, `.applied` | the copy it works in; the comparison, profile and try it is; or that it only brought files in from a copy |
| `run.started.profile`, `.digest`, `.model`, `.setup` | which profile; a digest of everything the setup comes to, so the same digest means the same setup; the model; each plugin with the name it has here. The digest covers every file that a command names, but not what such a program loads in turn |
| `step.at`, `.skipped` | the state of the whole folder just before this model call, for `restore`; what is not in it |
| `check.started.at`, `.skipped` | the same for each check, including checks in the project |
| `files.changed.check` | the number of the check whose changes were recorded, in place of a tool call id |
| `tool.intent.effect`, `approval.effect` | `read`, `write` or `exec` |
| `tool.outcome.saw` | the lines of a file that the reply showed in full, `from` and `to` of `of`, with a digest of the whole file. `to` below `from`: none, because a line came cut or a key was taken out. Only from the built-in file tools; `file.write` goes by it |
| `tool.outcome.saw.own` | what the tool wants to know again about a file with that digest, for itself. The file tools keep its encoding there when the bytes no longer show it |
| `tool.denied.by` | `policy`, `person`, `nobody`, `core`, or `tool`: the built-in tool itself refused before anybody was asked |
| `tool.intent.needs`, `question.needs` | where it runs: `""` in the fence, or the hole it has. Not there: no fence |
| `run.started.fence` | `true`: commands and checks of this attempt run in the fence |
| `approval.instead` | the words given with a "no" |
| `run.finished.limit` | which limit ended it: `steps`, `time`, `tokens`, `money`, or `price` if a price was not known |
| `run.finished.fault` | whose doing a failure was, see `loop` |
| `run.finished.all` | tokens, money, steps and requests of the whole run so far, so nobody has to add them up |
| `practice.started.sources` | optional project log data for each run in order, giving its request sequence, starting step and last event included in practice |

Whether a run is working, waiting for an answer or cut off is not in the log, because a crash writes nothing. `log::state` tells it from the
last events and from whether somebody holds the run's lock.
