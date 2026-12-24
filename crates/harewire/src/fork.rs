//! `harewire fork` and `harewire --copy`: a run in a copy of the folder, from the start or from a step of an earlier run.

use crate::catalogue::level;
use crate::chat::once;
use crate::copies::{Copy, Made, Source, hold, make, remove, room_for, size};
use crate::history::{check_project, store};
use crate::plugins::registry;
use crate::profiles;
use crate::project::{Project, check};
use crate::screen::Screen;
use crate::skills;
use crate::term::{one_line, safe, someone_is_here};
use harewire_core::assembly::open_snapshot;
use harewire_core::contract::Event;
use harewire_core::log::{Cut, Outside, cut};
use harewire_core::proc::RunLock;
use harewire_core::run::{Check, Origin, Outcome, begin, new_id};
use harewire_core::stdio::clip;
use serde_json::{Value, json};
use std::path::Path;

/// `project` for going on with a run: in its copy, if it works in one. Hold on to the lock for as long as that takes.
pub fn setup_for(project: &Project, events: &[Event]) -> Result<(Project, Option<RunLock>), String> {
    check_project(project, events)?;
    let created = events.first();
    if created.is_some_and(|e| e.data["applied"].is_object()) {
        return Err(
            "that is no conversation: it only brought files in from a copy. `harewire undo` takes them back".into()
        );
    }
    // What was allowed for that run was said about the plugins it had then.
    let started = events.iter().rfind(|e| e.kind == "run.started").map(|e| &e.data["digest"]);
    if started != profiles::about(project).get("digest") {
        let of = |v: &Value| serde_json::from_value::<Vec<String>>(v.clone()).unwrap_or_default();
        let said = events.iter().flat_map(|e| match e.kind.as_str() {
            "run.created" | "message" => of(&e.data["task"]["grants"]),
            "approval" => of(&e.data["grants"]),
            _ => vec![],
        });
        // What is allowed on this command line was said about the plugins there are now.
        let project = Project { allow: vec![], ..project.clone() };
        profiles::no_borrowed_yes(&project, &said.collect::<Vec<_>>())?;
    }
    let mut project = project.clone();
    project.withdrawn = skills::withdrawn(&project, events);
    let project = &project;
    match Copy::of_run(created) {
        None => Ok((project.clone(), None)),
        Some(copy) if copy.folder.is_dir() => {
            let hold = hold(&copy.id)?;
            Ok((project.inside(&copy.folder), Some(hold)))
        }
        Some(copy) => Err(format!(
            "the copy this session worked in ({}) was removed, so it cannot go on there. Start from one of its steps in a new copy: \
             harewire fork {}",
            copy.id, copy.run
        )),
    }
}

/// The profile and the model a run was last worked on with, by name.
pub fn worked_with(events: &[Event]) -> (Option<String>, Option<String>) {
    let started = events.iter().rfind(|e| e.kind == "run.started");
    let word = |k: &str| started.and_then(|e| e.data[k].as_str()).map(str::to_string);
    (word("profile"), word("model_name"))
}

/// The effort level that the person had picked for it, if any.
pub fn thought_with(events: &[Event]) -> Option<String> {
    let started = events.iter().rfind(|e| e.kind == "run.started")?;
    started.data["effort"].as_str().and_then(|word| level(word).ok())
}

/// What a model has to know when its earlier work happened in another folder.
pub fn moved(from: &Path, to: &Path) -> String {
    format!(
        "\nThe first part of this conversation happened in {}. You are now in a copy of that folder, {}, as it was at that \
         moment. Use only the copy: where the conversation names the old folder, the copy is meant.",
        from.display(),
        to.display()
    )
}

/// Commands and servers before and after the cut, for a person to think about.
pub fn cannot_be_rewound(outside: &[Outside], screen: &Screen) -> Vec<String> {
    const MOST: usize = 6;
    if outside.is_empty() {
        return vec![];
    }
    let mut out =
        vec!["These ran in the earlier session. What they changed outside the folder is not taken back:".to_string()];
    let line = |o: &Outside| {
        let about = o.args["command"].as_str().map_or_else(|| o.args.to_string(), str::to_string);
        let when = if o.later { "after this step, so the model does not know" } else { "before this step" };
        format!("  {} {}  {}", one_line(&o.tool), clip(&one_line(&about), 100), screen.dim(&format!("({when})")))
    };
    // The ones nobody will be told about matter most.
    let (later, before): (Vec<_>, Vec<_>) = outside.iter().partition(|o| o.later);
    out.extend(later.into_iter().chain(before).take(MOST).map(line));
    if outside.len() > MOST {
        out.push(format!("  and {} more", outside.len() - MOST));
    }
    out
}

pub fn say_left_out(left_out: &[String]) {
    if !left_out.is_empty() {
        let shown: Vec<_> = left_out.iter().take(12).map(|m| safe(m)).collect();
        let more = if left_out.len() > 12 { format!(" and {} more", left_out.len() - 12) } else { String::new() };
        eprintln!("  Not in the copy: {}{more}", shown.join(", "));
    }
}

/// Go back to a step of `run` and on from there. Without `step`: to before its last request.
pub fn fork(
    project: &Project,
    checks: &[String],
    (run, name): (&str, &str),
    step: Option<u64>,
    words: Option<&str>,
) -> Result<Outcome, String> {
    let events = store(project)?.events(run)?;
    check_project(project, &events)?;
    let cut = cut(run, &events, step)?;
    let from = Source::at(&cut)?;
    // The same checks as the run it comes from, or the two could not be compared.
    let mut all: Vec<Check> = cut.task.checks.clone();
    all.extend(checks.iter().map(|c| check(c)).filter(|c| !cut.task.checks.iter().any(|t| t.name == c.name)));
    let screen = Screen::new();
    eprintln!("  Session {name} as it was before step {}, in a copy.", cut.step);
    cannot_be_rewound(&cut.outside, &screen).iter().for_each(|l| eprintln!("  {l}"));
    let goal = words.unwrap_or(&cut.task.goal).to_string();
    work(project, from, Some(cut), &goal, words.is_none(), all)
}

/// A normal request, in a copy of the folder as it is now.
pub fn in_a_copy(project: &Project, goal: &str) -> Result<Outcome, String> {
    let mut snapshot = open_snapshot(&project.config, &registry()).map_err(|p| p.join("; "))?;
    let from = Source::now(&mut *snapshot, &project.config.dir)?;
    drop(snapshot);
    let checks = project.checks.iter().map(|c| check(c)).collect();
    work(project, from, None, goal, false, checks)
}

fn work(
    project: &Project,
    from: Source,
    cut: Option<Cut>,
    goal: &str,
    same_words: bool,
    checks: Vec<Check>,
) -> Result<Outcome, String> {
    let mut task = project.task(goal)?;
    let mut snapshot = open_snapshot(&project.config, &registry()).map_err(|p| p.join("; "))?;
    let whole = snapshot.restore(&from.place, from.at, None)?;
    room_for(whole.bytes)?;
    say_left_out(&from.left_out(&whole.missing));
    let run = new_id();
    let Made { copy, missing, hold: _hold } = make(project, &mut *snapshot, &from, &run, goal, None)?;
    say_left_out(&missing.into_iter().filter(|m| !whole.missing.contains(m)).collect::<Vec<_>>());
    drop(snapshot);
    eprintln!("  {} files, {}, in {}", whole.files, size(whole.bytes), copy.folder.display());

    task.workspace = copy.folder.clone();
    task.checks = checks;
    let names: Vec<_> = task.checks.iter().map(|c| c.name.clone()).collect();
    let mut told = project.tell(&copy.folder, &names, (!someone_is_here()).then_some(&project.grants()));
    if cut.as_ref().is_some_and(|c| !c.history.is_empty()) {
        told += &moved(&from.place, &copy.folder);
    }
    task.instructions = Some(told);
    let origin = Origin {
        id: Some(run.clone()),
        quietly: same_words && cut.as_ref().is_some_and(|c| c.midway),
        cut,
        about: json!({"copy": copy}).as_object().cloned().unwrap_or_default(),
    };
    let done =
        once(&project.inside(&copy.folder), |plugins, cancel, frontend| begin(plugins, task, origin, cancel, frontend));
    // It never started, so nobody needs the copy.
    if done.is_err() && store(project).and_then(|mut s| s.events(&run)).is_ok_and(|e| e.is_empty()) {
        let _ = remove(copy.home());
    }
    done
}

/// `from` of a run, for people: which run, which step.
pub fn comes_from(created: &Value) -> Option<(String, u64)> {
    Some((created["from"]["run"].as_str()?.into(), created["from"]["step"].as_u64()?))
}
