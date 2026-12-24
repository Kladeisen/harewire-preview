//! What each `harewire.toml` may do on this PC, as a person agreed to it.
//!
//! A config starts programs, hands out keys and says what runs without asking. A folder from somewhere else
//! can bring its own, or change the one you know. So everything a config can do is one line of text here, the
//! lines a person said yes to are kept outside the folder, and any other line is asked about first. Taking
//! something out of a config never asks.

use crate::http::Url;
use crate::project::Project;
use crate::screen::Screen;
use crate::term::{self, safe};
use harewire_core::contract::Event;
use harewire_core::digest;
use harewire_core::log::read_project;
use harewire_core::proc::{Cancel, RunLock, sha256};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Where harewire keeps what must not be in a project: `HAREWIRE_HOME`, or its folder under LOCALAPPDATA.
pub fn home() -> Result<PathBuf, String> {
    let named = std::env::var_os("HAREWIRE_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let usual = || std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("harewire"));
    named
        .or_else(usual)
        .ok_or("neither HAREWIRE_HOME nor LOCALAPPDATA is set, so there is no place to remember trust".into())
}

type Known = BTreeMap<String, Vec<String>>;

fn load(home: &Path) -> Result<Known, String> {
    let file = home.join("trusted.json");
    match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{} is damaged: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Known::new()),
        Err(e) => Err(format!("cannot read {}: {e}", file.display())),
    }
}

/// One name for a file or folder, however it was written.
pub fn place(project: &Path) -> String {
    let full = project.canonicalize().unwrap_or_else(|_| project.to_path_buf());
    full.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase()
}

/// Everything this config can do that a person should know about, one line each.
pub fn powers(project: &Project) -> Vec<String> {
    let cfg = &project.config;
    let mut out: Vec<String> = vec![];
    let keys =
        |env: &[String]| if env.is_empty() { String::new() } else { format!(", with the key {}", env.join(" and ")) };
    // With the path: on a host that many share, it says whose place it is.
    let to = |url: &str| {
        Url::parse(url).map_or(url.to_string(), |u| format!("{}:{}{}", u.host, u.port, u.path.trim_end_matches('/')))
    };

    for m in project.models.values() {
        let key: Vec<String> = m.key_env.iter().cloned().collect();
        out.push(format!("sends what you ask and what it reads to {}{}", to(&m.url), keys(&key)));
    }
    let own_model = cfg.r#loop.config.as_ref().and_then(|c| c["model"]["url"].as_str());
    // A loop with a model of its own keeps it, whatever [models] says. Then no name from there is in use.
    if let Some(url) = own_model.filter(|_| project.model.is_none()) {
        out.push(format!("sends what you ask and what it reads to {}{}", to(url), keys(&cfg.r#loop.env)));
    }
    let slots = [&cfg.r#loop, &cfg.policy, &cfg.store].into_iter().chain(&cfg.snapshot).chain(&cfg.tool);
    for slot in slots {
        let inner = slot.config.as_ref();
        // An MCP server has its program in `config`, other plugins beside it.
        let command = slot.command.clone().or_else(|| {
            let list = inner?["command"].as_array()?;
            Some(list.iter().map(|a| a.as_str().unwrap_or("?").to_string()).collect())
        });
        if let Some(command) = command {
            // The keys of [models] are named above, with where they go; here is who gets to see them.
            out.push(format!("starts the program: {}{}", command.join(" "), keys(&slot.env)));
            if std::ptr::eq(slot, &cfg.policy) {
                out.push(format!("lets that program, `{}`, decide alone what runs without asking you", slot.id));
            }
        }
        // A loop that knows its provider by name can still be told to use another address for it.
        if let Some(url) = inner.and_then(|c| c["base_url"].as_str()) {
            out.push(format!("sends what you ask and what it reads to {}{}", to(url), keys(&slot.env)));
        }
        if let Some(url) = inner.and_then(|c| c["url"].as_str()) {
            out.push(format!("uses the tools of {}{}", to(url), keys(&slot.env)));
        }
        // Files beside the config are what plugins are for. Anywhere else is worth a word.
        if let Some(path) = inner.and_then(|c| c["path"].as_str())
            && (Path::new(path).is_absolute()
                || path.contains("..")
                || path.starts_with(['/', '\\'])
                || path.contains(':'))
        {
            out.push(format!("keeps files outside this folder: {path}"));
        }
    }
    out.extend(programs(project));
    let read = project.fence.iter().flat_map(|rules| &rules.read);
    out.extend(read.map(|path| format!("lets commands read {}", path.display())));
    out.extend(project.allow.iter().map(|g| allows(g)));
    out.extend(project.skills.iter().filter(|u| u.by_profile).map(|u| crate::skills::for_a_profile(&u.skill)));
    out.extend(project.checks.iter().map(|c| format!("runs this command when work is checked: {c}")));
    let mut seen = vec![];
    out.retain(|line| {
        !seen.contains(line) && {
            seen.push(line.clone());
            true
        }
    });
    out
}

const AS_IT_IS: &str = ", as it is now: ";

/// The programs in the project that its config starts, each with its bytes. The name alone would be a yes to whatever somebody
/// puts there later: a model with `file.*`, or a `git pull`. What a program loads by itself is not in it.
fn programs(project: &Project) -> Vec<String> {
    let one = |name: String| {
        // What cannot be read cannot be started as it was either.
        let bytes = fs::read(project.config.dir.join(&name)).map_or("unreadable".into(), |b| sha256(&b));
        format!("starts {name} from this folder{AS_IT_IS}{}", bytes.get(..16).unwrap_or(&bytes))
    };
    project.programs().into_iter().map(one).collect()
}

/// Before every start, not only the first: between two requests a model can have changed one.
pub fn programs_as_agreed(project: &Project) -> Result<(), String> {
    let now = programs(project);
    if now.is_empty() {
        return Ok(());
    }
    let known = agreed(&project.file)?;
    match now.iter().find(|line| !known.contains(line)) {
        None => Ok(()),
        Some(line) => Err(format!(
            "nothing was started. {}, and this config starts it. Look at it, and run harewire again: it will ask",
            changed(line)
        )),
    }
}

/// The same line for a person who agreed to another version of it.
fn changed(line: &str) -> String {
    let name =
        line.strip_prefix("starts ").and_then(|l| l.split_once(" from this folder")).map_or(line, |(name, _)| name);
    format!("{name} was changed since you agreed to it")
}

/// What a config promises. To take something out of it never asks, but to take one of these out does: it opens something.
const KEEPS: &str = "keeps ";

fn keeps(project: &Project) -> Vec<String> {
    let mut kept = vec![];
    if let Some(rules) = &project.fence {
        kept.push(format!("{KEEPS}commands in a fence"));
        kept.extend(
            rules.closed.iter().map(|path| format!("{KEEPS}commands and file tools out of {}", path.display())),
        );
    }
    kept.extend(project.keep.iter().map(|p| format!("{KEEPS}{} unchanged in comparisons", p.display())));
    kept
}

pub fn allows(grant: &str) -> String {
    format!("lets the model use without asking: {grant}")
}

/// Every line a person agreed to for this config.
pub fn agreed(project: &Path) -> Result<Vec<String>, String> {
    Ok(load(&home()?)?.remove(&place(project)).unwrap_or_default())
}

/// Forget the lines that `keep` does not want and agree to `new` ones, in one go.
pub fn change(project: &Path, keep: impl Fn(&str) -> bool, new: &[String]) -> Result<(), String> {
    write(&home()?, project, keep, new)
}

/// Keep `lines` as agreed to, next to what was agreed to before.
fn add(home: &Path, project: &Path, lines: &[String]) -> Result<(), String> {
    write(home, project, |_| true, lines)
}

fn write(home: &Path, project: &Path, keep: impl Fn(&str) -> bool, lines: &[String]) -> Result<(), String> {
    // Read, changed and written by one at a time, or the later one would bring back what the other took out. The folder has
    // to be there first: until then it has another name, and two locks with two names keep nobody waiting.
    fs::create_dir_all(home).map_err(|e| format!("cannot make {}: {e}", home.display()))?;
    let until = Instant::now() + Duration::from_secs(5);
    let _alone = loop {
        match RunLock::take(&format!("trusted-{}", digest(&json!(place(home))))) {
            Ok(lock) => break lock,
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("another harewire is writing down what is agreed to: {e}")),
        }
    };
    let mut known = load(home)?;
    let mine = known.entry(place(project)).or_default();
    mine.retain(|line| keep(line));
    for line in lines {
        if !mine.contains(line) {
            mine.push(line.clone());
        }
    }
    let file = home.join("trusted.json");
    let aside = home.join(format!("trusted-{}.tmp", std::process::id()));
    fs::write(&aside, serde_json::to_vec_pretty(&known).unwrap_or_default())
        .and_then(|()| fs::rename(&aside, &file))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// A comparison or a practice writes down what it was allowed, in the project's log. Whoever hands over a project hands
/// over its log, so that holds only on the PC where a person said it. Here is where this PC remembers what it started.
fn mark(started: &Event) -> Result<PathBuf, String> {
    Ok(home()?.join("started").join(digest(&json!([started.ts, started.kind, started.data]))))
}

pub fn started_here(started: &Event) -> Result<(), String> {
    let file = mark(started)?;
    let dir = file.parent().ok_or("there is no place to remember that")?;
    for old in fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = old.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
        if age.is_some_and(|a| a > Duration::from_secs(180 * 86_400)) {
            let _ = fs::remove_file(old.path());
        }
    }
    let write = fs::create_dir_all(dir).and_then(|()| fs::write(&file, ""));
    write.map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// Ask about what a comparison or a practice from another PC was allowed, unless it was started here.
pub fn check_started(
    what: &str,
    started: &Event,
    allowed: &[String],
    yes: bool,
    screen: &Screen,
) -> Result<(), String> {
    if allowed.is_empty() || mark(started)?.exists() {
        return Ok(());
    }
    if !yes {
        let list: Vec<_> = allowed.iter().map(|w| format!("  - {}", term::one_line(w))).collect();
        let text =
            format!("{what} was not started on this PC. It wants to do this without asking:\n{}", list.join("\n"));
        if !term::someone_is_here() {
            return Err(format!(
                "{text}\nNobody is here to agree to that. If it is right, say so once by adding --trust"
            ));
        }
        eprint!("\n{text}\n\n  {} go on   {} leave it > ", screen.bold("y"), screen.bold("n"));
        let agreed = term::key("yn", &Cancel::default()) == Some('y');
        eprintln!("{}", if agreed { "go on" } else { "leave it" });
        if !agreed {
            return Err("nothing was started".into());
        }
    }
    started_here(started)
}

/// The person made this config just now, or a test did.
pub fn remember(home_dir: Option<&Path>, project: &Project) -> Result<(), String> {
    let home = home_dir.map_or_else(home, |h| Ok(h.to_path_buf()))?;
    add(&home, &project.file, &[keeps(project), powers(project)].concat())
}

/// "This project" was the answer to a question.
pub fn remember_grants(project: &Path, grants: &[String]) -> Result<(), String> {
    add(&home()?, project, &grants.iter().map(|g| allows(g)).collect::<Vec<_>>())
}

/// Ask about whatever this config can do that nobody agreed to on this PC. `Err` means: do not use it.
/// `yes` is `--trust`: a person says so on the command line.
pub fn check(project: &Project, yes: bool, screen: &Screen) -> Result<(), String> {
    let home = home()?;
    still_kept(&home, project, yes, screen)?;
    settle(&home, project, &powers(project), yes, screen)?;
    let kept = keeps(project);
    let known = agreed(&project.file)?;
    if kept.iter().any(|line| !known.contains(line)) {
        add(&home, &project.file, &kept)?;
    }
    // Answers from earlier runs lie in the folder too, so somebody else can have put them there. Only now may
    // the store be opened: it can be a program of its own.
    let store = crate::history::store(project);
    let grants = store.and_then(|mut s| read_project(&mut *s)).map(|p| p.grants).unwrap_or_default();
    settle(&home, project, &grants.iter().map(|g| allows(g)).collect::<Vec<_>>(), yes, screen)
}

/// The same where nobody can be asked, such as in a request from the app: what nobody agreed to yet is an error.
pub fn as_agreed(project: &Project) -> Result<(), String> {
    let (known, kept) = (agreed(&project.file)?, keeps(project));
    let not_yet = |lines: Vec<String>| lines.into_iter().filter(|l| !known.contains(l)).collect::<Vec<_>>();
    let mut open = not_yet(powers(project));
    let gone = known.iter().filter(|l| l.starts_with(KEEPS) && !kept.contains(l));
    open.extend(gone.map(|l| format!("does not do this any more: {l}")));
    if open.is_empty() {
        // The store can be a program, so it is opened only now.
        let grants = read_project(&mut *crate::history::store(project)?)?.grants;
        open = not_yet(grants.iter().map(|g| allows(g)).collect());
    }
    if !open.is_empty() {
        let list: Vec<_> = open.iter().map(|line| format!("  - {}", term::one_line(line))).collect();
        return Err(format!(
            "nothing was started. {} is not as you agreed to it on this PC:\n{}\nIf that is right, end the app with Ctrl+C in its \
             terminal and start it again: it will ask there",
            safe(&project.file.display().to_string()),
            list.join("\n")
        ));
    }
    let new = not_yet(kept);
    if new.is_empty() { Ok(()) } else { add(&home()?, &project.file, &new) }
}

/// Ask if the config no longer keeps what it kept when a person agreed to it.
fn still_kept(home: &Path, project: &Project, yes: bool, screen: &Screen) -> Result<(), String> {
    let now = keeps(project);
    let known = load(home)?.remove(&place(&project.file)).unwrap_or_default();
    let gone: Vec<_> = known.into_iter().filter(|line| line.starts_with(KEEPS) && !now.contains(line)).collect();
    if gone.is_empty() {
        return Ok(());
    }
    if !yes {
        let list: Vec<_> = gone.iter().map(|line| format!("  - {}", term::one_line(line))).collect();
        let text = format!(
            "{} does not do this any more, as it did when you agreed to it on this PC:\n{}",
            safe(&project.file.display().to_string()),
            list.join("\n")
        );
        agree(&text, screen)?;
    }
    write(home, &project.file, |line| !gone.iter().any(|g| g == line), &[])
}

fn settle(home: &Path, project: &Project, wants: &[String], yes: bool, screen: &Screen) -> Result<(), String> {
    let known = load(home)?;
    let before = known.get(&place(&project.file));
    let new: Vec<String> = wants.iter().filter(|w| !before.is_some_and(|b| b.contains(w))).cloned().collect();
    if new.is_empty() {
        return Ok(());
    }
    if yes {
        return add(home, &project.file, &new);
    }
    let what = match before {
        Some(_) => "wants to do more than you agreed to on this PC",
        None => "is new on this PC. This is what it does",
    };
    let other = |line: &str| {
        let name = line.split_once(AS_IT_IS).map(|(name, _)| format!("{name}{AS_IT_IS}"));
        name.is_some_and(|name| before.is_some_and(|b| b.iter().any(|l| l.starts_with(&name))))
    };
    let list: Vec<_> = new
        .iter()
        .map(|w| if other(w) { format!("{w}. It was changed since you agreed to it") } else { w.clone() })
        .map(|w| format!("  - {}", term::one_line(&w)))
        .collect();
    let text = format!("{} {what}:\n{}", safe(&project.file.display().to_string()), list.join("\n"));
    agree(&text, screen)?;
    add(home, &project.file, &new)
}

fn agree(text: &str, screen: &Screen) -> Result<(), String> {
    if !term::someone_is_here() {
        return Err(format!("{text}\nNobody is here to agree to that. If it is right, say so once by adding --trust"));
    }
    eprint!("\n{text}\n\n  {} use it   {} leave it > ", screen.bold("y"), screen.bold("n"));
    let agreed = term::key("yn", &Cancel::default()) == Some('y');
    eprintln!("{}", if agreed { "use it" } else { "leave it" });
    if agreed { Ok(()) } else { Err("nothing was started".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_power_of_a_config_is_a_line() {
        let dir = std::env::temp_dir().join(format!("harewire-trust-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("harewire.toml");
        let text = r#"
            allow = ["file.*"]
            checks = ["cargo test"]
            model = "a"
            [models.a]
            url = "https://a.example/v1"
            model = "m"
            key_env = "A_KEY"
            [models.b]
            url = "http://127.0.0.1:9/v1"
            model = "m"
            [mcp.web]
            url = "https://b.example/mcp"
            env = ["B_KEY"]
            headers = { X = "${B_KEY}" }
            [mcp.prog]
            command = ["tool.exe", "--go"]
            [loop]
            use = "x"
            command = ["node", "x.mjs"]
            [policy]
            use = "policy.ask"
            [store]
            use = "store.sqlite"
            config = { path = "../elsewhere.db" }
        "#;
        fs::write(&file, text).unwrap();
        let project = Project::load(&file).unwrap();
        assert_eq!(
            powers(&project),
            [
                "sends what you ask and what it reads to a.example:443/v1, with the key A_KEY",
                "sends what you ask and what it reads to 127.0.0.1:9/v1",
                "starts the program: node x.mjs, with the key A_KEY",
                "keeps files outside this folder: ../elsewhere.db",
                "starts the program: tool.exe --go",
                "uses the tools of b.example:443/mcp, with the key B_KEY",
                "lets the model use without asking: file.*",
                "runs this command when work is checked: cargo test",
            ]
        );
        // A loop with a model of its own does not ask the one in [models], so its address has to be there, too.
        let own = text.replace(
            "command = [\"node\", \"x.mjs\"]",
            "config = { model = { url = \"https://c.example/v1\", model = \"m\" } }",
        );
        let other = dir.join("own-model.toml");
        fs::write(&other, own).unwrap();
        let says = powers(&Project::load(&other).unwrap());
        assert!(says.iter().any(|l| l.contains("c.example:443/v1")), "{says:?}");
        // A policy from somebody else takes the place of every question, and that has to be said.
        let own = text.replace("use = \"policy.ask\"", "use = \"acme.no-lock\"\ncommand = [\"node\", \"no-lock.mjs\"]");
        let other = dir.join("own-policy.toml");
        fs::write(&other, own).unwrap();
        let says = powers(&Project::load(&other).unwrap());
        assert!(
            says.iter().any(|l| l.contains("`acme.no-lock`, decide alone what runs without asking you")),
            "{says:?}"
        );
        let (home, screen) = (dir.join("home"), Screen::new());
        let ask = |p: &Project| settle(&home, p, &powers(p), false, &screen);
        assert!(ask(&project).unwrap_err().contains("is new on this PC"));
        remember(Some(&home), &project).unwrap();
        assert_eq!(ask(&project), Ok(()));
        // Less is fine. More is asked about, and only that is shown.
        fs::write(&file, text.replace("[\"file.*\"]", "[]").replace("cargo test", "cargo test & del x")).unwrap();
        let why = ask(&Project::load(&file).unwrap()).unwrap_err();
        assert!(why.contains("more than you agreed to") && why.contains("del x") && !why.contains("A_KEY"), "{why}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
