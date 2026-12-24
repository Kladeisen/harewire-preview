# The app: how the window and the program talk

`harewire app` shows a project's sessions in a window. The program serves one page to this PC only and does all the work. The page draws and asks. This
file is the agreement between the two. Whoever changes one side changes this file first.

- **Program side:** `crates/harewire/src/app/`. It uses the same `Frontend` trait as the terminal. Nothing in `harewire-core` changes.
- **Page side:** `crates/harewire/page/`, plain JavaScript and CSS without a build step or a package. The program puts the files together when it starts.

## Words
A **session** is one conversation with its log. In the log and in Rust it is still called `run`; everything a person reads says session. A **request** is one
message of the person and all the work it causes.

## Start
`harewire app` in a folder with a `harewire.toml`. The question whether this config is trusted is asked in the terminal, before anything is served.

- It listens on `127.0.0.1` and a free port, prints `Harewire is at http://127.0.0.1:PORT/#TICKET`, and opens a window: Edge with `--app=`, else the normal
  browser. Edge gets a folder of its own in Harewire's home that no other running app uses: `window`, or else `window-2` and so on. `--no-window` only prints. `--port N` picks the port.
- Enter in the terminal opens one more window, with a new ticket. Ctrl+C stops the work that is going on, lets it write its log, and ends.
- Closing the window stops nothing.

## Who may talk to it
Any page in any browser can send requests to a port on this PC, and so can any program. So:

- A **ticket** is random, works once, and stands after `#`, so it is never sent by itself. The page trades it for a **key** with `POST /api/enter`, removes it
  from the address, keeps the key in `sessionStorage` and sends it as `Authorization: Bearer KEY` with everything under `/api/`. Without it: 401.
- `Host` must be exactly `127.0.0.1:PORT`, else 421. If there is an `Origin`, it must be `http://127.0.0.1:PORT`, else 403. There are no CORS headers and no cookies.
- A body must be `application/json`. At most 16 KB of head, 1 MB of body, 10 seconds to send them, 64 connections. If all are taken, the oldest one that has
  not shown the key makes room.
- The page has a strict Content-Security-Policy (hashes for its scripts and style, `connect-src 'self'`, no frames, Trusted Types), `no-store`, `nosniff`
  and `Referrer-Policy: no-referrer`.
- What a model, a tool, a file or a provider wrote is only ever text. The page builds elements and text nodes and never HTML.

This does not protect against another program that already runs as the same person outside of any fence. That program could do everything itself, and it can
get in here:

- The browser keeps the key on disk, in its folder in Harewire's home. The key works until the app ends.
- The address with the ticket stands in the terminal, in the browser's command line and in its history. Once a window has used it, it is worth nothing. One
  that nobody used works until the app ends or eight newer ones were made.

The page asks nobody but this program. The browser around it is Edge, and does what Edge does: it asks Microsoft for updates and lists, and looks for Cast
devices in the local network.

## Requests
Answers are JSON. Trouble is a fitting status with `{"error": "words for a person"}`.

| Request | Body or query | Answer |
|---|---|---|
| `GET /` | | the page |
| `POST /api/enter` | `{ticket}` | `{key}`, or 401 |
| `GET /api/state` | | State |
| `GET /api/session?id=ID` | | `{head: Head, events: [Event], question: Question or null, live: {text, thinking}}` |
| `GET /api/changes?id=ID` | | `{requests: [Changed]}`, the newest first |
| `GET /api/news` | | a stream, see below |
| `POST /api/say` | `{session, text, model, effort, check}` | `{session: ID}` as soon as it is in the log. 409 if that session is at work |
| `POST /api/resume` | `{session, model, effort}` | the same, for a session that was cut off, stopped or failed |
| `POST /api/stop` | `{session}` | `{}` |
| `POST /api/answer` | `{question, answer, instead}` | `{}`. 409 if that question is not open any more |
| `POST /api/undo` | `{session, request, unsure}` | `{text}`, what was taken back in words. 409 if `request` is not the one that would be taken back now |

- `say`: `session` is null for a new one. `model` is a `name` from State, null for the one the session had, or the usual one. `effort` is a level of that model,
  `""` for its default, null for what the session had. `check` true runs the project's checks before the work counts as done.
- `undo`: `request` is the number from Changed that the person agreed to. The program compares it while it holds the lock of the session, so another window or a
  terminal cannot put something else in its place. Without it, the last one is meant. The page always sends it.
- `answer`: `once`, `session`, `project`, `wider` or `no`. With `no`, `instead` can say what to do instead. For tools that changed: `yes` or `no`.

## State
```
{ version, folder, name, person: true,
  fence: bool, profile: "plain", checks: ["python test.py"],
  budget: { steps: 60, seconds: 1200, tokens: null, usd: 0.5 },
  model: "go", effort: "",
  models: [Offer], models_note: "" or why the list is short,
  sessions: [Head] }
```
**Offer**: `{ name: "go/glm-5.4", title: "GLM-5.4", at: "OpenCode Go", model: "glm-5.4", levels: ["low","high","max"], effort: "" or the level the config sets,
price: {input, output} or null, room: 200000, ready: bool, key: "NAME" or null, local: bool }`. `ready` false: the key is not stored on this PC. Then `key`
says which one, and the page shows `harewire key NAME`. A key is never typed into the page.

**Head**: `{ id, number, title, state, checked, ts, usd, tokens, requests, model, effort, copy: bool, applied: bool, here: bool, question: id or null, limits_used }`
- `state`: `working`, `waiting` (a question is open), `done`, `budget`, `stopped`, `failed`, `cutoff`.
- `checked`: `passed`, `failed` or `no`, of the last request.
- `usd`: null if a price is not known. `here` false while another program, such as a terminal, works on it. Then it can only be watched.
- `limits_used`: `{steps, seconds, tokens, usd}` of the last request.
- Tries of comparisons and practice are left out, as in `harewire sessions`.

## Event
The events of the log as they are stored, `{seq, ts, kind, data}`, with these changes:

- Left out: `loop.saved`, `told`, `history`, and `instructions` in tasks.
- Text in `output`, `text` and `args` longer than 60,000 letters is cut in the middle, and `data.cut` is true.
- `files.changed` gets `data.files`, a list of File. `question` events are not needed by the page, it gets a Question instead.

Kinds a page should know: `run.created` and `message` (`from`: `person` or `checks`, with `task`), `run.started`, `step`, `said`, `tool.intent`, `tool.outcome`,
`tool.denied`, `tool.unknown`, `tool.changed`, `approval`, `files.changed`, `check.started`, `check.finished`, `check.unknown`, `loop.note`, `undo.started`, `undo.finished`,
`run.finished`. An unknown kind is no error.

**File**: `{ path, how: "new"|"changed"|"deleted", plus, minus, lines: [[kind, old, new, text]] or null, more: 0 }`. `kind` is `+`, `-`, a space, or `@` for a gap. `old`
and `new` are line numbers or null. `lines` is null for what is not text. At most 2,000 lines, `more` says how many are missing.

**Changed**: `{ request: seq, asked, files: [File], unsure: [File], undone: bool, can: bool }`. `can`: this is the one that `undo` would take back now.

## Question
```
{ id, session, kind: "call", tool, title, path or null, command or null, file: File or null, args: [[name, text]],
  why, covers, wider, needs: null or "" or "internet" or "this-pc" or "everything", opens: ["…", "…"], since: ms }
{ id, session, kind: "tools", plugin, new: [[tool, text]], changed: [[tool, field, lines]], since: ms }
```
The page shows all of it. What it cannot show it must say is there. `covers` empty: only `once` and `no` are possible. `wider` empty: there is no such answer.
`needs` not empty: the call wants out of the fence, `opens` says in words what that means, and the button for it is never the first one or the one Enter presses.
A yes to a changed file counts for the file as it was shown: if it is not the same any more when the tool writes, nothing is written, and the model is told to look again.
A file that cannot be shown has `file: null` and the reason in `why`. A question that nobody answers stays open until the time budget ends.

## News
`GET /api/news` answers with one JSON object per line for as long as the page listens. An empty line every 10 seconds says that it is still there.

| `type` | With | Meaning |
|---|---|---|
| `hello` | `state` | always the first line |
| `event` | `session, event` | right after it is in the log |
| `live` | `session, text` or `thinking` or `retry` | not stored. `retry`: what came since the last `said` is void |
| `question` | `question` | it waits for an answer |
| `answered` | `session, question` | it does not wait any more, whoever answered |
| `head` | `head` | a session is new or changed |
| `models` | `models, models_note` | the list was brought up to date |
| `trouble` | `session, text` | a request ended before it was in the log, or a plugin did not start |

A page that falls behind by 4 MB is cut off. It then connects again and starts from `hello` and `/api/session`, so nothing has to be remembered for it.
Several windows may listen at once.
