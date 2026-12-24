//! `harewire init`, `harewire doctor` and `harewire key`: getting to a first answer, and finding out why not.

use crate::http::Url;
use crate::plugins::registry;
use crate::project::{FILE, Project, find};
use crate::screen::{Screen, money, seconds};
use crate::{fence, keys, term, trust};
use harewire_core::assembly::{PluginSet, Slot, compose};
use harewire_core::contract::Event;
use harewire_core::proc::Cancel;
use harewire_core::run::{Outcome, Status, start};
use harewire_core::stdio::scrub;
use serde_json::json;
use std::{fs, path::Path, time::Instant};

pub struct Plan {
    pub name: &'static str,
    pub title: &'static str,
    pub key: Option<&'static str>,
    pub get_key: &'static str,
    pub toml: &'static str,
}

/// Prices and addresses from the providers' own pages, 2026-12-22. By these addresses `crate::catalogue` knows what else each
/// provider has.
pub const PLANS: &[Plan] = &[
    Plan {
        name: "go",
        title: "OpenCode Go, DeepSeek V4.1 Flash",
        key: Some("OPENCODE_GO_API_KEY"),
        get_key: "https://opencode.ai/console",
        toml: r#"[models.go]                    # OpenCode Go
url = "https://opencode.ai/inference/go/openai/v1"
model = "deepseek-v4.1-flash"          # what else it has, such as go/glm-5.4: harewire models
key_env = "OPENCODE_GO_API_KEY"        # the NAME of the key, never the key itself
session_header = "x-opencode-session"
context = 200_000              # it takes 1M; less keeps it quick and cheap
max_output = 32_000
# extra = { reasoning_effort = "low" }   # thinks less: a little quicker. For one time: --effort low
# US dollars per million tokens, list price of 2026-12-22. Twice as much in the peak hours, Monday to Friday.
price = { input = 0.15, cached = 0.003, output = 0.60, peak = { times = 2, utc_hours = [[1, 4], [6, 10]] } }
"#,
    },
    Plan {
        name: "commandcode",
        title: "CommandCode, DeepSeek V4.1 Flash Fast",
        key: Some("COMMANDCODE_API_KEY"),
        get_key: "https://commandcode.ai/settings/keys",
        toml: r#"[models.commandcode]           # CommandCode
url = "https://api.commandcode.ai/provider/v1"
model = "deepseek/deepseek-v4.1-flash-fast"
key_env = "COMMANDCODE_API_KEY"
session_header = "CommandCode-Session-Id"
context = 200_000
max_output = 32_000
# extra = { reasoning_effort = "low" }   # thinks less: a little quicker. For one time: --effort low
price = { input = 0.16, cached = 0.016, output = 0.58, peak = { times = 2, utc_hours = [[1, 4], [6, 10]] } }
"#,
    },
    Plan {
        name: "local",
        title: "a model on this PC (Ollama, LM Studio, llama.cpp)",
        key: None,
        get_key: "",
        toml: r#"[models.local]                 # a server on this PC
url = "http://127.0.0.1:11434/v1"      # Ollama. LM Studio: port 1234, llama.cpp: 8080
model = "qwen3"
context = 32_000
price = { input = 0, output = 0 }
"#,
    },
];

/// The lines about the fence: on, unless this Windows or this folder cannot have it.
fn fence_text(cannot: Option<&str>, dir: &Path) -> String {
    let env: Vec<_> = [".env", ".env.local"].into_iter().filter(|f| dir.join(f).is_file()).collect();
    let closed = match env.is_empty() {
        true => "# closed = [\".env\"]             # what they may not even read here".into(),
        false => format!(
            "closed = {env:?}{:width$}# what they may not even read here",
            "",
            width = 23usize.saturating_sub(9 * env.len())
        ),
    };
    match cannot {
        None => format!(
            "# Commands run in a fence: they can use this folder, read installed programs, and nothing else. No network.\n\
             # What a command needs besides is asked about. Only the internet can be remembered, for exactly that command.\n\
             fence = true\n\
             # read = [\"C:/data\"]           # more folders that they may read\n\
             {closed}"
        ),
        Some(why) => format!(
            "# Commands run without a fence, so they can do whatever you can: {}.\n# fence = true",
            term::one_line(why)
        ),
    }
}

fn config_text(plan: &str, fence: &str) -> String {
    let models: Vec<_> = PLANS.iter().map(|p| p.toml).collect();
    format!(
        r#"# Harewire: the plugins this folder uses. Every line is yours to change; `harewire doctor` checks it.

model = "{plan}"                   # one of the [models] below

tools = ["file.read", "file.list", "file.search", "file.edit", "file.write", "shell"]

# What runs without asking. Everything else is asked about: once, this session, this project or no.
# Examples: "file.*"   "shell = cargo test"   "docs/*"   "shell: cargo *"
# The last one is wide: programs like cargo, git, npm and python can be told to run anything.
# With the fence there is one more: "shell in the fence", any command that stays in it.
allow = ["file.read", "file.list", "file.search"]

{fence}

# Commands that must succeed before the work counts as done, for example ["cargo test"]. In a chat they run when you type /check.
# They run in the fence too. One that needs more says so: "with internet: npm test"
checks = []

[budget]                       # the most one request may use
steps = 60
minutes = 20
tokens = 3_000_000
usd = 0.50

# ---- plugins: swap one by changing its `use` ----

[loop]
use = "loop.native"

[policy]
use = "policy.ask"             # or policy.grants (never asks), policy.readonly (never changes anything)

[store]
use = "store.sqlite"
config = {{ path = ".harewire/runs.db" }}

[snapshot]                     # remembers files, for `harewire undo`
use = "snapshot.local"
config = {{ path = ".harewire/files.db" }}

# MCP servers. What they offer is called `name/tool`, and `name/*` in `allow` covers all of it.
# [mcp.docs]
# command = ["some-server.exe", "--option"]      # a program to start
# url = "https://example.com/mcp"                # or an address
# headers = {{ Authorization = "Bearer ${{DOCS_KEY}}" }}
# env = ["DOCS_KEY"]                             # keys it gets, by name

# ---- models ----

{}"#,
        models.join("\n")
    )
}

/// Our own folder. It keeps itself out of git.
fn make_home(dir: &Path) -> Result<(), String> {
    let home = dir.join(".harewire");
    let make = || {
        fs::create_dir_all(&home)?;
        if home.join(".gitignore").exists() { Ok(()) } else { fs::write(home.join(".gitignore"), "*\n") }
    };
    make().map_err(|e| format!("cannot write in {}: {e}", home.display()))
}

pub fn init(plan: Option<&str>, screen: &mut Screen) -> Result<bool, String> {
    let dir = std::env::current_dir().map_err(|e| format!("cannot see the current folder: {e}"))?;
    if dir.join(FILE).exists() {
        println!("There is already a {FILE} here. Nothing was changed.\nCheck it with: harewire doctor");
        return Ok(true);
    }
    let ready = |p: &Plan| p.key.is_none_or(keys::has);
    let known: Vec<_> = PLANS.iter().map(|p| p.name).collect();
    let person = term::someone_is_here();
    let plan = match plan {
        Some(name) => PLANS
            .iter()
            .find(|p| p.name == name)
            .ok_or(format!("there is no plan `{name}`. There is: {}", known.join(", ")))?,
        None => {
            // The first with a key. A local model is only a guess, so it comes last.
            let best = PLANS.iter().position(|p| p.key.is_some_and(keys::has)).unwrap_or(0);
            if person {
                println!("\nWhich model should work in {}?\n", screen.bold(&dir.display().to_string()));
                for (i, p) in PLANS.iter().enumerate() {
                    let state = match p.key {
                        None => "",
                        Some(_) if ready(p) => "  key found",
                        Some(_) => "  no key yet",
                    };
                    println!("  {}  {}{}", screen.bold(&(i + 1).to_string()), p.title, screen.dim(state));
                }
                let answer =
                    term::line(&format!("\nPick 1 to {} [{}]: ", PLANS.len(), best + 1)).ok_or("nothing was set up")?;
                let pick = if answer.is_empty() { best + 1 } else { answer.parse().unwrap_or(0) };
                PLANS
                    .get(pick.wrapping_sub(1))
                    .ok_or_else(|| format!("`{answer}` is not one of them. Nothing was set up"))?
            } else {
                &PLANS[best]
            }
        }
    };
    if let Some(name) = plan.key.filter(|_| !ready(plan)) {
        if person {
            println!("\nThis plan needs a key. You get one at {}", plan.get_key);
            store_key(name)?;
        } else {
            println!("The key {name} is not set yet. Store it with: harewire key {name}");
        }
    }
    make_home(&dir)?;
    let cannot = fence::no_place(&dir).or_else(|| fence::try_it().err());
    let text = config_text(plan.name, &fence_text(cannot.as_deref(), &dir));
    fs::write(dir.join(FILE), text).map_err(|e| format!("cannot write {FILE}: {e}"))?;
    println!("\nWrote {}    the model, the plugins and the limits. Yours to edit.", screen.bold(FILE));
    println!("Wrote {}        history and undo. Keeps itself out of git.", screen.bold(".harewire"));
    match cannot {
        None => println!("Commands run in a fence: they can use this folder and nothing else, unless you say so."),
        Some(why) => println!("Commands run WITHOUT a fence, so what you say yes to can do whatever you can: {why}."),
    }

    let project = Project::load(&dir.join(FILE))?;
    trust::remember(None, &project)?;
    if !ready(plan) {
        return Ok(true);
    }
    println!("Asking {} for a first word …", project.model_line());
    match first_word(project) {
        Ok((o, took)) => {
            println!("It answers. {}", screen.dim(&format!("{} · {}", seconds(took), money(o.spent.cost()))));
            println!("\nTry:  {}", screen.bold("harewire \"write a haiku about hares in hares.txt\""));
            println!("  or  {}  to talk", screen.bold("harewire"));
            Ok(true)
        }
        Err(why) => {
            println!(
                "\nThe files are in place, but the model does not answer yet: {why}\nFix that and run: harewire doctor"
            );
            Ok(false)
        }
    }
}

/// Ask for a key without showing it, and keep it.
pub fn store_key(name: &str) -> Result<(), String> {
    if !keys::valid_name(name) {
        // Do not repeat it: it may be a key pasted in the wrong place.
        return Err("that is not a name for a key. Use the name from `key_env`, such as OPENCODE_GO_API_KEY".into());
    }
    if !term::someone_is_here() {
        return Err(format!(
            "`harewire key {name}` asks for the key, so it needs a terminal. Or set the environment variable {name}"
        ));
    }
    let key = term::hidden(&format!("Paste {name} (it is not shown): ")).unwrap_or_default();
    if key.is_empty() {
        return Err("no key was given, so nothing was stored".into());
    }
    keys::store(name, &key)?;
    println!("Stored in the Windows Credential Manager for your user. Remove it with: harewire key {name} --forget");
    if std::env::var(name).is_ok_and(|v| !v.trim().is_empty()) {
        println!("Note: the environment variable {name} is also set, and it goes first.");
    }
    Ok(())
}

/// One tiny request with nothing but the loop: no log, no tools that do anything.
fn first_word(mut project: Project) -> Result<(Outcome, f64), String> {
    let keep = |id: &str| Slot { id: id.into(), ..Default::default() };
    project.config.store = keep("store.memory");
    project.config.policy = keep("policy.readonly");
    project.config.snapshot = None;
    project.config.tool = vec![keep("file.list")];
    (project.checks, project.allow) = (vec![], vec![]);
    let mut plugins = build(&project)?;
    let mut task = project.task("Answer with the single word: ready")?;
    (task.max_steps, task.max_seconds) = (2, 90);
    task.instructions = Some("Answer in one word. Do not use tools.".into());
    let began = Instant::now();
    let o = start(&mut plugins, task, Cancel::default(), &mut |_: &Event| {})?;
    match o.status {
        Status::Done => Ok((o, began.elapsed().as_secs_f64())),
        _ => Err(o.text),
    }
}

pub fn build(project: &Project) -> Result<PluginSet, String> {
    if let Some(why) = &project.gone {
        return Err(why.clone());
    }
    trust::programs_as_agreed(project)?;
    let mut config = project.config.clone();
    if config.about.is_empty() {
        config.about = crate::profiles::about(project);
    }
    if !project.skills.is_empty() {
        crate::skills::no_open_door(project)?;
        config.tool.push(crate::skills::slot(&project.skills, project.inside_only.as_deref()));
    }
    // Last, so nothing that a profile brought can say otherwise.
    if let Some(rules) = &project.rules() {
        for slot in config.tool.iter_mut().filter(|t| t.id == "shell" || t.id == crate::skills::PLUGIN) {
            slot.config.get_or_insert_with(|| json!({}))["fence"] = json!(rules);
        }
        for slot in config.tool.iter_mut().filter(|t| t.id.starts_with("file.") && !rules.closed.is_empty()) {
            slot.config = Some(json!({"closed": rules.closed}));
        }
    }
    let mut plugins = compose(&config, &registry()).map_err(|problems| {
        let mut text = format!("the plugins in this config do not fit together:\n  - {}", problems.join("\n  - "));
        let key = problems.iter().find_map(|p| p.split("needs environment variable ").nth(1)?.split(',').next());
        if let Some(name) = key {
            text += &format!("\nTo store that key: harewire key {name}");
        }
        text
    })?;
    plugins.withdrawn = project.withdrawn.clone();
    Ok(plugins)
}

/// Look at everything that has to be right, and say what to do about what is not.
pub fn doctor(config: Option<&Path>, trusted: bool, screen: &mut Screen) -> Result<bool, String> {
    let mut fine = true;
    let mut line = |ok: bool, what: &str, fix: &str| {
        fine &= ok;
        let sign = if ok { screen.paint("\x1b[32m", "ok ") } else { screen.paint("\x1b[31m", "!! ") };
        println!("{sign} {what}");
        if !ok && !fix.is_empty() {
            println!("      {}", fix.replace('\n', "\n      "));
        }
    };
    line(true, &format!("harewire {}", env!("CARGO_PKG_VERSION")), "");
    let Some(file) = config.map(Path::to_path_buf).or_else(find) else {
        line(false, &format!("no {FILE} in this folder or above it"), "Set this folder up with: harewire init");
        return Ok(false);
    };
    let project = match Project::load(&file) {
        Ok(project) => project,
        Err(e) => {
            line(false, "the config cannot be read", &e);
            return Ok(false);
        }
    };
    line(true, &format!("config {}", project.file.display()), "");
    if let Err(e) = trust::check(&project, trusted, screen) {
        line(false, "this config is not trusted on this PC yet, so nothing in it was started", &e);
        return Ok(false);
    }
    let can = fence::no_place(&project.config.dir).map_or_else(fence::try_it, Err);
    match (&project.fence, can) {
        (Some(_), Ok(())) => line(true, "commands run in a fence. Tried just now: it holds", ""),
        (Some(_), Err(why)) => line(
            false,
            &format!("there is no fence for commands: {why}"),
            &format!(
                "Until that is right, commands do not run. Or take `fence = true` out of {FILE}: then what you say yes to can do whatever you can."
            ),
        ),
        (None, Ok(())) => line(
            true,
            &format!(
                "commands run without a fence, so what you say yes to can do whatever you can. Better: put `fence = true` in {FILE}, above the first [table]"
            ),
            "",
        ),
        (None, Err(why)) => line(true, &format!("commands run without a fence. There is none here: {why}"), ""),
    }
    let saved = if project.fence.is_some() { fence::saved_keys() } else { vec![] };
    if !saved.is_empty() {
        let names = saved.join(", ");
        line(
            true,
            &format!(
                "but Windows shows saved variables to every program, also in the fence: {}. Better: store it with `harewire key <NAME>` and take it out of there",
                term::one_line(&names)
            ),
            "",
        );
    }
    if let Some(why) = &project.gone {
        line(false, "the `model` of this config is not there any more", why);
    }
    let mut lacks_key = false;
    for (name, m) in &project.models {
        let used = project.model.as_deref() == Some(name);
        let Some(key) = &m.key_env else { continue };
        let have = keys::has(key);
        let fix = format!("Store it with: harewire key {key}\nOr set it as an environment variable.");
        lacks_key |= used && !have;
        if used || have {
            line(have, &format!("key {key} for `{name}`{}", if have { "" } else { " is not there" }), &fix);
        }
    }
    let price = project.model.as_ref().map(|n| project.models[n].price.is_some());
    if price == Some(false) {
        let fix = "Costs will be shown as unknown. Add `price` to the model to know them.";
        line(project.budget.usd.is_none(), "the model has no price", fix);
    }
    if lacks_key {
        println!("\nThe rest can be looked at once the key is there. Then run `harewire doctor` again.");
        return Ok(false);
    }
    if project.gone.is_some() {
        println!("\nThe rest can be looked at once there is a model. Then run `harewire doctor` again.");
        return Ok(false);
    }
    let plugins = build(&project);
    match plugins {
        Err(e) => line(false, "the plugins do not fit", &e),
        Ok(mut plugins) => {
            let list: Vec<_> = plugins.lineup.iter().filter(|m| m.id != "mcp").map(|m| m.id.as_str()).collect();
            line(true, &format!("plugins {}", list.join(", ")), "");
            for b in &mut plugins.tools {
                if !project.config.tool.iter().any(|t| t.name() == b.name && t.id == "mcp") {
                    continue;
                }
                match b.tools.tools(None) {
                    Ok(tools) => {
                        let names: Vec<_> = tools.iter().map(|t| t.name.as_str()).collect();
                        line(
                            true,
                            &format!(
                                "MCP server `{}`: {} tools ({})",
                                b.name,
                                names.len(),
                                harewire_core::stdio::clip(&term::safe(&names.join(", ")), 200)
                            ),
                            "",
                        );
                    }
                    Err(e) => line(false, &format!("MCP server `{}`", b.name), &scrub(&e, &plugins.secrets)),
                }
            }
            let model = project.model_line();
            let place = project
                .model
                .as_ref()
                .and_then(|n| Url::parse(&project.models[n].url).ok())
                .map_or(String::new(), |u| format!(" at {}", u.host));
            if project.model.is_some() {
                match first_word(project) {
                    Ok((o, took)) => line(
                        true,
                        &format!("{model}{place} answers ({}, {})", seconds(took), money(o.spent.cost())),
                        "",
                    ),
                    Err(e) => line(false, &format!("{model}{place} does not answer"), &e),
                }
            }
        }
    }
    println!(
        "\n{}",
        if fine { "Everything is in order." } else { "Fix the lines with !! and run `harewire doctor` again." }
    );
    Ok(fine)
}

/// The config as the core sees it, for `harewire plugins`.
pub fn show_plugins(plugins: &PluginSet, project: &Project) {
    for m in &plugins.lineup {
        let needs: Vec<_> = m.needs.iter().map(|n| format!("needs {} {}", n.contract, n.version)).collect();
        println!("{:<10}{:<18}{}  {}", m.contract, m.id, m.version, needs.join(", "));
    }
    let named = project.config.tool.iter().filter(|t| t.name.is_some());
    for t in named {
        println!("{:<10}{:<18}is called `{}` here", "tool", t.id, t.name());
    }
}
