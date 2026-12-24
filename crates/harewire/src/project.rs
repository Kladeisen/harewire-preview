//! `harewire.toml`: the short form a person writes, turned into the slots the core reads.
//!
//! | In the file | Becomes |
//! |---|---|
//! | `tools = ["shell"]` | one `[[tool]]` slot each |
//! | `[mcp.docs]` | a `[[tool]]` slot with `use = "mcp"` and `name = "docs"` |
//! | `model = "go"` with `[models.go]` | `model` in the loop's config, and its key in the loop's `env` |
//! | `model = "go/glm-5.4"` | the same with another model of that provider, see `crate::catalogue` |
//! | `allow`, `checks`, `[budget]` | the grants, checks and limits of each request |
//! | `fence`, `read`, `closed` | what commands may touch, see `crate::fence` |

use crate::catalogue;
use crate::fence::{self, Rules};
use crate::http::Url;
use crate::keys;
use crate::model::Model;
use crate::profiles::PLAIN;
use crate::skills::{self, Used};
use harewire_core::assembly::{Config, Slot};
use harewire_core::run::{Check, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::Time::SystemTimeToTzSpecificLocalTimeEx};

pub const FILE: &str = "harewire.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    model: Option<String>,
    #[serde(default)]
    models: BTreeMap<String, Model>,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    mcp: BTreeMap<String, Value>,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    checks: Vec<String>,
    #[serde(default)]
    keep: Vec<String>,
    #[serde(default)]
    fence: bool,
    #[serde(default)]
    read: Vec<String>,
    #[serde(default)]
    closed: Vec<String>,
    #[serde(default)]
    budget: Budget,
    r#loop: Slot,
    policy: Slot,
    store: Slot,
    snapshot: Option<Slot>,
    #[serde(default)]
    tool: Vec<Slot>,
}

/// What one request may use up.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub steps: Option<u32>,
    pub minutes: Option<f64>,
    pub tokens: Option<u64>,
    pub usd: Option<f64>,
}

impl Budget {
    pub fn steps(&self) -> u32 {
        self.steps.unwrap_or(60)
    }
    pub fn seconds(&self) -> u64 {
        (self.minutes.unwrap_or(20.0) * 60.0).clamp(1.0, 1e8) as u64
    }
}

#[derive(Clone)]
pub struct Project {
    pub config: Config,
    pub file: PathBuf,
    pub models: BTreeMap<String, Model>,
    /// The name of the model in use, if the config has any.
    pub model: Option<String>,
    /// The config names a model that its provider no longer has. This says so. Looking back works all the same.
    pub gone: Option<String>,
    /// How hard the person wants it to think, and about which model that was said.
    pub(crate) wish: Option<(String, String)>,
    /// What that is for the model in use.
    pub(crate) level: Option<String>,
    pub allow: Vec<String>,
    pub checks: Vec<String>,
    /// Project paths that tries in a comparison (including practice) must leave alone.
    pub keep: Vec<PathBuf>,
    pub budget: Budget,
    /// The profile this was changed into, or `plain`.
    pub profile: String,
    /// What that profile is for.
    pub why: String,
    /// What it tells the model besides the usual.
    pub more: Option<String>,
    /// Tool plugins it brought that are not built in.
    pub brought: Vec<String>,
    /// What a person switched on here, and what the profile brings.
    pub skills: Vec<Used>,
    /// Grants in the log of the run that goes on, which nobody agrees to any more.
    pub withdrawn: Vec<String>,
    /// Commands run in a fence, by these rules.
    pub fence: Option<Rules>,
    /// In practice: scripts of skills that visibly reach out do not run, except what these grants cover.
    pub inside_only: Option<Vec<String>>,
    /// A person is here and can answer: at the terminal, or in the app's window.
    pub person: bool,
}

/// A built-in tool plugin by its name.
pub fn bare_slot(id: String) -> Slot {
    Slot { id, ..Default::default() }
}

/// `[mcp.name]` as a slot.
pub fn mcp_slot(name: String, mut server: Value) -> Result<Slot, String> {
    let wrong = |why: &str| format!("[mcp.{name}]: {why}");
    let env = server.as_object_mut().ok_or_else(|| wrong("must be a table"))?.remove("env").unwrap_or(json!([]));
    let env = serde_json::from_value(env).map_err(|_| wrong("`env` must be a list of names"))?;
    Ok(Slot { id: "mcp".into(), name: Some(name), env, config: Some(server), ..Default::default() })
}

/// Read a TOML file. Also returns the directory it is in, which its relative paths start from.
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<(T, PathBuf), String> {
    let name = path.display();
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {name}: {e}"))?;
    let value = toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{name}: {e}"))?;
    let full = std::path::absolute(path).map_err(|e| format!("{name}: {e}"))?;
    Ok((value, full))
}

/// `harewire.toml` here or in a folder above, as git does it.
pub fn find() -> Option<PathBuf> {
    let here = std::env::current_dir().ok()?;
    here.ancestors().map(|dir| dir.join(FILE)).find(|f| f.is_file())
}

impl Project {
    pub fn load(path: &Path) -> Result<Project, String> {
        let (mut file, full): (File, _) = read(path)?;
        let dir = full.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut tool: Vec<Slot> = file.tools.into_iter().map(bare_slot).chain(file.tool).collect();
        for (name, server) in file.mcp {
            tool.push(mcp_slot(name, server).map_err(|e| format!("{}: {e}", path.display()))?);
        }
        for (name, m) in &mut file.models {
            if let Some(levels) = &mut m.levels {
                *levels = catalogue::levels_of_config(levels)
                    .map_err(|e| format!("{}: [models.{name}]: `levels`: {e}", path.display()))?;
            }
            // Never repeat what is there: it may be the key itself.
            if m.key_env.as_ref().is_some_and(|k| !keys::valid_name(k) || k.starts_with("sk")) {
                return Err(format!(
                    "{}: [models.{name}]: `key_env` must be the NAME of a key, such as OPENCODE_GO_API_KEY. If it is the key itself, \
                     take it out of the file and store it with `harewire key {}_API_KEY`",
                    path.display(),
                    name.to_uppercase().replace(|c: char| !c.is_ascii_alphanumeric(), "_")
                ));
            }
            // Here and not in a loop plugin, so it holds for all of them.
            let at = Url::parse(&m.url).map_err(|e| format!("{}: [models.{name}]: {e}", path.display()))?;
            if (m.key_env.is_some() || !m.headers.is_empty()) && !at.https && !at.is_this_pc() {
                return Err(format!(
                    "{}: [models.{name}]: will not send a key or headers to {} without https",
                    path.display(),
                    at.host
                ));
            }
        }
        let wrong = |what: &str, text: &str, why: String| format!("{}: {what} = [\"{text}\"]: {why}", path.display());
        let mut keep = vec![];
        for text in &file.keep {
            let name = fence::may_close(text).map_err(|e| wrong("keep", text, e))?;
            if name.is_absolute()
                || name.as_os_str().is_empty()
                || !name.iter().all(|p| crate::plugins::files::usable(&p.to_string_lossy()))
            {
                return Err(wrong("keep", text, "give a file or folder name relative to the project".into()));
            }
            keep.push(name);
        }
        let mut rules = Rules::default();
        for text in &file.read {
            rules.read.push(fence::may_read(text).map_err(|e| wrong("read", text, e))?);
        }
        for text in &file.closed {
            rules.closed.push(fence::may_close(text).map_err(|e| wrong("closed", text, e))?);
        }
        if !file.fence && !(file.read.is_empty() && file.closed.is_empty()) {
            return Err(format!(
                "{}: `read` and `closed` are about the fence. Add the line: fence = true",
                path.display()
            ));
        }
        // It would look as if it did something.
        if let Some(slot) = tool.iter().find(|s| s.config.as_ref().is_some_and(|c| c.get("fence").is_some())) {
            return Err(format!("{}: `{}`: the fence is a line of its own: fence = true", path.display(), slot.name()));
        }
        let config = Config {
            r#loop: file.r#loop,
            policy: file.policy,
            store: file.store,
            snapshot: file.snapshot,
            tool,
            dir,
            file: Some(full.clone()),
            keys: Some(keys::stored),
            ..Default::default()
        };
        let mut project = Project {
            config,
            file: full,
            models: file.models,
            model: None,
            gone: None,
            wish: None,
            level: None,
            allow: file.allow,
            checks: file.checks,
            keep,
            budget: file.budget,
            profile: PLAIN.into(),
            why: String::new(),
            more: None,
            brought: vec![],
            skills: vec![],
            withdrawn: vec![],
            fence: file.fence.then_some(rules),
            inside_only: None,
            person: crate::term::someone_is_here(),
        };
        let only = (project.models.len() == 1).then(|| project.models.keys().next().cloned()).flatten();
        match file.model.or(only) {
            Some(name) => {
                if let Err(why) = project.choose(&name) {
                    // A name that was right once must not keep anybody from their earlier work.
                    let Some((section, _)) = catalogue::section_of(&project, &name) else { return Err(why) };
                    project.choose(&section)?;
                    project.gone = Some(why);
                }
            }
            None if project.models.is_empty() => {}
            None => {
                return Err(format!(
                    "{}: say which model to use: model = \"{}\"",
                    path.display(),
                    project.names().join("\" or \"")
                ));
            }
        }
        Ok(project)
    }

    /// The rules of the fence. What decides what harewire does may only be read by commands: this config, and the programs in
    /// the project that it starts. Otherwise a command in the fence could have something run outside of it later.
    pub fn rules(&self) -> Option<Rules> {
        let mut rules = self.fence.clone()?;
        rules.keep.extend(self.programs().into_iter().map(PathBuf::from));
        rules.keep.extend(self.file.strip_prefix(&self.config.dir).ok().map(Path::to_path_buf));
        Some(rules)
    }

    /// The files in this folder that its plugins are started from, by their names in it.
    pub fn programs(&self) -> Vec<String> {
        let cfg = &self.config;
        let mut out: Vec<String> = vec![];
        for slot in [&cfg.r#loop, &cfg.policy, &cfg.store].into_iter().chain(&cfg.snapshot).chain(&cfg.tool) {
            let inner = slot.config.as_ref().and_then(|c| c.get("command")).and_then(Value::as_array);
            let words = inner.into_iter().flatten().filter_map(Value::as_str);
            for there in named_files(&cfg.dir, slot.command.iter().flatten().map(String::as_str).chain(words)) {
                let Ok(name) = there.strip_prefix(&cfg.dir) else { continue };
                // `./x` and `a\\b` have one name.
                let name = name.components().collect::<PathBuf>().to_string_lossy().replace('\\', "/");
                if !name.split('/').any(|part| part == "..") && !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        out
    }

    /// The values behind every key this config names. Not for showing: for keeping them out of what is written down.
    pub fn secrets(&self) -> Vec<String> {
        let cfg = &self.config;
        let slots = [&cfg.r#loop, &cfg.policy, &cfg.store].into_iter().chain(&cfg.snapshot).chain(&cfg.tool);
        let names = slots.flat_map(|s| &s.env).chain(self.models.values().filter_map(|m| m.key_env.as_ref()));
        let value = |name: &String| std::env::var(name).ok().or_else(|| cfg.keys.and_then(|look| look(name)));
        names.filter_map(value).map(|v| v.trim().to_string()).filter(|v| v.len() >= 8).collect()
    }

    /// The models that the config itself has.
    pub fn sections(&self) -> impl Iterator<Item = (&String, &Model)> {
        self.models.iter().filter(|(_, m)| m.of.is_none())
    }

    pub fn names(&self) -> Vec<&str> {
        self.sections().map(|(name, _)| name.as_str()).collect()
    }

    /// Put another model in the loop plugin: one of the config's, or `go/glm-5.4`, the model `glm-5.4` at the provider of
    /// [models.go].
    pub fn choose(&mut self, name: &str) -> Result<(), String> {
        let (name, model) = match self.models.get(name) {
            Some(model) => (name.to_string(), model.clone()),
            None => catalogue::find(self, name)?,
        };
        let slot = &mut self.config.r#loop;
        let config = slot.config.get_or_insert_with(|| json!({}));
        if !config.is_object() {
            return Err(format!("the `config` of `{}` must be a table", slot.id));
        }
        // A loop that was given its model in its own config keeps it.
        if self.model.is_none() && (config.get("model").is_some() || config.get("provider").is_some()) {
            return Ok(());
        }
        if let Some(old) = self.model.as_ref().and_then(|n| self.models[n].key_env.clone()) {
            slot.env.retain(|e| *e != old);
        }
        if let Some(key) = model.key_env.as_ref().filter(|k| !slot.env.contains(k)) {
            slot.env.push(key.clone());
        }
        self.models.insert(name.clone(), model);
        (self.model, self.gone) = (Some(name), None);
        self.put();
        Ok(())
    }

    /// The model in use, for showing.
    pub fn model_line(&self) -> String {
        match &self.model {
            Some(name) => {
                // `go/glm-5.4` says it already.
                let model = &self.models[name];
                let what = if model.of.is_some() { String::new() } else { format!(" ({})", model.model) };
                let effort = self.level.as_ref().map_or(String::new(), |l| format!(", effort {l}"));
                format!("{name}{what}{effort}")
            }
            None => self.config.r#loop.id.clone(),
        }
    }

    pub(crate) fn scripted(&self) -> bool {
        self.config.r#loop.id == "loop.scripted" && self.config.r#loop.command.is_none()
    }

    /// An unknown price is no promise that a try is free. Include cached input too.
    pub(crate) fn may_cost(&self, alternative: Option<&str>) -> bool {
        if self.scripted() {
            return false;
        }
        let slot = &self.config.r#loop;
        let inline = slot.config.as_ref().and_then(|c| c.get("model"));
        let price = match alternative.or(self.model.as_deref()) {
            Some(name) => self.models.get(name).and_then(|m| m.price.clone()),
            None => inline.and_then(|m| serde_json::from_value(m["price"].clone()).ok()),
        };
        price.is_none_or(|p| p.input != 0.0 || p.output != 0.0 || p.cached.unwrap_or_default() != 0.0)
    }

    /// One request with this project's limits, working in the project's folder.
    pub fn task(&self, goal: &str) -> Result<Task, String> {
        self.task_in(goal, &self.config.dir, &self.checks)
    }

    pub(crate) fn task_in(&self, goal: &str, workspace: &Path, checks: &[String]) -> Result<Task, String> {
        let priced = |name: &String| self.models[name].price.is_some();
        if let (Some(_), Some(name)) = (self.budget.usd, self.model.as_ref().filter(|n| !priced(n))) {
            let price = match self.models[name].of {
                None => format!("Give [models.{name}] a `price`"),
                Some(_) => "Pick another model".into(),
            };
            return Err(format!(
                "there is a money budget, but the price of `{name}` is not known, so it could not be kept. \
                 {price}, or take `usd` out of [budget] in {}",
                self.file.display()
            ));
        }
        let alone = !self.person;
        let grants = self.grants();
        Ok(Task {
            goal: goal.into(),
            workspace: workspace.into(),
            grants: grants.clone(),
            max_steps: self.budget.steps(),
            max_seconds: self.budget.seconds(),
            max_tokens: self.budget.tokens,
            max_usd: self.budget.usd,
            instructions: Some(self.tell(workspace, checks, alone.then_some(&grants))),
            checks: checks.iter().map(|c| check(c)).collect(),
            max_fixes: 2,
        })
    }

    /// `instructions`, and what the profile has to add.
    pub fn tell(&self, workspace: &Path, checks: &[String], alone: Option<&Vec<String>>) -> String {
        self.and_more(instructions(workspace, checks, alone))
    }

    pub fn and_more(&self, text: String) -> String {
        let hint = (!self.skills.is_empty()).then_some(skills::HINT);
        [Some(text.as_str()), hint, self.more.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("\n\n")
    }

    /// What runs without asking: `allow`, reading the skills there are, and those of their scripts that were agreed to.
    pub fn grants(&self) -> Vec<String> {
        let read = (!self.skills.is_empty()).then(|| skills::PLUGIN.to_string());
        self.allow.iter().cloned().chain(read).chain(self.skills.iter().flat_map(|u| u.allowed.clone())).collect()
    }

    /// The same setup for work in `folder`, a copy. The log and the snapshots stay where they are. Every other program
    /// starts in the copy, or it would look at the real files.
    pub fn inside(&self, folder: &Path) -> Project {
        let mut project = self.clone();
        let cfg = &mut project.config;
        cfg.about = crate::profiles::about(self);
        for slot in cfg.tool.iter_mut().chain([&mut cfg.r#loop, &mut cfg.policy]) {
            slot.dir = Some(folder.to_path_buf());
            // The program itself is the one the person knows, not what the model may have made of it in the copy.
            let real = |word: &str| {
                let there = cfg.dir.join(word);
                if there.is_file() { there.to_string_lossy().to_string() } else { word.to_string() }
            };
            slot.command = slot.command.take().map(|c| c.iter().map(|w| real(w)).collect());
            if let Some(list) = slot.config.as_mut().and_then(|c| c.get_mut("command")).and_then(Value::as_array_mut) {
                for word in list {
                    *word = word.as_str().map_or(Value::Null, |w| real(w).into());
                }
            }
        }
        project
    }
}

/// The programs that a command line names, seen from `dir`: `x.mjs`, `--import=x.mjs`, and `tools/x` for `tools/x.exe`. A log or
/// a database that is named there is none: it changes every day, and a question every day is one that nobody reads.
pub fn named_files<'a>(dir: &Path, words: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    const PROGRAMS: [&str; 31] = [
        "bat", "cjs", "cmd", "com", "cs", "cts", "dll", "exe", "fsx", "jar", "js", "jsx", "lua", "mjs", "mts", "node",
        "php", "pl", "ps1", "psm1", "py", "pyc", "pyw", "pyz", "rb", "sh", "ts", "tsx", "vbs", "wasm", "wsf",
    ];
    let ways = |word: &str| {
        let value = word.split_once('=').map(|(_, value)| value.to_string());
        [Some(word.to_string()), value, Some(format!("{word}.exe"))]
    };
    let there = |word: String| Some(dir.join(&word)).filter(|p| !word.is_empty() && p.is_file());
    let runs = |(n, path): &(usize, PathBuf)| {
        let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase());
        *n == 0 || kind.is_none_or(|kind| PROGRAMS.contains(&&*kind))
    };
    let named = words.enumerate().filter_map(|(n, word)| Some((n, ways(word).into_iter().flatten().find_map(there)?)));
    named.filter(runs).map(|(_, path)| path).collect()
}

/// A check is a command line. The `shell` plugin runs it, in the fence if there is one. `with internet: npm test` needs
/// more.
pub fn check(text: &str) -> Check {
    let args = match fence::of_check(text) {
        ("", command) => json!({"command": command}),
        (needs, command) => json!({"command": command, "needs": needs}),
    };
    Check { name: text.into(), tool: "shell".into(), args }
}

/// What every request tells the model, with today's facts. `alone`: nobody is here to ask, and this was allowed beforehand.
pub fn instructions(workspace: &Path, checks: &[String], alone: Option<&Vec<String>>) -> String {
    let folder = workspace.canonicalize().unwrap_or_else(|_| workspace.to_path_buf());
    let mut text = format!(
        "{}\nThe folder is {}. The computer runs Windows; shell commands go to cmd.exe. Today is {}.",
        crate::INSTRUCTIONS,
        folder.to_string_lossy().trim_start_matches(r"\\?\"),
        day_here(harewire_core::run::now_ms())
    );
    if let Some(grants) = alone {
        text += &format!(
            "\nNobody is here to answer questions or to allow calls. Allowed beforehand: {}. Other calls are most likely \
             refused, so plan without them.",
            if grants.is_empty() { "nothing".into() } else { grants.join(", ") }
        );
    }
    if !checks.is_empty() {
        let list: Vec<_> = checks.iter().map(|c| format!("  {c}")).collect();
        text += &format!(
            "\nWhen you say you are done, these commands are run, and all must succeed. You will hear if they do not:\n{}",
            list.join("\n")
        );
    }
    text
}

/// (year, month, day) in UTC for a Unix time in days.
pub fn date(days: u64) -> (u64, u64, u64) {
    // Counting years from March puts the leap day last.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let m = (5 * doy + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (yoe + era * 400 + (month <= 2) as u64, month, doy - (153 * m + 2) / 5 + 1)
}

/// The day that it is where the person is, at this Unix time.
pub fn day_here(ms: u64) -> String {
    let (year, month, day) = date(ms / 86_400_000);
    let (hour, minute) = (ms / 3_600_000 % 24, ms / 60_000 % 60);
    let utc = SYSTEMTIME {
        wYear: year as u16,
        wMonth: month as u16,
        wDay: day as u16,
        wHour: hour as u16,
        wMinute: minute as u16,
        ..Default::default()
    };
    let mut here = utc;
    // If that fails, `here` is still the day in UTC.
    unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut here) };
    format!("{}-{:02}-{:02}", here.wYear, here.wMonth, here.wDay)
}

/// A task in a file of its own: `harewire run task.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskFile {
    goal: String,
    workspace: PathBuf,
    #[serde(default)]
    grants: Vec<String>,
    max_steps: u32,
    max_seconds: u64,
    max_tokens: Option<u64>,
    max_usd: Option<f64>,
    #[serde(default)]
    checks: Vec<String>,
    #[serde(default = "two")]
    max_fixes: u32,
}
fn two() -> u32 {
    2
}

pub fn load_task(path: &Path) -> Result<Task, String> {
    load_task_with(path, vec![], &[])
}

/// Include the extra grants and checks before describing the task.
pub fn load_task_with(path: &Path, grants: Vec<String>, checks: &[String]) -> Result<Task, String> {
    let (mut t, full): (TaskFile, _) = read(path)?;
    t.grants.extend(grants);
    t.checks.extend_from_slice(checks);
    let workspace = full.parent().unwrap_or(Path::new(".")).join(t.workspace);
    Ok(Task {
        goal: t.goal,
        instructions: Some(instructions(&workspace, &t.checks, Some(&t.grants))),
        workspace,
        grants: t.grants,
        max_steps: t.max_steps,
        max_seconds: t.max_seconds,
        max_tokens: t.max_tokens,
        max_usd: t.max_usd,
        checks: t.checks.iter().map(|c| check(c)).collect(),
        max_fixes: t.max_fixes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        for (days, want) in
            [(0, (1970, 1, 1)), (11_016, (2000, 2, 29)), (20_809, (2026, 12, 22)), (20_819, (2027, 1, 1))]
        {
            assert_eq!(date(days), want);
        }
    }
}
