# Habit implementation notes

## Run results and undo

Harewire records `run.finished` after the loop has answered. Habit stores the observed steps with the run ID, the sequence number of the current `run.started` or `message`, and whether the task requires checks. On the next invocation, the first subsequent `run.finished`, `message` or `run.started` decides what happens.

- A finished run qualifies only with `status = "done"` and the expected check result. A later success cannot rescue a failed attempt.
- A new message or attempt supersedes the observation. During check repairs the live recorder retains the original file contents and records the revised result.
- If no decision is available, the observation stays pending, subject to the storage limits. Unchecked tasks can show an immediate preview calculated in memory. A preview alone cannot authorize a replay.
- Habit checks undo events against their request sequence numbers. It treats an interrupted undo conservatively. It excludes undone demonstrations and sends matching requests to the inner loop while that undo remains in the log. Undoing a chat follow-up leaves the first demonstration intact.

The loop contract has no final-result or undo callback. Habit opens the project's SQLite log read-only and verifies that it contains the current run. It reads the undo history and looks up retained examples, so a large log can add work. A missing log or an unverifiable previously confirmed result suspends automatic work. Keep the log with the project. An unrelated store cannot validate its history.

## What stayed and what changed

Command replay is needed for H1. The tests cover repeating a command without undo, deferring after undo and resuming a partially completed job. The argument checks in `learn.mjs` guard against changes to quoting, options and output redirection. The `LOOKS` filter in `record.mjs` keeps common inspection commands out of the replay. These rules are heuristics. Harewire's policy still decides which calls may run.

The cleanup removed the old rollback of already learned examples, duplicate argument parsing, a second pass to align file steps, separate handling for different kinds of refusals, and manual ISO week arithmetic. The file comparison remains useful for manual restores. The shared loop adapter already has a single source in `plugins/lib/between.mjs`.

## Small changes outside this plugin that would help

- **Harewire** could expose a read-only loop request for the outcome of a given run and request sequence, including checks and undo. A cursor for subsequent undo events would also let Habit avoid scanning the store. This would work after restarts and with other stores.
- **Harewire** could include the workspace and UTC date in each loop job. Habit still extracts them from the instructions.
- **The test lab** could provide one helper that builds a pi command without network permission and a `provider = "faux"` script. The Habit integration tests count `said` events with usage, observe the story sent to pi and assert the full event order including `told`.

## Remaining limits

- Undo covers the changes Harewire can restore. A command may affect other systems or files outside the snapshot. Wording that expresses the same intent in different terms may also evade a match.
- A fixed template can outlive the facts behind it. Review it before accepting. A short list may provide too little evidence to distinguish appending from sorting.
- File replacement protects against half-written memory. Concurrent writers can still lose an observation. The concurrency test checks file integrity and distinct IDs.
- The older `demo.mjs` and `evidence/` describe a previous version and its loopback provider. The current offline reproduction is the PowerShell walkthrough in the README.
