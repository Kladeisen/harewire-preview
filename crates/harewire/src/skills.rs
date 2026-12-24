//! `skills/<name>/SKILL.md`: notes on how to do one kind of job, with scripts if wanted. Written by a person, by another
//! agent, or by `harewire practice`.
//!
//! A skill is information. It cannot allow anything, and it is only given to a model after a person said yes to exactly these
//! bytes. That yes is kept outside the folder, with the digest of the whole skill in it, so one changed byte takes it back.
//! A run holds the bytes in memory from its first moment (`plugins/skill.rs`), so nothing it does can change what it
//! uses.

use crate::history::store;
use crate::plugins::files::{self, usable, walk};
use crate::plugins::shell::sends;
use crate::project::{FILE, Project};
use crate::screen::Screen;
use crate::term::{self, one_line, safe};
use crate::trust;
use harewire_core::assembly::Slot;
use harewire_core::contract::Event;
use harewire_core::digest;
use harewire_core::log::{PROJECT, forget_grant, read_project};
use harewire_core::proc::{Cancel, sha256};
use harewire_core::stdio::clip;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// The plugin that gives them to the model, and the tool that runs their scripts.
pub const PLUGIN: &str = "skill";
pub const RUN: &str = "skill/run";
pub const TEXT: &str = "SKILL.md";
/// How a yes to a skill begins in the file that remembers it.
const USES: &str = "uses the skill ";
const PROFILES_USE: &str = "gives the model, if a profile asks for it, the skill ";
const MOST_FILES: usize = 200;
const MOST_BYTES: u64 = 4 << 20;
/// Of the line that says when to use it. Every request pays for that line.
const MOST_WHEN: usize = 500;

pub type Files = BTreeMap<String, Vec<u8>>;

/// A skill as it is at one moment, all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    /// The name of its folder.
    pub name: String,
    /// One line: when to use it.
    pub when: String,
    /// Paths inside the folder, with `/`.
    pub files: Files,
    pub digest: String,
}

/// A skill that a run gets.
#[derive(Clone, Debug)]
pub struct Used {
    pub skill: Skill,
    /// Scripts of it that run without asking, as grants.
    pub allowed: Vec<String>,
    /// It is here because a profile names it, and not because it is on.
    pub by_profile: bool,
}

/// The line for a skill that a profile names. Its bytes need a yes as much as those of one that is on: they lie in the
/// project, where the model can write.
pub fn for_a_profile(skill: &Skill) -> String {
    format!("{PROFILES_USE}{} (read it first: harewire skills {})", skill.id(), skill.name)
}

/// Can a skill have this name?
pub fn valid(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(plain)
        && usable(name)
        && !["on", "off", "remove"].contains(&name)
}

pub fn folder(project: &Project) -> PathBuf {
    project.config.dir.join("skills")
}

/// Is `skills/` in this folder a place for skills, and not something else of that name?
pub fn is_home(root: &Path) -> bool {
    let is_skill = |e: fs::DirEntry| e.path().join(TEXT).is_file();
    root.join(FILE).is_file() && fs::read_dir(root.join("skills")).into_iter().flatten().flatten().any(is_skill)
}

/// Which program runs a script, by the end of its name. `None`: it is not a script that runs here.
pub fn runner(path: &str) -> Option<&'static str> {
    match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "py" => Some("python"),
        "js" | "mjs" | "cjs" => Some("node"),
        _ => None,
    }
}

impl Skill {
    /// Read `skills/<name>` as it is now.
    pub fn load(project: &Project, name: &str) -> Result<Skill, String> {
        if !valid(name) {
            return Err(format!("`{}` is not a name for a skill: only letters, digits, - and _", one_line(name)));
        }
        let name = &on_disk(project, name);
        let dir = folder(project).join(name);
        if !dir.join(TEXT).is_file() {
            return Err(format!("there is no skill `{name}`: no {}", dir.join(TEXT).display()));
        }
        Skill::new(name, read(&dir).map_err(|e| format!("the skill `{name}`: {e}"))?)
    }

    pub fn new(name: &str, files: Files) -> Result<Skill, String> {
        let wrong = |why: String| format!("the skill `{name}`: {why}");
        if !valid(name) {
            return Err(format!("`{}` is not a name for a skill: only letters, digits, - and _", one_line(name)));
        }
        let mut seen = BTreeSet::new();
        for path in files.keys() {
            let fine = !path.is_empty() && path.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && usable(p));
            if !fine || path.contains(['\\', ':']) || !seen.insert(path.to_lowercase()) {
                return Err(wrong(format!("`{}` is not a usable file name", one_line(path))));
            }
        }
        if files.len() > MOST_FILES || files.values().map(|b| b.len() as u64).sum::<u64>() > MOST_BYTES {
            return Err(wrong(format!("it is too big: at most {MOST_FILES} files and {} MB", MOST_BYTES >> 20)));
        }
        // Nobody could have seen what such a program does before saying yes to it.
        if let Some((path, _)) = files.iter().find(|(p, b)| runner(p).is_some() && std::str::from_utf8(b).is_err()) {
            return Err(wrong(format!(
                "{path} is a program, and it is not UTF-8 text, so it cannot be shown to you as it is. Save it as UTF-8"
            )));
        }
        let text = files.get(TEXT).ok_or_else(|| wrong(format!("there is no {TEXT}")))?;
        let text = std::str::from_utf8(text).map_err(|_| wrong(format!("{TEXT} is not UTF-8 text")))?;
        let (head, _) = halves(text);
        let when = field(head, "description").filter(|w| !w.is_empty()).ok_or_else(|| {
            wrong(format!(
                "{TEXT} does not say when to use it. It begins with these lines:\n---\nname: {name}\ndescription: Use when …\n---"
            ))
        })?;
        let list: Vec<_> = files.iter().map(|(path, bytes)| json!([path, sha256(bytes)])).collect();
        Ok(Skill { name: name.into(), when: clip(&when, MOST_WHEN), digest: digest(&json!(list)), files })
    }

    /// The name that belongs to these bytes and no others.
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.digest)
    }

    /// What it says, without the lines at the top that are for programs.
    pub fn text(&self) -> String {
        halves(&String::from_utf8_lossy(&self.files[TEXT])).1.trim().to_string()
    }

    /// Files in it that can be run, as the model names them.
    pub fn scripts(&self) -> Vec<String> {
        self.files.keys().filter(|p| runner(p).is_some()).map(|p| format!("{}/{p}", self.id())).collect()
    }

    /// A file of it that visibly reaches other computers, and by what.
    pub fn sends(&self) -> Option<(&str, &'static str)> {
        let runs = |p: &&String| runner(p).is_some() || p.ends_with(".py");
        self.files
            .keys()
            .filter(runs)
            .find_map(|p| Some((p.as_str(), sends(&String::from_utf8_lossy(&self.files[p]))?)))
    }

    /// What has to be allowed for its scripts to run without asking: these, as they are now, and nothing else.
    pub fn grants(&self) -> Vec<String> {
        self.scripts().iter().map(|s| format!("{RUN} = {s}")).collect()
    }

    pub fn size(&self) -> usize {
        self.files.values().map(Vec::len).sum()
    }
}

/// The name that a skill gives itself at the top.
pub fn name_in(text: &str) -> Option<String> {
    field(halves(text).0, "name")
}

/// Every file under `dir`. A link would bring in what is not in the folder, so there may be none.
pub fn read(dir: &Path) -> Result<Files, String> {
    let dir = dir.canonicalize().map_err(|e| format!("cannot read it: {e}"))?;
    let (mut found, mut bytes) = (vec![], 0);
    let skipped = walk(&dir, &dir, 20, files::SKIP, &mut |w| {
        if !w.meta.is_dir() {
            bytes += w.meta.len();
            found.push((w.path, w.full));
        }
        found.len() <= MOST_FILES && bytes <= MOST_BYTES
    })?;
    if let Some(odd) = skipped.iter().find(|s| !s.ends_with('/')) {
        return Err(format!("it cannot be used with {} in it", one_line(odd)));
    }
    let one = |(path, full): (String, PathBuf)| match fs::read(&full) {
        Ok(bytes) => Ok((path, bytes)),
        Err(e) => Err(format!("cannot read {path}: {e}")),
    };
    found.into_iter().map(one).collect()
}

/// Files as JSON: text as it is, the rest in hex.
pub fn to_json(files: &Files) -> Value {
    let one = |bytes: &Vec<u8>| match std::str::from_utf8(bytes) {
        Ok(text) => json!({"text": text}),
        Err(_) => json!({"hex": bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()}),
    };
    Value::Object(files.iter().map(|(path, bytes)| (path.clone(), one(bytes))).collect())
}

pub fn from_json(value: &Value) -> Option<Files> {
    let pair = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok();
    let one = |(path, v): (&String, &Value)| {
        let bytes = match (v["text"].as_str(), v["hex"].as_str()) {
            (Some(text), _) => text.as_bytes().to_vec(),
            (_, Some(hex)) if hex.len() % 2 == 0 => hex.as_bytes().chunks(2).map(pair).collect::<Option<_>>()?,
            _ => return None,
        };
        Some((path.clone(), bytes))
    };
    value.as_object()?.iter().map(one).collect()
}

// ---- the lines at the top ------------------------------------------------------------------

/// What stands between the two `---` at the top, and the rest.
fn halves(text: &str) -> (&str, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text.strip_prefix("---").filter(|r| r.starts_with(['\n', '\r'])) else { return ("", text) };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if at > 0 && line.trim_end() == "---" {
            return (&rest[..at], &rest[at + line.len()..]);
        }
        at += line.len();
    }
    ("", text)
}

/// The value of a key at the top, in one line. As much YAML as people write there: plain, quoted, folded, and going on in
/// the lines below.
fn field(head: &str, key: &str) -> Option<String> {
    let mut lines = head.lines();
    let first = lines.find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?.trim();
    let below: Vec<_> =
        lines.take_while(|l| l.trim().is_empty() || l.starts_with([' ', '\t'])).map(str::trim).collect();
    let folded = first.starts_with(['>', '|']) && first.len() <= 3;
    let all = if folded { below.join(" ") } else { format!("{first} {}", below.join(" ")) };
    let all = all.trim();
    let inner = |q: char| all.strip_prefix(q).and_then(|a| a.strip_suffix(q)).filter(|_| all.len() > 1);
    let value = match (inner('"'), inner('\'')) {
        _ if folded => all.to_string(),
        (Some(text), _) => text.replace("\\\"", "\"").replace("\\n", " ").replace("\\\\", "\\"),
        (_, Some(text)) => text.replace("''", "'"),
        _ => all.split(" #").next().unwrap_or_default().to_string(),
    };
    Some(value.split_whitespace().collect::<Vec<_>>().join(" "))
}

// ---- what a run gets -----------------------------------------------------------------------

/// The plugin for these skills. Their bytes are in its config, so nobody reads them from the disk again.
pub fn slot(used: &[Used], inside_only: Option<&[String]>) -> Slot {
    let one = |u: &Used| json!({"name": u.skill.name, "digest": u.skill.digest, "files": to_json(&u.skill.files)});
    let mut config = json!({"skills": used.iter().map(one).collect::<Vec<_>>()});
    if let Some(but) = inside_only {
        config["inside_only"] = json!(but);
    }
    Slot { id: PLUGIN.into(), config: Some(config), ..Default::default() }
}

/// What the model is told besides the tool itself.
pub const HINT: &str = "Skills are notes from earlier jobs. If one of them fits what you are asked, read it with the `skill` tool \
before you do anything else, and do what it says, unless the files of this job say something else.";

/// Give `project` the skills that a person switched on here. Returns what has to be said about those that are not as they were.
pub fn switch_on(project: &mut Project) -> Result<Vec<String>, String> {
    let agreed = trust::agreed(&project.file)?;
    let mut notes = vec![];
    for id in agreed.iter().filter_map(|l| l.strip_prefix(USES)) {
        let name = id.split('@').next().unwrap_or_default();
        match Skill::load(project, name) {
            Ok(skill) if skill.id() == id => {
                let allowed = agreed_scripts(&skill, &agreed);
                project.skills.push(Used { skill, allowed, by_profile: false });
            }
            Ok(_) => notes.push(format!(
                "the skill {name} is not what you said yes to, so it is not used. Look at it: harewire skills on {name}"
            )),
            Err(e) => notes.push(format!("a skill that you switched on is not used: {e}")),
        }
    }
    Ok(notes)
}

// ---- harewire skills -----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum State {
    On,
    /// Something in it is different from what the person said yes to.
    Changed,
    /// Made by practice, and nobody said yes yet.
    Draft,
    Off,
}

fn state(skill: &Skill, agreed: &[String], kept: Option<&Event>) -> State {
    let yes = |id: &str| agreed.iter().any(|l| l.strip_prefix(USES) == Some(id));
    let any = agreed.iter().filter_map(|l| l.strip_prefix(USES)).any(|id| id.split('@').next() == Some(&skill.name));
    match (yes(&skill.id()), any) {
        (true, _) => State::On,
        (_, true) => State::Changed,
        _ if kept.is_some_and(|e| e.data["digest"] == skill.digest.as_str()) => State::Draft,
        _ => State::Off,
    }
}

/// What practice wrote down when it made this skill, if it did.
fn kept(events: &[Event], name: &str) -> Option<Event> {
    events.iter().rfind(|e| e.kind == "practice.kept" && e.data["name"] == name).cloned()
}

/// The names in `skills/`, also those that cannot be used.
pub fn names(project: &Project) -> Vec<String> {
    let all = fs::read_dir(folder(project)).into_iter().flatten().flatten().filter(|e| e.path().is_dir());
    let names = all.map(|e| e.file_name().to_string_lossy().to_string());
    let mut names: Vec<_> = names.filter(|n| !n.starts_with('.')).collect();
    names.sort();
    names
}

/// `harewire skills …`
pub fn command(project: &Project, words: &[&str], yes: bool, screen: &Screen) -> Result<bool, String> {
    match *words {
        [] => list(project, screen),
        ["on", name] => on(project, name, yes, screen),
        ["off", name] => off(project, name).map(|line| println!("{line}")).map(|()| true),
        ["remove", name] => remove(project, name).map(|line| println!("{line}")).map(|()| true),
        [name] => {
            let skill = Skill::load(project, name)?;
            let events = store(project)?.events(PROJECT)?;
            show(project, &skill, kept(&events, name).as_ref(), screen);
            Ok(true)
        }
        _ => {
            Err("say it like this: harewire skills, harewire skills <name>, or harewire skills on|off|remove <name>"
                .into())
        }
    }
}

fn list(project: &Project, screen: &Screen) -> Result<bool, String> {
    let names = names(project);
    let agreed = trust::agreed(&project.file)?;
    let events = if names.is_empty() { vec![] } else { store(project)?.events(PROJECT)? };
    let mut fine = true;
    for name in &names {
        let skill = match Skill::load(project, name) {
            Ok(skill) => skill,
            Err(e) => {
                fine = false;
                println!("{}  {}", screen.bold(&one_line(name)), screen.paint("\x1b[31m", &safe(&e)));
                continue;
            }
        };
        let kept = kept(&events, name);
        let word = match state(&skill, &agreed, kept.as_ref()) {
            State::On => screen.paint("\x1b[32m", "on"),
            State::Changed => screen.paint("\x1b[33m", "changed since you said yes, so not used"),
            State::Draft => "draft, from practice".into(),
            State::Off => "off".into(),
        };
        println!("{}  {word}", screen.bold(name));
        println!("  {}", safe(&skill.when));
        let scripts = skill.scripts().len();
        let mut facts = vec![format!("{} files, {} KB", skill.files.len(), skill.size().div_ceil(1024))];
        if scripts > 0 {
            facts.push(format!("{scripts} of them can run"));
        }
        if let Some(e) = kept.filter(|e| e.data["digest"] == skill.digest.as_str()) {
            facts.push(safe(e.data["showed"].as_str().unwrap_or_default()));
        }
        println!("  {}", screen.dim(&facts.join(" · ")));
    }
    let hint = match names.is_empty() {
        true => {
            "No skills yet. A skill is a folder such as skills/invoices with a SKILL.md in it: how to do one kind of job here.\n\
             Write one yourself, or let harewire find out what helps after a job went wrong: harewire practice <session>"
        }
        false => "harewire skills <name>: read it · harewire skills on <name> · off <name> · remove <name>",
    };
    println!("{}", screen.dim(hint));
    Ok(fine)
}

/// Folders in a skill that belong to other programs, such as `.git/`. They are no part of it.
fn left_out(project: &Project, name: &str) -> Vec<String> {
    let Ok(dir) = folder(project).join(name).canonicalize() else { return vec![] };
    let all = walk(&dir, &dir, 20, files::SKIP, &mut |_| true).unwrap_or_default();
    all.into_iter().filter(|s| s.ends_with('/') && !s.ends_with("__pycache__/")).collect()
}

fn show(project: &Project, skill: &Skill, kept: Option<&Event>, screen: &Screen) {
    println!("{}  {}", screen.bold(&skill.name), screen.dim(&skill.digest));
    println!("{}\n", safe(&skill.when));
    println!("{}", safe(&skill.text()));
    for (path, bytes) in skill.files.iter().filter(|(p, _)| *p != TEXT) {
        println!("\n{}", screen.bold(&format!("---- {} ----", safe(path))));
        match std::str::from_utf8(bytes) {
            Ok(text) => println!("{}", safe(text).trim_end()),
            Err(_) => println!("{}", screen.dim(&format!("{} bytes, not text", bytes.len()))),
        }
    }
    println!();
    let left_out = left_out(project, &skill.name);
    if !left_out.is_empty() {
        println!("Not a part of it, so nobody gets it: {}\n", safe(&one_line(&left_out.join(", "))));
    }
    match kept {
        Some(e) if e.data["digest"] == skill.digest.as_str() => {
            let file = folder(project).join(evidence_name(&skill.name));
            println!(
                "What it showed: {}. All of it: {}",
                safe(e.data["showed"].as_str().unwrap_or_default()),
                file.display()
            );
        }
        Some(_) => {
            println!("It was made by practice and changed since, so what it showed then says nothing about it now.")
        }
        None => {
            println!(
                "Nobody has measured whether it helps. A comparison can: a profile with `skills = [\"{}\"]`",
                skill.name
            )
        }
    }
}

pub fn evidence_name(skill: &str) -> String {
    format!("{skill}.evidence.md")
}

fn on(project: &Project, name: &str, yes: bool, screen: &Screen) -> Result<bool, String> {
    let skill = Skill::load(project, name)?;
    let name = &skill.name.clone();
    let agreed = trust::agreed(&project.file)?;
    let events = store(project)?.events(PROJECT)?;
    let kept = kept(&events, name).filter(|e| e.data["digest"] == skill.digest.as_str());
    let grants = skill.grants();
    let (it, scripts) = (format!("{USES}{}", skill.id()), grants.iter().map(|g| trust::allows(g)).collect::<Vec<_>>());
    if agreed.contains(&it) && scripts.iter().all(|s| agreed.contains(s)) {
        println!("The skill {name} is on already.");
        return Ok(true);
    }
    show(project, &skill, kept.as_ref(), screen);
    // It was measured in the place of this one, not beside it.
    let instead = kept.as_ref().and_then(|e| e.data["instead_of"].as_str()).map(str::to_string);
    let instead = instead.filter(|old| *old != *name && agreed.iter().any(|l| l.starts_with(&format!("{USES}{old}@"))));
    println!("\nIf you switch it on, every request in this project");
    println!("  - {}", safe(&it));
    scripts.iter().for_each(|s| println!("  - {}", safe(s)));
    if let Some(old) = &instead {
        println!("  - no longer uses the skill {old}, because this one was measured in its place");
    }
    println!("This holds for what you see here. If a byte of it changes, it is off until you look again.");
    if !scripts.is_empty() {
        println!(
            "Its scripts are programs. {}",
            match project.fence.is_some() {
                true =>
                    "They run in the fence: this folder is all they can use, and there is no network unless you say yes to it.",
                false => "They can do anything on this PC that you can.",
            }
        );
    }
    let mut lines = vec![it];
    if yes {
        lines.extend(scripts);
    } else if term::someone_is_here() {
        let (y, a, n) = (screen.bold("y"), screen.bold("a"), screen.bold("n"));
        let answer = match scripts.is_empty() {
            true => {
                eprint!("\n  {y} switch it on   {n} leave it > ");
                term::key("yn", &Cancel::default())
            }
            false => {
                eprint!("\n  {y} switch it on, scripts too   {a} on, but ask before a script runs   {n} leave it > ");
                term::key("yan", &Cancel::default())
            }
        };
        eprintln!("{}", if matches!(answer, Some('y' | 'a')) { "on" } else { "leave it" });
        match answer {
            Some('y') => lines.extend(scripts),
            Some('a') => {}
            _ => return Err("nothing was switched on".into()),
        }
    } else {
        return Err("nobody is here to agree to that. If it is right, say so by adding --trust".into());
    }
    if let Some(old) = &instead {
        let old = agreed.iter().filter(|l| is_about(l, old)).map(|l| format!("{}{l}", waiting(name)));
        lines.extend(old.collect::<Vec<_>>());
    }
    let gone: Vec<String> = [Some(name.to_string()), instead].into_iter().flatten().collect();
    trust::change(&project.file, |l| !gone.iter().any(|name| is_about(l, name)), &lines)?;
    println!("The skill {name} is on. The next request uses it. Take that back with: harewire skills off {name}");
    Ok(true)
}

/// Is this line a yes to a skill of that name or to one of its scripts, whatever its bytes were?
fn is_about(line: &str, name: &str) -> bool {
    let scripts = trust::allows(&format!("{RUN} = "));
    let id = [USES, PROFILES_USE, &scripts].iter().find_map(|start| line.strip_prefix(start));
    id.and_then(|id| id.split('@').next()).is_some_and(|n| n.eq_ignore_ascii_case(name))
}

/// Windows takes `Claims` for `claims`. A yes does not, so there is one name for a skill: the one of its folder.
fn on_disk(project: &Project, name: &str) -> String {
    names(project).into_iter().find(|n| n.eq_ignore_ascii_case(name)).unwrap_or_else(|| name.into())
}

/// While a skill is on that was measured in the place of another one, the yes to the other one waits behind these words.
fn waiting(name: &str) -> String {
    format!("when {name} is switched off again: ")
}

fn off(project: &Project, name: &str) -> Result<String, String> {
    let name = &on_disk(project, name);
    let agreed = trust::agreed(&project.file)?;
    let was = agreed.iter().any(|l| is_about(l, name));
    // What it had taken the place of is on again, or waits no longer if it is the one that is switched off.
    let back: Vec<String> = agreed.iter().filter_map(|l| l.strip_prefix(&waiting(name)).map(str::to_string)).collect();
    let waits = |l: &str| {
        l.starts_with("when ") && l.split_once(" is switched off again: ").is_some_and(|(_, l)| is_about(l, name))
    };
    trust::change(&project.file, |l| !is_about(l, name) && !waits(l) && !l.starts_with(&waiting(name)), &back)?;
    let old = back.iter().find_map(|l| l.strip_prefix(USES)?.split('@').next());
    let old =
        old.map_or(String::new(), |old| format!(". The skill {old}, which it had taken the place of, is on again"));
    // "This project" answers about its scripts are in the log as well.
    let mut store = store(project)?;
    let start = format!("{RUN} = {name}@");
    for grant in read_project(&mut *store)?.grants.iter().filter(|g| g.starts_with(&start)) {
        forget_grant(&mut *store, grant)?;
    }
    match was {
        true => Ok(format!(
            "The skill {name} is off. No request gets it or runs its scripts. Its files are still in skills/{name}{old}"
        )),
        false if folder(project).join(name).is_dir() => Ok(format!("The skill {name} was not on.")),
        false => Err(format!("there is no skill `{}` here. `harewire skills` lists them", one_line(name))),
    }
}

/// Off, and its files too, if practice made them and nobody has worked on them since. What a person wrote is the person's.
fn remove(project: &Project, name: &str) -> Result<String, String> {
    let skill = Skill::load(project, name)?;
    let name = &skill.name.clone();
    let events = store(project)?.events(PROJECT)?;
    let was_off = off(project, name)?;
    let again = was_off.find(". The skill ").map_or(String::new(), |at| format!("{}.", &was_off[at + 1..]));
    let dir = folder(project).join(name);
    if !kept(&events, name).is_some_and(|e| e.data["digest"] == skill.digest.as_str()) {
        return Err(format!(
            "the skill {name} is off now.{again} Its files were not deleted: practice did not make them, or somebody worked on them since. \
             Delete the folder yourself if you do not need it: {}",
            dir.display()
        ));
    }
    let gone = |e: std::io::Error| format!("the skill {name} is off, but {} could not be deleted: {e}", dir.display());
    // Only what the digest covers was made by practice. Whatever else is in there is somebody's.
    let mut dirs = BTreeSet::from([dir.clone()]);
    for path in skill.files.keys() {
        fs::remove_file(dir.join(path)).map_err(gone)?;
        dirs.extend(Path::new(path).ancestors().skip(1).map(|d| dir.join(d)));
    }
    let _ = fs::remove_dir_all(dir.join("__pycache__"));
    for empty in dirs.iter().rev() {
        let _ = fs::remove_dir(empty);
    }
    let _ = fs::remove_file(folder(project).join(evidence_name(name)));
    if dir.exists() {
        let rest =
            fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| one_line(&e.file_name().to_string_lossy()));
        return Ok(format!(
            "The skill {name} is gone.{again} In {} there is still what practice did not make: {}",
            dir.display(),
            rest.collect::<Vec<_>>().join(", ")
        ));
    }
    let _ = fs::remove_dir(folder(project)); // only if nothing else is in it
    Ok(format!("The skill {name} is gone.{again} What practice found out is still in: harewire practice"))
}

/// The skills a profile names. `trust::check` asks about those that nobody said yes to. Their scripts need a yes of
/// their own.
pub fn bring(project: &mut Project, names: &[String]) -> Result<(), String> {
    for name in names {
        let skill = Skill::load(project, name)?;
        let allowed = agreed_scripts(&skill, &trust::agreed(&project.file)?);
        put(project, Used { skill, allowed, by_profile: true });
    }
    Ok(())
}

/// Scripts that this run was allowed to use, and that nobody agrees to any more.
pub fn withdrawn(project: &Project, events: &[Event]) -> Vec<String> {
    let of = |v: &Value| serde_json::from_value::<Vec<String>>(v.clone()).unwrap_or_default();
    let said = events.iter().flat_map(|e| [of(&e.data["task"]["grants"]), of(&e.data["grants"])].concat());
    let now = project.grants();
    said.filter(|g| g.starts_with(&format!("{RUN} = ")) && !now.contains(g)).collect()
}

fn agreed_scripts(skill: &Skill, agreed: &[String]) -> Vec<String> {
    skill.grants().into_iter().filter(|g| agreed.contains(&trust::allows(g))).collect()
}

/// A yes to a script is a yes to its bytes. A grant that covers every script, now and later, is not one that can be given.
pub fn no_open_door(project: &Project) -> Result<(), String> {
    let wide = |g: &&String| {
        let tool = g.split(" = ").next().unwrap_or_default().split(": ").next().unwrap_or_default();
        let exact = g.split_once(" = ").is_some_and(|(_, id)| id.contains('@'));
        !exact && (tool == RUN || tool == "skill/*")
    };
    match project.allow.iter().find(wide) {
        Some(g) => Err(format!(
            "`{g}` would let any script of any skill run, also one that somebody changes later. Take it out, and say yes to a skill \
             with its scripts: harewire skills on <name>"
        )),
        None => Ok(()),
    }
}

/// Leave only these on.
pub fn only(project: &mut Project, ids: &[String]) {
    project.skills.retain(|u| ids.contains(&u.skill.id()));
}

/// One more skill, in the place of one with the same name.
pub fn put(project: &mut Project, new: Used) {
    match project.skills.iter_mut().find(|u| u.skill.name == new.skill.name) {
        // The same bytes: what was said about them still holds.
        Some(old) if old.skill == new.skill => {}
        Some(old) => *old = new,
        None => project.skills.push(new),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(text: &str, more: &[(&str, &str)]) -> Result<Skill, String> {
        let files = more.iter().map(|(p, t)| (p.to_string(), t.as_bytes().to_vec()));
        Skill::new("claims", files.chain([(TEXT.to_string(), text.as_bytes().to_vec())]).collect())
    }

    #[test]
    fn the_lines_at_the_top_are_read_the_way_people_write_them() {
        for (head, when) in [
            (
                "name: x\ndescription: Decide claims. Use when: there are claims",
                "Decide claims. Use when: there are claims",
            ),
            ("description: \"Say \\\"no\\\" # not a comment\"\nname: x", "Say \"no\" # not a comment"),
            ("description: 'It''s late'  \n", "It's late"),
            ("description: plain # a comment", "plain"),
            ("description: >\n  folded\n  over lines\nlicense: MIT", "folded over lines"),
            ("description: |-\n  kept\n\n  too\nmetadata:\n  description: not this", "kept too"),
            ("description: goes on\n  in the next line\nallowed-tools: Bash(*)", "goes on in the next line"),
        ] {
            let s = skill(&format!("---\r\n{}\r\n---\r\n# Text\r\n---\r\nmore", head.replace('\n', "\r\n")), &[]);
            let s = s.unwrap_or_else(|e| panic!("{head}: {e}"));
            assert_eq!((s.when.as_str(), s.text().as_str()), (when, "# Text\r\n---\r\nmore"), "{head}");
        }
        for bad in
            ["# only text", "---\nname: x\n---\ntext", "---\ndescription:\n---\n", "---\ndescription: never closed", ""]
        {
            assert!(skill(bad, &[]).unwrap_err().contains("does not say when to use it"), "{bad:?}");
        }
    }

    #[test]
    fn the_digest_is_every_byte_and_every_name() {
        let head = "---\ndescription: x\n---\n";
        let of = |text: &str, more: &[(&str, &str)]| skill(&format!("{head}{text}"), more).unwrap().digest;
        let all = [
            of("a", &[]),
            of("b", &[]),
            of("a", &[("x.py", "1")]),
            of("a", &[("x.py", "2")]),
            of("a", &[("y.py", "1")]),
            of("a", &[("d/x.py", "1")]),
            of("a", &[("x.py", "1"), ("y.py", "")]),
        ];
        assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
        let s = skill(&format!("{head}a"), &[("d/x.py", "1"), ("notes.md", "n"), ("y.MJS", "2")]).unwrap();
        assert_eq!(s.scripts(), [format!("claims@{}/d/x.py", s.digest), format!("claims@{}/y.MJS", s.digest)]);
        assert_eq!(s.grants()[0], format!("skill/run = claims@{}/d/x.py", s.digest));
        assert_eq!(from_json(&to_json(&s.files)).unwrap(), s.files);
        let odd: Files = [("b".to_string(), vec![0xff, 0x00, 0x1b])].into();
        assert_eq!(from_json(&to_json(&odd)).unwrap(), odd);
    }

    #[test]
    fn a_file_name_cannot_lead_out_of_the_folder() {
        for bad in ["../x.py", "a/../../x", "C:x", "\\x", "/x", "a//b", "nul.py", "x.py.", "a:b", "skill.md"] {
            let ok = skill("---\ndescription: x\n---\n", &[(bad, "1")]);
            assert!(ok.is_err(), "{bad}");
        }
        for bad in ["", "a/b", "..", "a b", "a@b", "CON", "on", "off"] {
            assert!(!valid(bad), "{bad}");
        }
    }
}
