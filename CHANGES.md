# What changed

## 0.2.1, 24 December 2026

**Please update, above all if you open folders with a `harewire.toml` from somebody else.** Before Harewire uses such a config it
says what it may do, and which addresses get what you ask. One address was missing there: a config can give its `[loop]` a model
of its own, and if there was a model in `[models]`, too, only that one was named. Your text went to the other. All versions
until now have this. Now the question names every one of them.

If you agreed to a config of that kind, you will be asked once more. For all others nothing changes.

## 0.2.0, 24 December 2026

**Please update if you have 0.1.0.** There, a yes to an edit could change more than the question had shown.
It took a file that changed at just that moment, while the question was open: by you, or by another program. An edit of
every match then also changed the new places. Now a yes counts only for the file as you saw it. If it is another one when
the tool writes, nothing is written and the model has to look again.

New:

- **`harewire app` opens a window** for the folder you are in, with the same sessions as the terminal. It is early.
- **Models and how hard they think.** `harewire models` lists what your plan offers, with effort levels, room and prices from
  [models.dev](https://models.dev). Pick one with `--model go/glm-5.4 --effort high`, or with `/model` and `/effort` in a chat.
- **A run is called a session now.** The command is `harewire sessions`. `harewire runs` still works.

Mended:

- The file tools keep out of Harewire's own folder, also when your project is the folder that it lies in.

**To update,** close Harewire, then run `git pull` and `cargo build --release --locked` in the repository. Your configs, sessions and
keys stay as they are.

## 0.1.0, 23 December 2026

The first version for friends.
