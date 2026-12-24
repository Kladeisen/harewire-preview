//! Looking back: `harewire sessions`, `diff`, `undo` and `allowed`.

use crate::compare::{self, How};
use crate::copies::{self, Copy};
use crate::plugins::registry;
use crate::project::Project;
use crate::screen::{Screen, change_size, describe, money, tokens};
use crate::term::safe;
use crate::trust::place;
use harewire_core::assembly::{open_snapshot, open_store};
use harewire_core::contract::*;
use harewire_core::log::{
    PROJECT, SUMMARY, State, forget_grant, numbered, read_project, state, totals, touched, undoable,
};
use harewire_core::run::{now_ms, undo_request};
use serde_json::Value;
use std::path::Path;

fn joined(problems: Vec<String>) -> String {
    problems.join("; ")
}

pub fn store(project: &Project) -> Result<Box<dyn StorePlugin>, String> {
    open_store(&project.config, &registry()).map_err(joined)
}

/// A copied log is still readable. Only the original project may act on its absolute paths.
pub(crate) fn check_project(project: &Project, events: &[Event]) -> Result<(), String> {
    let Some(first) = events.first() else { return Ok(()) };
    let here = &project.config.dir;
    let origin = first.data["project"]
        .as_str()
        .map(Path::new)
        .or_else(|| first.data["copy"]["project"].as_str().and_then(|p| Path::new(p).parent()));
    let there = match origin {
        Some(dir) if place(dir) == place(here) => return Ok(()),
        Some(dir) => dir,
        None => {
            // Old logs only name the workspace. A task may run in a subfolder of this project.
            let workspace = first.data["task"]["workspace"].as_str().ok_or("this session has no readable workspace")?;
            let dir = Path::new(workspace);
            if Path::new(&place(dir)).starts_with(place(here)) {
                return Ok(());
            }
            dir
        }
    };
    Err(format!(
        "this session belongs to {}. This project is {}. Return to the original project or start a new session here",
        safe(&there.display().to_string()),
        here.display()
    ))
}

pub(crate) fn ago(ms: u64) -> String {
    let s = now_ms().saturating_sub(ms) / 1000;
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

/// Runs without the project's own log. The one where something last happened comes first.
pub fn all_runs(store: &mut dyn StorePlugin) -> Result<Vec<String>, String> {
    Ok(store.runs()?.into_iter().filter(|r| r != PROJECT).collect())
}

/// `last`, a number from `harewire sessions`, or the beginning of an id.
pub fn find_run(store: &mut dyn StorePlugin, which: &str) -> Result<String, String> {
    if store.events(which).is_ok_and(|e| !e.is_empty()) && which != PROJECT {
        return Ok(which.into());
    }
    let runs = all_runs(store)?;
    if runs.is_empty() {
        return Err("there are no sessions in this project yet".into());
    }
    if which == "last" {
        return last_run(store, false);
    }
    if let Ok(n) = which.parse::<usize>()
        && let Some(run) = numbered(store)?.get(n.wrapping_sub(1))
    {
        return Ok(run.clone());
    }
    let fits: Vec<_> = runs.iter().filter(|r| r.starts_with(which)).collect();
    match fits[..] {
        [one] => Ok(one.clone()),
        [] => Err(format!("no session `{which}` in this store. `harewire sessions` lists them")),
        _ => Err(format!("`{which}` fits {} sessions. Give more of the id", fits.len())),
    }
}

/// The run where something last happened. The tries of a comparison are nobody's last work, and `harewire sessions` does
/// not list them either. `work`: a run that only brought files in from a copy is not meant.
pub fn last_run(store: &mut dyn StorePlugin, work: bool) -> Result<String, String> {
    for run in all_runs(store)? {
        let events = store.events(&run)?;
        let is = |what: &str| events.first().is_some_and(|e| e.data[what].is_object());
        if !is("comparison") && !is("practice") && !(work && is("applied")) {
            return Ok(run);
        }
    }
    Err("there are only tries of comparisons in this project. Say which one: `harewire compare <number>` shows them"
        .into())
}

/// What was asked, in the person's words.
pub fn asked(events: &[Event]) -> String {
    in_one_line(events.first().and_then(|e| e.data["task"]["goal"].as_str()).unwrap_or_default())
}

fn in_one_line(goal: &str) -> String {
    safe(goal).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first `most` letters, for a person.
pub(crate) fn first_words(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

pub fn runs(project: &Project, most: usize, screen: &Screen) -> Result<(), String> {
    let mut store = store(project)?;
    let all = all_runs(&mut *store)?;
    if all.is_empty() {
        println!("No sessions in this project yet. Try: harewire \"what is in this folder?\"");
        return Ok(());
    }
    let numbers = numbered(&mut *store)?;
    let number = |run: &str| numbers.iter().position(|r| r == run).map_or(0, |n| n + 1);
    // A few events of each run, not all of them.
    let (tries, heads): (Vec<Head>, Vec<Head>) =
        store.heads(SUMMARY)?.into_iter().filter(|h| h.run != PROJECT).partition(|h| {
            let of = |what: &str| h.events.first().is_some_and(|e| e.data[what].is_object());
            most != usize::MAX && (of("comparison") || of("practice"))
        });
    let judged = if most == usize::MAX { compare::judged(&mut *store)? } else { Default::default() };
    let (mut used, mut usd, mut unpriced) = (0, 0.0, false);
    for head in heads.iter().take(most) {
        let find = |kind: &str| head.events.iter().find(|e| e.kind == kind);
        let created = find("run.created").map_or(Value::Null, |e| e.data.clone());
        let how = state(&head.run, &head.events);
        let end = find("run.finished").filter(|_| how == State::Ended);
        let word = match (how, end) {
            (State::Working, _) => "working",
            (State::Waiting, _) => "waiting",
            (_, Some(e)) => match (e.data["status"].as_str().unwrap_or_default(), e.data["checked"].as_str()) {
                ("done", _) if created["applied"].is_object() => "applied",
                ("done", Some("passed")) if created["comparison"].is_object() => {
                    match judged.get(&head.run).map(|t| t.how) {
                        Some(How::Passed) => "checked",
                        Some(How::Failed) => "failed",
                        _ => "unchecked",
                    }
                }
                ("done", Some("passed")) => "checked",
                ("done", _) => "finished",
                ("budget", _) => "budget",
                ("cancelled", _) => "stopped",
                _ => "failed",
            },
            _ => "cut off",
        };
        // Its last event has the sums. Runs without an end, and those from before there were sums, are read in full.
        let sums = match end.map(|e| &e.data["all"]).filter(|a| a.is_object()) {
            Some(all) => all.clone(),
            None => totals(&store.events(&head.run)?),
        };
        let (tokens_used, cost) = (sums["tokens"].as_u64().unwrap_or(0), sums["usd"].as_f64());
        let requests = sums["requests"].as_u64().unwrap_or(1);
        let mut notes = String::new();
        if requests > 1 {
            notes += &format!(" (+{} more)", requests - 1);
        }
        if let Some((parent, step)) = crate::fork::comes_from(&created) {
            notes += &format!(" (from session {}, step {step})", number(&parent));
        } else if created["copy"].is_object() {
            notes += " (in a copy)";
        }
        println!(
            "{:>3}  {:<11} {:<9} {:<14} {}{}",
            number(&head.run),
            ago(head.ts),
            word,
            if tokens_used > 0 { money(cost) } else { String::new() },
            first_words(&in_one_line(created["task"]["goal"].as_str().unwrap_or_default()), 70),
            screen.dim(&notes)
        );
        used += tokens_used;
        usd += cost.unwrap_or(0.0);
        unpriced |= tokens_used > 0 && cost.is_none();
    }
    if heads.len() > most {
        println!("     and {} older ones. `harewire sessions --all` shows them", heads.len() - most);
    }
    if !tries.is_empty() {
        let (notes, tries): (Vec<_>, Vec<_>) =
            tries.iter().partition(|h| h.events.first().is_some_and(|e| e.data["practice"].is_object()));
        if !tries.is_empty() {
            println!("     and {} tries in comparisons: `harewire compare`", tries.len());
        }
        if !notes.is_empty() {
            println!("     and {} sessions that wrote notes for practice: `harewire practice`", notes.len());
        }
    }
    if used > 0 {
        let more = if unpriced { " plus calls with an unknown price" } else { "" };
        println!("\n{}", screen.dim(&format!("Shown here: {}, {}{more}", tokens(used), money(Some(usd)))));
    }
    println!(
        "{}",
        screen.dim(
            "harewire show <number>: what happened · harewire chat <number>: go on with it · harewire undo <number>"
        )
    );
    Ok(())
}

/// For a live copy, preview the whole transfer. Otherwise show the last request with changes.
pub fn show_changes(project: &Project, run: &str, screen: &Screen) -> Result<(), String> {
    let mut store = store(project)?;
    let events = store.events(run)?;
    if let Some(copy) = Copy::of_run(events.first()) {
        if copy.folder.is_dir()
            && crate::trust::place(&copy.project) == crate::trust::place(&project.file)
            && !events[0].data["practice"].is_object()
        {
            let mut snapshot = open_snapshot(&project.config, &registry()).map_err(joined)?;
            let plan = copies::prepare(project, &copy, &events, &mut *store, &mut *snapshot)?;
            println!("{}", screen.dim(&format!("Whole copy, {}. Plan for `harewire apply`.", copy.folder.display())));
            if !plan.blocked.is_empty() {
                println!("Cannot apply this copy. {}", safe(&plan.blocked.join(" ")));
            } else if plan.changes.is_empty() {
                println!("The project already has all of it.");
            }
            if !plan.notes.is_empty() {
                println!("{}", safe(&plan.notes));
            }
            return show_files(&plan.changes, &mut *snapshot, screen);
        }
        println!("No transfer preview is available for this copy.");
    }
    let Some(t) = touched(&events).into_iter().rfind(|t| !t.changes.is_empty() || !t.unsure.is_empty()) else {
        if state(run, &events) == State::CutOff {
            println!("The session stopped before it finished. Check the files before using `harewire undo`.");
        } else {
            println!("No files were changed.");
        }
        return Ok(());
    };
    let mut snapshot = open_snapshot(&project.config, &registry()).map_err(joined)?;
    let take = events.first().is_some_and(|e| e.data["applied"].is_object());
    let end = events.iter().rfind(|e| e.kind == "run.finished");
    if take && !end.is_some_and(|e| e.data["status"] == "done") {
        let note = match end {
            Some(_) => "Applying failed. This was the plan. Nothing was applied.",
            None if t.undone => "Applying was cut off and then undone. This was the plan.",
            None => {
                "Applying was cut off. This was the plan. Check the files or use `harewire undo` to undo what was applied."
            }
        };
        println!("{}", screen.dim(note));
    } else if t.undone {
        println!("{}", screen.dim("These changes were taken back."));
    }
    if !take {
        println!("{}", screen.dim("Last request with file changes:"));
    }
    show_files(&t.changes, &mut *snapshot, screen)?;
    if !t.unsure.is_empty() {
        println!("\nUnsure who changed these files. Review them before using `--unsure`.");
        show_files(&t.unsure, &mut *snapshot, screen)?;
    }
    Ok(())
}

fn show_files(changes: &[Change], snapshot: &mut dyn SnapshotPlugin, screen: &Screen) -> Result<(), String> {
    for c in changes {
        if c.path.ends_with('/') {
            println!("\n{}", screen.bold(&describe(c)));
            continue;
        }
        let mut side = |id: &Option<String>| match id {
            Some(id) => snapshot.text(id).map(|t| t.ok_or(())),
            None => Ok(Ok(String::new())),
        };
        match (side(&c.before)?, side(&c.after)?) {
            (Ok(before), Ok(after)) => {
                println!("\n{} {}", screen.bold(&describe(c)), screen.dim(&change_size(Some(&before), Some(&after))));
                screen.show_diff(&before, &after).iter().for_each(|l| println!("  {l}"));
            }
            _ => println!("\n{} {}", screen.bold(&describe(c)), screen.dim("not text")),
        }
    }
    Ok(())
}

pub fn take_back(project: &Project, run: &str, unsure: bool) -> Result<String, String> {
    take_back_request(project, run, None, unsure)
}

pub(crate) fn take_back_request(
    project: &Project,
    run: &str,
    request: Option<u64>,
    unsure: bool,
) -> Result<String, String> {
    let mut store = store(project)?;
    // Whatever comes of it, say which work it is about.
    let events = store.events(run)?;
    check_project(project, &events)?;
    let mut snapshot = open_snapshot(&project.config, &registry()).map_err(joined)?;
    let number = numbered(&mut *store).ok().and_then(|all| all.iter().position(|r| r == run));
    let name = number.map_or_else(|| run.to_string(), |n| (n + 1).to_string());
    let about = |goal: &str| format!("{name} \"{}\"", first_words(&in_one_line(goal), 50));
    let t = undo_request(&mut *store, &mut *snapshot, run, request, unsure).map_err(|e| {
        let events = store.events(run).unwrap_or_default();
        let goal = undoable(&events).map_or_else(|| asked(&events), |t| t.asked);
        format!("{}: {e}", about(&goal))
    })?;
    let about = about(&t.asked);
    // The same names as in the project, and nothing in the project changed.
    let place = if Copy::of_run(events.first()).is_some() { ", in its copy only," } else { "" };
    let mut text = format!(
        "{about}{place}: took back {}",
        t.changes.iter().filter(|c| !c.path.ends_with('/')).map(back).collect::<Vec<_>>().join(", ")
    );
    if !t.unsure.is_empty() {
        let files: Vec<_> = t.unsure.iter().map(|c| safe(&c.path)).collect();
        text += &format!(
            "\nNot taken back, because a crash makes it unclear who changed them: {}. `harewire undo {name} --unsure` takes these back too.",
            files.join(", ")
        );
    }
    Ok(text)
}

/// Taken back, a new file is gone and a deleted one is there again.
fn back(c: &Change) -> String {
    let what = match (&c.before, &c.after) {
        (None, _) => "removed",
        (_, None) => "brought back",
        _ => "as it was",
    };
    format!("{} ({what})", safe(&c.path))
}

pub fn allowed(project: &Project, forget: Option<&str>) -> Result<(), String> {
    let mut store = store(project)?;
    let grants = read_project(&mut *store)?.grants;
    if let Some(which) = forget {
        let by_number = which.parse::<usize>().ok().and_then(|n| grants.get(n.wrapping_sub(1)));
        let grant =
            by_number.or_else(|| grants.iter().find(|g| *g == which)).ok_or(format!("`{which}` is not in the list"))?;
        forget_grant(&mut *store, grant)?;
        println!("Forgotten: {}", safe(grant));
        return Ok(());
    }
    println!("From {}:", project.file.display());
    println!("  {}", if project.allow.is_empty() { "(nothing)".into() } else { project.allow.join("\n  ") });
    for used in project.skills.iter().filter(|u| !u.allowed.is_empty()) {
        println!("\nFrom the skill {0}, until you say `harewire skills off {0}`:", used.skill.name);
        used.allowed.iter().for_each(|g| println!("  {}", safe(g)));
    }
    println!("\nWhat you said yes to for this project:");
    if grants.is_empty() {
        println!("  (nothing)");
    }
    for (i, g) in grants.iter().enumerate() {
        println!("  {}  {}", i + 1, safe(g));
    }
    if !grants.is_empty() {
        println!("\nTake one away with: harewire allowed --forget <number>");
    }
    Ok(())
}
