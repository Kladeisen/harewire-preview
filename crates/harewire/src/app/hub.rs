//! What goes on now: the sessions at work here, the pages that listen, and the questions that are open.
//!
//! All of it is behind one lock, and whatever a page hears is put in line while that lock is held. So every page hears the same things
//! in the same order, and `seq` says where the log it has read and the news it hears fit together. The log itself is read behind a
//! second lock, which is always taken first.

use super::http::{Connection, No};
use super::lock;
use super::source::Source;
use super::view::{self, Bill, Pictures, Standing, Sums};
use crate::{catalogue, history};
use harewire_core::contract::*;
use harewire_core::log::{PROJECT, SUMMARY, State, numbered};
use harewire_core::proc::{Cancel, POLL, Stop, working};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::Write,
    net::{Shutdown, TcpStream},
    sync::{Arc, Condvar, Mutex, MutexGuard, mpsc::SyncSender},
    time::{Duration, Instant},
};

/// Bytes that a page may be behind.
const MOST_BEHIND: usize = 4 << 20;
/// How often a page hears that we are still there.
const PULSE: Duration = Duration::from_secs(10);
/// How often to look what other programs do.
const LOOK: Duration = Duration::from_secs(2);
/// Bytes of an answer that is still coming, kept for pages that open now. More than any model says in one go.
const MOST_LIVE: usize = 4 << 20;

// ---- pages that listen ---------------------------------------------------------------------

#[derive(Default)]
struct Line {
    waiting: VecDeque<Arc<str>>,
    bytes: usize,
    cut: bool,
}

struct Listener {
    line: Mutex<Line>,
    more: Condvar,
    stream: Arc<TcpStream>,
}

impl Listener {
    /// Never waits. False: this page is too far behind, and is cut off.
    fn tell(&self, text: &Arc<str>) -> bool {
        let mut line = lock(&self.line);
        line.bytes += text.len();
        if line.cut || line.bytes > MOST_BEHIND {
            *line = Line { cut: true, ..Default::default() };
            // A write that is stuck comes back by this.
            let _ = self.stream.shutdown(Shutdown::Both);
        } else {
            line.waiting.push_back(text.clone());
        }
        self.more.notify_one();
        !line.cut
    }

    /// What there is to say, or nothing after `PULSE`. `None`: it is cut off.
    fn next(&self) -> Option<Option<Arc<str>>> {
        let line = lock(&self.line);
        let quiet = |line: &mut Line| line.waiting.is_empty() && !line.cut;
        let (mut line, _) = self.more.wait_timeout_while(line, PULSE, quiet).unwrap_or_else(|e| e.into_inner());
        if line.cut {
            return None;
        }
        let text = line.waiting.pop_front();
        line.bytes -= text.as_ref().map_or(0, |t| t.len());
        Some(text)
    }
}

fn text(kind: &str, mut with: Value) -> Arc<str> {
    with["type"] = kind.into();
    (with.to_string() + "\n").into()
}

// ---- sessions at work here -----------------------------------------------------------------

/// An answer as it comes. `at` counts as JavaScript does, so a page can tell what of a piece it already has.
#[derive(Default)]
struct Coming {
    text: String,
    at: usize,
}

struct Work {
    cancel: Cancel,
    /// The newest event of each kind in `SUMMARY`.
    events: Vec<Event>,
    sums: Sums,
    number: usize,
    ts: u64,
    said: Coming,
    thought: Coming,
    question: Option<String>,
    /// Somebody waits to hear that the request is in the log, or why not.
    begun: Option<SyncSender<Result<(), No>>>,
    /// Its last event is there. Only plugins and locks still have to be let go of.
    ended: bool,
}

impl Work {
    fn add(&mut self, e: &Event) {
        self.sums.add(e);
        self.ts = e.ts;
        if SUMMARY.contains(&&*e.kind) {
            self.events.retain(|old| old.kind != e.kind);
            self.events.push(e.clone());
        }
        match e.kind.as_str() {
            "message" | "run.started" | "said" | "run.finished" => {
                (self.said, self.thought) = Default::default();
            }
            _ => {}
        }
        // One that is resumed can end more than once.
        self.ended = e.kind == "run.finished";
    }

    /// `None`: it is not in the log yet.
    fn head(&self, run: &str) -> Option<Value> {
        self.events.iter().find(|e| e.kind == "run.created")?;
        // A page can ask for a snapshot as soon as it hears run.finished, before leave releases the plugins.
        let standing =
            if self.ended { Standing::Logged(State::Ended) } else { Standing::Ours(self.question.as_deref()) };
        Some(view::head(run, self.number, self.ts, &self.events, &Bill::of(&self.sums), &standing))
    }
}

struct Open {
    view: Value,
    answers: Vec<&'static str>,
    deadline: Instant,
}

/// Up to where pages know the events of a session.
#[derive(Clone, Copy)]
struct Seen {
    ts: u64,
    /// `None`: nobody has counted yet.
    seq: Option<u64>,
}

#[derive(Default)]
struct Inner {
    listeners: Vec<Arc<Listener>>,
    work: HashMap<String, Work>,
    undoing: HashSet<String>,
    questions: BTreeMap<String, Open>,
    /// Given, and not yet picked up by whoever asked.
    answers: HashMap<String, (String, String)>,
    seen: HashMap<String, Seen>,
    /// The line about each session, as pages know it.
    told: HashMap<String, Value>,
    ending: bool,
}

impl Inner {
    // The first listener takes a baseline before joining. A session first seen after that is all news.
    fn seen(&self, run: &str) -> Option<Seen> {
        self.seen.get(run).copied().or_else(|| (!self.listeners.is_empty()).then_some(Seen { ts: 0, seq: Some(0) }))
    }

    fn tell(&mut self, text: Arc<str>) {
        self.listeners.retain(|l| l.tell(&text));
    }

    fn tell_head(&mut self, run: &str) {
        if let Some(head) = self.work.get(run).and_then(|w| w.head(run)) {
            self.tell(text("head", json!({"head": head})));
            self.told.insert(run.into(), head);
        }
    }

    fn tell_event(&mut self, run: &str, event: Option<Value>) {
        if let Some(event) = event {
            self.tell(text("event", json!({"session": run, "event": event})));
        }
    }
}

// ---- the log, for looking ------------------------------------------------------------------

/// The log as this app reads it. Every session at work has a store of its own, as if it were another program.
struct Reader {
    store: Box<dyn StorePlugin>,
    numbers: HashMap<String, usize>,
    /// What sessions without an end have used, up to an event.
    bills: HashMap<String, (u64, Sums)>,
}

/// A session at rest, or one that another program works on.
struct Listed {
    run: String,
    ts: u64,
    /// The newest event that is known. There can be later ones.
    seq: u64,
    ended: bool,
    head: Value,
}

fn newest(events: &[Event]) -> u64 {
    events.iter().map(|e| e.seq).max().unwrap_or(0)
}

impl Reader {
    fn number(&mut self, run: &str) -> Result<usize, String> {
        if !self.numbers.contains_key(run) {
            let all = numbered(&mut *self.store)?;
            self.numbers = all.into_iter().enumerate().map(|(n, run)| (run, n + 1)).collect();
        }
        Ok(self.numbers.get(run).copied().unwrap_or(0))
    }

    /// As `harewire sessions` lists them: without the tries of comparisons and practice.
    fn list(&mut self, but: &HashSet<String>) -> Result<Vec<Listed>, String> {
        let is_try = |h: &Head| {
            let created = h.events.iter().find(|e| e.kind == "run.created");
            created.is_none_or(|e| e.data["comparison"].is_object() || e.data["practice"].is_object())
        };
        // Undo can follow run.finished, even within the same millisecond.
        let heads = self.store.heads(&[SUMMARY, &["undo.started", "undo.finished"]].concat())?.into_iter();
        let mut out = vec![];
        for h in heads.filter(|h| h.run != PROJECT && !but.contains(&h.run) && !is_try(h)) {
            let standing = Standing::logged(&h.run, &h.events);
            let bill = match Bill::at_the_end(&h.events).filter(|_| matches!(standing, Standing::Logged(State::Ended)))
            {
                Some(bill) => bill,
                None => {
                    // `ts` is that of the very last event, whatever its kind.
                    let known = self.bills.get(&h.run).filter(|(ts, _)| *ts == h.ts);
                    let sums = match known {
                        Some((_, sums)) => sums.clone(),
                        None => Sums::of(&self.store.events(&h.run)?),
                    };
                    let bill = Bill::of(&sums);
                    self.bills.insert(h.run.clone(), (h.ts, sums));
                    bill
                }
            };
            let number = self.number(&h.run)?;
            out.push(Listed {
                head: view::head(&h.run, number, h.ts, &h.events, &bill, &standing),
                ended: matches!(standing, Standing::Logged(State::Ended)),
                seq: newest(&h.events),
                ts: h.ts,
                run: h.run,
            });
        }
        Ok(out)
    }

    /// The same for one session, from all of its events.
    fn one(&mut self, run: &str, events: &[Event]) -> Result<Value, String> {
        let h = Head::of(run.into(), events, SUMMARY);
        let (number, standing) = (self.number(run)?, Standing::logged(run, &h.events));
        Ok(view::head(run, number, h.ts, &h.events, &Bill::of(&Sums::of(events)), &standing))
    }
}

// ---- the hub -------------------------------------------------------------------------------

pub struct Hub {
    pub source: Source,
    inner: Mutex<Inner>,
    /// Something in `inner` is different that somebody may wait for.
    turned: Condvar,
    reader: Mutex<Option<Reader>>,
}

fn broken(why: String) -> No {
    No::new(500, format!("the log cannot be read: {why}"))
}

pub fn unknown() -> No {
    No::new(404, "there is no such session in this project")
}

impl Hub {
    pub fn new(source: Source) -> Hub {
        Hub { source, inner: Mutex::default(), turned: Condvar::new(), reader: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    fn wait<'a>(&self, inner: MutexGuard<'a, Inner>, most: Duration) -> MutexGuard<'a, Inner> {
        self.turned.wait_timeout(inner, most).unwrap_or_else(|e| e.into_inner()).0
    }

    /// Read in the log. If the store fails it is opened once more: it can be a program that fell over.
    fn read<T>(&self, mut read: impl FnMut(&mut Reader) -> Result<T, String>) -> Result<T, String> {
        let mut held = lock(&self.reader);
        let mut again = true;
        loop {
            let reader = match &mut *held {
                Some(reader) => reader,
                none => {
                    let store = history::store(&self.source.last())?;
                    none.insert(Reader { store, numbers: HashMap::new(), bills: HashMap::new() })
                }
            };
            match read(reader) {
                Err(_) if std::mem::take(&mut again) => *held = None,
                result => return result,
            }
        }
    }

    /// Every event of a session, which has to be one of this project's.
    pub fn events(&self, run: &str) -> Result<Vec<Event>, No> {
        let name = !run.is_empty() && run.len() <= 100 && run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !name || run == PROJECT {
            return Err(unknown());
        }
        let events = self.read(|r| r.store.events(run)).map_err(broken)?;
        if events.is_empty() { Err(unknown()) } else { Ok(events) }
    }

    // ---- what a page asks for ----------------------------------------------------------------

    pub fn state(&self) -> Result<Value, No> {
        let project = self.source.usual();
        let offers = catalogue::offers(&project);
        let ours: Vec<(String, Value)> = {
            let inner = self.lock();
            inner.work.iter().filter_map(|(run, w)| Some((run.clone(), w.head(run)?))).collect()
        };
        let but = ours.iter().map(|(run, _)| run.clone()).collect();
        let listed = self.read(|r| r.list(&but)).map_err(broken)?;
        let mut sessions: Vec<_> =
            ours.into_iter().map(|(_, head)| head).chain(listed.into_iter().map(|l| l.head)).collect();
        sessions.sort_by_key(|head| std::cmp::Reverse(head["ts"].as_u64()));
        let (dir, budget) = (&project.config.dir, &project.budget);
        Ok(json!({"version": env!("CARGO_PKG_VERSION"), "folder": dir.display().to_string(),
            "name": dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().to_string()),
            "person": true, "fence": project.fence.is_some(), "profile": project.profile, "checks": project.checks,
            "budget": {"steps": budget.steps(), "seconds": budget.seconds(), "tokens": budget.tokens, "usd": budget.usd},
            "model": project.model, "effort": project.effort(), "models": offers.models, "models_note": offers.note,
            "sessions": sessions}))
    }

    pub fn session(&self, run: &str) -> Result<Value, No> {
        // First where it stands and then the log, up to exactly there. What comes later comes as news.
        let ours = {
            let inner = self.lock();
            inner.work.get(run).and_then(|w| {
                let upto = inner.seen.get(run)?.seq?;
                let question = w.question.as_ref().and_then(|q| inner.questions.get(q)).map(|q| q.view.clone());
                let live = json!({"text": w.said.text, "thinking": w.thought.text, "after": upto});
                Some((w.head(run)?, question, live, upto))
            })
        };
        let mut events = self.events(run)?;
        let (head, question, live) = match ours {
            Some((head, question, live, upto)) => {
                events.retain(|e| e.seq <= upto);
                (head, question, live)
            }
            None => {
                let head = self.read(|r| r.one(run, &events)).map_err(broken)?;
                (head, None, json!({"text": "", "thinking": "", "after": newest(&events)}))
            }
        };
        let mut pictures = Pictures::new(self.source.last());
        let events: Vec<_> = events.iter().filter_map(|e| view::event(e, &mut pictures)).collect();
        Ok(json!({"head": head, "events": events, "question": question, "live": live}))
    }

    pub fn changes(&self, run: &str) -> Result<Value, No> {
        let events = self.events(run)?;
        let still = !self.lock().work.contains_key(run) && !working(run);
        Ok(view::changes(&events, still, &mut Pictures::new(self.source.last())))
    }

    /// Tell one page everything from now on, for as long as it listens.
    pub fn listen(&self, connection: &mut Connection) {
        // Nobody listened for a while: what happened meanwhile is in the state, and is no news.
        if self.lock().listeners.is_empty()
            && let Err(why) = self.look()
        {
            return connection.answer(broken(why));
        }
        let (line, more) = (Mutex::default(), Condvar::new());
        let listener = Arc::new(Listener { line, more, stream: connection.stream.clone() });
        // Before the state is put together. What happens in between is then in the news, and at worst in both.
        self.lock().listeners.push(listener.clone());
        let begun = match self.state() {
            Err(no) => {
                connection.answer(no);
                false
            }
            Ok(state) => {
                connection.stream()
                    && (&*connection.stream).write_all(text("hello", json!({"state": state})).as_bytes()).is_ok()
            }
        };
        while begun && let Some(news) = listener.next() {
            if (&*connection.stream).write_all(news.as_deref().unwrap_or("\n").as_bytes()).is_err() {
                break;
            }
        }
        self.lock().listeners.retain(|l| !Arc::ptr_eq(l, &listener));
    }

    // ---- what happens in a session here ------------------------------------------------------

    /// Take a session to work on it. Nobody else in this app can until `leave`.
    pub fn enter(&self, run: &str, cancel: &Cancel, begun: SyncSender<Result<(), No>>) -> Result<(), No> {
        let until = Instant::now() + Duration::from_secs(5);
        let mut inner = self.lock();
        loop {
            if inner.ending {
                return Err(No::new(503, "Harewire is ending"));
            }
            match inner.work.get(run) {
                None if !inner.undoing.contains(run) => break,
                // The page has seen the end and somebody was quick. A moment later it would have been fine.
                Some(w) if w.ended && Instant::now() < until => inner = self.wait(inner, POLL),
                _ => return Err(No::new(409, "this session is at work. Stop it, or wait until it is done")),
            }
        }
        let work = Work {
            cancel: cancel.clone(),
            events: vec![],
            sums: Sums::default(),
            number: 0,
            ts: 0,
            said: Coming::default(),
            thought: Coming::default(),
            question: None,
            begun: Some(begun),
            ended: false,
        };
        inner.work.insert(run.into(), work);
        Ok(())
    }

    /// The events of a session before we do anything in it. What another program added since we looked last is news.
    pub fn catch_up(&self, run: &str, events: &[Event], pictures: &mut Pictures) -> Result<(), No> {
        let number = if events.is_empty() { 0 } else { self.read(|r| r.number(run)).map_err(broken)? };
        let seen = self.lock().seen(run);
        let fresh = fresh(events, seen, pictures);
        let mut inner = self.lock();
        fresh.into_iter().for_each(|event| inner.tell_event(run, Some(event)));
        inner.seen.insert(run.into(), Seen { ts: events.last().map_or(0, |e| e.ts), seq: Some(newest(events)) });
        if let Some(work) = inner.work.get_mut(run) {
            work.number = number;
            events.iter().for_each(|e| work.add(e));
            work.ended = false;
        }
        Ok(())
    }

    /// Something is in the log now.
    pub fn happened(&self, run: &str, e: &Event, pictures: &mut Pictures) {
        // Between our look at the log and our lock on it another program can have written something, too.
        let seen = self.lock().seen.get(run).copied();
        let gap = seen.and_then(|s| s.seq).is_some_and(|seq| e.seq > seq + 1);
        let missed = if gap { self.events(run).unwrap_or_default() } else { vec![] };
        let missed: Vec<_> = missed.into_iter().filter(|m| m.seq < e.seq).collect();
        let fresh = fresh(&missed, seen, pictures);
        let shown = view::event(e, pictures);
        let number = match e.kind == "run.created" {
            true => self.read(|r| r.number(run)).ok(),
            false => None,
        };

        let mut inner = self.lock();
        fresh.into_iter().for_each(|event| inner.tell_event(run, Some(event)));
        inner.tell_event(run, shown);
        inner.seen.insert(run.into(), Seen { ts: e.ts, seq: Some(e.seq) });
        let Some(work) = inner.work.get_mut(run) else { return };
        work.number = number.unwrap_or(work.number);
        let after = seen.and_then(|s| s.seq).unwrap_or(0);
        missed.iter().filter(|m| m.seq > after).for_each(|m| work.add(m));
        work.add(e);
        let ours = match e.kind.as_str() {
            "message" => e.data["from"] == "person",
            kind => ["run.created", "run.started"].contains(&kind),
        };
        if ours && let Some(begun) = work.begun.take() {
            let _ = begun.send(Ok(()));
        }
        // The end is told when it is really over, by `leave`. Until then nothing more could be said in it.
        if SUMMARY.contains(&&*e.kind) && !work.ended || ["step", "said"].contains(&&*e.kind) {
            inner.tell_head(run);
        }
    }

    pub fn live(&self, run: &str, piece: &Live) {
        let mut inner = self.lock();
        let after = inner.seen.get(run).and_then(|s| s.seq);
        let Some(work) = inner.work.get_mut(run) else { return };
        let (name, words) = match piece {
            Live::Text(t) => ("text", t),
            Live::Thinking(t) => ("thinking", t),
            Live::Retry(why) => ("retry", why),
        };
        let mut news = json!({"session": run, "after": after});
        news[name] = words.as_str().into();
        let coming = match piece {
            Live::Retry(_) => {
                (work.said, work.thought) = Default::default();
                return inner.tell(text("live", news));
            }
            // Only a sign that it is still busy.
            _ if words.is_empty() => return,
            Live::Text(_) => &mut work.said,
            Live::Thinking(_) => &mut work.thought,
        };
        news["at"] = coming.at.into();
        coming.at += words.encode_utf16().count();
        if coming.text.len() + words.len() <= MOST_LIVE {
            coming.text += words;
        }
        inner.tell(text("live", news));
    }

    /// Put a question to whoever listens, and wait. `None`: it was stopped, or the time is up.
    pub fn ask(
        &self,
        run: &str,
        (mut view, answers): (Value, Vec<&'static str>),
        stop: &Stop,
    ) -> Option<(String, String)> {
        let id = super::door::random().ok()?[..16].to_string();
        (view["id"], view["session"]) = (json!(id), json!(run));
        let mut inner = self.lock();
        if stop.why().is_some() {
            return None;
        }
        inner.work.get_mut(run)?.question = Some(id.clone());
        inner.tell(text("question", json!({"question": view})));
        inner.questions.insert(id.clone(), Open { view, answers, deadline: stop.deadline });
        inner.tell_head(run);
        loop {
            if let Some(answer) = inner.answers.remove(&id) {
                return Some(answer);
            }
            if stop.why().is_some() {
                inner.close(run, &id);
                return None;
            }
            inner = self.wait(inner, POLL * 3);
        }
    }

    /// The first answer that fits counts. Every later one hears that the question is not open any more.
    pub fn answer(&self, id: &str, answer: &str, instead: &str) -> Result<(), No> {
        let mut inner = self.lock();
        let closed = || No::new(409, "that question is not open any more");
        let open = inner.questions.get(id).ok_or_else(closed)?;
        let run = open.view["session"].as_str().ok_or_else(closed)?;
        // The worker may still be asleep after a stop or when the deadline passes.
        if Instant::now() >= open.deadline || inner.work.get(run).is_none_or(|w| w.cancel.is_cancelled()) {
            return Err(closed());
        }
        if !open.answers.contains(&answer) {
            let all = open.answers.join("`, `");
            return Err(No::new(400, format!("that is not an answer to this question. Possible: `{all}`")));
        }
        if !instead.trim().is_empty() && (answer != "no" || open.view["kind"] != "call") {
            return Err(No::new(400, "what to do instead goes only with a no to a call"));
        }
        let run = run.to_string();
        inner.answers.insert(id.into(), (answer.into(), instead.into()));
        inner.close(&run, id);
        self.turned.notify_all();
        Ok(())
    }

    /// Cancel the work in a session, and with it the question that is open there.
    pub fn stop(&self, run: &str) -> Result<(), No> {
        if let Some(work) = self.lock().work.get(run) {
            work.cancel.cancel();
            self.turned.notify_all();
            return Ok(());
        }
        self.events(run)?;
        match working(run) {
            true => Err(elsewhere()),
            // It ended just now. That is what was wanted.
            false => Ok(()),
        }
    }

    /// The work is over and its locks are free. `why`: what is still to be said about it.
    pub fn leave(&self, run: &str, result: Result<(), No>) {
        let mut inner = self.lock();
        let work = inner.work.remove(run);
        // Whatever became of the thread, no question may stay behind.
        if let Some(id) = work.as_ref().and_then(|w| w.question.clone()) {
            inner.close(run, &id);
        }
        let known = work.as_ref().is_some_and(|w| w.events.iter().any(|e| e.kind == "run.created"));
        // Also if nothing came of it: somebody can have asked for the state meanwhile.
        inner.told.remove(run);
        if let Err(no) = &result {
            inner.tell(text("trouble", json!({"session": known.then_some(run), "text": no.why})));
        }
        drop(inner);
        self.turned.notify_all();
        if let Some(begun) = work.and_then(|w| w.begun) {
            let _ = begun.send(result.and(Err(No::new(500, "it ended before it began"))));
        }
        if let Err(why) = self.look() {
            self.trouble(None, &format!("the log cannot be read: {why}"));
        }
    }

    pub fn trouble(&self, run: Option<&str>, why: &str) {
        self.lock().tell(text("trouble", json!({"session": run, "text": why})));
    }

    /// Do something to a session at rest that no work may come across.
    pub fn alone<T>(&self, run: &str, act: impl FnOnce() -> T) -> Result<T, No> {
        {
            let mut inner = self.lock();
            if inner.ending {
                return Err(No::new(503, "Harewire is ending"));
            }
            if inner.work.contains_key(run) || !inner.undoing.insert(run.into()) {
                return Err(No::new(409, "this session is at work. Stop it, or wait until it is done"));
            }
        }
        struct Done<'a>(&'a Hub, &'a str);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.lock().undoing.remove(self.1);
                self.0.turned.notify_all();
            }
        }
        let done = Done(self, run);
        let result = act();
        drop(done);
        if let Err(why) = self.look() {
            self.trouble(None, &format!("the log cannot be read: {why}"));
        }
        Ok(result)
    }

    // ---- what other programs do --------------------------------------------------------------

    /// Compare the log with what pages know, and tell them what is different.
    fn look(&self) -> Result<(), String> {
        // One look at a time, and all of it behind the lock of the log. So a later look never says something older, and a page that
        // begins to listen meanwhile gets its first line after this.
        self.read(|r| {
            let but: HashSet<String> = self.lock().work.keys().cloned().collect();
            for listed in r.list(&but)? {
                let run = &listed.run;
                let seen = self.lock().seen(run);
                let news = seen.is_some_and(|s| listed.ts != s.ts || s.seq.is_some_and(|seq| listed.seq > seq));
                // Ended sessions finish on a known kind. Others may have more events after the summary.
                let baseline = Seen { ts: listed.ts, seq: Some(listed.seq) };
                let (mut now, mut fresh_ones) = (seen.unwrap_or(baseline), vec![]);
                if news || !listed.ended && seen.is_none() {
                    let events = r.store.events(run)?;
                    if news && !self.lock().listeners.is_empty() {
                        fresh_ones = fresh(&events, seen, &mut Pictures::new(self.source.last()));
                    }
                    now = Seen { ts: events.last().map_or(0, |e| e.ts), seq: Some(newest(&events)) };
                }
                let mut inner = self.lock();
                // We began to work on it meanwhile, and that says all of it itself.
                if inner.work.contains_key(run) {
                    continue;
                }
                fresh_ones.into_iter().for_each(|event| inner.tell_event(run, Some(event)));
                inner.seen.insert(run.clone(), now);
                if inner.told.get(run) != Some(&listed.head) {
                    inner.tell(text("head", json!({"head": listed.head})));
                    inner.told.insert(run.clone(), listed.head);
                }
            }
            Ok(())
        })
    }

    /// Look at what other programs do, only while a page listens. Never returns.
    pub fn watch(&self) {
        let mut pause = LOOK;
        loop {
            std::thread::sleep(pause);
            if self.lock().listeners.is_empty() {
                continue;
            }
            let began = Instant::now();
            // Trouble with the log is told when somebody asks for something, and not every two seconds.
            let _ = self.look();
            // A log with thousands of sessions must not keep a processor busy.
            pause = LOOK.max(began.elapsed() * 20);
        }
    }

    pub fn models(&self) {
        let offers = catalogue::offers(&self.source.usual());
        self.lock().tell(text("models", json!({"models": offers.models, "models_note": offers.note})));
    }

    /// Stop everything and wait until it is written down. Returns how many are still at work after `most`, or when `now` says so.
    pub fn end(&self, most: Duration, now: &Cancel) -> usize {
        let until = Instant::now() + most;
        let mut inner = self.lock();
        inner.ending = true;
        inner.work.values().for_each(|w| w.cancel.cancel());
        self.turned.notify_all();
        while inner.work.len() + inner.undoing.len() > 0 && Instant::now() < until && !now.is_cancelled() {
            inner = self.wait(inner, POLL * 3);
        }
        inner.work.len() + inner.undoing.len()
    }

    pub fn at_work(&self) -> usize {
        self.lock().work.len()
    }
}

impl Inner {
    /// A question that does not wait any more, whoever answered.
    fn close(&mut self, run: &str, id: &str) {
        if self.questions.remove(id).is_none() {
            return;
        }
        if let Some(work) = self.work.get_mut(run) {
            work.question = None;
        }
        self.tell(text("answered", json!({"session": run, "question": id})));
        self.tell_head(run);
    }
}

pub fn elsewhere() -> No {
    No::new(409, "another program, such as a terminal, works on this session. Here it can only be watched")
}

/// The events that pages do not know yet, ready for them.
fn fresh(events: &[Event], seen: Option<Seen>, pictures: &mut Pictures) -> Vec<Value> {
    let new = |e: &&Event| match seen {
        Some(Seen { seq: Some(seq), .. }) => e.seq > seq,
        Some(Seen { ts, .. }) => e.ts > ts,
        // Nobody could have it open.
        None => false,
    };
    events.iter().filter(new).filter_map(|e| view::event(e, pictures)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entered() -> Hub {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scripted.toml");
        let project = crate::project::Project::load(&file).unwrap();
        let hub = Hub::new(Source::new(project, Default::default()));
        let (begun, _heard) = std::sync::mpsc::sync_channel(1);
        assert!(hub.enter("r", &Cancel::default(), begun).is_ok());
        hub
    }

    #[test]
    fn a_finished_request_has_its_final_status_while_plugins_are_closing() {
        let hub = entered();
        let mut inner = hub.lock();
        let work = inner.work.get_mut("r").unwrap();
        work.add(&Event { seq: 1, ts: 1, kind: "run.created".into(), data: json!({}) });
        assert_eq!(work.head("r").unwrap()["state"], "working");
        let data = json!({"status": "failed", "checked": "failed"});
        work.add(&Event { seq: 2, ts: 2, kind: "run.finished".into(), data });
        let head = work.head("r").unwrap();
        assert_eq!((&head["state"], &head["checked"]), (&json!("failed"), &json!("failed")));
    }

    #[test]
    fn stop_and_timeout_reject_answers_before_the_worker_wakes_up() {
        let hub = entered();
        // Leave the worker asleep until both requests have arrived.
        let view = json!({"kind": "call", "session": "r", "id": "q"});
        hub.lock().work.get_mut("r").unwrap().question = Some("q".into());
        let open = Open { view, answers: vec!["once"], deadline: Instant::now() };
        hub.lock().questions.insert("q".into(), open);
        assert_eq!(hub.answer("q", "once", "").err().map(|no| no.status), Some(409));
        hub.lock().questions.get_mut("q").unwrap().deadline += Duration::from_secs(60);
        assert!(hub.stop("r").is_ok());
        assert_eq!(hub.answer("q", "once", "").err().map(|no| no.status), Some(409));
        assert!(hub.lock().answers.is_empty());
    }
}
