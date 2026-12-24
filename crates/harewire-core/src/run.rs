//! One run: start it, go on with it, say something more, check the result, take its changes back.
//!
//! Everything is an event in the store. On a tool call the order is fixed:
//! policy -> person, if the policy says so -> `tool.intent` committed -> tool runs -> `tool.outcome` or `tool.unknown`
//! -> loop hears back. So a `tool.intent` with nothing after it means nobody knows what happened. `resume`
//! writes that down as `tool.unknown`, and no call id is ever run twice.

use crate::assembly::{PluginSet, Rest};
use crate::contract::*;
use crate::frontend::Frontend;
use crate::host::{LoopHost, Tools};
use crate::log::{Cut, Past, Spent, Touched, read_past, read_project, totals, undoable};
use crate::proc::{Cancel, RunLock, Stop};
use crate::stdio::scrub;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// One request: what is wanted, and what it may do and use up.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub goal: String,
    /// The only directory file tools may touch.
    pub workspace: PathBuf,
    /// What this task may do, read by the policy plugin. Empty means nothing.
    pub grants: Vec<String>,
    pub max_steps: u32,
    pub max_seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_usd: Option<f64>,
    /// How to behave, for the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// All of these must pass before the work counts as done.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
    /// How often the model may be sent back when they fail.
    #[serde(skip_serializing_if = "is_zero")]
    pub max_fixes: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A tool call the task itself makes to see whether the work is right. It passes if it is not an error.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Check {
    /// For people and for the model, such as the command line.
    pub name: String,
    /// The tool plugin that runs it.
    pub tool: String,
    pub args: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Done,
    Failed,
    Cancelled,
    Budget,
}

/// What the task's own checks said. A model's word for it is not a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Checked {
    Passed,
    Failed,
    /// There were none, or it never got that far.
    No,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub run: String,
    pub status: Status,
    /// The final answer, or why there is none.
    pub text: String,
    pub checked: Checked,
    pub steps: u32,
    pub seconds: f64,
    pub spent: Spent,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Refuse a task these plugins cannot do as written, by name, before anything runs.
pub fn fits(plugins: &PluginSet, task: &Task) -> Result<(), String> {
    if task.max_steps == 0 || task.max_seconds == 0 {
        return Err("max_steps and max_seconds must be at least 1".into());
    }
    let the_loop = plugins.the_loop();
    if (task.max_tokens.is_some() || task.max_usd.is_some()) && !the_loop.version.satisfies(Version(1, 1)) {
        return Err(format!(
            "loop plugin `{}` speaks loop {} and does not report tokens, so a token or money budget cannot be kept. \
             Take the budget out, or use a loop that speaks 1.1",
            the_loop.id, the_loop.version
        ));
    }
    for check in &task.checks {
        if !plugins.tools.iter().any(|t| t.name == check.tool) {
            return Err(format!(
                "the check `{}` needs the tool plugin `{}`, which is not in this config",
                check.name, check.tool
            ));
        }
    }
    Ok(())
}

fn log(plugins: &mut PluginSet, frontend: &mut dyn Frontend, run: &str, kind: &str, data: Value) -> Result<(), String> {
    let data = crate::stdio::scrub_value(&data, &plugins.secrets);
    let ts = now_ms();
    let seq = plugins.store.append(run, ts, kind, &data)?;
    frontend.event(&Event { seq, ts, kind: kind.into(), data });
    Ok(())
}

fn past_of(plugins: &mut PluginSet, run: &str) -> Result<Past, String> {
    let id = plugins.the_loop().id.clone();
    read_past(run, &plugins.store.events(run)?, &id)
}

fn valid_id(run: &str) -> Result<(), String> {
    match !run.is_empty() && run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        true => Ok(()),
        false => Err(format!("`{run}` is not a session id")),
    }
}

/// A name no other run has.
pub fn new_id() -> String {
    format!("r{:x}-{:04x}", now_ms(), RandomState::new().hash_one(0) as u16)
}

/// Where a run comes from, when a person did not simply ask for something.
#[derive(Default)]
pub struct Origin {
    /// Its id, if the caller has to know it beforehand. From `new_id`.
    pub id: Option<String>,
    /// It goes on from here. `task.workspace` must be a copy of the folder as it was at the cut.
    pub cut: Option<Cut>,
    /// The task's goal is what the parent was at work on, not something a person says now. The model hears nothing new.
    pub quietly: bool,
    /// Goes into `run.created` as it is. The core does not read it.
    pub about: Map<String, Value>,
}

const TAKEN_BACK: &str =
    "[The file changes of an earlier request were taken back. Look at the files again before relying on them.]\n\n";

/// Start a new run of `task`. `Err` means it never started.
pub fn start(
    plugins: &mut PluginSet,
    task: Task,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
) -> Result<Outcome, String> {
    begin(plugins, task, Origin::default(), cancel, frontend)
}

/// The same for a run that comes from somewhere.
pub fn begin(
    plugins: &mut PluginSet,
    mut task: Task,
    origin: Origin,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
) -> Result<Outcome, String> {
    fits(plugins, &task)?;
    let ws = std::path::absolute(&task.workspace).map_err(|e| format!("bad workspace path: {e}"))?;
    std::fs::create_dir_all(&ws).map_err(|e| format!("cannot create workspace {}: {e}", ws.display()))?;
    task.workspace = ws;

    let run = origin.id.unwrap_or_else(new_id);
    valid_id(&run)?;
    let _lock = RunLock::take(&run)?;
    let mut created = json!({"run": run, "task": task, "project": plugins.project});
    let mut history = vec![];
    if let Some(cut) = origin.cut {
        if !cut.history.is_empty() {
            knows_the_past(plugins)?;
        }
        history = cut.history;
        let words = if cut.undone { format!("{TAKEN_BACK}{}", task.goal) } else { task.goal.clone() };
        created["from"] = json!({"run": cut.run, "step": cut.step, "events": history.len(),
            "said": (!origin.quietly).then_some(words)});
    }
    for (key, value) in origin.about {
        created[key] = value;
    }
    log(plugins, frontend, &run, "run.created", created)?;
    if !history.is_empty() {
        log(plugins, frontend, &run, "history", json!({"events": history}))?;
    }
    attempt(plugins, &run, cancel, frontend, None)
}

/// Can these plugins go on with a conversation? A loop that speaks 1.0 begins every run from nothing.
pub fn knows_the_past(plugins: &PluginSet) -> Result<(), String> {
    let the_loop = plugins.the_loop();
    match the_loop.version.satisfies(Version(1, 1)) {
        true => Ok(()),
        false => Err(format!(
            "loop plugin `{}` speaks loop {} and cannot go on with a conversation; that needs 1.1",
            the_loop.id, the_loop.version
        )),
    }
}

/// Continue a run that crashed, failed or was cancelled. Never repeats a tool call.
pub fn resume(
    plugins: &mut PluginSet,
    run: &str,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
) -> Result<Outcome, String> {
    resume_with(plugins, run, cancel, frontend, |_| None)
}

/// Refresh just the instructions for this attempt, using the saved request under the run lock.
pub fn resume_with(
    plugins: &mut PluginSet,
    run: &str,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
    refresh: impl FnOnce(&Task) -> Option<String>,
) -> Result<Outcome, String> {
    valid_id(run)?;
    let _lock = RunLock::take(run)?;
    let past = past_of(plugins, run)?;
    match past.finished {
        Some(Status::Done) => return Err(format!("session {run} is already done")),
        Some(Status::Budget) => return Err(format!("session {run} used up its budget; start a new one")),
        Some(Status::Failed | Status::Cancelled) | None => {}
    }
    fits(plugins, &past.task)?;
    let instructions = refresh(&past.task);
    settle(plugins, run, past, frontend)?;
    attempt(plugins, run, cancel, frontend, instructions)
}

/// Say something more in a run, whatever state it is in. `task` is this request: its goal is what is said,
/// and its grants and budget replace the earlier ones. The workspace stays the same.
pub fn say(
    plugins: &mut PluginSet,
    run: &str,
    mut task: Task,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
) -> Result<Outcome, String> {
    valid_id(run)?;
    knows_the_past(plugins)?;
    fits(plugins, &task)?;
    let _lock = RunLock::take(run)?;
    let past = past_of(plugins, run)?;
    task.workspace = past.task.workspace.clone();
    let mut text = task.goal.clone();
    if past.undone {
        text = format!("{TAKEN_BACK}{text}");
    }
    settle(plugins, run, past, frontend)?;
    log(plugins, frontend, run, "message", json!({"from": "person", "text": text, "task": task}))?;
    attempt(plugins, run, cancel, frontend, None)
}

/// Write down as unknown what was running when harewire stopped.
fn settle(plugins: &mut PluginSet, run: &str, past: Past, frontend: &mut dyn Frontend) -> Result<(), String> {
    for (kind, data) in recovery(&past, plugins.split().1.snapshot)? {
        log(plugins, frontend, run, kind, data)?;
    }
    Ok(())
}

/// The caller holds the run lock. Undo needs the same evidence as resume, without a running loop.
fn recovery(past: &Past, mut snapshot: Option<&mut dyn SnapshotPlugin>) -> Result<Vec<(&'static str, Value)>, String> {
    let mut events = vec![];
    let mut look = |file: Option<&str>, at: u64| {
        let _writing = RunLock::workspace(&past.task.workspace)?;
        snapshot
            .as_mut()
            .ok_or("no snapshot available for recovery")?
            .take_since(&past.task.workspace, file, at)
            .map_err(|e| format!("cannot recover changes: {e}. Check the files before retrying"))
    };
    for pending in &past.open {
        let (call, tool) = (&pending.call, &pending.tool);
        if let Some(at) = pending.at {
            let taken = look(pending.file.as_deref(), at)?;
            if !taken.changes.is_empty() || !taken.skipped.is_empty() {
                events.push((
                    "files.changed",
                    json!({"call": call, "at": taken.at, "changes": taken.changes,
                    "skipped":taken.skipped, "unsure": true, "late": true}),
                ));
            }
        }
        let output = "outcome unknown: harewire stopped while this was running. It may or may not have \
                      happened, and it was not run again; check before retrying.";
        events.push(("tool.unknown", json!({"call": call, "tool": tool, "output": output, "late": true})));
    }
    for (n, start) in &past.checks {
        if !start["passed"].is_boolean()
            && let Some(at) = start["at"].as_u64()
        {
            // Record even an empty result. A later undo must never attribute subsequent edits to this check.
            let taken = look(None, at)?;
            events.push((
                "files.changed",
                json!({"check": n, "at": taken.at, "changes": taken.changes,
                "skipped": taken.skipped, "unsure": true, "late": true}),
            ));
        }
    }
    Ok(events)
}

fn host<'a>(
    rest: Rest<'a>,
    run: &'a str,
    past: &'a Past,
    cancel: Cancel,
    frontend: &'a mut dyn Frontend,
) -> Result<LoopHost<'a>, String> {
    let project = read_project(rest.store)?;
    let mut grants = [past.task.grants.clone(), past.grants.clone(), project.grants].concat();
    grants.retain(|g| !rest.withdrawn.contains(g));
    let left = Duration::from_secs(past.task.max_seconds).saturating_sub(past.used);
    Ok(LoopHost {
        run,
        task: &past.task,
        store: rest.store,
        policy: rest.policy,
        snapshot: rest.snapshot,
        tool_sets: rest.tools,
        frontend,
        secrets: rest.secrets,
        stop: Stop { cancel, deadline: Instant::now() + left, max_seconds: past.task.max_seconds },
        waited: Duration::ZERO,
        steps: past.steps,
        spent: past.spent.clone(),
        calls: past.calls.clone(),
        saw: [project.saw, past.saw.clone()].concat(),
        halt: None,
        incomplete: None,
        checks: past.checks.clone(),
        grants,
        pins: project.pins,
        tools: Tools::default(),
        skipped: BTreeSet::new(),
        told: past.told.clone(),
    })
}

fn attempt(
    plugins: &mut PluginSet,
    run: &str,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
    instructions: Option<String>,
) -> Result<Outcome, String> {
    let mut past = past_of(plugins, run)?;
    if instructions.is_some() {
        past.task.instructions = instructions;
    }
    let names: Vec<_> = plugins.lineup.iter().map(|m| format!("{}={}@{}", m.contract, m.id, m.version)).collect();
    let part = |(m, name): (&Manifest, &String)| json!({"contract": m.contract, "id": m.id, "version": m.version, "name": name});
    let setup: Vec<_> = plugins.lineup.iter().zip(&plugins.names).map(part).collect();
    let mut begun = json!({"attempt": past.attempts + 1, "plugins": names, "setup": setup});
    for (key, value) in &plugins.about {
        begun[key] = value.clone();
    }
    log(plugins, frontend, run, "run.started", begun)?;
    plugins.tools.iter_mut().for_each(|t| t.tools.refresh());

    let began = Instant::now();
    let (mut first, mut sent_back) = (past.attempts == 0 && !past.forked, past.sent_back);
    let takes_messages = plugins.the_loop().version.satisfies(Version(1, 1));
    let this_loop = plugins.the_loop().id.clone();
    let (the_loop, rest) = plugins.split();
    let mut host = host(rest, run, &past, cancel, frontend)?;

    let mut checked = Checked::No;
    let result = loop {
        // Read again each time round: the log is where the conversation is.
        let now = match host.store.events(run).and_then(|events| read_past(run, &events, &this_loop)) {
            Ok(now) => now,
            Err(e) => break Err(LoopError::Halted(Halt::Store(e))),
        };
        let tools = match host.tools_for_loop().and_then(|tools| host.log_told().map(|()| tools)) {
            Ok(tools) => tools,
            Err(halt) => break Err(halt.into()),
        };
        let job = Job {
            run: run.into(),
            goal: now.goal,
            tools: tools.unwrap_or_else(|| host.tools_told()),
            resume: (!std::mem::take(&mut first)).then_some(Resume { saved: now.saved, calls: now.calls }),
            instructions: past.task.instructions.clone(),
            story: now.story,
            message: now.message,
        };
        let reply = the_loop.run(&job, &mut host);
        if let Some(reason) = host.incomplete.take()
            && host.halt.is_none()
            && reply.is_ok()
        {
            if now.incomplete {
                let why = if reason == "length" {
                    "the answer reached the output limit. Raise `max_output` for this model"
                } else {
                    "the model returned an empty answer"
                };
                break Err(LoopError::Because(Fault::Model, format!("{why} after one retry")));
            }
            host.live(Live::Retry(format!("incomplete answer ({reason})")));
            // The same question would most likely get the same answer.
            let text = if reason == "length" {
                "[Your last answer was cut off at the output limit, where thinking counts too. Nothing in it was used or run. \
                 Think less and work in smaller pieces, for example one file at a time and a long file in several steps.]"
            } else {
                "[Your last answer was empty. Go on with the work, or say how it ended.]"
            };
            if let Err(halt) = host.log("message", json!({"from": "harewire", "text": text})) {
                break Err(halt.into());
            }
            continue;
        }
        let text = match reply {
            Ok(text) if host.halt.is_none() && !past.task.checks.is_empty() => text,
            other => break other,
        };
        let failed = match host.run_checks(sent_back + 1) {
            Ok(failed) => failed,
            Err(why) => break Err(why),
        };
        if failed.is_empty() {
            checked = Checked::Passed;
            break Ok(text);
        }
        checked = Checked::Failed;
        if let Some(why) = host.overrun() {
            break Err(why.into());
        }
        let failed = failed.join("\n\n");
        let first_line = failed.lines().next().unwrap_or_default().trim_start_matches("$ ");
        if !takes_messages {
            let why = format!(
                "the check `{first_line}` failed, and loop plugin `{this_loop}` cannot be sent back to fix it (it speaks loop 1.0)"
            );
            break Err(LoopError::Because(Fault::Work, why));
        }
        if sent_back >= past.task.max_fixes {
            let tries = if sent_back == 0 { String::new() } else { format!(" after {} tries", sent_back + 1) };
            break Err(LoopError::Because(Fault::Work, format!("the check `{first_line}` still fails{tries}")));
        }
        sent_back += 1;
        let text = format!(
            "The work is not done: a check failed. Find the cause, fix it, then finish again. \
             Do not change the check itself. (Attempt {sent_back} of {} to fix it.)\n\n{failed}",
            past.task.max_fixes
        );
        if let Err(halt) = host.log("message", json!({"from": "checks", "text": text})) {
            break Err(halt.into());
        }
    };

    // A halt decides the status whatever the loop claims: it cannot talk its way out of a budget.
    let halt = host.check().err().or(match &result {
        Err(LoopError::Halted(h)) => Some(h.clone()),
        _ => None,
    });
    let limit = halt.clone().or(host.overrun()).and_then(|h| h.limit());
    let (status, text, fault) = match (halt, result) {
        (Some(h @ Halt::Cancelled), _) => (Status::Cancelled, h.to_string(), None),
        (Some(h @ Halt::Store(_)), _) => (Status::Failed, h.to_string(), Some(Fault::Store)),
        (Some(h), _) => (Status::Budget, h.to_string(), None),
        (None, Ok(text)) => (Status::Done, text, None),
        (None, Err(LoopError::Failed(why))) => (Status::Failed, why, None),
        (None, Err(LoopError::Because(fault, why))) => (Status::Failed, why, Some(fault)),
        (None, Err(LoopError::Halted(_))) => unreachable!("taken as halt above"),
    };
    let text = scrub(&text, host.secrets);
    let active = past.used + began.elapsed().saturating_sub(host.waited);
    let seconds = (active.as_secs_f64() * 10.0).round() / 10.0;
    let (steps, spent) = (host.steps, host.spent.clone());
    let mut end = json!({"status": status, "text": text, "steps": steps, "seconds": seconds, "checked": checked});
    if let Some(why) = host.overrun() {
        end["overrun"] = json!(why.to_string());
    }
    if spent.calls > 0 {
        end["tokens"] = json!(spent.tokens());
        end["usd"] = json!(spent.cost());
    }
    if let Some(limit) = limit {
        end["limit"] = limit.into();
    }
    if let Some(fault) = fault {
        end["fault"] = json!(fault);
    }
    drop(host);
    plugins
        .store
        .events(run)
        .and_then(|events| {
            end["all"] = totals(&events);
            log(plugins, frontend, run, "run.finished", end)
        })
        .map_err(|e| format!("session {run}: {text}; and the end was not stored: {e}"))?;
    Ok(Outcome { run: run.into(), status, text, checked, steps, seconds, spent })
}

/// Read a run back.
pub fn trace(store: &mut dyn StorePlugin, run: &str) -> Result<Vec<Event>, String> {
    let events = store.events(run)?;
    if events.is_empty() { Err(format!("no session `{run}` in this store")) } else { Ok(events) }
}

/// Take back the file changes of the latest request in `run` that still has any. All of them or none.
/// `unsure` includes changes that somebody else may have made, and takes a file that others worked on in between
/// back to their last version.
pub fn undo(
    store: &mut dyn StorePlugin,
    snapshot: &mut dyn SnapshotPlugin,
    run: &str,
    unsure: bool,
) -> Result<Touched, String> {
    undo_request(store, snapshot, run, None, unsure)
}

/// Like `undo`, but a confirmation can name the request it was for.
pub fn undo_request(
    store: &mut dyn StorePlugin,
    snapshot: &mut dyn SnapshotPlugin,
    run: &str,
    request: Option<u64>,
    unsure: bool,
) -> Result<Touched, String> {
    valid_id(run)?;
    let _lock = RunLock::take(run)?;
    let mut events = trace(store, run)?;
    let past = read_past(run, &events, "")?;
    for (kind, data) in recovery(&past, Some(snapshot))? {
        let ts = now_ms();
        let seq = store.append(run, ts, kind, &data)?;
        events.push(Event { seq, ts, kind: kind.into(), data });
    }
    // Recovery itself may have found changes from a newer request.
    let latest = undoable(&events);
    if request.is_some() && request != latest.as_ref().map(|t| t.request) {
        return Err(
            "Nothing was taken back. There is newer work or that request was already undone. Check the changes again."
                .into(),
        );
    }
    let mut what = latest.ok_or("there are no file changes to take back in this session")?;
    if unsure {
        let more = std::mem::take(&mut what.unsure);
        what.changes.extend(more);
    } else if !what.shared.is_empty() {
        return Err(format!(
            "nothing was taken back: somebody else changed {} in the middle of the work, and that would be lost. \
             To go back only to that version, say `--unsure`",
            what.shared.join(", ")
        ));
    }
    if what.changes.is_empty() {
        let files: Vec<_> = what.unsure.iter().map(|c| c.path.as_str()).collect();
        return Err(format!(
            "nothing was taken back: it is not certain who changed {}. Take a look, and to take that back too, \
             say `--unsure`",
            files.join(", ")
        ));
    }
    let workspace = past.task.workspace;
    let _writing = RunLock::workspace(&workspace)?;
    snapshot.put_back(&workspace, &what.changes)?;
    // Only now, so that a refusal leaves no trace: the run would become the latest work without any work. Nothing is lost
    // if harewire is killed before this. The same undo can be said again and finds the files as they should be.
    let request = what.request;
    let mut log = |kind, data| store.append(run, now_ms(), kind, &data);
    log("undo.started", json!({"request": request, "changes": what.changes, "late": true}))
        .and_then(|_| log("undo.finished", json!({"request": request, "ok": true, "late": true})))
        .map_err(|e| format!("the files are back, but that could not be written down: {e}. Say it again"))?;
    Ok(what)
}
