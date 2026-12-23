# House-rules

Keep a file private, leave tests alone or ask before a push. This policy plugin checks each tool call against rules you write in `harewire.toml`.

## Add it

With Node 26 on your PATH, replace your `[policy]` section with the following. Change `C:/path/to` to the folder that contains `plugins`.

```toml
[policy]
use = "policy.house-rules"
command = ["node", "--permission", "--allow-fs-read=*", "C:/path/to/plugins/house-rules/house-rules.mjs"]

[policy.config]
rules = [
  "never touch .env, *.pem or secrets/",
  "never change tests/",
  "never run git push without asking",
  "after using web/*, ask before running anything",
  "never repeat a call more than 3 times",
]
```

**Check the names before you start.** Run this in the folder containing `harewire.toml`.

```powershell
node C:/path/to/plugins/house-rules/house-rules.mjs check
```

If you wrote `test/` but the folder is called `tests/`, you’ll see a warning. The rule stays active for files created later. Harewire captures the plugin’s startup warnings, so use `check` to see them. It reads the quoted list above and checks up to 20,000 entries, skipping folders such as `node_modules`.

## How permissions work

Rules can only restrict what you allow. A clear violation stops the call even if you granted the tool. If a command might break a rule, the plugin can ask you. A matching command grant can settle that uncertainty. If nobody answers, the call is refused.

For other calls the plugin uses the grant rules of `policy.ask`. With `fence = true`, `shell in the fence` covers commands that stay inside. Neither `shell` nor `shell = npm ci` grants internet access. That takes a separate yes, such as `shell with internet = npm ci`. A request for `this-pc` or `everything` can only be approved once at the prompt.

## Write a rule

- Use `read`, `change` or `touch` for files. Touch means either reading or changing. A final `.`, `!` or `?` ends the sentence. Put double quotes around names with spaces or a final punctuation mark.
- A name like `.env` or `tests/` matches at any depth. With `only change src/`, changes must stay under the top-level `src/`. Use `**/src/` to include nested folders.
- For `file.search`, a protected line that matches the search can stop the call. The plugin checks UTF-8, UTF-16 and Windows-1252 text.
- Use `run` for commands and `use` for tools. Try `ask before running npm install`, `only use file.read, file.search` or `run npm install at most once`.
- `never run pip` covers `pip3`, `pip3.12` and `py -m pip`. `never run python` covers `python3` and `py`. An explicit version stays specific to that version.
- `after` and call limits count attempts that were allowed or sent to you for approval. The plugin cannot tell whether a command succeeded. Counts reset when the plugin restarts.

## Try a call offline

Run this from your project folder. It checks the call without executing it.

```powershell
node C:/path/to/plugins/house-rules/house-rules.mjs try "never touch .env" -- file.read .env
```

The answer starts with `refused` and names the rule. An unrecognized sentence stops setup and explains what to change.

## Limits

The plugin reads file names and may read file contents to check a search. It can miss indirect actions. For example, `node build.mjs` could read a file without naming it on the command line. Keep private data out of reach of programs you allow.

To remove the plugin, restore your previous policy. From the repository root, run `node --test plugins/house-rules/` to check it.
