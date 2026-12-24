//! One request in a session: a thread of its own with plugins of its own, and the page as the person's side of it.

use super::http::No;
use super::hub::{Hub, elsewhere, unknown};
use super::source::Wish;
use super::view::{self, Pictures};
use crate::chat::{resume, workspace};
use crate::fork::setup_for;
use crate::setup::build;
use crate::{history, trust};
use harewire_core::contract::*;
use harewire_core::frontend::{Answer, Frontend, Question, ToolNews};
use harewire_core::proc::{Cancel, Stop, working};
use harewire_core::run::{Origin, begin, new_id, say};
use serde_json::Value;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, mpsc::sync_channel},
    thread,
};

pub enum What {
    /// A message of the person, in a new session or in one that is there. With the project's checks, if they want that.
    Say { text: String, check: bool },
    /// Go on where it was cut off, stopped or failed.
    GoOn,
}

/// Begin a request. Returns the session's id as soon as the request is in its log; the work goes on.
pub fn start(hub: &Arc<Hub>, session: Option<String>, what: What, wish: Wish) -> Result<String, No> {
    let new = session.is_none();
    let run = session.unwrap_or_else(new_id);
    if !new {
        hub.events(&run)?; // or it would be at work under any name
    }
    let cancel = Cancel::default();
    let (begun, heard) = sync_channel(1);
    hub.enter(&run, &cancel, begun)?;
    let (ours, id) = (hub.clone(), run.clone());
    let worker = move || {
        let work = AssertUnwindSafe(|| work(&ours, &id, new, what, &wish, cancel));
        let done = catch_unwind(work).unwrap_or_else(|_| {
            Err(No::new(500, "Harewire itself made a mistake in this session. The terminal says more"))
        });
        ours.leave(&id, done);
    };
    if let Err(e) = thread::Builder::new().name(format!("session {run}")).spawn(worker) {
        hub.leave(&run, Err(No::new(500, format!("Windows gave no thread to work in: {e}"))));
    }
    heard.recv().unwrap_or_else(|_| Err(No::new(500, "it ended before it began")))?;
    Ok(run)
}

/// Everything is made here and let go of here: Windows ties a lock to the thread that took it.
fn work(hub: &Arc<Hub>, run: &str, new: bool, what: What, wish: &Wish, cancel: Cancel) -> Result<(), No> {
    // What cannot be done as things are.
    let cannot = |why: String| No::new(422, why);
    let events = if new { vec![] } else { hub.events(run)? };
    let mut pictures = Pictures::new(hub.source.last());
    hub.catch_up(run, &events, &mut pictures)?;
    if working(run) {
        return Err(elsewhere());
    }
    let project = hub.source.project(&events, wish).map_err(cannot)?;
    hub.source.notes().iter().for_each(|note| hub.trouble((!new).then_some(run), note));
    let (inside, _hold) = setup_for(&project, &events).map_err(cannot)?;
    let task = match &what {
        What::GoOn => None,
        What::Say { check: true, .. } if project.checks.is_empty() => {
            return Err(cannot("this project has no `checks` in harewire.toml".into()));
        }
        What::Say { text, check } => {
            let checks = if *check { &project.checks[..] } else { &[] };
            Some(project.task_in(text, &workspace(&project, &events), checks).map_err(cannot)?)
        }
    };
    let mut plugins = build(&inside).map_err(cannot)?;
    let mut page = Page { hub, run, config: project.file.clone(), pictures: Pictures::new(inside.clone()) };
    let done = match task {
        None => resume(&inside, &events, &mut plugins, run, cancel, &mut page),
        Some(task) if new => {
            let origin = Origin { id: Some(run.into()), ..Default::default() };
            begin(&mut plugins, task, origin, cancel, &mut page)
        }
        Some(task) => say(&mut plugins, run, task, cancel, &mut page),
    };
    done.map(|_| ()).map_err(cannot)
}

/// Take back the changes of the last request that has any. Returns what was done, in words.
pub fn undo(hub: &Hub, run: &str, request: Option<u64>, unsure: bool) -> Result<String, No> {
    if hub.events(run)?.is_empty() {
        return Err(unknown());
    }
    hub.alone(run, || {
        if working(run) {
            return Err(elsewhere());
        }
        let project = hub.source.project(&[], &Wish::default()).map_err(|why| No::new(422, why))?;
        history::take_back_request(&project, run, request, unsure).map_err(|why| No::new(409, why))
    })?
}

/// The person's side of one request, for as many pages as there are.
struct Page<'a> {
    hub: &'a Hub,
    run: &'a str,
    config: PathBuf,
    pictures: Pictures,
}

impl Page<'_> {
    fn put(&self, question: (Value, Vec<&'static str>), stop: &Stop) -> Option<(String, String)> {
        self.hub.ask(self.run, question, stop)
    }
}

impl Frontend for Page<'_> {
    fn event(&mut self, e: &Event) {
        // As on the terminal: kept outside the folder as well, because what lies in it could have been put there by somebody else.
        if e.kind == "approval" && e.data["answer"] == "project" {
            let grants: Vec<String> = serde_json::from_value(e.data["grants"].clone()).unwrap_or_default();
            if let Err(why) = trust::remember_grants(&self.config, &grants) {
                self.hub.trouble(Some(self.run), &why);
            }
        }
        self.pictures.refill();
        self.hub.happened(self.run, e, &mut self.pictures);
    }

    fn live(&mut self, piece: &Live) {
        self.hub.live(self.run, piece);
    }

    fn ask(&mut self, q: &Question, stop: &Stop) -> Answer {
        match self.put(view::question(q), stop) {
            Some((answer, instead)) => match answer.as_str() {
                "once" => Answer::Once,
                "session" => Answer::Run,
                "project" => Answer::Project,
                "wider" => Answer::Wider,
                _ => Answer::No(instead),
            },
            // The core sees the stop first.
            None if stop.cancel.is_cancelled() => Answer::No(String::new()),
            None => Answer::Nobody,
        }
    }

    fn agree(&mut self, news: &ToolNews, stop: &Stop) -> bool {
        self.put(view::news(news), stop).is_some_and(|(answer, _)| answer == "yes")
    }
}
