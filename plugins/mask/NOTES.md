# What would have to change outside Mask

Mask changes nothing outside its own folder. These are the points where Harewire or the shared code in `plugins/lib/` sets a limit, each with the
smallest change that would do. The line numbers are those of this clone. The first two are worth the most.

## 1. Let a loop ask the person something (loop 1.4)

A name that somebody types in the request goes to the provider if it is on no list. Mask sees before the first request that something looks
like a name, but it can only write a `note`. The request leaves a few milliseconds later, before anybody has read it. The right moment is a
question: "Ingrid Solheim is on no list. Hide it in this session? y hide it, n send it". Only Harewire can put it, because a loop has no
access to the keyboard.

Until then Mask does three things: it looks for the name in the files that the request mentions, says before the request goes out what it could
not find there, and says afterwards what turned out to be a name.

**Smallest change:** a request `ask {text}` from the loop, with the answer `{yes: true}`, `{yes: false}`, or `{yes: null}` if nobody is
there. That is one arm beside `"note"` in `crates/harewire-core/src/stdio.rs:541`, one method in the trait `Host` (`crates/harewire-core/src/contract.rs:521`), and one with a
default of "nobody" in the trait `Front` (`crates/harewire-core/src/frontend.rs:48`). On the screen `choose()` does it already, as in `agree()`
(`crates/harewire/src/screen.rs:429`). An older Harewire ends a run at an unknown request, so Mask must only ask if `hello` offered 1.4.

## 2. `plugins/lib/between.mjs`: pass on whose fault it was

If a run fails, pi says why in `error.data.fault`: the provider was away, a key is wrong, the model gave nothing usable (loop 1.3). `between.mjs`
hands on the message alone. Tried with a provider that refuses: with pi the log has `fault: "provider"`, with Mask in front of pi it has none. In a
comparison a profile with Mask then loses a try because its provider was away. The same is true of habit, which uses the same file.

**Smallest change,** three lines:

- line 24: `asked?.fail(Object.assign(new Error(m.error.message), { data: m.error.data }))`
- line 32: `error: { code: -32000, message: e.message, data: e.data }`
- line 89: `minor > 3 ? "1.3" : version` instead of `minor > 2 ? "1.2" : version`

Tried on a copy of the plugin: with these lines the log has `fault: "provider"` with Mask, too. Mask itself hands the error on whole already. One
expectation in `mask.test.mjs` names 1.2 as the highest version and would change with it.

## 3. Let the built-in loop run as a program

`harewire init` sets up `loop.native`, and Mask cannot stand in front of it: there is no program to start. So whoever wants Mask has to install Node and
pi first. **Smallest change:** `harewire plugin loop.native` serves the built-in loop on stdin and stdout, in the protocol that both sides speak
already. Then the part behind the `"--"` in Mask's `command` is `"harewire", "plugin", "loop.native"`.

## 4. Tell a report from a warning

"mask: the model got stand-ins for 2 names" is good news, and "this was sent before it was clear that it is private" is not. Both get the same yellow `!`,
so the warning does not stand out. **Smallest change:** a note may have `kind: "info"`, and `crates/harewire/src/screen.rs:349` leaves out the `!` then. It
would help, too, if a note were not cut after 400 characters (line 350): a long list of names loses the advice at its end.

## 5. Say in which folder the work is done

Mask looks for the files that a request mentions in the folder of `harewire.toml`. In a copy (`--copy`, `fork`, `compare`) the work is done somewhere
else. A name that stands only in a file which the run itself has made or changed there is not looked up. **Smallest change:** `run` gets
`workspace`, which the core knows anyway.

## Not a change in Harewire, but a choice: a list of first names

In letters without a list Mask misses about seven of ten names, nearly all of them first names that stand alone: "Ola called", "ask Emma". A built-in list
of common first names would find most of these. It is left out for now:

- A list knows some countries and not others. Who is not on it would be protected less, and would not be told.
- Many first names are ordinary words: Per, Dag, Liv, Stig, Bo; Will, Mark, Rose, Grace, Bill. Each would be hidden in texts and in code where nobody is
  meant.
- The names that matter are known to the person who uses Mask. `names` collects them from files, and the rest takes a few minutes by hand.

If you want it all the same: the smallest form is a file with one name on each line, given as a second `words_file`. A single word on the list is
only found with a capital letter, as today.
