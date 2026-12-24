# Signal

Signal is a read-only Harewire plugin that groups errors and warnings and shows where they cluster. You choose one log. The model can choose only a starting line.

Signal treats HTTP 500–599 as errors and 429 as throttling. It looks for a response status after the HTTP version in an access log or in a field like `status=503` or `"status": 429`. An order number such as `/orders/429` does not count.

## Try it offline

On Windows, have Node 26 on your PATH and Harewire at `bin/harewire.exe` or `target/release/harewire.exe`. Run the demo from the repository root.

```powershell
node plugins/signal/demo.mjs
```

A script plays the model. [With Signal](evidence/with.json), the call `{"from":42001}` compares the last 1,000 lines of a sample log with the first 42,000.

```text
43000 lines. From line 42001, 5 flagged in 2 groups.
error timeout x4 (0 before, new), first 42006, last 42112, peak 3 at lines 42100-42149
warn retry x1 (42 before, flat), first 43000, last 43000, peak 1 at lines 43000-43000
```

**Start at line 42100.** The busiest 50-line stretch (`peak`) contains three of the four new timeouts. Retries stayed at one per thousand lines (`flat`).

[Without Signal](evidence/without.json), Harewire refuses the same call. The log is unchanged and the first session still opens. The demo regenerates both records.

## Add it to your project

In `harewire.toml`, put `allow` before the first table or add `"signal"` to the existing list. Append the `[[tool]]` block. Replace `C:/path/to` with this repository's absolute path and `service.log` with a workspace-relative path using `/`.

```toml
allow = ["signal"]

[[tool]]
use = "signal"
command = ["node", "C:/path/to/plugins/signal/signal.mjs", "service.log"]
```

For a task file, put `grants = ["signal"]` in that file. Ask Harewire “Use Signal to find new faults from line 42001.” Omit `from` to scan the whole log. To remove Signal, delete its tool block and permission.

## Limits

- Signal looks for English fault words and HTTP statuses. It can miss quiet failures or merge errors that differ only by number. It shows up to eight groups, most severe first.
- Use a stable copy in UTF-8, UTF-16 or Windows-1252. A byte-order mark helps Signal recognize UTF-16. Without one, it can miss text that has few zero bytes.
- Keep the file within 16 MiB, 250,000 lines, 16 KiB per line and 25,000 distinct fault patterns. Signal refuses links, dot-prefixed paths and some sensitive names.
- Only labels, counts and line numbers go back to the model. Those can still be sensitive. Leave out shell and other file tools if the log is private.

From the repository root, run `node --test plugins/signal/test.mjs plugins/signal/review.test.mjs` to check Signal.
