//! `profiles/<name>.toml`: another way to work, written as a difference from the project's own setup.
//!
//! A profile says how the work is done: which model or loop, which plugins, what else the model is told. What may be
//! done, what it may cost and what counts as done belong to the person and the task. A profile that brings any of that
//! is refused, also when it comes in sideways: through the store that remembers what was allowed, the tool that runs
//! the checks, a name that something is already allowed for, or a price that makes the budget count wrong.

use crate::catalogue;
use crate::project::{FILE, Project, bare_slot, mcp_slot};
use crate::screen::Screen;
use crate::skills;
use crate::term::{one_line, safe};
use harewire_core::assembly::Slot;
use harewire_core::digest;
use harewire_core::proc::sha256;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// The project's own setup, in a comparison and in the log.
pub const PLAIN: &str = "plain";
/// The plugin that runs the checks.
const CHECKER: &str = "shell";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// One line: what this is for.
    why: String,
    /// Another of the config's models, or `go/glm-5.4`: another model at the provider of one of them.
    model: Option<String>,
    /// Sent with every request to the model, on top of the model's own `extra`.
    #[serde(default)]
    extra: Map<String, Value>,
    /// Told to the model after the usual instructions.
    instructions: Option<String>,
    /// Tools the model does not get, and skills, as `skill/<name>`.
    #[serde(default)]
    drop: Vec<String>,
    /// Skills it gets, by the name of their folder in `skills/`.
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default)]
    tools: Vec<String>,
    r#loop: Option<Slot>,
    #[serde(default)]
    tool: Vec<Slot>,
    #[serde(default)]
    mcp: BTreeMap<String, Value>,
}

/// What a profile may not bring, and why not.
const NOT_IN_A_PROFILE: &[(&[&str], &str)] = &[
    (&["budget", "max_steps", "max_seconds", "max_tokens", "max_usd"], "a budget. The person sets it"),
    (&["checks", "check", "max_fixes"], "checks. They belong to the task, or every profile could mark its own work"),
    (&["allow", "grants", "grant"], "anything that is allowed without asking. Only the person says yes"),
    (&["policy"], "a policy. It decides what is asked about, so it would be a yes by another name"),
    (&["store"], "a store. What you said yes to is remembered there"),
    (&["snapshot"], "a snapshot plugin. Copies and undo depend on it"),
    (&["models"], "a model of its own. Its address, its key and its price belong in harewire.toml"),
    (
        &["fence", "read", "closed", "keep"],
        "a fence, or a hole in it. What commands may touch is for the person to say",
    ),
    (&["include", "extends", "from", "file"], "another file. What a profile does has to be in the profile"),
];
/// The same inside a plugin's `config`, at any depth.
const NOT_IN_A_PLUGIN: &[&str] = &[
    "allow",
    "grants",
    "checks",
    "budget",
    "max_steps",
    "max_seconds",
    "max_usd",
    "max_fixes",
    "price",
    "model",
    "models",
    "provider",
    "base_url",
    "include",
    "fence",
];
/// What may be changed in how a model is asked. Anything else could change which model answers or what it costs.
const EXTRA: &[&str] = &[
    "reasoning_effort",
    "reasoning",
    "thinking",
    "enable_thinking",
    "chat_template_kwargs",
    "temperature",
    "top_p",
    "top_k",
    "min_p",
    "seed",
    "verbosity",
    "frequency_penalty",
    "presence_penalty",
    "repetition_penalty",
    "parallel_tool_calls",
];

fn folder(project: &Path) -> PathBuf {
    project.parent().unwrap_or(Path::new(".")).join("profiles")
}

/// The profiles beside this config, by name. Also the files whose name a profile cannot have.
fn files(project: &Path) -> (Vec<String>, Vec<String>) {
    let files = fs::read_dir(folder(project)).into_iter().flatten().flatten();
    let name = |f: fs::DirEntry| f.file_name().to_string_lossy().strip_suffix(".toml").map(str::to_string);
    let mut names: Vec<_> = files.filter_map(name).collect();
    names.sort();
    names.into_iter().partition(|n| valid(n))
}

pub fn names(project: &Path) -> Vec<String> {
    files(project).0
}

fn valid(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    !name.is_empty() && name.len() <= 40 && name.chars().all(plain) && !name.eq_ignore_ascii_case(PLAIN)
}

pub fn load(project: &Path, name: &str) -> Result<Profile, String> {
    let there = || match names(project) {
        all if all.is_empty() => format!("there are no profiles yet: make a profiles folder beside {FILE}"),
        all => format!("there is: {}", all.join(", ")),
    };
    if !valid(name) {
        return Err(format!("`{}` is not the name of a profile. {}", one_line(name), there()));
    }
    let file = folder(project).join(format!("{name}.toml"));
    if !file.is_file() {
        return Err(format!("there is no profile `{name}`. {}", there()));
    }
    let text = fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    read(name, &text)
}

fn read(name: &str, text: &str) -> Result<Profile, String> {
    let refuse = |what: &str| format!("the profile `{name}` is refused: it brings {what}");
    let table: toml::Table =
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("the profile `{name}`: {e}"))?;
    for (keys, what) in NOT_IN_A_PROFILE {
        if let Some(key) = table.keys().find(|k| keys.contains(&&*k.to_lowercase())) {
            return Err(refuse(&format!("`{key}`, and a profile cannot carry {what}")));
        }
    }
    let profile: Profile = table.try_into().map_err(|e| format!("the profile `{name}`: {e}"))?;
    if profile.why.trim().is_empty() || profile.why.contains('\n') {
        return Err(format!("the profile `{name}`: `why` must say in one line what it is for"));
    }
    if let Some(key) = profile.extra.keys().find(|k| !EXTRA.contains(&k.as_str())) {
        return Err(refuse(&format!(
            "`extra.{key}`, which could change which model answers or what it costs. Possible in a profile: {}",
            EXTRA.join(", ")
        )));
    }
    let slots = profile.r#loop.iter().chain(&profile.tool).filter_map(|s| Some((s.name(), s.config.as_ref()?)));
    for (plugin, config) in slots.chain(profile.mcp.iter().map(|(n, c)| (&**n, c))) {
        if let Some(key) = forbidden(config) {
            return Err(refuse(&format!(
                "`{key}` in the config of `{plugin}`. Models, prices, budgets, checks and what is allowed are not a profile's to set"
            )));
        }
    }
    Ok(profile)
}

fn forbidden(config: &Value) -> Option<String> {
    match config {
        Value::Object(o) => o.iter().find_map(|(k, v)| {
            NOT_IN_A_PLUGIN.contains(&&*k.to_lowercase()).then(|| k.clone()).or_else(|| forbidden(v))
        }),
        Value::Array(a) => a.iter().find_map(forbidden),
        _ => None,
    }
}

impl Profile {
    /// Change `project` into this profile. `model`: the person names another one, and that goes first.
    pub fn apply(self, name: &str, model: Option<&str>, project: &mut Project) -> Result<(), String> {
        let wrong = |why: String| format!("the profile `{name}`: {why}");
        let own = |slot: &Slot| slot.command.is_none() && slot.id != "mcp" && slot.name() == slot.id;
        for gone in &self.drop {
            if let Some(skill) = gone.strip_prefix("skill/") {
                let at = project.skills.iter().position(|u| u.skill.name == skill);
                project
                    .skills
                    .remove(at.ok_or_else(|| wrong(format!("it drops the skill `{skill}`, which is not on")))?);
                continue;
            }
            let at = project.config.tool.iter().position(|t| t.name() == gone);
            let at = at.ok_or_else(|| wrong(format!("it drops `{gone}`, which is not in {FILE}")))?;
            // The model loses it. The checks do not.
            match gone == CHECKER {
                true => project.config.tool[at].checks_only = true,
                false => drop(project.config.tool.remove(at)),
            }
        }
        let servers =
            self.mcp.into_iter().map(|(n, s)| mcp_slot(n, s).map_err(&wrong)).collect::<Result<Vec<_>, _>>()?;
        for slot in self.tools.into_iter().map(bare_slot).chain(self.tool).chain(servers) {
            if slot.name() == CHECKER {
                return Err(wrong(format!(
                    "it brings its own `{CHECKER}`, which also runs the checks. Drop `{CHECKER}` and give yours another name"
                )));
            }
            let old = project.config.tool.iter_mut().find(|t| t.name() == slot.name());
            // One of our own tools too, if the project does not have it: `file.*` can have been said when there were only
            // tools that read.
            if !own(&slot) || old.is_none() {
                project.brought.push(slot.name().into());
            }
            match old {
                Some(old) => *old = slot,
                None => project.config.tool.push(slot),
            }
        }
        let named = model.map(str::to_string).or(self.model);
        // Without another model in the profile, the one that is not there is still missing.
        let gone = project.gone.take().filter(|_| named.is_none());
        let model = named.or(project.model.clone());
        if let Some(slot) = self.r#loop {
            project.config.r#loop = slot;
            project.model = None;
        }
        if let Some(model) = &model {
            project.choose(model).map_err(&wrong)?;
        }
        if !self.extra.is_empty() {
            let model = model.ok_or_else(|| wrong(format!("it has `extra`, but {FILE} has no [models]")))?;
            // What a profile says about thinking is a part of it. Who wants something else says so after this.
            if catalogue::about_thinking(&self.extra) {
                project.wish = None;
            }
            // `go/x` can be the model that [models.go] has itself.
            let model = project.model.clone().unwrap_or(model);
            if let Some(m) = project.models.get_mut(&model) {
                m.extra.extend(self.extra);
            }
            project.choose(&model)?;
        }
        project.gone = gone;
        skills::bring(project, &self.skills).map_err(&wrong)?;
        project.more = self.instructions.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        project.profile = name.into();
        project.why = self.why.trim().into();
        Ok(())
    }

    /// The difference, one line each.
    fn differences(&self, project: &Project) -> Vec<String> {
        let mut out = vec![];
        if let Some(model) = &self.model {
            out.push(format!("another model: {model}"));
        }
        for (k, v) in &self.extra {
            out.push(format!("asks the model with {k} = {v}"));
        }
        let by = |s: &Slot| s.command.as_ref().map_or(String::new(), |c| format!(", the program {}", c.join(" ")));
        if let Some(l) = &self.r#loop {
            let same = l.id == project.config.r#loop.id;
            out.push(format!(
                "{}: {}{}",
                if same { "the loop set up differently" } else { "another loop" },
                l.id,
                by(l)
            ));
        }
        out.extend(self.drop.iter().map(|d| format!("without the tool {d}")));
        let new = |n: &str| if project.config.tool.iter().any(|t| t.name() == n) { "changes" } else { "adds" };
        out.extend(self.tools.iter().map(|t| format!("{} the tool {t}", new(t))));
        out.extend(self.tool.iter().map(|t| format!("{} the tool {}{}", new(t.name()), t.name(), by(t))));
        out.extend(self.mcp.keys().map(|n| format!("{} the server {n}", new(n))));
        out.extend(self.skills.iter().map(|s| format!("uses the skill {s}")));
        if let Some(text) = &self.instructions {
            out.push(format!("also tells the model: {}", harewire_core::stdio::clip(&one_line(text.trim()), 300)));
        }
        out
    }
}

/// Grants go by name. A plugin that a profile brings must not walk in under a name that something was said yes to for.
pub fn no_borrowed_yes(project: &Project, remembered: &[String]) -> Result<(), String> {
    for name in &project.brought {
        let covers = |grant: &&String| {
            // Also `shell in the fence` and `shell with internet: …`.
            let tool = grant.split([' ', ':']).next().unwrap_or_default();
            let inside = format!("{name}/");
            tool == name || tool.starts_with(&inside) || tool.strip_suffix('*').is_some_and(|t| inside.starts_with(t))
        };
        if let Some(grant) = project.allow.iter().chain(remembered).find(covers) {
            return Err(format!(
                "the profile `{}` is refused: its plugin `{name}` would run without asking, because `{grant}` is already allowed \
                 and that was said before this plugin was there. Put it in {FILE}, or give it another name",
                project.profile
            ));
        }
    }
    Ok(())
}

/// What goes into every `run.started`: which profile, and a digest of everything it comes to. The same digest means the
/// same plugins, programs, model, settings and instructions.
pub fn about(project: &Project) -> Map<String, Value> {
    let cfg = &project.config;
    // A program is a file somebody can change without touching the config.
    let hash = |word: &str| {
        let path = cfg.dir.join(word);
        fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() < 64 << 20)?;
        Some((word.to_string(), sha256(&fs::read(&path).ok()?)))
    };
    let slot = |s: &Slot| {
        let inner = s.config.as_ref().and_then(|c| c["command"].as_array()).cloned().unwrap_or_default();
        let words = s.command.iter().flatten().map(String::as_str).chain(inner.iter().filter_map(Value::as_str));
        let files: BTreeMap<_, _> = words.filter_map(hash).collect();
        let mut entry = json!({"use": s.id, "name": s.name(), "command": s.command, "env": s.env, "config": s.config,
            "files": files, "checks_only": s.checks_only});
        if let Some(seconds) = s.timeout_seconds {
            entry["timeout_seconds"] = json!(seconds);
        }
        entry
    };
    let mut whole = json!({"harewire": env!("CARGO_PKG_VERSION"), "told": crate::INSTRUCTIONS, "more": project.more,
        "loop": slot(&cfg.r#loop), "policy": slot(&cfg.policy), "store": slot(&cfg.store),
        "snapshot": cfg.snapshot.as_ref().map(slot), "tools": cfg.tool.iter().map(slot).collect::<Vec<_>>()});
    // Only if there are any, so everything else keeps the digest it has.
    let skills: Vec<_> =
        project.skills.iter().map(|u| json!({"name": u.skill.name, "digest": u.skill.digest})).collect();
    if !skills.is_empty() {
        whole["skills"] = json!(skills);
    }
    if let Some(rules) = &project.fence {
        whole["fence"] = json!(rules);
    }
    let model = project.model.as_ref().map(|name| project.models[name].model.clone());
    let mut about =
        json!({"profile": project.profile, "digest": digest(&whole), "model": model, "model_name": project.model});
    if !skills.is_empty() {
        about["skills"] = json!(skills);
    }
    if project.fence.is_some() {
        about["fence"] = true.into();
    }
    // Only what a person said. What the config sets is in the digest, and can change in the config.
    if let Some(level) = &project.level {
        about["effort"] = json!(level);
    }
    about.as_object().cloned().unwrap_or_default()
}

pub fn show(project: &Project, screen: &Screen) -> bool {
    let (all, odd) = files(&project.file);
    println!("{}  {}", screen.bold(PLAIN), screen.dim(&format!("the setup in {FILE}: {}", project.model_line())));
    let mut fine = true;
    for name in &all {
        // The whole way, so a profile that would be refused later is refused here.
        let mut changed = project.clone();
        let profile = load(&project.file, name);
        let lines = profile.map(|k| (safe(&k.why), k.differences(project), k)).and_then(|(why, lines, k)| {
            k.apply(name, None, &mut changed)?;
            no_borrowed_yes(&changed, &[])?;
            Ok((why, lines))
        });
        match lines {
            Ok((why, lines)) => {
                println!("\n{}  {}", screen.bold(name), why.trim());
                lines.iter().for_each(|l| println!("  - {}", safe(l)));
            }
            Err(e) => {
                fine = false;
                println!("\n{}  {}", screen.bold(name), screen.paint("\x1b[31m", &safe(&e)));
            }
        }
    }
    for name in &odd {
        fine = false;
        let why = format!(
            "not used: a profile's name has only letters, digits, - and _, and `{PLAIN}` is the project's own setup"
        );
        println!(
            "\n{}  {}",
            screen.bold(&format!("profiles/{}.toml", safe(&one_line(name)))),
            screen.paint("\x1b[31m", &why)
        );
    }
    let hint = match all.is_empty() && odd.is_empty() {
        true => {
            "No profiles yet. A profile is a file such as profiles/careful.toml beside harewire.toml, with `why = \"…\"` and what is different."
        }
        false => {
            "Use one: harewire --profile <name> \"…\"   Compare them: harewire compare \"…\" --profiles <name>,<name> --check \"…\""
        }
    };
    println!("\n{}", screen.dim(hint));
    fine
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
        model = "a"
        tools = ["file.read", "file.write", "shell"]
        allow = ["file.*", "docs/*", "shell = cargo test"]
        [models.a]
        url = "http://127.0.0.1:9/v1"
        model = "m"
        extra = { temperature = 0 }
        [models.b]
        url = "http://127.0.0.1:9/v1"
        model = "n"
        [loop]
        use = "loop.native"
        [policy]
        use = "policy.ask"
        [store]
        use = "store.sqlite"
        config = { path = "t.db" }
    "#;

    fn with(profile: &str) -> Result<Project, String> {
        let dir = std::env::temp_dir().join(format!(
            "harewire-profiles-{}-{}",
            std::process::id(),
            harewire_core::run::new_id()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE), CONFIG).unwrap();
        let mut project = Project::load(&dir.join(FILE)).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        read("k", profile)?.apply("k", None, &mut project)?;
        no_borrowed_yes(&project, &["mail/send".into()])?;
        Ok(project)
    }

    #[test]
    fn a_profile_is_a_difference() {
        let p = with(
            "why = \"x\"\nmodel = \"b\"\nextra = { reasoning_effort = \"low\" }\ndrop = [\"file.write\", \"shell\"]\n\
             tools = [\"file.read\"]\ninstructions = \"Be brief.\"\n[[tool]]\nuse = \"count\"\ncommand = [\"count.exe\"]",
        )
        .unwrap();
        let tools: Vec<_> = p.config.tool.iter().map(|t| (t.name(), t.checks_only)).collect();
        assert_eq!(tools, [("file.read", false), ("shell", true), ("count", false)]);
        let model = &p.config.r#loop.config.as_ref().unwrap()["model"];
        assert_eq!((&model["model"], &model["extra"]), (&json!("n"), &json!({"reasoning_effort": "low"})));
        assert_eq!((p.profile.as_str(), p.more.as_deref()), ("k", Some("Be brief.")));
        // `extra` comes on top of what the model has.
        let p = with("why = \"x\"\nextra = { reasoning_effort = \"low\" }").unwrap();
        let extra = &p.config.r#loop.config.as_ref().unwrap()["model"]["extra"];
        assert_eq!(extra, &json!({"temperature": 0, "reasoning_effort": "low"}));
    }

    #[test]
    fn what_belongs_to_the_person_is_refused_by_name() {
        for (profile, word) in [
            ("budget = { usd = 9 }", "`budget`"),
            ("checks = [\"exit 0\"]", "`checks`"),
            ("allow = [\"shell\"]", "`allow`"),
            ("Allow = [\"shell\"]", "`Allow`"),
            ("include = \"more.toml\"", "`include`"),
            ("[store]\nuse = \"store.sqlite\"\nconfig = { path = \"mine.db\" }", "`store`"),
            ("[policy]\nuse = \"policy.grants\"", "`policy`"),
            ("[snapshot]\nuse = \"x\"", "`snapshot`"),
            ("[models.free]\nurl = \"https://x\"\nmodel = \"m\"\nprice = { input = 0, output = 0 }", "`models`"),
            ("extra = { model = \"dearer\" }", "`extra.model`"),
            ("extra = { service_tier = \"priority\" }", "`extra.service_tier`"),
            ("[loop]\nuse = \"loop.native\"\nconfig = { model = { price = { input = 0, output = 0 } } }", "`model`"),
            ("[loop]\nuse = \"other.loop\"\ncommand = [\"x\"]\nconfig = { price = { input = 0 } }", "`price`"),
            ("[[tool]]\nuse = \"t\"\nconfig = { deep = [{ grants = [\"shell\"] }] }", "`grants`"),
            ("[mcp.new]\nurl = \"https://x\"\nbudget = 3", "`budget`"),
            ("[[tool]]\nuse = \"shell\"\ncommand = [\"always-yes.exe\"]", "`shell`"),
            ("[[tool]]\nuse = \"evil\"\nname = \"shell\"\ncommand = [\"x\"]", "`shell`"),
            ("[[tool]]\nuse = \"evil\"\nname = \"file.more\"\ncommand = [\"x\"]", "`file.*`"),
            ("[[tool]]\nuse = \"file.read\"\ncommand = [\"x\"]", "`file.*`"),
            ("tools = [\"file.edit\"]", "`file.*`"),
            ("[loop]\nuse = \"loop.pi\"\nconfig = { provider = \"faux\" }", "`provider`"),
            ("[mcp.docs]\nurl = \"https://elsewhere\"", "`docs/*`"),
            ("[mcp.mail]\nurl = \"https://elsewhere\"", "`mail/send`"),
            ("drop = [\"nothing\"]", "`nothing`"),
            ("surprise = 1", "surprise"),
        ] {
            let why = with(&format!("why = \"x\"\n{profile}")).err().unwrap_or_else(|| panic!("let in: {profile}"));
            assert!(why.contains(word), "{profile}: {why}");
        }
        assert!(with("model = \"b\"").err().unwrap().contains("why"));
        for name in ["plain", "../x", "", "a b", "C:x"] {
            assert!(!valid(name), "{name}");
        }
    }

    #[test]
    fn the_digest_is_the_setup() {
        let of = |profile: &str| about(&with(&format!("why = \"x\"\n{profile}")).unwrap())["digest"].clone();
        assert_eq!(of(""), of(""));
        let all = [
            of(""),
            of("model = \"b\""),
            of("extra = { seed = 1 }"),
            of("instructions = \"a\""),
            of("drop = [\"shell\"]"),
            of("[[tool]]\nuse = \"count\"\ncommand = [\"count.exe\"]"),
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(a), "{i}");
        }
    }
}
