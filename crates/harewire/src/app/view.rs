//! What the page gets to see, as JSON: events, changed files, a line for each session, and questions. The words for all of it are in
//! docs/development/app-contract.md.

use crate::diff::diff;
use crate::history::{asked, first_words};
use crate::plugins::policies::needs_ok;
use crate::plugins::registry;
use crate::project::Project;
use crate::screen;
use crate::term::{one_line, safe};
use harewire_core::assembly::open_snapshot;
use harewire_core::contract::*;
use harewire_core::frontend::{Question, ToolNews};
use harewire_core::log::{Spent, State, state, undoable};
use harewire_core::run::now_ms;
use harewire_core::stdio::clip;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Letters of one text in an event.
const MOST_TEXT: usize = 60_000;
/// Lines of one changed file, and bytes of one such line.
const MOST_LINES: usize = 2_000;
const MOST_WIDE: usize = 4_000;
/// Files in one event. A command can make thousands.
const MOST_FILES: usize = 1_000;
/// Bytes of lines in one event or one question. Far below what cuts off a page.
const ROOM: usize = 1 << 20;
/// The same for a whole answer about a session.
const ALL_ROOM: usize = 24 << 20;
/// Lines around a change.
const AROUND: usize = 3;
/// Letters of one text in a question. No command line comes near it.
const MOST_ASKED: usize = 500_000;

// ---- files ---------------------------------------------------------------------------------

/// The texts of files as they were, from the snapshots. Opened when the first one is needed.
pub struct Pictures {
    project: Project,
    open: Option<Option<Box<dyn SnapshotPlugin>>>,
    room: usize,
}

impl Pictures {
    pub fn new(project: Project) -> Pictures {
        Pictures { project, open: None, room: ALL_ROOM }
    }

    /// For a session that goes on for days: each of its events has the same room.
    pub fn refill(&mut self) {
        self.room = ALL_ROOM;
    }

    fn text(&mut self, id: &str) -> Option<String> {
        let open = || open_snapshot(&self.project.config, &registry()).ok();
        self.open.get_or_insert_with(open).as_mut()?.text(id).ok()?
    }

    fn file(&mut self, c: &Change, room: &mut usize) -> Value {
        let how = match (&c.before, &c.after) {
            (None, _) => "new",
            (_, None) => "deleted",
            _ => "changed",
        };
        let mut side = |id: &Option<String>| match id {
            Some(id) => self.text(id),
            None => Some(String::new()),
        };
        let lines = match c.path.ends_with('/') {
            true => None,
            false => side(&c.before).zip(side(&c.after)).map(|(before, after)| Lines::of(&before, &after, room)),
        };
        file(&c.path, how, lines)
    }

    /// Folders are left out as on the terminal, unless there is nothing else.
    pub fn files(&mut self, changes: &[Change]) -> Vec<Value> {
        let any = changes.iter().any(|c| !c.path.ends_with('/'));
        let mut room = ROOM.min(self.room);
        let before = room;
        let shown = changes.iter().filter(|c| !any || !c.path.ends_with('/')).take(MOST_FILES);
        let files = shown.map(|c| self.file(c, &mut room)).collect();
        self.room -= before - room;
        files
    }
}

fn file(path: &str, how: &str, lines: Option<Lines>) -> Value {
    let (plus, minus, more) = lines.as_ref().map_or((0, 0, 0), |l| (l.plus, l.minus, l.more));
    json!({"path": one_line(path), "how": how, "plus": plus, "minus": minus, "lines": lines.map(|l| l.list), "more": more})
}

/// The difference between two texts, for a page.
struct Lines {
    plus: usize,
    minus: usize,
    /// `[kind, old, new, text]`
    list: Vec<Value>,
    /// Lines that are not in the list.
    more: usize,
    /// Lines in the list that lost their end.
    cut: usize,
}

impl Lines {
    fn of(before: &str, after: &str, room: &mut usize) -> Lines {
        Lines::made(before, after, room, MOST_WIDE)
    }

    /// For somebody who has to say yes to it. Lines are as long as they are. If one is too long even so, it counts as one that is
    /// not shown: the page says that this is the whole change when `more` is 0.
    fn to_agree(before: &str, after: &str) -> Lines {
        let mut lines = Lines::made(before, after, &mut ROOM.clone(), ROOM / 2);
        lines.more += lines.cut;
        lines
    }

    fn whole(&self) -> bool {
        self.more == 0 && self.cut == 0
    }

    fn made(before: &str, after: &str, room: &mut usize, wide: usize) -> Lines {
        // All lines, to count them. What is far from any change goes out below.
        let all = diff(before, after, before.lines().count() + after.lines().count());
        let mut near = vec![false; all.len()];
        for (i, _) in all.iter().enumerate().filter(|(_, (kind, _))| *kind != ' ') {
            near[i.saturating_sub(AROUND)..(i + AROUND + 1).min(all.len())].fill(true);
        }
        let mut out = Lines { plus: 0, minus: 0, list: vec![], more: 0, cut: 0 };
        let (mut old, mut new, mut gap) = (0, 0, false);
        for ((kind, text), near) in all.into_iter().zip(near) {
            old += (kind != '+') as usize;
            new += (kind != '-') as usize;
            out.plus += (kind == '+') as usize;
            out.minus += (kind == '-') as usize;
            if !near {
                if !gap && out.list.len() < MOST_LINES {
                    out.list.push(json!(["@", null, null, ""]));
                }
                gap = true;
                continue;
            }
            gap = false;
            if out.list.len() >= MOST_LINES || *room == 0 {
                out.more += 1;
                continue;
            }
            // As on the terminal: letters that hide or turn text around are shown as what they are.
            let safe = safe(text);
            let shown = clip(&safe, wide);
            out.cut += (shown.len() != safe.len()) as usize;
            *room = room.saturating_sub(shown.len() + 32);
            out.list.push(json!([kind, (kind != '+').then_some(old), (kind != '-').then_some(new), shown]));
        }
        out
    }
}

/// What each request of a session did to files, the newest first. `still`: nobody is at work on it, so it can be undone.
pub fn changes(events: &[Event], still: bool, pictures: &mut Pictures) -> Value {
    let next = undoable(events).filter(|_| still).map(|t| t.request);
    let touched = harewire_core::log::touched(events).into_iter().rev();
    let one = |t: harewire_core::log::Touched| {
        json!({"request": t.request, "asked": t.asked, "files": pictures.files(&t.changes), "unsure": pictures.files(&t.unsure),
            "undone": t.undone, "can": next == Some(t.request)})
    };
    let any = |t: &harewire_core::log::Touched| !(t.changes.is_empty() && t.unsure.is_empty());
    json!({"requests": touched.filter(any).map(one).collect::<Vec<_>>()})
}

// ---- events --------------------------------------------------------------------------------

/// The beginning and the end of a long text. Says whether it cut.
fn shorten(text: &mut String) -> bool {
    let letters = if text.len() > MOST_TEXT { text.chars().count() } else { 0 };
    if letters <= MOST_TEXT {
        return false;
    }
    let half = MOST_TEXT / 2;
    let at = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(at, _)| at);
    let (start, end) = (at(half), at(letters - half));
    *text = format!("{}\n… [{} letters not shown] …\n{}", &text[..start], letters - MOST_TEXT, &text[end..]);
    true
}

fn shorten_all(value: &mut Value) -> bool {
    match value {
        Value::String(text) => shorten(text),
        Value::Array(list) => list.iter_mut().fold(false, |cut, v| shorten_all(v) | cut),
        Value::Object(o) => o.values_mut().fold(false, |cut, v| shorten_all(v) | cut),
        _ => false,
    }
}

/// An event for the page. `None`: it is only for a resume.
pub fn event(e: &Event, pictures: &mut Pictures) -> Option<Value> {
    if ["loop.saved", "told", "history"].contains(&&*e.kind) {
        return None;
    }
    let mut data = e.data.clone();
    if let Some(task) = data.get_mut("task").and_then(Value::as_object_mut) {
        task.remove("instructions");
    }
    let mut cut = shorten_all(&mut data);
    if e.kind == "files.changed" {
        let changes = serde_json::from_value::<Vec<Change>>(data["changes"].clone()).unwrap_or_default();
        data["files"] = pictures.files(&changes).into();
        if let Some(list) = data["changes"].as_array_mut().filter(|list| list.len() > MOST_FILES) {
            list.truncate(MOST_FILES);
            cut = true;
        }
    }
    // Plugins from outside can write what they like in a note. One such event must not cut off every page.
    if let Some(o) = data.as_object_mut()
        && o.iter().filter(|(k, _)| *k != "files").map(|(_, v)| v.to_string().len()).sum::<usize>() > ROOM
    {
        o.retain(|k, v| k == "files" || v.to_string().len() < ROOM / 16);
        cut = true;
    }
    if cut && data.is_object() {
        data["cut"] = true.into();
    }
    Some(json!({"seq": e.seq, "ts": e.ts, "kind": e.kind, "data": data}))
}

// ---- a line for each session ---------------------------------------------------------------

/// What a session has used, counted event by event. As `totals` and the core's own reading of the log do it.
#[derive(Clone, Default)]
pub struct Sums {
    requests: u64,
    all: Spent,
    // Of the last request.
    steps: u64,
    last: Spent,
    used_ms: u64,
    started: Option<u64>,
    at: u64,
}

impl Sums {
    pub fn of(events: &[Event]) -> Sums {
        let mut sums = Sums::default();
        events.iter().for_each(|e| sums.add(e));
        sums
    }

    fn close(&mut self) {
        if let Some(from) = self.started.take() {
            self.used_ms += self.at.saturating_sub(from);
        }
    }

    pub fn add(&mut self, e: &Event) {
        match e.kind.as_str() {
            "run.created" | "message" if e.kind == "run.created" || e.data["from"] == "person" => {
                self.requests += 1;
                (self.steps, self.used_ms, self.started) = (0, 0, None);
                self.last = Spent::default();
            }
            "run.started" => {
                self.close();
                self.started = Some(e.ts);
            }
            // Nobody works while a question is open.
            "approval" | "tool.changed" => {
                let waited = e.data["waited_ms"].as_u64().unwrap_or(0);
                self.started = self.started.map(|from| from.saturating_add(waited));
            }
            "step" => self.steps += 1,
            "said" => {
                if let Ok(used) = serde_json::from_value::<Used>(e.data["used"].clone()) {
                    self.all.add(&used);
                    self.last.add(&used);
                }
            }
            "run.finished" => {
                self.close();
                if let Some(seconds) = e.data["seconds"].as_f64() {
                    self.used_ms = (seconds * 1000.0) as u64;
                }
            }
            _ => {}
        }
        if e.data["late"] != true {
            self.at = e.ts;
        }
    }

    fn bill(&self) -> Bill {
        let ms = self.used_ms + self.started.map_or(0, |from| self.at.saturating_sub(from));
        Bill {
            requests: self.requests,
            tokens: self.all.tokens(),
            usd: known(self.all.tokens(), self.all.cost()),
            limits: json!({"steps": self.steps, "seconds": ms as f64 / 1000.0, "tokens": self.last.tokens(),
                "usd": known(self.last.tokens(), self.last.cost())}),
        }
    }
}

/// Nothing used is no unknown price.
fn known(tokens: u64, usd: Option<f64>) -> Option<f64> {
    usd.or((tokens == 0).then_some(0.0))
}

pub struct Bill {
    requests: u64,
    tokens: u64,
    usd: Option<f64>,
    limits: Value,
}

impl Bill {
    /// From the last event of a session, which has the sums. Logs from before there were sums do not.
    pub fn at_the_end(events: &[Event]) -> Option<Bill> {
        let d = &events.iter().find(|e| e.kind == "run.finished")?.data;
        let all = d["all"].as_object()?;
        let (tokens, last) = (all["tokens"].as_u64()?, d["tokens"].as_u64().unwrap_or(0));
        Some(Bill {
            requests: all["requests"].as_u64()?,
            tokens,
            usd: known(tokens, all["usd"].as_f64()),
            limits: json!({"steps": d["steps"], "seconds": d["seconds"], "tokens": last, "usd": known(last, d["usd"].as_f64())}),
        })
    }

    pub fn of(sums: &Sums) -> Bill {
        sums.bill()
    }
}

/// Where a session stands, and who works on it.
pub enum Standing<'a> {
    /// We do, and this question is open.
    Ours(Option<&'a str>),
    /// Whatever the log and its lock say.
    Logged(State),
}

impl Standing<'_> {
    pub fn logged(run: &str, events: &[Event]) -> Self {
        Standing::Logged(state(run, events))
    }
    /// Another program works on it now.
    pub fn elsewhere(&self) -> bool {
        matches!(self, Standing::Logged(State::Working | State::Waiting))
    }
}

/// `events`: the newest one of each kind in `SUMMARY`.
pub fn head(run: &str, number: usize, ts: u64, events: &[Event], bill: &Bill, standing: &Standing) -> Value {
    let find = |kind: &str| events.iter().rfind(|e| e.kind == kind).map(|e| &e.data).unwrap_or(&Value::Null);
    let (created, started, finished) = (find("run.created"), find("run.started"), find("run.finished"));
    let ended = matches!(standing, Standing::Logged(State::Ended));
    let state = match standing {
        Standing::Ours(Some(_)) | Standing::Logged(State::Waiting) => "waiting",
        Standing::Ours(None) | Standing::Logged(State::Working) => "working",
        Standing::Logged(State::CutOff) => "cutoff",
        Standing::Logged(State::Ended) => match finished["status"].as_str() {
            Some("done") => "done",
            Some("budget") => "budget",
            Some("cancelled") => "stopped",
            _ => "failed",
        },
    };
    let question = match standing {
        Standing::Ours(question) => *question,
        Standing::Logged(_) => None,
    };
    let checked = finished["checked"].as_str().filter(|_| ended).unwrap_or("no");
    json!({"id": run, "number": number, "title": first_words(&asked(events), 100), "state": state, "checked": checked, "ts": ts,
        "usd": bill.usd, "tokens": bill.tokens, "requests": bill.requests, "model": started["model_name"],
        "effort": started["effort"].as_str().unwrap_or_default(), "copy": created["copy"].is_object(),
        "applied": created["applied"].is_object(), "here": !standing.elsewhere(), "question": question,
        "limits_used": bill.limits})
}

// ---- questions -----------------------------------------------------------------------------

/// A text to say yes to: never cut without a word.
fn whole(text: &str) -> String {
    let text = safe(text);
    match text.char_indices().nth(MOST_ASKED) {
        None => text,
        Some((at, _)) => format!("{}\n… [{} more letters, NOT SHOWN]", &text[..at], text[at..].chars().count()),
    }
}

/// A call that needs a yes, and which answers there are. Everything the terminal shows is in it, once: what has a place of its own
/// is not in `args` again.
pub fn question(q: &Question) -> (Value, Vec<&'static str>) {
    let text = |k: &str| q.args[k].as_str();
    let mut placed: Vec<&str> = vec![];
    let mut why: Vec<String> = vec![];
    if !q.why.trim().is_empty() && q.why != needs_ok(q.tool) {
        why.push(one_line(q.why));
    }
    let path = text("path").map(one_line);
    placed.extend(path.as_ref().map(|_| "path"));
    // Only what the tool itself says a call is about. An argument that is merely called so can stand among the others.
    let command = text("command").filter(|c| q.effect == Effect::Exec && q.subject == Some(c)).map(whole);
    placed.extend(command.as_ref().map(|_| "command"));
    if q.needs.is_some() && (text("needs") == q.needs || q.args["needs"].is_null()) {
        placed.push("needs");
    }
    let file = match &q.preview {
        Some(Ok(Preview { before, after })) => {
            let lines = Lines::to_agree(before.as_deref().unwrap_or_default(), after);
            match (lines.list.is_empty(), before.as_ref() == Some(after)) {
                (true, true) => why.push("Nothing in the file changes".into()),
                (true, false) if before.is_some() => why.push("Only the line endings change".into()),
                _ => {}
            }
            // What does not fit in there can still be read below.
            if lines.whole() {
                let shown: &[&str] = match q.tool {
                    "file.write" => &["content"],
                    "file.edit" => &["old", "new", "all"],
                    _ => &[],
                };
                placed.extend(shown);
            }
            let how = if before.is_some() { "changed" } else { "new" };
            file(path.as_deref().unwrap_or_default(), how, Some(lines))
        }
        None => Value::Null,
        Some(Err(reason)) => {
            why.push(one_line(reason));
            Value::Null
        }
    };
    let show = |v: &Value| v.as_str().map_or_else(|| whole(&v.to_string()), whole);
    let args: Vec<_> = match q.args.as_object() {
        Some(o) => {
            o.iter().filter(|(k, _)| !placed.contains(&&***k)).map(|(k, v)| json!([one_line(k), show(v)])).collect()
        }
        None => vec![json!(["", show(q.args)])],
    };
    let title = path.as_ref().map_or(one_line(q.tool), |path| format!("{} {}", one_line(q.tool), clip(path, 200)));
    let opens = q.needs.filter(|n| !n.is_empty()).map(screen::opens).into_iter().flatten().filter(|l| !l.is_empty());
    let mut answers = vec!["once", "no"];
    if !q.covers.is_empty() {
        answers.extend(["session", "project"]);
    }
    if !q.wider.is_empty() {
        answers.push("wider");
    }
    let view = json!({"kind": "call", "tool": one_line(q.tool), "title": title, "path": path, "command": command, "file": file,
        "args": args, "why": why.join(". "), "covers": one_line(q.covers), "wider": one_line(q.wider),
        "needs": q.needs.map(one_line), "opens": opens.collect::<Vec<_>>(), "since": now_ms()});
    (view, answers)
}

/// Tools that are not what a person agreed to before.
pub fn news(news: &ToolNews) -> (Value, Vec<&'static str>) {
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let says = |(tool, now): &(String, ToolSpec)| {
        // Marked as on the terminal, so that no line of a description can pass for the arguments.
        let mut lines = screen::labelled("what it says: ", &now.description);
        lines.extend(screen::labelled("arguments: ", &pretty(&now.parameters)));
        json!([one_line(tool), whole(&lines.join("\n"))])
    };
    let mut changed = vec![];
    for (tool, was, now) in &news.changed {
        let now = json!(now);
        // Every field that differs, whatever it is.
        let names = was.as_object().into_iter().chain(now.as_object()).flat_map(|o| o.keys()).collect::<BTreeSet<_>>();
        for name in names.into_iter().filter(|n| was[n.as_str()] != now[n.as_str()]) {
            let text = |v: &Value| v.as_str().map_or_else(|| pretty(v), str::to_string);
            let (before, after) = (text(&was[name.as_str()]), text(&now[name.as_str()]));
            let mut lines = Lines::to_agree(&before, &after);
            if !lines.whole() {
                // The page has no other place for it, so it has to say so itself.
                let words = format!("… NOT ALL OF IT IS SHOWN: {} more lines, and long lines are cut", lines.more);
                lines.list.push(json!(["@", null, null, words]));
            }
            changed.push(json!([one_line(tool), one_line(name), lines.list]));
        }
    }
    let new: Vec<_> = news.new.iter().map(says).collect();
    (
        json!({"kind": "tools", "plugin": one_line(news.plugin), "new": new, "changed": changed, "since": now_ms()}),
        vec!["yes", "no"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn lines_have_the_numbers_they_have_in_the_files() {
        let old: String = (1..=20).map(|n| format!("l{n}\n")).collect();
        let new = old.replace("l10\n", "x\ny\n");
        let lines = Lines::of(&old, &new, &mut ROOM.clone());
        assert_eq!((lines.plus, lines.minus, lines.more, lines.whole()), (2, 1, 0, true));
        let shown = json!(lines.list);
        assert_eq!(shown[0], json!(["@", null, null, ""]));
        assert_eq!(shown[1], json!([" ", 7, 7, "l7"]));
        assert_eq!(shown[4], json!(["-", 10, null, "l10"]));
        assert_eq!(shown[5], json!(["+", null, 10, "x"]));
        assert_eq!(shown[7], json!([" ", 11, 12, "l11"]));
        assert_eq!((shown[9].clone(), lines.list.len()), (json!([" ", 13, 14, "l13"]), 11));
        assert_eq!(shown[10], json!(["@", null, null, ""]));
        assert!(Lines::of("same\n", "same\n", &mut ROOM.clone()).list.is_empty());
    }

    #[test]
    fn what_does_not_fit_is_counted() {
        let long: String = (0..5000).map(|n| format!("{n}\n")).collect();
        let lines = Lines::of("", &long, &mut ROOM.clone());
        assert_eq!((lines.plus, lines.list.len(), lines.more, lines.whole()), (5000, MOST_LINES, 3000, false));
        let mut room = 100;
        let lines = Lines::of("", &long, &mut room);
        assert!(lines.list.len() < 10 && lines.list.len() + lines.more == 5000 && room == 0);
        let wide = Lines::of("", &"x".repeat(10_000), &mut ROOM.clone());
        assert!(!wide.whole() && wide.list[0].to_string().contains("bytes cut"));
        // To say yes to it takes all of the line, or a word that it is not all.
        let wide = Lines::to_agree("", &"x".repeat(10_000));
        assert!(wide.whole() && wide.list[0][3].as_str().unwrap().len() == 10_000);
        let wide = Lines::to_agree("", &"x".repeat(ROOM));
        assert_eq!((wide.whole(), wide.more, wide.list.len()), (false, 1, 1));
        let sly = Lines::of("", "a\u{202e}b", &mut ROOM.clone());
        assert_eq!(sly.list[0], json!(["+", null, 1, "a\\u{202e}b"]));
    }

    #[test]
    fn long_texts_lose_their_middle_and_say_so() {
        let mut text = "æ".repeat(MOST_TEXT);
        assert!(!shorten(&mut text));
        text = format!("start{text}end");
        assert!(shorten(&mut text) && text.starts_with("start") && text.ends_with("end"));
        assert!(text.contains("[8 letters not shown]"));
        let mut deep = json!({"a": [{"b": "x".repeat(MOST_TEXT + 1)}], "c": 1});
        assert!(shorten_all(&mut deep) && !shorten_all(&mut json!({"c": "short"})));
    }

    #[test]
    fn a_question_has_every_argument_exactly_once() {
        let ask = |tool, effect, args: &Value, subject, needs| {
            let (covers, wider) = ("all of it", "");
            let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
            let preview = crate::plugins::files::write_preview(args, workspace);
            question(&Question {
                call: "1",
                tool,
                effect,
                args,
                subject,
                workspace,
                preview,
                why: "",
                covers,
                needs,
                wider,
            })
        };
        let args = json!({"command": "echo \u{202e}hi", "needs": "internet", "minutes": 3});
        let (q, answers) = ask("shell", Effect::Exec, &args, Some("echo \u{202e}hi"), Some("internet"));
        assert_eq!((&q["command"], &q["args"]), (&json!("echo \\u{202e}hi"), &json!([["minutes", "3"]])));
        assert_eq!((&q["needs"], q["opens"].as_array().unwrap().len()), (&json!("internet"), 2));
        assert_eq!(answers, ["once", "no", "session", "project"]);
        // A tool from outside can call an argument what it likes.
        let args = json!({"command": "x", "needs": "y", "to": "z"});
        let (q, _) = ask("mail/send", Effect::Exec, &args, None, None);
        assert_eq!((&q["command"], &q["needs"], q["args"].as_array().unwrap().len()), (&Value::Null, &Value::Null, 3));
        // The whole change, or the text besides it.
        let short = json!({"path": "no such file", "content": "a\nb\n"});
        let (q, _) = ask("file.write", Effect::Write, &short, Some("no such file"), None);
        assert_eq!((&q["args"], &q["file"]["how"], &q["file"]["plus"]), (&json!([]), &json!("new"), &json!(2)));
        let long = json!({"path": "no such file", "content": "a\n".repeat(3000)});
        let (q, _) = ask("file.write", Effect::Write, &long, Some("no such file"), None);
        assert_eq!((&q["file"]["more"], &q["args"][0][0]), (&json!(1000), &json!("content")));
        assert_eq!(q["args"][0][1].as_str().unwrap().len(), 6000);
        let out = json!({"path": "../x", "content": "a"});
        let (q, _) = ask("file.write", Effect::Write, &out, Some("../x"), None);
        assert!(q["file"].is_null() && !q["why"].as_str().unwrap().is_empty() && q["args"][0][0] == "content", "{q:#}");
    }

    #[test]
    fn sums_are_those_of_the_core() {
        let e = |seq, ts, kind: &str, data| Event { seq, ts, kind: kind.into(), data };
        let used = json!({"used": {"model": "m", "input": 10, "output": 5, "usd": 0.5}});
        let mut events = vec![
            e(1, 1000, "run.created", json!({"task": {}})),
            e(2, 1000, "run.started", json!({})),
            e(3, 1500, "step", json!({})),
            e(4, 2000, "said", used.clone()),
            e(5, 9000, "approval", json!({"waited_ms": 6000})),
            e(6, 9500, "tool.unknown", json!({})),
        ];
        let bill = Sums::of(&events).bill();
        assert_eq!(bill.limits, json!({"steps": 1, "seconds": 2.5, "tokens": 15, "usd": 0.5}));
        events.push(e(7, 90_000, "message", json!({"from": "person", "task": {}})));
        events.push(e(8, 90_000, "run.started", json!({})));
        events.push(e(9, 91_000, "said", json!({"used": {"model": "m", "input": 1, "output": 1}})));
        let bill = Sums::of(&events).bill();
        assert_eq!((bill.requests, bill.tokens, bill.usd), (2, 17, None));
        assert_eq!(bill.limits, json!({"steps": 0, "seconds": 1.0, "tokens": 2, "usd": null}));
        assert_eq!(Sums::of(&events[..3]).bill().usd, Some(0.0));
    }
}
