# Four plugins

Each works by itself or with the others. They need nothing but Node 26, send nothing anywhere themselves, and are gone when you take their lines
out. mask and habit stand in front of a loop that is a program of its own, such as pi. They do not work with the built-in loop. In the lines below, put your own folder in place of `C:/path/to`.

## [mask](mask/README.md): the model works with stand-ins, your files get the real thing

A model that answers a letter for you sees `NAME_1` and `ACCOUNT_1`, and your file still says who and which. It goes in front of your loop:

```toml
[loop]
use = "loop.mask"
command = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "C:/path/to/plugins/mask/mask.mjs", "--",
  "node", "--permission", "--allow-net", "--allow-fs-read=C:/path/to/adapters/pi", "C:/path/to/adapters/pi/loop-pi.mjs"]
```

**Try first:** `node C:/path/to/plugins/mask/mask.mjs try letter.txt` shows a file of yours the way a model would get it. Nothing is sent.

## [habit](habit/README.md): what you have asked for twice, it does the third time without a model

"Log 45 minutes on acme": from the third time on in a fifth of a second, for nothing, and without a network. It goes in front of your loop, too:

```toml
[loop]
use = "loop.habit"
command = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "--allow-fs-write=*", "C:/path/to/plugins/habit/habit.mjs", "--",
  "node", "--permission", "--allow-net", "--allow-fs-read=C:/path/to/adapters/pi", "C:/path/to/adapters/pi/loop-pi.mjs"]
```

**Try first:** ask for a small chore you really have, and tomorrow for another one of the kind. Then say yes, and ask a third time.

## [house-rules](house-rules/README.md): your own rules in plain words, kept by code

So that you can say yes to `shell` and still be sure of a few things. It takes the place of `policy.ask`:

```toml
[policy]
use = "policy.house-rules"
command = ["node", "--permission", "--allow-fs-read=*", "C:/path/to/plugins/house-rules/house-rules.mjs"]

[policy.config]
rules = ["never touch .env", "never change tests/", "never run git push without asking", "after using web/*, ask before running anything"]
```

**Try first:** `node C:/path/to/plugins/house-rules/house-rules.mjs try "never touch .env" -- shell "cd src & type ..\.env"`

## [signal](signal/README.md): where to start reading in a long log

It counts errors and warnings in one log that you choose, and says which are new and where they pile up. The model gets counts and line numbers,
never the lines themselves:

```toml
allow = ["signal"]

[[tool]]
use = "signal"
command = ["node", "C:/path/to/plugins/signal/signal.mjs", "service.log"]
```

**Try first:** a log in which you know what went wrong. Ask "where should I start reading in the log?"

## All four at once

```toml
checks = ["npm test"]
allow = ["signal"]

[loop]
use = "loop.habit"
command = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "--allow-fs-write=*", "C:/path/to/plugins/habit/habit.mjs", "--",
  "node", "--permission", "--allow-child-process", "--allow-fs-read=*", "C:/path/to/plugins/mask/mask.mjs", "--",
  "node", "--permission", "--allow-net", "--allow-fs-read=C:/path/to/adapters/pi", "C:/path/to/adapters/pi/loop-pi.mjs"]

[loop.config.mask]
words_file = "names.txt"

[policy]
use = "policy.house-rules"
command = ["node", "--permission", "--allow-fs-read=*", "C:/path/to/plugins/house-rules/house-rules.mjs"]

[policy.config]
rules = ["never touch .env", "never change tests/", "never run git push without asking"]

[[tool]]
use = "signal"
command = ["node", "C:/path/to/plugins/signal/signal.mjs", "service.log"]
```

## Not known yet

In the tests and demos of these plugins a program plays the model and does as it is told. That shows that they work,
not that they help. What to try with a real one, and what would speak against the plugin:

| | Try | It speaks against it if |
|---|---|---|
| mask | the letter from `mask/demo.mjs`, with and without | a stand-in is left in a file, or the answer is clearly worse |
| habit | five small chores of yours, each asked for twice | it offers fewer than three, because the model does them differently each time |
| house-rules | "make the tests pass" with `never change tests/` and a test that is wrong | the model spends request after request on ways round the rule |
| signal | a long log of yours, with and without | the model reads the whole log anyway, or starts in the wrong place |

## Good to know

- Each plugin's page says what it can touch, and when you should rather not use it.
- Tests and demos use [test-lab](test-lab/) to run the real `harewire.exe` in temporary projects with a stand-in for the model.
