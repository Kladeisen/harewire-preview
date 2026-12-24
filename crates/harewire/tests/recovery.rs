//! Undo after something went wrong: a crash, somebody else at work, an undo that is cut off itself. And that a run is
//! still the same run when it is named a second time.

mod common;
use common::*;
use harewire::{
    history::{find_run, take_back},
    plugins::registry,
    project::Project,
};
use harewire_core::{
    assembly::{open_snapshot, open_store},
    contract::*,
    proc::Cancel,
    run::{Status, Task, now_ms, say, start},
};
use serde_json::{Value, json};
use std::fs;

const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \"files.db\" }\n";

fn project(testbed: &Testbed) -> Project {
    Project::load(&testbed.dir.join("harewire.toml")).unwrap()
}

#[test]
fn a_call_stopped_after_dispatch_is_unknown_in_the_next_chat() {
    let plugin = any_plugin("[[tool]]", "slow", "slow tool 1.0 hang");
    let command = "echo partway& echo x>>ran.txt& ping -n 60 127.0.0.1 >nul";
    for (name, args) in [("slow", json!({})), ("shell", json!({"command": command}))] {
        let (url, seen) = fake_provider(vec![answer("", &[(name, args)]), answer("Checked.", &[])]);
        let testbed = Testbed::new("stopped")
            .config(&[&on_model("loop.native", &url, ""), GRANTS, SQLITE, TOOLS, &plugin])
            .task(&format!(r#""{name}""#), 4, 30);
        let mut plugins = harewire::setup::build(&project(&testbed)).unwrap();
        let task = harewire::load_task(&testbed.dir.join("task.toml")).unwrap();
        let cancel = Cancel::default();
        let (button, marker) = (cancel.clone(), testbed.ws("ran.txt"));
        let press = std::thread::spawn(move || {
            wait_for("the effect", || fs::read(&marker).ok().filter(|b| !b.is_empty()));
            button.cancel();
        });
        let stopped = start(&mut plugins, task.clone(), cancel, &mut Person::default()).unwrap();
        press.join().unwrap();
        assert_eq!(stopped.status, Status::Cancelled);
        let id = &stopped.run;
        let events = testbed.events(id);
        let ends: Vec<_> = events.iter().filter(|e| e.kind == "tool.outcome" || e.kind == "tool.unknown").collect();
        assert_eq!(ends.len(), 1);
        assert_eq!(ends[0].kind, "tool.unknown", "{name}: {:?}", ends[0].data);
        assert_eq!(ends[0].data["killed"], true);
        let shown = testbed.call(&["show", id]).out;
        let line = shown.lines().find(|l| l.contains("tool.unknown")).unwrap();
        let next = Task { goal: "check what happened".into(), ..task };
        let done = say(&mut plugins, id, next, Cancel::default(), &mut Person::default()).unwrap();
        assert_eq!(done.status, Status::Done);
        let body = sent(&seen, 1);
        let reply = body["messages"].as_array().unwrap().iter().find(|m| m["role"] == "tool").unwrap();
        for text in [line, reply["content"].as_str().unwrap()] {
            assert!(text.contains("outcome unknown") && text.contains("check before retrying"), "{text}");
            if name == "shell" {
                assert!(text.contains("partway"), "{text}");
            }
        }
        assert_eq!(fs::read_to_string(testbed.ws("ran.txt")).unwrap().lines().count(), 1);
        assert_eq!(testbed.kinds(id).iter().filter(|k| *k == "tool.unknown").count(), 1);
    }
}

fn slow_call(mode: &str, seconds: u32, run_seconds: u32) -> Testbed {
    let tool = any_plugin("[[tool]]", "slow", mode) + &format!("timeout_seconds = {seconds}\n");
    let steps = r#"{ tool = "slow", args = { child = true } }, { tool = "file.read", args = { path = "next.txt" } }"#;
    let testbed = Testbed::new("deadline").config(&[&scripted(steps), GRANTS, SQLITE, &tool, TOOLS]);
    fs::write(testbed.ws("next.txt"), "still working").unwrap();
    testbed.task(r#""slow", "file.read""#, 3, run_seconds)
}

fn times_out(mode: &str) {
    let testbed = slow_call(mode, 1, 10);
    let mut plugins = harewire::setup::build(&project(&testbed)).unwrap();
    let task = harewire::load_task(&testbed.dir.join("task.toml")).unwrap();
    let marker = testbed.ws("ran.txt");
    let watch = std::thread::spawn(move || {
        let pid = wait_for("the tool", || fs::read_to_string(&marker).ok()?.trim().parse().ok());
        assert_all_gone(&tree_with(pid, "ping.exe"));
    });
    let done = start(&mut plugins, task, Cancel::default(), &mut Person::default()).unwrap();
    // The profile is still alive. Dropping it here would kill any leftover child and hide the fault.
    watch.join().unwrap();
    assert_eq!(done.status, Status::Done, "{}", done.text);
    let events = testbed.events(&done.run);
    let ends: Vec<_> = events.iter().filter(|e| e.kind == "tool.outcome" || e.kind == "tool.unknown").collect();
    assert_eq!(ends.len(), 2);
    assert_eq!(ends[0].kind, "tool.unknown", "{:?}", ends[0]);
    assert_eq!(ends[0].data["tool"], "slow");
    assert_eq!(ends[0].data["killed"], true);
    assert!(ends[0].data["output"].as_str().unwrap().contains("1 s"), "{:?}", ends[0]);
    assert!((1000..4000).contains(&ends[0].data["ms"].as_u64().unwrap()));
    assert_eq!(ends[1].kind, "tool.outcome");
    assert_eq!(ends[1].data["tool"], "file.read");
    assert_eq!(ends[1].data["is_error"], false);
    assert!(done.text.contains("still working"), "{}", done.text);
    assert_eq!(fs::read_to_string(testbed.ws("ran.txt")).unwrap().lines().count(), 1);
}

#[test]
fn a_hanging_tool_uses_only_its_own_time() {
    times_out("slow tool 1.0 hang");
}

#[test]
fn notifications_do_not_buy_a_tool_more_time() {
    times_out("slow tool 1.1 busy");
}

#[test]
fn the_run_deadline_still_wins_during_notifications() {
    let testbed = slow_call("slow tool 1.1 busy", 10, 1);
    let ran = testbed.run();
    assert!(ran.out.contains("BUDGET") && ran.out.contains("time budget used up (1 s)"), "{}", ran.out);
    let kinds = testbed.kinds(&ran.id());
    assert_eq!(kinds.iter().filter(|k| *k == "tool.unknown").count(), 1, "{}", ran.out);
    assert!(!kinds.iter().any(|k| k == "tool.outcome"));
}

#[test]
fn a_tool_timeout_must_be_positive_and_on_an_external_tool() {
    let zero = slow_call("slow tool 1.0 hang", 0, 10).run();
    assert!(zero.err.contains("timeout_seconds"), "{}", zero.err);
    let testbed = Testbed::new("misplaced").config(&[&scripted(""), GRANTS, SQLITE, TOOLS, "timeout_seconds = 1"]);
    let ran = testbed.call(&["plugins"]);
    assert_ne!(ran.code, 0, "{}", ran.out);
    assert!(ran.err.contains("timeout_seconds") && ran.err.contains("shell"), "{}", ran.err);
}

/// A run written down by hand, with real files, a real snapshot and a real store: what happened is then exact.
struct Told {
    testbed: Testbed,
    run: String,
    store: Box<dyn StorePlugin>,
    snapshot: Box<dyn SnapshotPlugin>,
}

impl Told {
    fn new(files: &[(&str, &str)]) -> Told {
        let testbed = Testbed::new("told").config(&[&scripted(""), GRANTS, SQLITE, SNAPSHOT, TOOLS]);
        files.iter().for_each(|(name, text)| fs::write(testbed.ws(name), text).unwrap());
        let config = project(&testbed).config;
        let store = open_store(&config, &registry()).unwrap();
        let mut snapshot = open_snapshot(&config, &registry()).unwrap();
        snapshot.take(&testbed.ws(""), None).unwrap();
        // Its own name: a run is locked for the whole PC while something is done with it.
        let run = testbed.dir.file_name().unwrap().to_string_lossy().to_lowercase();
        Told { testbed, run, store, snapshot }
    }
    fn log(&mut self, kind: &str, data: Value) {
        self.store.append(&self.run, now_ms(), kind, &data).unwrap();
    }
    fn asks(&mut self, goal: &str) {
        let task = Task {
            goal: goal.into(),
            workspace: self.testbed.ws(""),
            max_steps: 9,
            max_seconds: 60,
            ..Default::default()
        };
        let first = self.store.events(&self.run).unwrap().is_empty();
        match first {
            true => self.log("run.created", json!({"run": self.run, "task": task})),
            false => self.log("message", json!({"from": "person", "text": goal, "task": task})),
        }
    }
    /// The model writes files. `unsure`: as resume notes it after a crash.
    fn writes(&mut self, files: &[(&str, &str)], unsure: bool) {
        files.iter().for_each(|(name, text)| fs::write(self.testbed.ws(name), text).unwrap());
        let taken = self.snapshot.take(&self.testbed.ws(""), None).unwrap();
        self.log("files.changed", json!({"call": "c", "at": taken.at, "changes": taken.changes, "unsure": unsure}));
    }
    /// From here on another run of the same project.
    fn new_run(&mut self, name: &str, goal: &str) {
        self.run = format!("{}-{name}", self.testbed.dir.file_name().unwrap().to_string_lossy().to_lowercase());
        self.asks(goal);
    }
    /// The program itself, as a person calls it.
    fn says(&self, args: &[&str]) -> String {
        let ran = self.testbed.call(args);
        ran.out + &ran.err
    }
    fn undo(&self, unsure: bool) -> Result<String, String> {
        take_back(&project(&self.testbed), &self.run, unsure)
    }
    fn is(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.testbed.ws(name)).ok()
    }
}

#[test]
fn what_undo_leaves_after_a_crash_can_be_taken_back_as_it_says() {
    let mut t = Told::new(&[]);
    t.asks("first");
    t.writes(&[("first.txt", "1")], false);
    t.asks("second");
    t.writes(&[("sure.txt", "s")], false);
    t.writes(&[("maybe.txt", "m")], true);
    let said = t.undo(false).unwrap();
    assert!(said.contains("sure.txt") && said.contains("maybe.txt") && said.contains("--unsure"), "{said}");
    assert_eq!((t.is("sure.txt"), t.is("maybe.txt")), (None, Some("m".into())));
    // The advice it just gave, and nothing of the request before.
    let said = t.undo(true).unwrap();
    assert!(said.contains("maybe.txt") && !said.contains("first.txt") && !said.contains("sure.txt"), "{said}");
    assert_eq!((t.is("maybe.txt"), t.is("first.txt")), (None, Some("1".into())));
    // Now it is the turn of the one before.
    t.undo(false).unwrap();
    assert_eq!(t.is("first.txt"), None);
    assert!(t.undo(true).is_err());
}

#[test]
fn a_file_changed_before_and_during_a_crash_goes_back_to_the_start_or_stays() {
    for crash_first in [false, true] {
        let mut t = Told::new(&[("both.txt", "mine")]);
        t.asks("go");
        t.writes(&[("both.txt", "one"), ("other.txt", "o")], crash_first);
        t.writes(&[("both.txt", "two")], !crash_first);
        if !crash_first {
            // What is certain goes back. The file that is not certain stays, and it says so.
            let said = t.undo(false).unwrap();
            assert!(said.contains("both.txt") && said.contains("--unsure"), "{said}");
            assert_eq!((t.is("other.txt"), t.is("both.txt")), (None, Some("two".into())));
        }
        t.undo(true).unwrap();
        assert_eq!((t.is("other.txt"), t.is("both.txt")), (None, Some("mine".into())), "crash first: {crash_first}");
    }
}

#[test]
fn an_undo_that_is_killed_in_the_middle_can_be_said_again_and_leaves_no_mess() {
    const FILES: usize = 500;
    let name = |n: usize| format!("f{n:03}.txt");
    // Killing it between two renames takes luck, so there are a few tries.
    let caught = (0..8).any(|_| {
        let mut t = Told::new(&[]);
        (0..FILES).for_each(|n| fs::write(t.testbed.ws(&name(n)), format!("before {n}")).unwrap());
        t.snapshot.take(&t.testbed.ws(""), None).unwrap();
        t.asks("go");
        let after: Vec<_> = (0..FILES).map(|n| (name(n), format!("after {n}"))).collect();
        t.writes(&after.iter().map(|(a, b)| (&a[..], &b[..])).collect::<Vec<_>>(), false);
        let mut child = t.testbed.command(&["undo", &t.run]).spawn().unwrap();
        wait_for("the first file to go back", || (t.is(&name(0))? == "before 0").then_some(()));
        child.kill().unwrap();
        child.wait().unwrap();
        // Every file is the one or the other, never half of it.
        let left = (0..FILES).filter(|n| t.is(&name(*n)).unwrap() == format!("after {n}")).count();
        let back = (0..FILES).filter(|n| t.is(&name(*n)).unwrap() == format!("before {n}")).count();
        assert_eq!(left + back, FILES);

        // What it left behind is nobody's business: not the model's, not the next look's, not git's.
        let seen = fs::read_dir(t.testbed.ws("")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
        let strange: Vec<_> = seen.filter(|n| !n.starts_with('f') && n != ".harewire").collect();
        assert_eq!(strange, Vec::<String>::new());
        let taken = t.snapshot.take(&t.testbed.ws(""), None).unwrap();
        assert!(taken.changes.iter().all(|c| c.path.starts_with('f')), "{:?}", taken.changes);

        t.undo(false).unwrap();
        assert!((0..FILES).all(|n| t.is(&name(n)).unwrap() == format!("before {n}")));
        assert!(!t.testbed.ws(".harewire").exists(), "a finished undo clears up after the one before");
        left > 0
    });
    assert!(caught, "never caught it in the middle");
}

// ---- which run is meant -------------------------------------------------------------------------

/// The numbers and first words in `harewire runs`, from the top.
fn listed(t: &Told) -> Vec<(String, String)> {
    let line = |l: &str| {
        let number = l.split_whitespace().next()?.parse::<u32>().ok()?;
        Some((number.to_string(), l.split_whitespace().last()?.to_string()))
    };
    t.says(&["runs"]).lines().filter_map(line).collect()
}

#[test]
fn saying_the_same_undo_twice_never_takes_back_other_work() {
    let mut t = Told::new(&[("calendar.py", "wrong")]);
    t.new_run("a", "fix calendar");
    t.writes(&[("calendar.py", "right")], false);
    let fix = t.run.clone();
    t.new_run("b", "write notes");
    t.writes(&[("plan.md", "plan"), ("done.md", "done")], false);
    let notes = t.run.clone();
    let list = [("2", "notes"), ("1", "calendar")].map(|(n, w)| (n.to_string(), w.to_string()));
    assert_eq!(listed(&t), list);

    fs::write(t.testbed.ws("calendar.py"), "mine").unwrap();
    let before = t.store.events(&fix).unwrap().len();
    for _ in 0..3 {
        let said = t.says(&["undo", "1"]);
        assert!(said.contains("1 \"fix calendar\": nothing was taken back: calendar.py was changed since"), "{said}");
        assert_eq!((t.is("plan.md"), t.is("calendar.py")), (Some("plan".into()), Some("mine".into())));
        // Nothing happened, so it is not the latest work now, and `last` is still the notes.
        assert_eq!(t.store.events(&fix).unwrap().len(), before);
        assert_eq!(listed(&t), list);
        assert_eq!(find_run(&mut *t.store, "last").unwrap(), notes);
    }

    // When it does work it comes to the top of the list, under the number it always had.
    fs::write(t.testbed.ws("calendar.py"), "right").unwrap();
    let said = t.says(&["undo", "1"]);
    assert!(said.contains("1 \"fix calendar\": took back calendar.py"), "{said}");
    assert_eq!(listed(&t), [list[1].clone(), list[0].clone()]);
    let said = t.says(&["undo", "1"]);
    assert!(said.contains("1 \"fix calendar\": there are no file changes to take back"), "{said}");
    assert_eq!((t.is("plan.md"), t.is("calendar.py")), (Some("plan".into()), Some("wrong".into())));
    // Every way to name a run still finds it.
    for (name, run) in [("1", &fix), ("2", &notes), (&fix[..], &fix), (&notes[..], &notes), ("last", &fix)] {
        assert_eq!(&find_run(&mut *t.store, name).unwrap(), run, "{name}");
    }
    assert_eq!(find_run(&mut *t.store, "told").unwrap_err(), "`told` fits 2 sessions. Give more of the id");
    for name in ["0", "3", "project"] {
        assert!(find_run(&mut *t.store, name).is_err(), "{name}");
    }
}

#[test]
fn an_undo_in_a_chat_names_the_request_it_is_about() {
    let mut t = Told::new(&[]);
    t.asks("first thing");
    t.writes(&[("one.txt", "1")], false);
    let long = format!("second thing {}", "ø".repeat(80));
    t.asks(&long);
    t.writes(&[("two.txt", "2")], false);
    t.writes(&[("maybe.txt", "m")], true);
    let said = t.undo(false).unwrap();
    assert!(said.starts_with(&format!("1 \"second thing {}…\": took back two.txt", "ø".repeat(37))), "{said}");
    assert!(said.contains("`harewire undo 1 --unsure`"), "{said}");
    let said = t.undo(true).unwrap();
    assert!(said.starts_with("1 \"second thing") && said.contains(": took back maybe.txt"), "{said}");
    assert!(t.undo(false).unwrap().starts_with("1 \"first thing\": took back one.txt"));
}

#[test]
fn each_project_counts_its_own_runs() {
    let (mut a, mut b) = (Told::new(&[]), Told::new(&[]));
    a.new_run("x", "first here");
    b.new_run("y", "first there");
    a.new_run("z", "second here");
    let find = |t: &mut Told, n: &str| find_run(&mut *t.store, n);
    assert!(find(&mut a, "1").unwrap().ends_with("-x"));
    assert!(find(&mut b, "1").unwrap().ends_with("-y"));
    assert!(find(&mut a, "2").unwrap().ends_with("-z"));
    assert!(find(&mut b, "2").is_err());
}

#[test]
fn a_number_survives_a_clock_that_was_set_back() {
    let mut t = Told::new(&[]);
    // Three runs from before numbers were written down: counted by when they were made, not by when they were last used.
    for (run, ts) in [("b", 2000), ("a", 3000), ("c", 1000), ("b", 9000)] {
        t.store.append(run, ts, "run.created", &json!({})).unwrap();
    }
    let runs = |t: &mut Told| ["1", "2", "3", "4"].map(|n| find_run(&mut *t.store, n).unwrap_or_default());
    assert_eq!(runs(&mut t), ["c", "b", "a", ""]);
    t.store.append("d", 5, "run.created", &json!({})).unwrap();
    assert_eq!(runs(&mut t), ["c", "b", "a", "d"]);
}
