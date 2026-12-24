//! Copies of a project's folder to work in: `harewire --copy`, `fork`, `copies` and `apply`.
//!
//! A copy lies in Harewire's own folder, away from the project: git, cargo and npm look upwards for the project they
//! belong to and must not find the real one. It is written by the snapshot plugin from what it remembers, so it can be
//! the folder as it was at any step. What a run changes in it stays there until a person applies it.
//!
//! A copy is no fence. Without `fence = true` a command can still name any path on this PC, and what it does out there is done.

use crate::compare;
use crate::history::{asked, first_words, store};
use crate::plugins::registry;
use crate::project::{FILE, Project};
use crate::screen::{Screen, describe};
use crate::term::{one_line, safe};
use crate::trust;
use harewire_core::assembly::open_snapshot;
use harewire_core::contract::*;
use harewire_core::digest;
use harewire_core::log::{Cut, SUMMARY, latest_request, numbered, undoable};
use harewire_core::proc::{RunLock, working};
use harewire_core::run::{Task, new_id, now_ms};
use harewire_core::stdio::{clip, scrub};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

const NOTE: &str = "copy.json";
/// All copies together, in gigabytes. `HAREWIRE_COPIES_GB` sets another limit.
const MOST_GB: u64 = 10;

/// What is written down about a copy: beside it, and in `run.created` of the run that works in it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Copy {
    pub id: String,
    /// The run that works in it.
    pub run: String,
    /// The config of the project it comes from.
    pub project: PathBuf,
    /// Where the work is done.
    pub folder: PathBuf,
    /// The real folder, and what the snapshot plugin calls the state of it that this work builds on.
    pub of: PathBuf,
    pub at: u64,
    /// What the snapshot plugin calls that same state here, in the copy.
    pub start: u64,
    pub made: u64,
    /// What it is for, in words.
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<u64>,
}

impl Copy {
    /// The copy a run works in, if it does.
    pub fn of_run(created: Option<&Event>) -> Option<Copy> {
        serde_json::from_value(created?.data["copy"].clone()).ok()
    }
    /// Where it lies, with what belongs to it.
    pub fn home(&self) -> &Path {
        self.folder.parent().unwrap_or(&self.folder)
    }
    /// Is somebody at work in it, or about to be?
    fn busy(&self) -> bool {
        let comparison = self.comparison.map(|n| compare::lock_name(&self.project, n));
        working(&self.run) || working(&lock_name(&self.id)) || comparison.is_some_and(|comparison| working(&comparison))
    }
}

fn lock_name(id: &str) -> String {
    lock_in(&home().unwrap_or_default(), id)
}

/// Another HAREWIRE_HOME on this PC has copies of its own. Names are short, so both can have one called `cc39`.
fn lock_in(home: &Path, id: &str) -> String {
    format!("copy-{}-{id}", digest(&json!(trust::place(home))))
}

/// Nobody removes or applies a copy while this is held. Held from its first moment: a run has its own lock only once
/// all its plugins have started.
pub fn hold(id: &str) -> Result<RunLock, String> {
    RunLock::take(&lock_name(id)).map_err(|_| format!("somebody is at work in the copy {id} right now"))
}

/// Of `path (why)`, the path. Both can have brackets in them.
fn path_of(line: &str) -> &str {
    let mut open = 0;
    for (at, c) in line.char_indices().rev() {
        match c {
            ')' => open += 1,
            '(' if open == 1 => return line[..at].trim_end(),
            '(' => open -= 1,
            _ if open == 0 => return line,
            _ => {}
        }
    }
    line
}

fn home() -> Result<PathBuf, String> {
    Ok(trust::home()?.join("copies"))
}

fn limit() -> u64 {
    let set = std::env::var("HAREWIRE_COPIES_GB").ok().and_then(|v| v.trim().parse::<f64>().ok());
    set.map_or(MOST_GB << 30, |gb| (gb.max(0.0) * (1u64 << 30) as f64) as u64)
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{} KB", bytes >> 10),
        1_048_576..1_073_741_824 => format!("{} MB", bytes >> 20),
        _ => format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64),
    }
}

/// Bytes and files under a folder. Links are not followed.
fn weigh(dir: &Path) -> (u64, u64) {
    let (mut bytes, mut files, mut todo) = (0, 0, vec![dir.to_path_buf()]);
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => todo.push(entry.path()),
                Ok(m) if m.is_file() => (bytes, files) = (bytes + m.len(), files + 1),
                _ => {}
            }
        }
    }
    (bytes, files)
}

/// Every copy on this PC, the newest first: its folder, and what is known about it.
pub fn all() -> Result<Vec<(PathBuf, Option<Copy>)>, String> {
    let read = |dir: &Path| serde_json::from_slice::<Copy>(&fs::read(dir.join(NOTE)).ok()?).ok();
    let folders = fs::read_dir(home()?).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
    let mut all: Vec<_> = folders.map(|dir| (dir.clone(), read(&dir))).collect();
    all.sort_by_key(|(_, copy)| std::cmp::Reverse(copy.as_ref().map_or(0, |c| c.made)));
    Ok(all)
}

/// Is there room for `bytes` more? Said before anything is written.
pub fn room_for(bytes: u64) -> Result<(), String> {
    let used: u64 = all()?.iter().map(|(dir, _)| weigh(dir).0).sum();
    match used + bytes > limit() {
        false => Ok(()),
        true => Err(format!(
            "that needs {}, and copies may take {} in all, of which {} are used. Make room with: harewire copies --remove <id>. \
             Or set HAREWIRE_COPIES_GB to a higher number",
            size(bytes),
            size(limit()),
            size(used)
        )),
    }
}

/// What a copy is made from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    /// The folder, and the state of it to write.
    pub place: PathBuf,
    pub at: u64,
    /// If that folder is a copy itself: the real one behind it, and the state that all of this builds on.
    pub under: Option<(PathBuf, u64)>,
    /// What was not remembered in that state, as the snapshot plugin said.
    pub skipped: Vec<String>,
}

impl Source {
    /// The folder as it is now.
    pub fn now(snapshot: &mut dyn SnapshotPlugin, place: &Path) -> Result<Source, String> {
        let taken = snapshot.take(place, None)?;
        let place = std::path::absolute(place).map_err(|e| e.to_string())?;
        Ok(Source { place, at: taken.at, under: None, skipped: taken.skipped })
    }

    /// The folder as it was at a cut.
    pub fn at(cut: &Cut) -> Result<Source, String> {
        let at = cut.at.ok_or_else(|| {
            let why = if cut.skipped.is_empty() { "it has no snapshot".into() } else { cut.skipped.join("; ") };
            format!("the folder was not remembered at step {}, so it cannot be brought back: {why}", cut.step)
        })?;
        let copy = cut.copy.as_ref().and_then(|c| serde_json::from_value::<Copy>(c.clone()).ok());
        let under = copy.map(|c| (c.of, c.at));
        Ok(Source { place: cut.task.workspace.clone(), at, under, skipped: cut.skipped.clone() })
    }

    /// What will not be in the copy, in words. `missing` is what `restore` said.
    pub fn left_out(&self, missing: &[String]) -> Vec<String> {
        let known: Vec<_> = missing.iter().map(|m| path_of(m)).collect();
        let more = self.skipped.iter().map(|s| s.trim_start_matches("not remembered: "));
        let more = more.filter(|m| !known.contains(&path_of(m))).map(str::to_string);
        missing.iter().cloned().chain(more).collect()
    }
}

/// A copy that was just made, and that nobody else can touch as long as this lives.
pub struct Made {
    pub copy: Copy,
    /// What could not be written after all.
    pub missing: Vec<String>,
    pub hold: RunLock,
}

/// Write a copy for `run`. Nothing is left of it if that fails.
pub fn make(
    project: &Project,
    snapshot: &mut dyn SnapshotPlugin,
    from: &Source,
    run: &str,
    what: &str,
    comparison: Option<u64>,
) -> Result<Made, String> {
    let (of, at) = from.under.clone().unwrap_or((from.place.clone(), from.at));
    let (mut copy, hold) = place(project, run, what, comparison, (of, at))?;
    let mut fill = || -> Result<Vec<String>, String> {
        let folder = copy.folder.clone();
        // First as the real folder was, so that later the snapshot plugin can say everything that is different from
        // that.
        let mut missing = snapshot.restore(&copy.of, at, Some(&folder))?.missing;
        copy.start = snapshot.take(&folder, None)?.at;
        if from.under.is_some() {
            empty(&folder).map_err(|e| format!("cannot write in {}: {e}", folder.display()))?;
            missing = snapshot.restore(&from.place, from.at, Some(&folder))?.missing;
        }
        note(&copy)?;
        Ok(missing)
    };
    match fill() {
        Ok(missing) => Ok(Made { copy, missing, hold }),
        Err(e) => {
            drop(hold);
            let _ = remove(copy.home());
            Err(e)
        }
    }
}

/// What is in the copy now is what the work in it begins with.
pub fn ready(copy: &mut Copy, snapshot: &mut dyn SnapshotPlugin) -> Result<(), String> {
    copy.start = snapshot.take(&copy.folder, None)?.at;
    note(copy)
}

fn note(copy: &Copy) -> Result<(), String> {
    let note = serde_json::to_vec_pretty(copy).map_err(|e| e.to_string())?;
    let home = copy.home();
    fs::write(home.join(NOTE), note).map_err(|e| format!("cannot write in {}: {e}", home.display()))
}

/// A new empty folder among the copies. `of`: the real folder, and the state of it that this builds on.
pub fn place(
    project: &Project,
    run: &str,
    what: &str,
    comparison: Option<u64>,
    (of, at): (PathBuf, u64),
) -> Result<(Copy, RunLock), String> {
    let copies = home()?;
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    fs::create_dir_all(&copies).map_err(|e| format!("cannot make {}: {e}", copies.display()))?;
    if real(&copies).starts_with(real(&project.config.dir)) {
        return Err(format!(
            "copies would lie in {}, inside the project itself, where git and other programs would mix the two up. \
             Set HAREWIRE_HOME to a folder outside it",
            copies.display()
        ));
    }
    // Short, because Windows has little patience with long paths, and never used before.
    let digits = run.bytes().rev().filter(u8::is_ascii_alphanumeric).chain(new_id().into_bytes().into_iter().rev());
    let letters: String = digits.map(char::from).filter(|c| *c != '-').take(24).collect();
    let new = |id: &String| !copies.join(id).with_extension(GONE).exists() && fs::create_dir(copies.join(id)).is_ok();
    let id = (4..letters.len()).map(|n| letters[..n].to_string()).find(new);
    let id = id.ok_or_else(|| format!("cannot make a folder in {}", copies.display()))?;
    let hold = hold(&id)?;
    // Some programs name things after the folder they are in.
    let name = of.file_name().unwrap_or(std::ffi::OsStr::new("work"));
    let folder = copies.join(&id).join(name);
    let copy = Copy {
        id: id.clone(),
        run: run.into(),
        project: project.file.clone(),
        folder: folder.clone(),
        of,
        at,
        start: 0,
        made: now_ms(),
        what: clip(&scrub(what, &project.secrets()), 200),
        comparison,
    };
    // Before the first file: if this is killed in the middle, the folder still says whose it is and can be removed.
    let made = note(&copy)
        .and_then(|()| fs::create_dir(&folder).map_err(|e| format!("cannot make {}: {e}", folder.display())));
    match made {
        Ok(()) => Ok((copy, hold)),
        Err(e) => {
            drop(hold);
            let _ = remove(&copies.join(&id));
            Err(e)
        }
    }
}

fn empty(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() { fs::remove_dir_all(path)? } else { fs::remove_file(path)? }
    }
    Ok(())
}

/// What is left of a copy that is being removed. Half a copy must not look like one from which files were deleted.
const GONE: &str = "gone";

/// Delete a copy with everything in it, or leave all of it. Links in it go, what they lead to stays.
pub fn remove(dir: &Path) -> Result<(), String> {
    let _hold = hold(&dir.file_name().unwrap_or_default().to_string_lossy())?;
    let gone = dir.with_extension(GONE);
    // Windows does not rename a folder in which somebody has a file open. That can also be a virus scanner, for a moment.
    let mut tries = 0;
    while let Err(e) = fs::rename(dir, &gone) {
        tries += 1;
        if tries == 20 {
            return Err(format!("nothing was removed: a program is still using something in {}: {e}", dir.display()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = fs::remove_file(gone.join(NOTE));
    let target = &gone;
    if fs::remove_dir_all(target).is_ok() {
        return Ok(());
    }
    // git marks its files as not to be changed, and Windows then refuses to delete them.
    let mut todo = vec![target.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            if meta.is_dir() {
                todo.push(entry.path());
            } else if meta.is_file() && meta.permissions().readonly() {
                let mut open = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                open.set_readonly(false);
                let _ = fs::set_permissions(entry.path(), open);
            }
        }
    }
    fs::remove_dir_all(target)
        .map_err(|e| format!("cannot remove all of {}: {e}. Is a program still using it?", target.display()))
}

// ---- harewire copies -----------------------------------------------------------------------

fn ours(copy: &Option<Copy>, project: &Project) -> bool {
    copy.as_ref().is_some_and(|c| trust::place(&c.project) == trust::place(&project.file))
}

pub fn list(project: Option<&Project>, screen: &Screen) -> Result<(), String> {
    let all = all()?;
    let numbers = project.and_then(|p| numbered(&mut *store(p).ok()?).ok()).unwrap_or_default();
    let mut total = 0;
    for (dir, copy) in &all {
        let (bytes, files) = weigh(dir);
        total += bytes;
        let id = dir.file_name().unwrap_or_default().to_string_lossy();
        let Some(c) = copy else {
            println!("{id:<8} {:>8}  {}", size(bytes), screen.dim("left over from something that was cut off"));
            continue;
        };
        let place = match project.filter(|p| ours(copy, p)) {
            Some(_) => {
                numbers.iter().position(|r| *r == c.run).map_or("session ?".into(), |n| format!("session {}", n + 1))
            }
            None => format!("of {}", c.project.parent().unwrap_or(&c.project).display()),
        };
        let state = match c.busy() {
            true => ", at work now",
            false if c.start == 0 => ", cut off while it was made",
            false => "",
        };
        println!(
            "{id:<8} {:>8}  {files} files, {}{state}  {place}: {}",
            size(bytes),
            crate::history::ago(c.made),
            safe(&first_words(&c.what, 60))
        );
    }
    if all.is_empty() {
        println!("There are no copies.");
    }
    println!(
        "{}",
        screen.dim(&format!(
            "{} of at most {} in {}\nharewire copies --remove <id>, or `all` for every copy of this project",
            size(total),
            size(limit()),
            home()?.display()
        ))
    );
    Ok(())
}

/// `which`: an id, or `all` that belong to this project.
pub fn clean(which: &str, project: Option<&Project>) -> Result<String, String> {
    let mine = |dir: &Path, copy: &Option<Copy>| match (which, project) {
        ("all", Some(project)) => ours(copy, project) || dir.extension().is_some_and(|e| e == GONE),
        ("all", None) => false,
        _ => dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(which)),
    };
    let chosen: Vec<_> = all()?.into_iter().filter(|(dir, copy)| mine(dir, copy)).collect();
    if chosen.is_empty() && which != "all" {
        return Err(format!("there is no copy `{which}`. `harewire copies` lists them"));
    }
    if let Some((_, Some(copy))) = chosen.iter().find(|(_, c)| c.as_ref().is_some_and(Copy::busy)) {
        return Err(format!("nothing was removed: a session is at work in {} right now", copy.id));
    }
    let bytes: u64 = chosen.iter().map(|(dir, _)| weigh(dir).0).sum();
    for (dir, _) in &chosen {
        remove(dir)?;
    }
    Ok(format!(
        "Removed {}, {}. What the sessions in them did is still in `harewire sessions`.",
        count(chosen.len(), "copy"),
        size(bytes)
    ))
}

fn count(n: usize, one: &str) -> String {
    match (n, one) {
        (1, one) => format!("1 {one}"),
        (n, "copy") => format!("{n} copies"),
        (n, one) => format!("{n} {one}s"),
    }
}

// ---- harewire apply ------------------------------------------------------------------------

/// A check belongs to one answer in the copy. Never run it here on the person's behalf.
fn check_note(
    project: &Project,
    events: &[Event],
    copy: &Copy,
    snapshot: &mut dyn SnapshotPlugin,
    project_changed: bool,
    left_out: bool,
) -> String {
    let request = latest_request(events);
    let checks = request[0].data["task"]["checks"].as_array().into_iter().flatten();
    let mut commands: Vec<_> = checks.filter_map(|c| c["name"].as_str()).map(str::to_string).collect();
    let end = request.iter().rfind(|e| matches!(e.kind.as_str(), "run.started" | "run.finished"));
    let start = request.iter().rfind(|e| e.kind == "check.started" && e.data["n"] == 1);
    let mut reasons = vec![];
    if project_changed {
        reasons.push("the project changed since the copy was made");
    }
    if commands.is_empty() {
        reasons.push("there were no checks");
        // Logged commands are already scrubbed. Today's config may now have a check for this project.
        if !project.checks.is_empty() {
            let secrets = project.secrets();
            commands.extend(project.checks.iter().map(|c| scrub(c, &secrets)));
        }
    } else if !end.is_some_and(|e| e.data["status"] == "done" && e.data["checked"] == "passed") {
        reasons.push("the copy did not pass all its checks");
    } else {
        // Snapshot numbers can advance in other folders too. Compare contents in this copy alone.
        let at = start.and_then(|e| e.data["at"].as_u64());
        let since = at.and_then(|at| snapshot.take_since(&copy.folder, None, at).ok());
        match since {
            Some(t) if !t.changes.is_empty() => reasons.push("the copy changed since its checks ran"),
            None => reasons.push("the copy can't be compared with the version that passed"),
            Some(t) if left_out || !t.skipped.is_empty() || start.is_some_and(|e| e.data["skipped"].is_array()) => {
                reasons.push("some files were left out")
            }
            _ => {}
        }
    }
    if reasons.is_empty() {
        return String::new();
    }
    let mut note = format!("\n  This result is unchecked because {}.", reasons.join(" and "));
    if commands.is_empty() {
        note += "\n  For future copies, use --check \"<command>\".";
    } else {
        note += "\n  Run in cmd.exe from the project folder";
        for name in &commands {
            note += &format!("\n    {}", one_line(crate::fence::of_check(name).1));
        }
    }
    note
}

/// Bring what a run changed in its copy into the real folder: all of it or nothing. `undo` takes it back.
pub fn apply(project: &Project, run: &str, name: &str, screen: &Screen) -> Result<String, String> {
    let mut store = store(project)?;
    let events = store.events(run)?;
    let copy = Copy::of_run(events.first())
        .ok_or_else(|| format!("session {name} worked in the project itself, so there is nothing to apply"))?;
    if events.first().is_some_and(|e| e.data["practice"].is_object()) {
        return Err(format!(
            "session {name} wrote notes for practice, and `harewire skills` is where to find them. There is nothing to apply"
        ));
    }
    // A project folder that was itself copied brings the log along. The files would land in the first one.
    if trust::place(&copy.project) != trust::place(&project.file) {
        return Err(format!(
            "nothing was applied: that copy was made of {}, and this is {}",
            copy.of.display(),
            project.config.dir.display()
        ));
    }
    let (_lock, _hold) = (RunLock::take(run)?, hold(&copy.id)?);
    if !copy.folder.is_dir() {
        return Err(format!("the copy that session {name} worked in was removed, so there is nothing left to apply"));
    }
    if at_work_in(&mut *store, &copy.of) {
        return Err(
            "nothing was applied: a session is at work in the project right now, and the two would get mixed up".into(),
        );
    }
    // A second one would bring the rest, and one `undo` would then take back only that.
    if let Some(half) = cut_off_before(&mut *store, &copy.id)? {
        let all = numbered(&mut *store).unwrap_or_default();
        let half = all.iter().position(|r| *r == half).map_or(half, |n| (n + 1).to_string());
        return Err(format!(
            "nothing was applied: harewire was stopped in the middle of applying this copy before. Take that back first: harewire undo {half}"
        ));
    }
    let mut snapshot = open_snapshot(&project.config, &registry()).map_err(|p| p.join("; "))?;
    let _writing = RunLock::workspace(&copy.of)?;
    let Transfer { changes: plan, at, notes, blocked } = prepare(project, &copy, &events, &mut *store, &mut *snapshot)?;
    if !blocked.is_empty() {
        return Err(format!("nothing was applied. {}{notes}", blocked.join(" ")));
    }
    if plan.is_empty() {
        return Ok(format!("The project already has all of it. Nothing was changed.{notes}"));
    }
    for c in &plan {
        println!("  {}", describe(c));
    }
    println!("{}", screen.dim(&format!("into {}", copy.of.display())));
    let goal = format!("apply what session {name} did: {}", first_words(&asked(&events), 80));
    let (id, ts) = (new_id(), now_ms());
    let _taking = RunLock::take(&id)?;
    let task = Task { goal, workspace: copy.of.clone(), max_steps: 1, max_seconds: 1, ..Default::default() };
    let files = plan.iter().filter(|c| !c.path.ends_with('/')).count();
    let text = format!("Applied {} from the copy of session {name}.", count(files, "file"));
    let mut log = |kind: &str, data: Value| store.append(&id, ts, kind, &data);
    // Written down first. If harewire is killed in the middle, `undo` knows what to do: it passes over files that are
    // already as they were.
    let created = log(
        "run.created",
        json!({"run": id, "task": task, "project": project.config.dir,
        "applied": {"run": run, "copy": copy.id}}),
    )
    .and_then(|seq| log("files.changed", json!({"at": at, "changes": plan})).map(|_| seq))
    .map_err(|e| format!("nothing was applied: it could not be written down: {e}"))?;
    // Undo, the other way round: all of it or nothing.
    let forward: Vec<_> = plan
        .iter()
        .map(|c| Change { path: c.path.clone(), before: c.after.clone(), after: c.before.clone() })
        .collect();
    if let Err(e) = snapshot.put_back(&copy.of, &forward) {
        let Some(why) = e.strip_prefix("nothing was taken back: ") else {
            return Err(format!("only a part was applied: {e}. `harewire undo` takes that part back"));
        };
        let why = format!("nothing was applied: {why}");
        let undone = json!({"request": created, "changes": plan, "ok": true});
        log("undo.started", undone.clone()).and_then(|_| log("undo.finished", undone)).and_then(|_| {
            log("run.finished", json!({"status": "failed", "text": why, "steps": 0, "seconds": 0, "checked": "no"}))
        })?;
        return Err(why);
    }
    log("run.finished", json!({"status": "done", "text": text, "steps": 0, "seconds": 0, "checked": "no"}))?;
    Ok(format!("{text} `harewire undo` takes that back.{notes}"))
}

/// Both `diff` and `apply` compare the whole copy with the same starting point and the live project.
pub(crate) struct Transfer {
    pub changes: Vec<Change>,
    at: u64,
    pub notes: String,
    pub blocked: Vec<String>,
}

pub(crate) fn prepare(
    project: &Project,
    copy: &Copy,
    events: &[Event],
    store: &mut dyn StorePlugin,
    snapshot: &mut dyn SnapshotPlugin,
) -> Result<Transfer, String> {
    let run = &copy.run;
    let mut blocked = vec![];
    let now = snapshot.take_since(&copy.folder, None, copy.start)?;

    let lost: Vec<&str> = now.skipped.iter().map(|s| s.trim_start_matches("not remembered: ")).collect();
    let not_kept = |path: &str| lost.iter().any(|l| path_of(l) == path);
    let config = project.file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let decides = |path: &str| {
        let path = path.to_lowercase();
        let name = path.rsplit('/').next().unwrap_or_default();
        name == FILE || path == config || path.starts_with("profiles/")
    };
    let (left, all): (Vec<Change>, Vec<Change>) =
        now.changes.into_iter().partition(|c| not_kept(&c.path) || decides(&c.path));
    let mut notes = String::new();
    if copy.comparison.is_some()
        && events.iter().find(|e| e.kind == "run.finished").is_some_and(|e| e.data["checked"] == "passed")
    {
        match compare::judged(store)?.get(run) {
            Some(t) if t.how == compare::How::Passed => {}
            Some(t) => blocked
                .push(format!("The comparison rejected this try because it {}. Choose another try.", one_line(&t.why))),
            None => blocked.push("The comparison has no verdict for this try. Check `harewire compare` first.".into()),
        }
    }
    if let Some(n) = copy.comparison
        && let Some(hint) = compare::hint_for(store, n, run)?
    {
        notes += &format!("\n  {hint}");
    }
    for c in left.iter().filter(|c| !c.path.ends_with('/')) {
        let why =
            if decides(&c.path) { "it decides what I may do, so change it yourself" } else { "it was not remembered" };
        notes += &format!("\n  not applied: {} ({why})", safe(&c.path));
    }
    for l in lost.iter().filter(|l| !left.iter().any(|c| c.path == path_of(l))) {
        notes += &format!("\n  not applied: {} (never remembered)", safe(l));
    }
    if all.is_empty() {
        blocked.push("The copy has no changes that can be applied.".into());
    }
    // What became of the project since it was copied. Nothing is touched before it is certain that all of it fits.
    let since = snapshot.take_since(&copy.of, None, copy.at)?;
    let (changes, others, conflicts) = plan(&all, &since.changes);
    if !conflicts.is_empty() {
        blocked.push(format!("File conflict: {}. Resolve the differences in the copy first.", conflicts.join(", ")));
    }
    let folder = trust::place(&copy.of);
    let base = Path::new(&folder).strip_prefix(trust::place(&project.config.dir)).unwrap_or(Path::new(""));
    let keep: Vec<_> = project.keep.iter().map(|p| p.to_string_lossy().to_lowercase()).collect();
    if !keep.is_empty()
        && let Some(c) = changes.iter().find(|c| {
            let path = base.join(&c.path).to_string_lossy().to_lowercase();
            keep.iter().any(|k| Path::new(&path).starts_with(k))
        })
    {
        blocked.push(format!("You asked to keep {}. Leave it unchanged in the copy and try again.", one_line(&c.path)));
    }
    if !others.is_empty() {
        let more = if others.len() > 5 { format!(" and {} more", others.len() - 5) } else { String::new() };
        let some: Vec<_> = others.iter().take(5).map(|p| safe(p)).collect();
        notes += &format!("\n  different in the project than in the copy, and left alone: {}{more}", some.join(", "));
    }
    let left_out = !left.is_empty() || !lost.is_empty();
    if blocked.is_empty() {
        notes += &check_note(project, events, copy, snapshot, !since.changes.is_empty(), left_out);
    }
    Ok(Transfer { changes, at: since.at, notes, blocked })
}

/// The `apply` of this copy that did not get to its end and was not taken back.
fn cut_off_before(store: &mut dyn StorePlugin, copy: &str) -> Result<Option<String>, String> {
    // A 1.0 store cannot say which runs there are.
    for h in store.heads(SUMMARY).unwrap_or_default() {
        let of = |kind: &str| h.events.iter().find(|e| e.kind == kind);
        let ours = of("run.created").is_some_and(|e| e.data["applied"]["copy"] == copy) && of("run.finished").is_none();
        if ours && undoable(&store.events(&h.run)?).is_some() {
            return Ok(Some(h.run));
        }
    }
    Ok(None)
}

/// Is a run changing files in this folder right now?
fn at_work_in(store: &mut dyn StorePlugin, folder: &Path) -> bool {
    let here = trust::place(folder);
    // A 1.0 store cannot say which runs there are.
    store.heads(SUMMARY).unwrap_or_default().iter().any(|h| {
        let task = h.events.iter().find(|e| e.kind == "run.created").map(|e| &e.data["task"]["workspace"]);
        working(&h.run) && task.and_then(Value::as_str).is_some_and(|w| trust::place(Path::new(w)) == here)
    })
}

/// What has to change in the project so that `wanted`, the changes in a copy, are in it too. `since`: how the project
/// differs from what the copy began with. Also returns the files that are different there and not part of this.
/// The last list names the files that both sides changed.
fn plan(wanted: &[Change], since: &[Change]) -> (Vec<Change>, Vec<String>, Vec<String>) {
    let key = |path: &str| path.to_lowercase(); // to Windows `Readme` and `README` are one file
    let by_name = |changes: &'_ [Change]| {
        let mut all: HashMap<String, Vec<Change>> = HashMap::new();
        changes.iter().for_each(|c| all.entry(key(&c.path)).or_default().push(c.clone()));
        all
    };
    let (ours, theirs) = (by_name(wanted), by_name(since));
    let there = |path: &str| {
        let same = theirs.get(&key(path))?;
        // A changed name is one entry for the old and one for the new.
        same.iter().find(|r| r.after.is_some()).or(same.first())
    };
    let (mut plan, mut clash): (Vec<Change>, Vec<String>) = (vec![], vec![]);
    for c in wanted {
        // The copy changed the letters of a name: two entries again, and only together they make sense.
        let renamed = ours[&key(&c.path)].iter().any(|o| o.path != c.path);
        let real = there(&c.path).filter(|_| !renamed);
        let path = real.filter(|r| r.after.is_some()).map_or(&c.path, |r| &r.path).clone();
        let now = real.map_or(&c.before, |r| &r.after);
        if *now == c.after {
            continue;
        }
        if *now != c.before {
            clash.push(format!("{path} was {} since", if now.is_some() { "changed" } else { "deleted" }));
        }
        plan.push(Change { path, before: c.before.clone(), after: c.after.clone() });
    }
    // Folders that are gone from the project and come back with what goes in them.
    let mut folders: Vec<Change> = vec![];
    let mut planned: HashSet<String> = plan.iter().map(|c| key(&c.path)).collect();
    for c in plan.iter().filter(|c| c.after.is_some()) {
        for (at, _) in c.path.trim_end_matches('/').match_indices('/') {
            let folder = &c.path[..=at];
            if let Some(r) = there(folder).filter(|r| r.after.is_none())
                && planned.insert(key(folder))
            {
                folders.push(Change { path: folder.into(), before: None, after: r.before.clone() });
            }
        }
    }
    plan.extend(folders);
    let others = since.iter().filter(|r| !r.path.ends_with('/') && !ours.contains_key(&key(&r.path)));
    let mut others: Vec<_> = others.map(|r| r.path.clone()).collect();
    others.dedup_by_key(|p| key(p));
    (plan, others, clash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_of_two_homes_with_the_same_name_are_not_in_each_others_way() {
        let of = |home: &str| lock_in(Path::new(home), "cc39");
        assert_ne!(of("C:/one/copies"), of("C:/two/copies"));
        let _held = RunLock::take(&of("C:/one/copies")).unwrap();
        assert!(working(&of("C:/one/copies")) && !working(&of("C:/two/copies")));
    }
}
