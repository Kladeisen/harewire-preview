//! `harewire app`: a project's sessions in a window. This program serves one page to this PC only and does all the work; the page
//! draws and asks. What the two say to each other is in docs/development/app-contract.md.
//!
//! `http` reads requests, `door` decides who may talk to us, `hub` knows what goes on and tells every page, `work` does one request,
//! `view` says how things look as JSON, `source` reads the project's files, `page` is the page and `window` shows it.

mod door;
mod http;
mod hub;
mod page;
mod source;
mod view;
mod window;
mod work;

pub use source::Said;

use crate::project::Project;
use crate::{catalogue, history, term};
use door::Door;
use http::{Answer, Connection, Head, No};
use hub::Hub;
use page::Page;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use source::{Source, Wish};
use std::{
    io::{Write, stdin, stdout},
    net::{Ipv4Addr, TcpListener},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::channel},
    thread,
    time::Duration,
};
use work::What;

/// How long the work may take to write down that it was stopped.
const LAST_WORDS: Duration = Duration::from_secs(10);
/// How often to ask whether there are new models. The app can stay open for days.
const NEW_MODELS: Duration = Duration::from_secs(6 * 60 * 60);

/// A thread that failed while it held a lock must not take everybody else with it. What is behind our locks is right after each step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct App {
    door: Door,
    page: Page,
    hub: Arc<Hub>,
}

fn persistent(project: &Project) -> Result<(), String> {
    if project.config.store.id == "store.memory" {
        return Err(
            "this config keeps its log only in memory, and the app reads every session from there. Use store.sqlite"
                .into(),
        );
    }
    Ok(())
}

/// Serve `project` until Ctrl+C. `project` is trusted, and is as `said` on the command line.
pub fn run(project: Project, said: Said, port: u16, window: bool) -> Result<(), String> {
    // Before there is any other thread. Later one of them reads the keyboard, and then nobody may ask about it any more.
    let console = term::has_console();
    term::someone_is_here();
    term::keep_to_ourselves();
    persistent(&project)?;
    // A store that cannot list is better found out now than in the window.
    history::store(&project)?.heads(&["run.created"])?;
    let page = Page::new()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|e| format!("cannot listen on port {port} of this PC: {e}. Leave --port out to take a free one"))?;
    let port = listener.local_addr().map_err(|e| format!("cannot see which port it is: {e}"))?.port();
    let hub = Arc::new(Hub::new(Source::new(project, said)));
    let app = App { door: Door::new(port)?, page, hub: hub.clone() };
    let app = Arc::new(app);

    let stop = term::cancel();
    let serving = app.clone();
    let start = |name: &str, work: Box<dyn FnOnce() + Send>| {
        let started = thread::Builder::new().name(name.into()).spawn(work);
        started.map(|_| ()).map_err(|e| format!("Windows gave no thread to work in: {e}"))
    };
    start("doors", Box::new(move || http::serve(listener, move |connection| serving.serve(connection))))?;
    let ours = hub.clone();
    start("watch", Box::new(move || ours.watch()))?;
    let ours = hub.clone();
    start(
        "models",
        Box::new(move || {
            loop {
                // Not there is not new. The list that we have says itself how old it is.
                if catalogue::refresh() == Ok(true) {
                    ours.models();
                }
                thread::sleep(NEW_MODELS);
            }
        }),
    )?;

    let mut windows = window::Windows::default();
    let mut show = || -> Result<(), String> {
        let address = app.door.address()?;
        println!("Harewire is at {address}");
        let _ = stdout().flush();
        if window && let Err(why) = windows.open(&address) {
            eprintln!("  {}. Open that address yourself, it works once", term::safe(&why));
        }
        Ok(())
    };
    show()?;
    let more = match (console, window) {
        (true, true) => "Enter opens one more window",
        (true, false) => "Enter gives a new address",
        (false, _) => "This terminal is no Windows console, so Enter does nothing here",
    };
    eprintln!("  That address works once. {more}. Closing a window stops nothing. Ctrl+C ends Harewire.");

    // `enter` stays here, too, so that `entered` waits even if there is no keyboard.
    let (enter, entered) = channel();
    let keys = enter.clone();
    if console {
        start(
            "keyboard",
            Box::new(move || {
                let mut line = String::new();
                while matches!(stdin().read_line(&mut line), Ok(1..)) && keys.send(()).is_ok() {
                    line.clear();
                }
            }),
        )?;
    }
    while !stop.is_cancelled() {
        if entered.recv_timeout(Duration::from_millis(50)).is_ok() {
            show()?;
            // A key that is held down is one wish.
            while entered.try_recv().is_ok() {}
        }
    }
    drop(enter);

    // From here on a second Ctrl+C means now.
    stop.reset();
    if hub.at_work() > 0 {
        eprintln!("  Stopping what is at work. Ctrl+C again does not wait for it.");
    }
    let left = hub.end(LAST_WORDS, &stop);
    if left > 0 {
        eprintln!("  {left} still at work. What it did until now is in the log, and it can go on from there.");
    }
    drop(windows);
    Ok(())
}

// ---- requests ------------------------------------------------------------------------------

#[derive(Deserialize)]
struct Enter {
    ticket: String,
}

#[derive(Deserialize)]
struct Say {
    session: Option<String>,
    text: String,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    check: Option<bool>,
}

#[derive(Deserialize)]
struct GoOn {
    session: String,
    model: Option<String>,
    effort: Option<String>,
}

#[derive(Deserialize)]
struct Stop {
    session: String,
}

#[derive(Deserialize)]
struct Reply {
    question: String,
    answer: String,
    instead: Option<String>,
}

#[derive(Deserialize)]
struct Undo {
    session: String,
    request: Option<u64>,
    #[serde(default)]
    unsure: Option<bool>,
}

/// The body of a request. Only a page of ours can send this type without being asked by the browser first.
fn read<T: DeserializeOwned>(connection: &mut Connection, head: &Head) -> Result<T, No> {
    let kind = head.header("content-type").unwrap_or_default().split(';').next().unwrap_or_default().trim();
    if !kind.eq_ignore_ascii_case("application/json") {
        return Err(No::new(415, "send that as application/json"));
    }
    let body = connection.body(head)?;
    serde_json::from_slice(&body).map_err(|e| No::new(400, format!("that request cannot be read: {e}")))
}

/// `id=…` and nothing else.
fn id(head: &Head) -> Result<&str, No> {
    let id = head.query.as_deref().and_then(|q| q.strip_prefix("id=")).filter(|id| !id.contains(['&', '=']));
    id.ok_or_else(|| No::new(400, "say which session: ?id=…"))
}

const ASKED_FOR: [&str; 5] = ["/", "/api/state", "/api/session", "/api/changes", "/api/news"];
const SENT: [&str; 6] = ["/api/enter", "/api/say", "/api/resume", "/api/stop", "/api/answer", "/api/undo"];

impl App {
    fn serve(&self, connection: &mut Connection) {
        let head = match connection.head() {
            Ok(head) => head,
            Err(no) => return connection.answer(no),
        };
        if let Err(no) = self.may(connection, &head) {
            return connection.answer(no);
        }
        if (&*head.method, &*head.path) == ("GET", "/api/news") {
            return self.hub.listen(connection);
        }
        match self.answer(connection, &head) {
            Ok(answer) => connection.answer(answer),
            Err(no) => connection.answer(no),
        }
    }

    /// Everything about who asks, before anything about what.
    fn may(&self, connection: &Connection, head: &Head) -> Result<(), No> {
        self.door.right_place(head)?;
        if head.path.starts_with("/api") && head.path != "/api/enter" {
            self.door.has_key(head)?;
            connection.known();
        }
        let known = |paths: &[&str]| paths.contains(&&*head.path);
        match &*head.method {
            "GET" if known(&ASKED_FOR) => Ok(()),
            "POST" if known(&SENT) => Ok(()),
            _ if known(&ASKED_FOR) || known(&SENT) => Err(No::new(405, "that is not how to ask for this")),
            _ => Err(No::new(404, "there is nothing here")),
        }
    }

    fn answer(&self, connection: &mut Connection, head: &Head) -> Result<Answer, No> {
        let hub = &self.hub;
        if head.method == "GET" {
            return match &*head.path {
                "/api/state" => Ok(Answer::json(&hub.state()?)),
                "/api/session" => Ok(Answer::json(&hub.session(id(head)?)?)),
                "/api/changes" => Ok(Answer::json(&hub.changes(id(head)?)?)),
                _ => Ok(self.page.answer()),
            };
        }
        let done: Value = match &*head.path {
            "/api/enter" => json!({"key": self.door.enter(&read::<Enter>(connection, head)?.ticket)?}),
            "/api/say" => {
                let Say { session, text, model, effort, check } = read(connection, head)?;
                if text.trim().is_empty() {
                    return Err(No::new(400, "say something"));
                }
                let what = What::Say { text, check: check.unwrap_or(false) };
                json!({"session": work::start(hub, session, what, Wish { model, effort })?})
            }
            "/api/resume" => {
                let GoOn { session, model, effort } = read(connection, head)?;
                json!({"session": work::start(hub, Some(session), What::GoOn, Wish { model, effort })?})
            }
            "/api/stop" => {
                hub.stop(&read::<Stop>(connection, head)?.session)?;
                json!({})
            }
            "/api/answer" => {
                let Reply { question, answer, instead } = read(connection, head)?;
                hub.answer(&question, &answer, instead.as_deref().unwrap_or_default())?;
                json!({})
            }
            _ => {
                let Undo { session, request, unsure } = read(connection, head)?;
                json!({"text": work::undo(hub, &session, request, unsure.unwrap_or(false))?})
            }
        };
        Ok(Answer::json(&done))
    }
}
