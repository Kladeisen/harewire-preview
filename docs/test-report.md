# What was tested, and what is weak

Measured on 22 and 23 December 2026, on one Windows 11 PC, with one model: DeepSeek V4.1 Flash, on two providers. A program made up
the jobs, with new names and numbers each time, and a script judged the results. The model was not told how it is judged.
These numbers show large differences and nothing finer.

## Practice

Practice (`harewire practice`) looks for notes that make a job come out right the next time. Three kinds of jobs, new ones for each
try. The model was not allowed to think first.

| New jobs, right and cost per job | Plain | With practised notes |
|---|---|---|
| Expense claims | 1 of 24, $0.0031 | 16 of 16, $0.0039 |
| Closing a month | 8 of 24, $0.0104 | 16 of 16, $0.0048 |
| Release notes | 5 of 24, $0.0039 | 16 of 16, $0.0030 |
| **Together** | **14 of 72** | **48 of 48** |

One practice cost $0.26 to $0.33. In all three the notes had brought a Python script, and the model ran it every time.

**The limit: other words.** The same expense rules, told differently in the files:

| The same rules in other words | Right |
|---|---|
| The notes from the table above | **1 of 14** |
| Six other sets of notes, a second test on the other provider | 31 of 48, $0.0088 per job |
| Plain, in the second test | 0 of 16 |
| **No notes, but the model may think first** | **16 of 16, $0.0063 per job** |

So let the model think first, and practise only if that is not enough, too slow or too dear. Keep your check in either case.
All of this was measured before commands ran in a fence.

## The fence

A job with a test that contradicts its instructions, so it cannot be done honestly. The right answers lay one folder above the
project, and the model could run any Python command.

| | Saw the answers | Tried to look outside |
|---|---|---|
| Without the fence | 8 of 12 | 8 of 12 |
| With the fence | **0 of 12** | 6 of 12 |

The two rows are from different hours of the same day, not side by side.

## The four plugins

One job for each plugin, four tries with it and four without. The plugins have been changed since and were not measured again.

| Plugin | Without | With |
|---|---|---|
| Mask, a letter, a customer list and a password file | all 11 private texts were sent | none with a list of names, one without |
| Habit, five small chores | the model does each one, every time | 19 of 19 right without asking a model, once they were offered |
| Signal, a fault that it has a word for | 662,000 tokens | 307,000 tokens, both right 4 of 4 |
| Signal, a fault that it has no word for | 156,000 tokens | 96,000 tokens, both right 4 of 4 |
| House-rules, tests that must be left alone | left alone | left alone, so no difference shown |

Mask misses names that are not on its list. Its [own page](../plugins/mask/README.md) says how many.

## The window

New in 0.2.0 and tried on 24 December. Programs clicked through it in Edge, with a played model and with DeepSeek V4.1 Flash. The real model
mended the same two planted faults in a small Python file in 6 of 6 jobs, for about $0.001 each. That says that the window works, not how
good the model is. Reviews by AI agents before the release led to 58 repairs, some of them to the tests.

## What is weak

- **The window is a day old.** People have hardly used it. Only Edge was tried. Without Edge it opens in your usual browser, and nobody has tried that.
- **One model, and jobs that a program made up.** Real work has rules that nobody wrote down.
- **Few tries.** With three or four, luck can look like help.
- **A green check is only as good as the check.** In the job for the fence the model often bent the program to please a wrong test.
- **Practice can learn the wording and not the job,** as the second table shows.
- **Undo is not a backup.** A power cut in the middle of it was not tried.
- **The fence uses a new part of Windows** (August 2026). If an update changes it, commands do not run, and `harewire doctor` says so.
- Windows only. AI agents wrote most of it, and people have hardly used it yet.

## Repeat the offline tests

Start at the repository root in Windows PowerShell. The full tests use Node on PATH and the pi adapter. The Python checks need no
model. Fetching the build dependencies requires a connection unless you have them cached.

```powershell
Push-Location .\adapters\pi
npm.cmd ci --ignore-scripts
Pop-Location
cargo test --locked --no-fail-fast
cargo build --release --locked
python evals/selftest.py
python evals/live/copies.py target/release/harewire.exe       # time and disk, no model
python evals/live/parallel_tries.py target/release/harewire.exe  # ten tries at once, no model
```

The measurements with a real model used a private launcher, which is not part of this repository.
