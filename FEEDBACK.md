# Feedback on Harewire

A few lines about one job are useful. Answer whichever questions fit.

1. What did you want Harewire to do?
2. Where did you first have to stop or guess?
3. Which permission request was hard to judge?
4. How did you decide whether the result was right?
5. Did undo or a copy leave any files in an unexpected state?
6. Did a comparison help you choose a setup?
7. Was the time or cost a surprise?
8. What would make you use it again?
9. If you used the window, what did you look for and not find?

## If you read the code

Pick one. An opinion with a reason helps as much as a fault.

1. **Should talking to the model be a contract of its own?** Now each loop plugin does it, so both
   loops have their own retries and price calculation, and the core's money limit relies on what the
   loop reports. Compare `native.rs` in the built-in plugins with `adapters/pi/loop-pi.mjs`.
2. **Who should decide what a command may reach?** Look at how a tool call is decided in
   `crates/harewire-core/src/host.rs`, and at what the person is asked. What would you not trust?
3. **Do our comparisons support what we conclude?** A profile wins on passed checks. If the best are
   level, the cheapest wins. What is the smallest test you would trust? Start with the [test report](docs/test-report.md).
4. **Is the pi adapter worth keeping?** Mask and Habit need it, and it shows that a loop can be swapped.
   It is also tied to one version of pi, and everything has to be tested twice.

5. **Would you trust the window?** It is a page on `127.0.0.1` with a ticket that works once and a key. Look at
   `crates/harewire/src/app/door.rs` and at [what page and program agreed on](docs/development/app-contract.md).

AI agents wrote most of the code and the documents, directed by one maintainer.

## Report a fault

[Open an issue](../../issues/new). Give the smallest steps that reproduce
the fault, what you expected and what happened. Include your Windows and
Harewire versions, the model name or script, and any relevant plugin.

In the affected project, find the session number and inspect it locally.
Replace `3` with the number you saw. If you followed [Try Harewire](TRY-IT.md),
use `& $hw` in place of `harewire`.

```powershell
harewire --version
harewire sessions
harewire show 3
```

For the first scripted demo, run `& $hw show last --config .\scripted.toml`
in the demo folder. If the job never started, the error message alone may help.

**A log can contain private text.** Read it before sharing. Remove keys,
names, paths, prompts, file contents and command output that should stay
private. Paste only the lines needed to show the problem. Leave out the
log if you are unsure. Keep the project database and key files private.
