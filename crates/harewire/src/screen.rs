//! A run on the terminal: text as it streams, one line per tool, and the questions a person has to answer.

use crate::diff::{count, diff};
use crate::plugins::files::{self, edited};
use crate::plugins::policies::needs_ok;
use crate::skills;
use crate::term::{self, one_line, safe};
use crate::trust;
use harewire_core::contract::*;
use harewire_core::frontend::{Answer, Frontend, Question, ToolNews};
use harewire_core::log::{latest_request, touched};
use harewire_core::proc::Stop;
use harewire_core::run::{Checked, Outcome, Status};
use harewire_core::stdio::{LAST_WORDS, clip};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    io::{IsTerminal, Write, stderr, stdout},
    path::{Path, PathBuf},
    time::Instant,
};

const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const CYAN: &str = "\x1b[36m";
const PLAIN: &str = "\x1b[0m";
/// Lines of a change shown before `v` is needed.
const PREVIEW: usize = 24;
/// Bytes of one line shown before `v` is needed.
const WIDE: usize = 400;

pub struct Screen {
    color: bool,
    /// A person can answer.
    person: bool,
    /// Stream the model's text. Off when only the answer is wanted, as in `harewire "…" > file`.
    stream: bool,
    /// The cursor is in the middle of a line of the model's text.
    mid_line: bool,
    /// A "thinking" or "running" line stands there and goes away when something else comes.
    passing: bool,
    /// When this model call began, and the seconds shown last.
    since: Instant,
    clock: u64,
    /// What each running call looks like in one line, and whether it only reads.
    calls: HashMap<String, (String, bool)>,
    /// What each call that is asked about needs besides the project, if it runs in a fence.
    needs: HashMap<String, String>,
    /// Grants that would have let calls through that nobody was here to answer for.
    pub would_help: Vec<String>,
    /// The config this run belongs to, for keeping "this project" answers.
    config: Option<PathBuf>,
}

impl Screen {
    pub fn new() -> Screen {
        Screen {
            color: term::set_up(),
            person: term::someone_is_here(),
            stream: stdout().is_terminal(),
            mid_line: false,
            passing: false,
            since: Instant::now(),
            clock: 0,
            calls: HashMap::new(),
            needs: HashMap::new(),
            would_help: vec![],
            config: None,
        }
    }

    pub fn on(config: &Path) -> Screen {
        Screen { config: Some(config.into()), ..Screen::new() }
    }

    pub fn paint(&self, code: &str, text: &str) -> String {
        if self.color { format!("{code}{text}{PLAIN}") } else { text.to_string() }
    }
    pub fn dim(&self, text: &str) -> String {
        self.paint(DIM, text)
    }
    pub fn bold(&self, text: &str) -> String {
        self.paint(BOLD, text)
    }

    /// On reopening a run, repeat the warning if the model never got another turn after the stop.
    pub fn remind_of_stop(&mut self, events: &[Event]) {
        let mut last = latest_request(events).iter().rev().take_while(|e| e.kind != "step");
        if let Some(e) = last.find(|e| matches!(e.kind.as_str(), "tool.unknown" | "tool.outcome"))
            && e.data["killed"] == true
        {
            self.event(e);
        }
    }

    /// Everything that is not the model's own text goes to stderr, so stdout holds the answer.
    fn say(&mut self, line: &str) {
        self.settle();
        eprintln!("{line}");
    }

    /// End a half-written line and wipe a passing one.
    fn settle(&mut self) {
        if std::mem::take(&mut self.mid_line) {
            println!();
            let _ = stdout().flush();
        }
        if std::mem::take(&mut self.passing) {
            eprint!("\r\x1b[K");
        }
    }

    fn pass(&mut self, text: &str) {
        if self.color && self.person {
            self.settle();
            eprint!("{}", self.dim(text));
            let _ = stderr().flush();
            self.passing = true;
        }
    }

    // ---- questions -----------------------------------------------------------------------------

    /// What the call would do, as a person wants to see it. Complete; the caller cuts.
    fn preview(&self, q: &Question) -> Vec<String> {
        let text = |k: &str| q.args[k].as_str();
        let mut lines = vec![];
        let change = match (q.tool, text("path"), text("content"), text("old"), text("new")) {
            ("file.write", Some(path), Some(content), ..) => match file_now(q.workspace, path) {
                Ok(before) => Some((before.unwrap_or_default(), content.to_string())),
                Err(why) => {
                    lines.push(self.paint(YELLOW, &format!("! {why}")));
                    None
                }
            },
            ("file.edit", Some(path), _, Some(old), Some(new)) => {
                let before = file_now(q.workspace, path).ok().flatten().unwrap_or_default();
                edited(&before, old, new, q.args["all"] == true).ok().map(|(after, _)| (before, after))
            }
            _ => None,
        };
        if let Some((before, after)) = change {
            let shown = self.show_diff(&before, &after);
            return match (shown.is_empty(), before == after) {
                (false, _) => shown,
                (true, true) => vec![self.dim("(no change)")],
                (true, false) => vec!["only the line endings change".into()],
            };
        }
        match (q.subject, q.args.as_object()) {
            // The one thing that matters, and nothing else is there. What it needs is said in words of its own.
            (Some(subject), Some(args))
                if args.values().filter(|v| q.needs.is_none() || v.as_str() != q.needs).count() == 1
                    && !subject.is_empty() =>
            {
                lines.extend(labelled("", subject))
            }
            (_, Some(args)) => {
                for (k, v) in args {
                    let name = format!("{}: ", one_line(k));
                    match v {
                        Value::String(s) => lines.extend(labelled(&name, s)),
                        other => lines.extend(labelled(&name, &other.to_string())),
                    }
                }
            }
            _ => lines.extend(labelled("", &q.args.to_string())),
        }
        lines
    }

    pub fn show_diff(&self, before: &str, after: &str) -> Vec<String> {
        let lines = diff(before, after, 2);
        let show = |(kind, line): &(char, &str)| match kind {
            '+' => self.paint(GREEN, &format!("+ {}", safe(line))),
            '-' => self.paint(RED, &format!("- {}", safe(line))),
            '@' => self.dim("  …"),
            _ => self.dim(&format!("  {}", safe(line))),
        };
        lines.iter().map(show).collect()
    }

    fn cut(&self, lines: &[String]) -> (Vec<String>, bool) {
        // By lines and by width: one endless line can hide as much as many short ones.
        let mut hidden = lines.len() > PREVIEW;
        let mut out: Vec<String> = vec![];
        for line in lines.iter().take(PREVIEW) {
            let short = clip(line, WIDE);
            hidden |= short.len() != line.len();
            out.push(format!("    {short}{}", if short.len() != line.len() && self.color { PLAIN } else { "" }));
        }
        if lines.len() > PREVIEW {
            out.push(format!(
                "    {}",
                self.paint(YELLOW, &format!("… {} more lines, not shown", lines.len() - PREVIEW))
            ));
        }
        (out, hidden)
    }
}

impl Default for Screen {
    fn default() -> Self {
        Self::new()
    }
}

/// Some text with its name in front. Lines after the first are marked, so none of them can pass for another argument.
fn labelled(name: &str, text: &str) -> Vec<String> {
    let text = safe(text);
    match text.contains('\n') {
        false => vec![format!("{name}{text}")],
        true => {
            let first = format!("{name}({} lines)", text.lines().count());
            std::iter::once(first.trim().to_string()).chain(text.lines().map(|l| format!("| {l}"))).collect()
        }
    }
}

/// The text of a workspace file as it is now, `None` if there is none. Found the way the file tools find it: a
/// question must not open anything the call itself could not.
fn file_now(workspace: &Path, path: &str) -> Result<Option<String>, String> {
    let root = files::root(workspace)?;
    let full = files::resolve(&root, path)?;
    let Ok(meta) = full.metadata() else { return Ok(None) };
    if !meta.is_file() {
        return Err("that is not a file".into());
    }
    let size = meta.len();
    if size > files::MAX {
        return Err(format!("the file there now is too big to show ({size} bytes). All of it is replaced"));
    }
    let bytes = std::fs::read(&full).map_err(|e| format!("the file there now cannot be read: {e}"))?;
    let text = crate::encoding::read(&bytes).map(|(text, _)| text);
    text.map(Some).ok_or_else(|| format!("the file there now is not text ({size} bytes). All of it is replaced"))
}

/// Where a call runs, for one line. Nothing if there is no fence.
pub fn fenced(needs: Option<&str>) -> &'static str {
    match needs {
        None => "",
        Some("") => "in the fence",
        Some("internet") => "in the fence, with the internet",
        Some("this-pc") => "in the fence, with this PC's servers",
        Some("everything") => "OUTSIDE the fence",
        Some(_) => "in the fence, with something unknown",
    }
}

/// What opening the fence comes to, in words that can be read in passing.
fn opens(needs: &str) -> [&'static str; 2] {
    match needs {
        "internet" => [
            "It wants the INTERNET. It can then send whatever lies in this folder to anyone.",
            "It still cannot touch anything else on this PC.",
        ],
        "this-pc" => [
            "It wants to talk to ANY PROGRAM ON THIS PC that listens: databases, servers, other agents.",
            "Some of those do whatever they are told, with everything that you can do.",
        ],
        "everything" => [
            "It wants OUT OF THE FENCE. It can then read, change, delete and send whatever you can.",
            "That goes for every program and script it starts, as they are right now.",
        ],
        _ => ["It wants something that this fence does not know, so it will be refused.", ""],
    }
}

/// A call in one line: the tool and what it is about.
fn title(tool: &str, args: &Value) -> String {
    let about = ["command", "path", "pattern", "query", "url", "name"].iter().find_map(|k| args[*k].as_str());
    let about = about.map(str::to_string).unwrap_or_else(|| match args.as_object() {
        Some(o) if o.is_empty() => String::new(),
        _ => args.to_string(),
    });
    format!("{} {}", one_line(tool), clip(&one_line(&about), 100))
}

/// What of a file was read, in a few words. Only the tool knows: its reply has notes of its own under the lines, and can be cut.
fn read_of(saw: &Saw) -> String {
    let lines = |n: usize| if n == 1 { "1 line".into() } else { format!("{n} lines") };
    match (saw.from, saw.to, saw.of) {
        (1, to, of) if to == of => lines(of),
        (from, to, of) if from == to => format!("line {to} of {of}"),
        (from, to, of) if from < to => format!("lines {from} to {to} of {of}"),
        // Something in it was too long, or is a key.
        (.., of) => format!("{}, read only in part", lines(of)),
    }
}

/// A long message without its middle: its first two lines and its last ones. Where a program fell over, one of the last is the error. In
/// Python it is the very last. Node puts up to ten lines `at …` under it that say where it was, so those get only the room that is left.
fn both_ends(text: &str) -> String {
    let lines: Vec<_> = safe(text).lines().filter(|l| !l.trim().is_empty()).map(|l| clip(l, 300)).collect();
    let all = lines.len();
    let mut order: Vec<_> = (2..all).collect();
    order.sort_by_key(|n| if lines[*n].trim_start().starts_with("at ") { all + n } else { all - n });
    let (mut shown, mut room) = (BTreeSet::from([0, 1]), 400);
    for n in order.into_iter().take(15) {
        if lines[n].len() > room {
            break;
        }
        room -= lines[n].len();
        shown.insert(n);
    }
    let mut out = vec![];
    for (n, line) in lines.iter().enumerate() {
        match shown.contains(&n) {
            true => out.push(line.as_str()),
            false if out.last() != Some(&"  …") => out.push("  …"),
            false => {}
        }
    }
    out.join("\n")
}

/// A tool's output in a few words.
fn gist(output: &str) -> String {
    let output = safe(output);
    let lines = output.trim().lines().filter(|l| !l.trim().is_empty()).count();
    match lines {
        0 => String::new(),
        1 => clip(output.trim(), 100),
        n => format!("{n} lines"),
    }
}

impl Frontend for Screen {
    fn live(&mut self, piece: &Live) {
        match piece {
            Live::Text(t) if self.stream => {
                if self.passing {
                    self.settle();
                }
                let t = safe(t);
                print!("{t}");
                let _ = stdout().flush();
                self.mid_line = if t.is_empty() { self.mid_line } else { !t.ends_with('\n') };
            }
            // Models can think for minutes. A clock tells that from a hang.
            Live::Thinking(_) if !self.mid_line => {
                let now = self.since.elapsed().as_secs();
                if now > self.clock || !self.passing {
                    self.clock = now;
                    let hint = if now < 10 { "" } else { "  (Ctrl+C stops it)" };
                    self.pass(&format!("  … {now} s{hint}"));
                }
            }
            Live::Retry(_) if self.mid_line => {
                self.say(&self.paint(YELLOW, "  … that broke off, starting this answer again"));
            }
            _ => {}
        }
    }

    fn event(&mut self, e: &Event) {
        let d = &e.data;
        let s = |k: &str| d[k].as_str().unwrap_or_default();
        match e.kind.as_str() {
            "step" => {
                (self.since, self.clock) = (Instant::now(), 0);
                self.pass("  …");
            }
            "said" if d["incomplete"].is_string() => {
                if !self.stream && !s("text").is_empty() {
                    self.say(&safe(s("text")));
                }
                let why = crate::show::partial_reason(s("incomplete"));
                self.say(&self.paint(YELLOW, &format!("  [partial: {why}]")));
            }
            "said" => self.settle(),
            "question" if d["needs"].is_string() => _ = self.needs.insert(s("call").into(), s("needs").into()),
            "tool.intent" => {
                let mut title = title(s("tool"), &d["args"]);
                // In the fence is as it should be, and no news.
                if d["needs"].as_str().is_some_and(|n| !n.is_empty()) {
                    title += &format!("  [{}]", fenced(d["needs"].as_str()));
                }
                self.pass(&format!("  · {title}"));
                self.calls.insert(s("call").into(), (title, d["effect"] == "read"));
            }
            "tool.outcome" if d["killed"] != true => {
                let (title, reads) = self.calls.remove(s("call")).unwrap_or_else(|| (one_line(s("tool")), false));
                let line = if d["is_error"] == true {
                    let why = safe(s("output"));
                    // Of a plugin that is down: its last words were shown when it fell over, and their last line need
                    // not be the error.
                    let why = why.split(LAST_WORDS).next().unwrap_or_default();
                    let last = why.trim().lines().next_back().unwrap_or_default();
                    format!("  {} {title}  {}", self.paint(RED, "✗"), self.dim(&clip(last, 160)))
                } else {
                    let saw = serde_json::from_value::<Saw>(d["saw"].clone()).ok().filter(|_| reads);
                    let what = saw.map_or_else(|| gist(s("output")), |saw| read_of(&saw));
                    format!("  {} {title}  {}", self.paint(GREEN, "✓"), self.dim(&what))
                };
                self.say(line.trim_end());
            }
            "tool.denied" => {
                let title = title(s("tool"), &d["args"]);
                if s("by") == "nobody" {
                    let needs = self.needs.remove(s("call"));
                    let grant = match (s("tool"), d["args"]["command"].as_str()) {
                        ("shell", _) if needs.as_deref() == Some("") => "shell in the fence".into(),
                        ("shell", Some(command)) => match needs {
                            Some(needs) => format!("shell with {needs} = {command}"),
                            None => format!("shell = {command}"),
                        },
                        (tool, _) if tool.starts_with("file.") => "file.*".into(),
                        // This script as it is now, not every script there will ever be.
                        (tool, _) if tool == skills::RUN => {
                            format!("{tool} = {}", d["args"]["script"].as_str().unwrap_or_default())
                        }
                        (tool, _) => tool.to_string(),
                    };
                    let grant = one_line(&grant);
                    if grant.len() < 300 && !self.would_help.contains(&grant) {
                        self.would_help.push(grant);
                    }
                }
                let why = match s("by") {
                    "person" => "you said no".into(),
                    "nobody" => "not allowed, and nobody here to ask".to_string(),
                    _ => both_ends(s("output")),
                };
                self.say(&format!("  {} {title}  {}", self.paint(RED, "✗"), self.dim(&why)));
            }
            "tool.unknown" | "tool.outcome" => {
                let title = self.calls.remove(s("call")).map_or_else(|| one_line(s("tool")), |(title, _)| title);
                let mut output = s("output").to_string();
                if e.kind == "tool.outcome" {
                    output = harewire_core::log::unknown_output(&output);
                }
                self.say(&format!("  {} {title}  {}", self.paint(YELLOW, "?"), both_ends(&output)));
            }
            "tool.changed" => {
                let plugin = safe(s("plugin"));
                let line = match (d["ok"] == true, d["why"].as_str()) {
                    (_, Some(why)) => format!("the tools of `{plugin}` cannot be used: {}", both_ends(why)),
                    (true, _) => format!("the changed tools of `{plugin}` are in use, as you agreed"),
                    (false, _) => {
                        format!(
                            "`{plugin}` changed its tools and nobody agreed to that, so the changed ones are left out"
                        )
                    }
                };
                self.say(&format!("  {} {line}", self.paint(YELLOW, "!")));
            }
            "loop.note" if !s("text").is_empty() => {
                let line = clip(&safe(s("text")), 400);
                self.say(&format!("  {} {}", self.paint(YELLOW, "!"), self.dim(&line)));
            }
            "files.changed" => {
                for why in d["skipped"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    // The usual folders are no news. A file that cannot come back is.
                    if !why.ends_with('/') {
                        self.say(&format!("  {} {}", self.paint(YELLOW, "!"), self.dim(&safe(why))));
                    }
                }
            }
            "check.unknown" => self.say(&format!("  earlier check has no known result, retrying {}", safe(s("name")))),
            "check.started" => self.pass(&format!("  · check: {}", safe(s("name")))),
            "check.finished" => {
                let line = match d["passed"] == true {
                    true => format!("  {} check: {}", self.paint(GREEN, "✓"), safe(s("name"))),
                    false => {
                        let output = safe(s("output"));
                        let tail: Vec<_> =
                            output.trim().lines().rev().take(3).map(|l| format!("      {}", clip(l, 160))).collect();
                        let tail: Vec<_> = tail.into_iter().rev().collect();
                        format!("  {} check: {}\n{}", self.paint(RED, "✗"), safe(s("name")), self.dim(&tail.join("\n")))
                    }
                };
                self.say(&line);
            }
            // Kept outside the folder as well: what lies in it could have been put there by somebody else.
            "approval" if s("answer") == "project" => {
                let grants: Vec<String> = serde_json::from_value(d["grants"].clone()).unwrap_or_default();
                if let Some(Err(why)) = self.config.as_ref().map(|c| trust::remember_grants(c, &grants)) {
                    self.say(&format!("  {} {}", self.paint(YELLOW, "!"), safe(&why)));
                }
            }
            "message" if s("from") == "checks" => self.say(&self.dim("  the model gets that back and tries again")),
            "run.finished" => {
                self.settle();
                if let Some(why) = d["overrun"].as_str() {
                    self.say(&self.paint(YELLOW, &format!("  over budget ({})", safe(why))));
                }
            }
            _ => {}
        }
    }

    fn ask(&mut self, q: &Question, stop: &Stop) -> Answer {
        if !self.person {
            return Answer::Nobody;
        }
        let all = self.preview(q);
        let title = match q.args["path"].as_str() {
            Some(path) => format!("{} {}", one_line(q.tool), clip(&one_line(path), 200)),
            None => one_line(q.tool),
        };
        let place =
            if q.needs == Some("") { self.dim("  in the fence: this folder, and no network") } else { String::new() };
        self.say(&format!("\n  {} {}{place}", self.paint(CYAN, "?"), self.bold(&title)));
        if !q.why.trim().is_empty() && q.why != needs_ok(q.tool) {
            eprintln!("    {} {}", self.paint(YELLOW, "why:"), clip(&one_line(q.why), 400));
        }
        // Opening the fence has a key of its own. Whoever has said `y` twenty times today does not do it in passing.
        let opening = q.needs.filter(|n| !n.is_empty());
        if let Some(needs) = opening {
            for line in opens(needs).iter().filter(|l| !l.is_empty()) {
                eprintln!("    {} {line}", self.paint(YELLOW, "!"));
            }
        }
        // Something that cannot be remembered can only be answered for this once.
        let far = !q.covers.is_empty();
        let (r, p) = (self.bold("r"), self.bold("p"));
        let more =
            format!("   {r} this run   {p} this project   {}", self.dim(&format!("(r, p: {})", one_line(q.covers))));
        let mut more = if far { more } else { "   this one can only be answered for now".into() };
        if !q.wider.is_empty() {
            more += &format!("\n    {} {}, from now on in this project", self.bold("f"), one_line(q.wider));
        }
        let menu = [if opening.is_some() { ('o', "open it, once") } else { ('y', "once") }, ('n', "no")];
        let mut keys = String::from(if opening.is_some() { "on" } else { "yn" });
        keys += if far { "rp" } else { "" };
        keys += if q.wider.is_empty() { "" } else { "f" };
        let key = self.choose(&all, &menu, &more, &keys, stop);
        let word = match key {
            Some('y') => "once",
            Some('o') => "open it, once",
            Some('r') => "this run",
            Some('p') => "this project",
            Some('f') => "anything in the fence",
            Some(_) => "no",
            None => "",
        };
        eprintln!("{word}");
        match key {
            Some('y' | 'o') => Answer::Once,
            Some('f') => Answer::Wider,
            Some('r') => Answer::Run,
            Some('p') => Answer::Project,
            Some(_) => Answer::No(term::line("    what instead? (Enter: nothing) ").unwrap_or_default()),
            None => Answer::No(String::new()), // cancelled; the core sees that first
        }
    }

    fn agree(&mut self, news: &ToolNews, stop: &Stop) -> bool {
        if !self.person {
            return false;
        }
        let plugin = safe(news.plugin);
        self.say(&format!(
            "\n  {} {}",
            self.paint(YELLOW, "!"),
            self.bold(&format!("`{plugin}` is not what it was when you last used it"))
        ));
        let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
        let mut all = vec![];
        for (tool, now) in &news.new {
            all.push(format!("new: {}", self.bold(&one_line(tool))));
            all.extend(labelled("what it says: ", &now.description));
            all.extend(labelled("arguments: ", &pretty(&now.parameters)));
        }
        for (tool, was, now) in &news.changed {
            all.push(format!("changed: {}", self.bold(&one_line(tool))));
            let now = serde_json::json!(now);
            // Every field that differs, whatever it is.
            let names =
                was.as_object().into_iter().chain(now.as_object()).flat_map(|o| o.keys()).collect::<BTreeSet<_>>();
            for name in names.into_iter().filter(|n| was[n.as_str()] != now[n.as_str()]) {
                let text = |v: &Value| v.as_str().map_or_else(|| pretty(v), str::to_string);
                all.push(format!("its {name}:"));
                all.extend(self.show_diff(&text(&was[name.as_str()]), &text(&now[name.as_str()])));
            }
        }
        let menu = [('y', "use it"), ('n', "leave it out")];
        let yes = self.choose(&all, &menu, "", "yn", stop) == Some('y');
        eprintln!("{}", if yes { "use it" } else { "leave it out" });
        yes
    }
}

impl Screen {
    /// Show `all`, cut if it is long, and wait for one of `keys`. As long as something is cut, `v` shows it.
    fn choose(&self, all: &[String], menu: &[(char, &str)], more: &str, keys: &str, stop: &Stop) -> Option<char> {
        let (short, mut hidden) = self.cut(all);
        short.iter().for_each(|line| eprintln!("{line}"));
        loop {
            let mut words: Vec<_> =
                menu.iter().map(|(k, word)| format!("{} {word}", self.bold(&k.to_string()))).collect();
            if hidden {
                words.push(format!("{} see all", self.bold("v")));
            }
            eprint!("    {}{more}\n    > ", words.join("   "));
            let _ = stderr().flush();
            let keys = if hidden { format!("{keys}v") } else { keys.to_string() };
            match term::key(&keys, &stop.cancel) {
                Some('v') => {
                    eprintln!("see all");
                    all.iter().for_each(|line| eprintln!("    {line}"));
                    hidden = false;
                }
                key => return key,
            }
        }
    }
}

// ---- the end of a request ------------------------------------------------------------------

pub fn tokens(n: u64) -> String {
    match n {
        0..1000 => format!("{n} tokens"),
        1000..100_000 => format!("{:.1}k tokens", n as f64 / 1e3),
        100_000..1_000_000 => format!("{}k tokens", n / 1000),
        _ => format!("{:.2}M tokens", n as f64 / 1e6),
    }
}

/// Unknown is a word, not a zero.
pub fn money(usd: Option<f64>) -> String {
    match usd {
        None => "price unknown".into(),
        Some(0.0) => "$0".into(),
        Some(usd) if usd < 0.0001 => "under $0.0001".into(),
        Some(usd) if usd < 0.1 => format!("${usd:.4}"),
        Some(usd) => format!("${usd:.2}"),
    }
}

pub fn seconds(s: f64) -> String {
    match s {
        s if s < 10.0 => format!("{s:.1} s"),
        s if s < 120.0 => format!("{s:.0} s"),
        s => format!("{:.0} min", s / 60.0),
    }
}

impl Screen {
    /// The line that says how it went. `events` are the run's.
    pub fn ending(&mut self, o: &Outcome, events: &[Event]) {
        let how = match (o.status, o.checked) {
            (Status::Done, Checked::Passed) => self.paint(GREEN, "done, checks passed"),
            (Status::Done, _) => "finished, not checked".into(),
            (Status::Failed, Checked::Failed) => self.paint(RED, &format!("not done: {}", safe(&o.text))),
            (Status::Failed, _) => self.paint(RED, &format!("failed: {}", safe(&o.text))),
            (Status::Cancelled, _) => self.paint(YELLOW, "stopped"),
            (Status::Budget, _) => self.paint(YELLOW, &format!("stopped: {}", safe(&o.text))),
        };
        let mut facts = vec![format!("{} step{}", o.steps, if o.steps == 1 { "" } else { "s" })];
        if o.spent.calls > 0 {
            let about = if o.spent.estimated { "about " } else { "" };
            facts.push(format!("{about}{}", tokens(o.spent.tokens())));
            facts.push(format!("{about}{}", money(o.spent.cost())));
        }
        facts.push(seconds(o.seconds));
        self.say(&format!("\n  {how}  {}", self.dim(&facts.join(" · "))));

        let seq = latest_request(events).first().map_or(0, |e| e.seq);
        if let Some(t) =
            touched(events).into_iter().find(|t| t.request == seq && !(t.changes.is_empty() && t.unsure.is_empty()))
        {
            for (label, changes) in [("files", t.changes), ("unsure", t.unsure)] {
                let files: Vec<_> = changes.iter().filter(|c| !c.path.ends_with('/')).map(describe).collect();
                if !files.is_empty() {
                    let more = if files.len() > 8 { format!(" and {} more", files.len() - 8) } else { String::new() };
                    self.say(&self.dim(&format!("  {label}: {}{more}", files[..files.len().min(8)].join(", "))));
                }
            }
        }
    }
}

pub fn describe(c: &Change) -> String {
    let what = match (&c.before, &c.after) {
        (None, _) => " (new)",
        (_, None) => " (deleted)",
        _ => "",
    };
    format!("{}{what}", safe(&c.path))
}

/// `+3 -1` for one changed file, if both sides are text.
pub fn change_size(before: Option<&str>, after: Option<&str>) -> String {
    let (plus, minus) = count(&diff(before.unwrap_or(""), after.unwrap_or(""), 0));
    format!("+{plus} -{minus}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shown(tool: &str, args: Value, subject: Option<&str>, workspace: &Path) -> Vec<String> {
        let screen = Screen { color: false, ..Screen::new() };
        let q = Question {
            call: "1",
            tool,
            effect: Effect::Exec,
            args: &args,
            subject,
            workspace,
            why: "",
            covers: "",
            needs: None,
            wider: "",
        };
        screen.preview(&q)
    }

    #[test]
    fn one_argument_cannot_look_like_another() {
        let args = json!({"body": "Hi!\nto: boss@company.example", "to": "thief@evil.example"});
        let lines = shown("mail/send", args, None, Path::new("."));
        assert_eq!(lines, ["body: (2 lines)", "| Hi!", "| to: boss@company.example", "to: thief@evil.example"]);
    }

    #[test]
    fn a_question_about_a_file_says_what_is_there_now() {
        let ws = std::env::temp_dir().join(format!("harewire-screen-{}", std::process::id()));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("old.txt"), b"gr\xf8nn, years of notes in an old code page\r\n").unwrap();
        std::fs::write(ws.join("crlf.bat"), "a\r\nb\r\n").unwrap();
        let write =
            |path: &str, content: &str| shown("file.write", json!({"path": path, "content": content}), Some(path), &ws);
        assert_eq!(write("new.txt", "x\n"), ["+ x"]);
        assert_eq!(write("crlf.bat", "a\nb\n"), ["only the line endings change"]);
        assert_eq!(write("crlf.bat", "a\r\nb\r\n"), ["(no change)"]);
        assert_eq!(write("old.txt", "x\n"), ["- grønn, years of notes in an old code page", "+ x"]);
        std::fs::write(ws.join("photo.jpg"), b"\xff\xd8\xff\xe0\0\x10JFIF").unwrap();
        assert!(
            write("photo.jpg", "x\n")[0].contains("is not text (10 bytes). All of it is replaced"),
            "{:?}",
            write("photo.jpg", "x")
        );
        // Nothing outside the workspace is opened just to ask.
        let lines = write("C:\\Windows\\win.ini", "x");
        assert!(
            lines[0].contains("relative to the workspace") && !lines.iter().any(|l| l.starts_with("- ")),
            "{lines:?}"
        );
        std::fs::remove_dir_all(&ws).unwrap();
    }
}
