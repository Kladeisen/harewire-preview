//! Reading a run back from its events. The log is the only state there is: budgets left, the
//! conversation, what a person agreed to and what can be undone are all worked out here.

use crate::contract::*;
use crate::proc::working;
use crate::run::{Status, Task};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// The project's own log: remembered grants and the tool descriptions a person has seen.
pub const PROJECT: &str = "project";

pub(crate) struct OpenCall {
    pub call: String,
    pub tool: String,
    pub at: Option<u64>,
    pub file: Option<String>,
}

/// What the events say about a run.
#[derive(Default)]
pub(crate) struct Past {
    /// Of the latest request. Its goal is what was asked last.
    pub task: Task,
    /// What the run began with.
    pub goal: String,
    pub attempts: u64,
    pub finished: Option<Status>,

    // Since the latest request began.
    pub steps: u32,
    pub used: Duration,
    pub spent: Spent,
    /// Times the checks failed and the model was told.
    pub sent_back: u32,
    /// The last answer was incomplete and still needs its one retry.
    pub incomplete: bool,
    /// Unresolved starts by check number. The workspace can change between attempts.
    pub checks: BTreeMap<u64, Value>,

    pub calls: Vec<PastCall>,
    /// Calls with no outcome. A recorded post-call snapshot no longer needs recovery.
    pub open: Vec<OpenCall>,
    /// What the replies showed of files.
    pub saw: Vec<Saw>,
    pub saved: Vec<Value>,
    pub story: Vec<Entry>,
    /// Said by a person, not saved by the loop.
    pub message: Option<String>,
    /// "This session" answers.
    pub grants: Vec<String>,
    /// File changes were taken back and the model has not been told.
    pub undone: bool,
    /// Part of the story happened in another run.
    pub forked: bool,
    /// Digest of the instructions and tools the model was told last.
    pub told: Option<String>,
}

/// Tokens and money. `None` is "not known", which is not the same as nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spent {
    pub calls: u64,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    /// What the calls with a known price cost.
    pub usd: f64,
    /// Models whose price is not known.
    pub unpriced: Option<String>,
    pub estimated: bool,
}

impl Spent {
    pub fn add(&mut self, used: &Used) {
        self.calls += 1;
        self.input += used.input;
        self.cached += used.cached;
        self.output += used.output;
        self.estimated |= used.estimated;
        match used.usd {
            Some(usd) => self.usd += usd,
            None => self.unpriced = Some(used.model.clone()),
        }
    }
    pub fn tokens(&self) -> u64 {
        self.input + self.output
    }
    /// The total, only if all of it is known.
    pub fn cost(&self) -> Option<f64> {
        (self.calls > 0 && self.unpriced.is_none()).then_some(self.usd)
    }
    /// Everything a list of events says was used.
    pub fn of<'a>(events: impl IntoIterator<Item = &'a Event>) -> Spent {
        let mut spent = Spent::default();
        for used in events.into_iter().filter(|e| e.kind == "said").filter_map(used) {
            spent.add(&used);
        }
        spent
    }
}

fn used(said: &Event) -> Option<Used> {
    serde_json::from_value(said.data["used"].clone()).ok()
}

/// A person asked for something here. Checks that failed are part of the same request.
fn begins_request(e: &Event) -> bool {
    e.kind == "run.created" || e.kind == "message" && e.data["from"] == "person"
}

/// The events of the latest request.
pub fn latest_request(events: &[Event]) -> &[Event] {
    &events[events.iter().rposition(begins_request).unwrap_or(0)..]
}

/// A run as one story. For a fork that is what came before the cut, as its parent wrote it down, and then its own events.
pub fn whole(events: &[Event]) -> Result<Cow<'_, [Event]>, String> {
    let before = events.first().and_then(|e| e.data["from"]["events"].as_u64()).unwrap_or(0);
    if before == 0 {
        return Ok(events.into());
    }
    let history = events.get(1).filter(|e| e.kind == "history").map(|e| e.data["events"].clone());
    let mut all: Vec<Event> = history.and_then(|h| serde_json::from_value(h).ok()).unwrap_or_default();
    if all.len() as u64 != before {
        return Err("this fork was cut off before it began. Fork again".into());
    }
    all.push(events[0].clone());
    all.extend_from_slice(&events[2..]);
    Ok(all.into())
}

/// Keep the warning ahead of any output, even when a reader only shows the first line.
pub fn unknown_output(output: &str) -> String {
    format!("outcome unknown: the call may have taken effect, so check before retrying.\n{output}")
}

/// `this_loop` is the loop that will read the result: it gets back only what it wrote itself.
pub(crate) fn read_past(run: &str, events: &[Event], this_loop: &str) -> Result<Past, String> {
    let events = whole(events)?;
    let first = events.first().ok_or_else(|| format!("no session `{run}` in this store"))?;
    let task = |v: &Value| {
        serde_json::from_value::<Task>(v.clone()).map_err(|e| format!("session `{run}` has no readable task: {e}"))
    };
    let mut past = Past { task: task(&first.data["task"])?, ..Default::default() };
    past.goal = past.task.goal.clone();
    past.story.push(Entry::Person { text: past.goal.clone(), from_checks: false });

    let mut intents: BTreeMap<String, Value> = BTreeMap::new();
    let mut loops: Vec<String> = vec![];
    // The clock runs from `run.started` to the last event of that attempt, not while nobody worked on it.
    let (mut started, mut last) = (None, first.ts);
    for (i, e) in events.iter().enumerate() {
        let text = |k: &str| e.data[k].as_str().unwrap_or_default().to_string();
        let mut close = |state, output, is_error| {
            let (call, tool) = (text("call"), text("tool"));
            past.open.retain(|c| c.call != call);
            let args = intents.remove(&call).unwrap_or_else(|| e.data["args"].clone());
            let done = PastCall { call, tool, args, state, output, is_error };
            if !matches!(past.story.last(), Some(Entry::Model { .. })) {
                past.story.push(Entry::Model { text: String::new(), wants: 0, own: None, calls: vec![] });
            }
            if let Some(Entry::Model { calls, .. }) = past.story.last_mut() {
                calls.push(done.clone());
            }
            past.calls.push(done);
        };
        match e.kind.as_str() {
            "run.started" => {
                if let Some(from) = started.replace(e.ts) {
                    past.used += Duration::from_millis(last.saturating_sub(from));
                }
                past.attempts += 1;
                past.finished = None;
                let plugins = e.data["plugins"].as_array().into_iter().flatten().filter_map(Value::as_str);
                let name = plugins.filter_map(|b| b.strip_prefix("loop=")).filter_map(|b| b.split('@').next()).next();
                loops.push(name.unwrap_or_default().to_string());
            }
            "message" | "run.created" if i > 0 => {
                past.checks.clear();
                let from = text("from");
                if begins_request(e) {
                    past.task = task(&e.data["task"])?;
                    (past.steps, past.sent_back, past.used) = (0, 0, Duration::ZERO);
                    past.spent = Spent::default();
                    (past.finished, started) = (None, None);
                    past.undone = false;
                } else if from == "checks" {
                    past.sent_back += 1;
                }
                // Being told why does not earn another try.
                past.incomplete &= from == "harewire";
                let mut words = e.data["text"].as_str();
                if e.kind == "run.created" {
                    // A fork begins here. The model knows what came before, and its call ids are taken. What a person
                    // allowed for that run, and what a loop kept for itself, does not come along.
                    (past.forked, past.attempts, past.message) = (true, 0, None);
                    past.grants.clear();
                    words = e.data["from"]["said"].as_str();
                }
                if let Some(words) = words {
                    let fork = e.kind == "run.created";
                    past.story.push(Entry::Person { text: words.into(), from_checks: !fork && from != "person" });
                    past.message = Some(match past.message.take() {
                        Some(earlier) => format!("{earlier}\n\n{words}"),
                        None => words.into(),
                    });
                }
            }
            "run.finished" => {
                past.finished = serde_json::from_value(e.data["status"].clone()).ok();
                past.sent_back = 0; // somebody who resumes this wants it tried again
                if let Some(from) = started.take() {
                    past.used += Duration::from_millis(e.ts.saturating_sub(from));
                }
            }
            "step" => past.steps += 1,
            "check.started" | "check.finished" | "check.unknown" => {
                if let Some(n) = e.data["n"].as_u64() {
                    if e.kind == "check.started" {
                        past.checks.insert(n, e.data.clone());
                    } else {
                        past.checks.remove(&n);
                    }
                }
            }
            "said" => {
                past.checks.clear();
                if let Some(used) = used(e) {
                    past.spent.add(&used);
                }
                // A transport failure can have a bill without becoming an answer or a new retry allowance.
                let incomplete = e.data["incomplete"].as_str();
                if incomplete != Some("interrupted") {
                    past.incomplete = incomplete.is_some();
                }
                if incomplete.is_none() {
                    past.message = None;
                    past.story.push(Entry::Model {
                        text: text("text"),
                        wants: e.data["wants"].as_u64().unwrap_or(0) as u32,
                        own: loops.last().is_some_and(|l| l == this_loop).then(|| e.data["own"].clone()),
                        calls: vec![],
                    });
                }
            }
            "loop.saved" => {
                past.saved.push(e.data.clone());
                past.message = None;
            }
            "approval" | "tool.changed" => {
                // Move this attempt's start forward. Its waits can never erase earlier work.
                if let Some(from) = &mut started {
                    *from = from.saturating_add(e.data["waited_ms"].as_u64().unwrap_or(0));
                }
                if e.kind == "approval" && e.data["answer"] == "run" {
                    past.grants.extend(strings(&e.data["grants"]));
                }
            }
            "tool.intent" => {
                past.open.push(OpenCall {
                    call: text("call"),
                    tool: text("tool"),
                    at: e.data["at"].as_u64(),
                    file: e.data["file"].as_str().map(str::to_owned),
                });
                intents.insert(text("call"), e.data["args"].clone());
            }
            "files.changed" if e.data["at"].is_u64() => {
                // A crash between the post-check snapshot and its result must not count the same changes twice.
                if let Some(n) = e.data["check"].as_u64()
                    && let Some(start) = past.checks.get_mut(&n)
                {
                    start["at"] = Value::Null;
                }
                if let Some(c) = past.open.iter_mut().find(|c| c.call == e.data["call"]) {
                    c.at = None;
                }
            }
            // Older logs recorded a stopped call as a finished one.
            "tool.outcome" if e.data["killed"] == true => {
                close(CallState::Unknown, unknown_output(&text("output")), true)
            }
            "tool.outcome" => {
                close(CallState::Done, text("output"), e.data["is_error"].as_bool().unwrap_or(true));
                past.saw.extend(serde_json::from_value::<Saw>(e.data["saw"].clone()));
            }
            "tool.denied" => close(CallState::Denied, text("output"), true),
            "tool.unknown" => close(CallState::Unknown, text("output"), true),
            "undo.finished" => past.undone |= e.data["ok"] == true,
            "told" => past.told = Some(text("digest")),
            _ => {}
        }
        // Written down after the fact, so it says nothing about how long the work took.
        if e.data["late"] != true {
            last = e.ts;
        }
    }
    if let Some(from) = started {
        past.used += Duration::from_millis(last.saturating_sub(from));
    }
    if past.forked || loops.iter().any(|l| l != this_loop) {
        past.saved.clear();
    }
    Ok(past)
}

// ---- going back ----------------------------------------------------------------------------

/// A place in a run from which another run can go on: just before a model call.
pub struct Cut {
    pub run: String,
    /// Which model call, counted from 1 through the whole run.
    pub step: u64,
    /// The request that call belonged to.
    pub task: Task,
    /// In the middle of that request. Otherwise it is cut off too, and what is asked now takes its place.
    pub midway: bool,
    /// The folder at that moment, by the snapshot plugin's own name for it. `None`: not remembered.
    pub at: Option<u64>,
    /// What was not remembered at that moment, in words.
    pub skipped: Vec<String>,
    /// `copy` in the `run.created` this step belongs to, as whoever made that run wrote it.
    pub copy: Option<Value>,
    /// The parent's events up to there, without what only its own bookkeeping needs.
    pub history: Vec<Event>,
    /// File changes had been taken back and the model has not been told.
    pub undone: bool,
    /// Calls that may have changed something outside the folder. No copy takes that back.
    pub outside: Vec<Outside>,
}

pub struct Outside {
    pub tool: String,
    pub args: Value,
    /// It ran after the cut, so the model will not know about it.
    pub later: bool,
}

/// What of a run its forks take along: enough to tell the story again.
const HISTORY: &[&str] = &[
    "run.created",
    "message",
    "run.started",
    "run.finished",
    "step",
    "said",
    "tool.intent",
    "tool.outcome",
    "tool.denied",
    "tool.unknown",
    "undo.finished",
];

/// Cut a run before its model call number `step`, or before its last request.
pub fn cut(run: &str, events: &[Event], step: Option<u64>) -> Result<Cut, String> {
    let all = whole(events)?;
    let steps: Vec<usize> = (0..all.len()).filter(|i| all[*i].kind == "step").collect();
    let request = |before: usize| all[..before].iter().rposition(begins_request).unwrap_or(0);
    let (i, end) = match step {
        Some(n) => {
            let i = steps.get((n as usize).wrapping_sub(1)).ok_or_else(|| match steps.len() {
                0 => format!("session {run} never asked the model anything, so there is no step to go back to"),
                1 => format!("session {run} has one step, so only --at 1 is possible"),
                most => format!("session {run} has {most} steps, so --at can be 1 to {most}"),
            })?;
            (*i, *i)
        }
        None => {
            let from = request(all.len());
            let i = steps.iter().find(|i| **i > from);
            (
                *i.ok_or("the last request of this session never got to the model, so there is nothing to go back to")?,
                from,
            )
        }
    };
    let task = serde_json::from_value(all[request(i)].data["task"].clone())
        .map_err(|e| format!("session {run} has no readable task: {e}"))?;
    let reaches_out = |e: &&Event| {
        let d = &e.data;
        e.kind == "tool.intent" && d["effect"] != "read" && (d["effect"] == "exec" || !d["file"].is_string())
    };
    let outside = all.iter().enumerate().filter(|(_, e)| reaches_out(e)).map(|(n, e)| Outside {
        tool: e.data["tool"].as_str().unwrap_or_default().into(),
        args: e.data["args"].clone(),
        later: n > end,
    });
    let undone = all[..end].iter().rposition(|e| e.kind == "undo.finished" && e.data["ok"] == true);
    Ok(Cut {
        run: run.into(),
        step: steps.iter().take_while(|s| **s <= i).count() as u64,
        task,
        midway: step.is_some(),
        at: all[i].data["at"].as_u64(),
        skipped: strings(&all[i].data["skipped"]),
        copy: all[..i].iter().rfind(|e| e.kind == "run.created").and_then(|e| e.data.get("copy").cloned()),
        undone: undone.is_some_and(|u| u > request(end)),
        outside: outside.collect(),
        history: all[..end].iter().filter(|e| HISTORY.contains(&&*e.kind)).cloned().collect(),
    })
}

// ---- how a run is doing --------------------------------------------------------------------

/// The kinds of which the newest one each is enough for a list of runs. For `StorePlugin::heads`.
pub const SUMMARY: &[&str] =
    &["run.created", "message", "run.started", "question", "approval", "tool.changed", "run.finished"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Somebody is at work on it now, here or in another program.
    Working,
    /// The same, and a question is open.
    Waiting,
    /// It was not finished and nobody is at work on it.
    CutOff,
    /// See `status` in its last `run.finished`.
    Ended,
}

/// How a run is doing. `events` are all of its events, or the newest of each `SUMMARY` kind.
pub fn state(run: &str, events: &[Event]) -> State {
    let last = |kinds: &[&str]| events.iter().filter(|e| kinds.contains(&&*e.kind)).map(|e| e.seq).max();
    if last(&["run.finished"]) > last(&["run.created", "message", "run.started"]) {
        return State::Ended;
    }
    match working(run) {
        false => State::CutOff,
        true if last(&["question"]) > last(&["approval", "tool.changed", "run.started"]) => State::Waiting,
        true => State::Working,
    }
}

/// What a run came to in all its requests, for the end of its log.
pub fn totals(events: &[Event]) -> Value {
    let count = |f: &dyn Fn(&Event) -> bool| events.iter().filter(|e| f(e)).count();
    let spent = Spent::of(events);
    json!({"requests": count(&begins_request), "steps": count(&|e| e.kind == "step"), "tokens": spent.tokens(),
        "usd": spent.cost(), "estimated": spent.estimated})
}

#[test]
fn a_kill_in_an_older_log_is_also_unknown_on_resume() {
    let events = [
        Event { seq: 1, ts: 1, kind: "run.created".into(), data: json!({"task":{}}) },
        Event {
            seq: 2,
            ts: 2,
            kind: "tool.outcome".into(),
            data: json!({"call":"c", "tool":"t", "output":"halfway", "killed":true}),
        },
    ];
    let call = &read_past("r", &events, "test").unwrap().calls[0];
    assert_eq!(call.state, CallState::Unknown);
    assert!(call.is_error && call.output.contains("outcome unknown") && call.output.contains("halfway"));
}

#[test]
fn waits_belong_to_the_attempt_that_incurred_them() {
    let event = |ts, kind: &str, data| Event { seq: ts, ts, kind: kind.into(), data };
    let events = [
        event(0, "run.created", json!({"task":{}})),
        event(10, "run.started", json!({})),
        event(110, "run.finished", json!({"status":"failed"})),
        event(400, "run.started", json!({})),
        event(700, "approval", json!({"waited_ms":250})),
        event(900, "tool.changed", json!({"waited_ms":180})),
        // The previous attempt was interrupted.
        event(2000, "run.started", json!({})),
        event(2040, "approval", json!({"waited_ms":30})),
        event(2100, "run.finished", json!({"status":"done"})),
    ];
    let active = |n| read_past("r", &events[..n], "test").unwrap().used.as_millis();
    assert_eq!(active(6), 100 + 70);
    assert_eq!(active(8), 100 + 70 + 10);
    assert_eq!(active(9), 100 + 70 + 70);
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

// ---- the project's log ---------------------------------------------------------------------

#[derive(Default)]
pub struct Project {
    /// What a person said yes to for this project.
    pub grants: Vec<String>,
    /// Tool id -> the description a person has seen, for tools whose text comes from outside.
    pub pins: BTreeMap<String, Value>,
    /// What tools want to know again about files, from all runs.
    pub saw: Vec<Saw>,
}

pub fn read_project(store: &mut dyn StorePlugin) -> Result<Project, String> {
    let mut project = Project::default();
    for e in store.events(PROJECT)? {
        match e.kind.as_str() {
            "grant.added" => {
                for g in strings(&e.data["grants"]) {
                    if !project.grants.contains(&g) {
                        project.grants.push(g);
                    }
                }
            }
            "grant.removed" => {
                let gone = strings(&e.data["grants"]);
                project.grants.retain(|g| !gone.contains(g));
            }
            "tool.pinned" => {
                project.pins.insert(e.data["tool"].as_str().unwrap_or_default().into(), e.data["spec"].clone());
            }
            "file.known" => project.saw.extend(serde_json::from_value::<Saw>(e.data["saw"].clone())),
            _ => {}
        }
    }
    Ok(project)
}

/// Take back a "this project" answer.
pub fn forget_grant(store: &mut dyn StorePlugin, grant: &str) -> Result<(), String> {
    store.append(PROJECT, crate::run::now_ms(), "grant.removed", &json!({"grants": [grant]})).map(|_| ())
}

/// The runs of this project in the order they were made: the first one is number 1. It is written down in the project's
/// own log when somebody first asks, and from then on a run keeps its place, whatever happens in it and whatever the
/// clock does.
pub fn numbered(store: &mut dyn StorePlugin) -> Result<Vec<String>, String> {
    let read = |store: &mut dyn StorePlugin| {
        let (mut list, mut seen) = (vec![], BTreeSet::new());
        for e in store.events(PROJECT)?.iter().filter(|e| e.kind == "run.numbered") {
            list.extend(strings(&e.data["runs"]).into_iter().filter(|r| seen.insert(r.clone())));
        }
        Ok::<Vec<String>, String>(list)
    };
    let list = read(store)?;
    let mut new = vec![];
    for run in store.runs()?.into_iter().filter(|r| r != PROJECT && !list.contains(r)) {
        new.push((store.events(&run)?.first().map_or(0, |e| e.ts), run));
    }
    if new.is_empty() {
        return Ok(list);
    }
    new.sort();
    let new: Vec<_> = new.into_iter().map(|(_, run)| run).collect();
    store.append(PROJECT, crate::run::now_ms(), "run.numbered", &json!({"runs": new}))?;
    // Read again: another harewire may have done the same just now, and what was written first counts.
    read(store)
}

// ---- file changes --------------------------------------------------------------------------

/// What one request did to files.
pub struct Touched {
    /// The event that began the request.
    pub request: u64,
    pub asked: String,
    /// One entry per path, first `before` to last `after`.
    pub changes: Vec<Change>,
    /// Somebody else may have had a hand in these: seen after a crash, or without a look at the files just before.
    /// No path is in both lists.
    pub unsure: Vec<Change>,
    /// Files somebody else changed between two calls. `changes` goes back to their last version, no further.
    pub shared: Vec<String>,
    /// All of it was taken back. After an undo of a part, the lists have only what is left.
    pub undone: bool,
    /// What could not be remembered.
    pub skipped: Vec<String>,
}

/// One change per path, from where it started to where it ended. If a change does not begin where the one before
/// it ended, somebody else was at the file in between: then it starts from theirs, and the path is in `shared`.
fn net(all: Vec<Change>, shared: &mut Vec<String>) -> Vec<Change> {
    let mut net: Vec<Change> = vec![];
    for c in all {
        match net.iter_mut().find(|n| n.path == c.path) {
            Some(n) if n.after == c.before => n.after = c.after,
            Some(n) => {
                shared.push(c.path.clone());
                *n = c;
            }
            None => net.push(c),
        }
    }
    net.retain(|c| c.before != c.after);
    net
}

/// What an undo is about: the latest request that still has file changes.
pub fn undoable(events: &[Event]) -> Option<Touched> {
    touched(events).into_iter().rfind(|t| !t.undone && !(t.changes.is_empty() && t.unsure.is_empty()))
}

/// File changes per request, oldest first.
pub fn touched(events: &[Event]) -> Vec<Touched> {
    // To Windows `Readme` and `README` are one file.
    let key = |path: &str| path.to_lowercase();
    let changes_of = |e: &Event| serde_json::from_value::<Vec<Change>>(e.data["changes"].clone()).unwrap_or_default();
    #[derive(Default)]
    struct Notes {
        doubt: BTreeSet<String>,
        gone: Vec<Change>,
    }
    let mut all: Vec<(Touched, Notes)> = vec![];
    let mut trying: BTreeSet<String> = BTreeSet::new(); // what the undo that is under way is about
    for e in events {
        if begins_request(e) {
            let asked = e.data["task"]["goal"].as_str().unwrap_or_default().to_string();
            let (changes, unsure, shared, skipped) = (vec![], vec![], vec![], vec![]);
            let t = Touched { request: e.seq, asked, changes, unsure, shared, undone: false, skipped };
            all.push((t, Notes::default()));
        }
        match e.kind.as_str() {
            "files.changed" => {
                let Some((now, notes)) = all.last_mut() else { continue };
                let changes = changes_of(e);
                if e.data["unsure"] == true {
                    notes.doubt.extend(changes.iter().map(|c| key(&c.path)));
                }
                now.changes.extend(changes);
                now.skipped.extend(strings(&e.data["skipped"]));
            }
            "undo.started" => trying = changes_of(e).iter().map(|c| key(&c.path)).collect(),
            "undo.finished" if e.data["ok"] == true => {
                let Some((t, notes)) = all.iter_mut().find(|(t, _)| t.request == e.data["request"]) else { continue };
                let so_far = net(std::mem::take(&mut t.changes), &mut t.shared);
                let (gone, left) = so_far.into_iter().partition(|c| trying.contains(&key(&c.path)));
                t.changes = left;
                notes.gone.extend::<Vec<_>>(gone);
                notes.doubt.retain(|p| !trying.contains(p));
                t.shared.retain(|p| !trying.contains(&key(p)));
            }
            _ => {}
        }
    }
    let finish = |(mut t, notes): (Touched, Notes)| {
        let left = net(std::mem::take(&mut t.changes), &mut t.shared);
        if left.is_empty() && !notes.gone.is_empty() {
            (t.changes, t.undone) = (notes.gone, true);
            return t;
        }
        // A folder is as doubtful as what is in it.
        let doubtful = |path: &str| {
            let path = key(path);
            notes.doubt.contains(&path) || path.ends_with('/') && notes.doubt.iter().any(|d| d.starts_with(&path))
        };
        (t.unsure, t.changes) = left.into_iter().partition(|c| doubtful(&c.path));
        t.shared.retain(|p| !doubtful(p));
        t
    };
    all.into_iter().map(finish).collect()
}
