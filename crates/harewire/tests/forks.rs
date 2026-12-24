//! Going back to a step, trying again in a copy, and bringing the result in. With both loops.

mod common;
use common::*;
use harewire::copies::{Copy, Source, make};
use harewire::project::Project;
use harewire::setup::build;
use harewire_core::assembly::open_snapshot;
use harewire_core::contract::Event;
use harewire_core::frontend::Answer;
use harewire_core::log::cut;
use harewire_core::proc::Cancel;
use harewire_core::run::{Status, new_id, start};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

const TOOLS: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"shell\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str =
    "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\", max_file_mb = 1 }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const ALL: &str = "allow = [\"file.*\", \"shell\"]";

fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}
fn shell(command: &str) -> (&'static str, Value) {
    ("shell", json!({"command": command}))
}
/// The conversation it was sent, as one text.
fn heard(body: &Value) -> String {
    body["messages"].to_string()
}

fn testbed(the_loop: &str, url: &str, allow: &str) -> Testbed {
    let testbed = Testbed::apart("forks");
    fs::write(testbed.dir.join("start.txt"), "as it began\r\n").unwrap();
    testbed.config(&[allow, &on_model(the_loop, url, PRICE), ASK, STORE, SNAPSHOT, TOOLS])
}

fn last_run(testbed: &Testbed) -> Vec<Event> {
    let project = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut store = harewire::history::store(&project).unwrap();
    let run = harewire::history::find_run(&mut *store, "last").unwrap();
    store.events(&run).unwrap()
}

fn copy_of(testbed: &Testbed) -> Copy {
    Copy::of_run(last_run(testbed).first()).expect("it worked in a copy")
}

// ---- the folder as it was ------------------------------------------------------------------

struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % sides
    }
}

/// Do something to the folder, as a person or a program might while the model thinks.
fn disturb(dir: &Path, dice: &mut Dice) {
    let there: Vec<String> = files(dir).into_keys().filter(|f| f != "harewire.toml").collect();
    let plain: Vec<_> = there.iter().filter(|f| !f.ends_with('/')).cloned().collect();
    let pick = |dice: &mut Dice, from: &[String]| (!from.is_empty()).then(|| from[dice.roll(from.len())].clone());
    let bytes = |dice: &mut Dice, n: usize| (0..n).map(|_| dice.roll(256) as u8).collect::<Vec<u8>>();
    let fresh = |dice: &mut Dice| {
        let name = ["a.txt", "blåbær 🐇.md", "UPPER.TXT", "no ending", "x.bin", ".hidden"][dice.roll(6)];
        let folder = ["", "sub/", "sub/deep/er/", "Other Folder/"][dice.roll(4)];
        (folder.to_string(), format!("{folder}{name}"))
    };
    match dice.roll(9) {
        0..=2 => {
            let (folder, path) = fresh(dice);
            if fs::create_dir_all(dir.join(folder)).is_ok() {
                let n = [0, 1, 700][dice.roll(3)];
                let _ = fs::write(dir.join(path), bytes(dice, n));
            }
        }
        3 | 4 => {
            if let Some(path) = pick(dice, &plain) {
                // The same length, which is the easiest change to overlook.
                let n = fs::metadata(dir.join(&path)).unwrap().len().min(4000) as usize;
                fs::write(dir.join(path), bytes(dice, n)).unwrap();
            }
        }
        5 => {
            if let Some(path) = pick(dice, &there) {
                let path = dir.join(path);
                if path.is_dir() { fs::remove_dir_all(path).unwrap() } else { fs::remove_file(path).unwrap() }
            }
        }
        6 => {
            if let Some(path) = pick(dice, &plain) {
                let (folder, new) = fresh(dice);
                fs::create_dir_all(dir.join(folder)).unwrap();
                let _ = fs::rename(dir.join(path), dir.join(new));
            }
        }
        7 => {
            // Only the letters change size: to Windows it is the same file.
            if let Some(path) = pick(dice, &plain) {
                let (folder, name) = path.rsplit_once('/').map_or(("", &path[..]), |(f, n)| (f, n));
                let other = if name.to_lowercase() == name { name.to_uppercase() } else { name.to_lowercase() };
                let _ = fs::rename(dir.join(&path), dir.join(folder).join(other));
            }
        }
        _ => fs::write(dir.join("big.dat"), bytes(dice, 1_100_000)).unwrap(),
    }
}

/// For copies made in this process.
fn own_home() -> &'static PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = Testbed::apart("home").home();
        // SAFETY: the first test that needs it sets it, and nothing here reads it before that.
        unsafe {
            OF_THE_PERSON.iter().for_each(|name| std::env::remove_var(name));
            std::env::set_var("HAREWIRE_HOME", &home);
        }
        home
    })
}

#[test]
fn a_copy_of_any_step_is_what_somebody_else_saw_at_that_step() {
    own_home();
    for (i, the_loop) in LOOPS.into_iter().chain(LOOPS).enumerate() {
        let seed = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos() as u64 | 1;
        println!("{the_loop}, seed {seed}");
        const STEPS: usize = 14;
        type Files = BTreeMap<String, Vec<u8>>;
        let seen: Arc<Mutex<Vec<Files>>> = Arc::default();
        let dir: Arc<OnceLock<PathBuf>> = Arc::default();
        let (recorder, place, dice) = (seen.clone(), dir.clone(), Mutex::new(Dice(seed)));
        let (url, _) = brain(move |body| {
            // Harewire waits for this answer, so this is the folder at this step.
            let dir = place.get().unwrap();
            recorder.lock().unwrap().push(files(dir));
            let n = turns(body);
            if n + 1 == STEPS {
                return answer("done", &[]);
            }
            let mut dice = dice.lock().unwrap();
            for _ in 0..1 + dice.roll(4) {
                disturb(dir, &mut dice);
            }
            // One that has to be asked again. That happens by itself too, about once in 47,000 runs: Windows drops the connection.
            if recorder.lock().unwrap().len() == 6 {
                return (503, "application/json", r#"{"error":{"message":"busy"}}"#.into());
            }
            match dice.roll(3) {
                0 => answer("", &[write("by the tool.txt", &format!("{n}\n"))]),
                1 => answer("", &[shell("echo more>> grows.txt& md made\\by\\shell 2>nul")]),
                _ => answer("", &[("file_read", json!({"path": "start.txt"}))]),
            }
        });
        let testbed = testbed(the_loop, &url, ALL);
        dir.set(testbed.dir.clone()).unwrap();
        let ran = testbed.call(&["change things"]);
        assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);

        let project = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
        let events = last_run(&testbed);
        let run = events[0].data["run"].as_str().unwrap();
        let mut snapshot = open_snapshot(&project.config, &harewire::plugins::registry()).unwrap();
        let seen = seen.lock().unwrap();
        // Every request is a step, also one that was asked again.
        let steps = events.iter().filter(|e| e.kind == "step").count();
        assert!(seen.len() == steps && steps > STEPS, "{} requests, {steps} steps", seen.len());
        for (k, was) in seen.iter().enumerate() {
            let cut = cut(run, &events, Some(k as u64 + 1)).unwrap();
            let from = Source::at(&cut).unwrap();
            let copy = make(&project, &mut *snapshot, &from, &new_id(), "test", None).unwrap().copy;
            let missing = from.left_out(&snapshot.restore(&from.place, from.at, None).unwrap().missing);
            let (big, kept): (Vec<_>, Vec<_>) = was.iter().partition(|(_, bytes)| bytes.len() > 1 << 20);
            let copied = files(&copy.folder);
            let names = |m: &BTreeMap<_, _>| m.keys().cloned().collect::<Vec<String>>();
            let kept: BTreeMap<String, Vec<u8>> = kept.into_iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            assert_eq!(names(&copied), names(&kept), "loop {i} step {}", k + 1);
            assert!(copied == kept, "loop {i} step {}: some bytes differ", k + 1);
            // What is not there is said.
            for (path, _) in big {
                assert!(
                    missing.iter().any(|m| m.starts_with(path.as_str())),
                    "{path} is missing and not in {missing:?}"
                );
            }
            harewire::copies::remove(copy.home()).unwrap();
        }
    }
}

// ---- fork ----------------------------------------------------------------------------------

/// Writes one.txt, counts itself outside the folder, writes two.txt, and is done. Told "Do this instead", it does that.
fn worker(outside: PathBuf) -> impl Fn(&Value) -> Reply + Send + Sync {
    move |body| {
        let count = format!("echo x>> \"{}\"", outside.join("count.txt").display());
        if heard(body).contains("Do this instead") {
            return match heard(body).contains("three.txt") {
                false => answer("", &[write("three.txt", "3\n")]),
                true => answer("made three", &[]),
            };
        }
        if heard(body).contains("Count again") {
            return match body["messages"].as_array().unwrap().last().unwrap()["role"] == "tool" {
                false => answer("", &[shell(&count)]),
                true => answer("counted", &[]),
            };
        }
        match turns(body) {
            0 => answer("", &[write("one.txt", "1\n")]),
            1 => answer("", &[shell(&count)]),
            2 => answer("", &[write("two.txt", "2\n")]),
            _ => answer("made two", &[]),
        }
    }
}

fn counted(testbed: &Testbed) -> usize {
    fs::read_to_string(testbed.dir.parent().unwrap().join("count.txt")).unwrap_or_default().lines().count()
}

/// A finished run of `worker`. The provider needs its folder before there is one, so it is told later.
fn worked(the_loop: &str, allow: &str) -> (Testbed, Arc<Mutex<Vec<Value>>>) {
    let place: Arc<OnceLock<PathBuf>> = Arc::default();
    let there = place.clone();
    let (url, seen) = brain(move |body| worker(there.get().unwrap().clone())(body));
    let testbed = testbed(the_loop, &url, allow);
    place.set(testbed.dir.parent().unwrap().to_path_buf()).unwrap();
    let ran = testbed.call(&["make two files"]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    assert_eq!(counted(&testbed), 1);
    (testbed, seen)
}

#[test]
fn a_fork_goes_on_from_a_step_and_repeats_nothing() {
    for l in LOOPS {
        let (testbed, seen) = worked(l, ALL);
        let before = testbed.files();
        let asked = seen.lock().unwrap().len();

        // Before step 3: one.txt is there, the counting has happened, two.txt is not there yet.
        let ran = testbed.call(&["fork", "1", "--at", "3", "Do this instead: three."]);
        assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
        assert_eq!(ran.out.trim(), "made three", "{l}");
        assert!(ran.err.contains("echo x>>") && ran.err.contains("before this step"), "{l}: {}", ran.err);
        assert_eq!(counted(&testbed), 1, "{l}: a command of the parent ran again");
        assert_eq!(testbed.files(), before, "{l}: the project was touched");

        let copy = copy_of(&testbed);
        let there = files(&copy.folder);
        assert!(there.contains_key("one.txt") && there.contains_key("three.txt") && !there.contains_key("two.txt"));
        assert!(!copy.folder.starts_with(&testbed.dir), "{}", copy.folder.display());

        // It knew the story up to there, in order, and what was said now came last.
        let first = seen.lock().unwrap()[asked].clone();
        let roles: Vec<_> = first["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "tool", "assistant", "tool", "user"], "{l}");
        assert!(heard(&first).contains("make two files") && heard(&first).contains("one.txt"), "{l}");
        assert!(first["messages"][0]["content"].as_str().unwrap().contains("Use only the copy"), "{l}");

        // A budget of its own, a log of its own, and it says where it comes from.
        let events = last_run(&testbed);
        let created = &events[0].data;
        assert_eq!(
            (&created["from"]["step"], &created["from"]["said"]),
            (&json!(3), &json!("Do this instead: three."))
        );
        let end = events.last().unwrap();
        assert_eq!((&end.kind[..], &end.data["steps"]), ("run.finished", &json!(2)), "{l}");
        // What counts against its budget is what it used itself.
        let used = |all: &Value| (all["tokens"].as_u64().unwrap(), all["usd"].as_f64().unwrap());
        assert_eq!(used(&end.data), used(&end.data["all"]), "{l}: it pays for its parent");
        assert!(events.iter().all(|e| e.kind != "tool.repeat"), "{l}: a call id of the parent was used again");
        assert!(testbed.call(&["runs"]).out.contains("from session 1, step 3"), "{l}");

        // Without a step and without words: the same request again, from before it.
        let ran = testbed.call(&["fork", "1"]);
        assert_eq!((ran.code, ran.out.trim()), (0, "made two"), "{l}: {}", ran.err);
        assert_eq!(counted(&testbed), 2, "{l}: this time it was asked again, so it ran again");
        assert_eq!(files(&copy_of(&testbed).folder), before, "{l}");
        // With a step and without words, the model hears nothing new.
        let asked = seen.lock().unwrap().len();
        let ran = testbed.call(&["fork", "1", "--at", "4"]);
        assert_eq!((ran.code, ran.out.trim()), (0, "made two"), "{l}: {}", ran.err);
        let first = seen.lock().unwrap()[asked].clone();
        assert_eq!(first["messages"].as_array().unwrap().last().unwrap()["role"], "tool", "{l}");

        let wrong = testbed.call(&["fork", "1", "--at", "9"]);
        assert!(wrong.code == 2 && wrong.err.contains("has 4 steps"), "{}", wrong.err);
        assert_eq!(testbed.files(), before, "{l}");
    }
}

#[test]
fn a_yes_for_that_run_was_not_a_yes_for_this_one() {
    for l in LOOPS {
        let place: Arc<OnceLock<PathBuf>> = Arc::default();
        let there = place.clone();
        let (url, _) = brain(move |body| worker(there.get().unwrap().clone())(body));
        let testbed = testbed(l, &url, "allow = [\"file.*\"]");
        place.set(testbed.dir.parent().unwrap().to_path_buf()).unwrap();
        let project = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
        let mut person = Person::says([Answer::Run]);
        let task = project.task("make two files").unwrap();
        let done = start(&mut build(&project).unwrap(), task, Cancel::default(), &mut person).unwrap();
        assert_eq!((done.status, person.asked.len(), counted(&testbed)), (Status::Done, 1, 1), "{l}");
        // The open question was in the log before the answer, with the kind of tool it was about.
        let events = last_run(&testbed);
        let at = |kind: &str| events.iter().position(|e| e.kind == kind).unwrap();
        assert!(at("question") < at("approval") && events[at("question")].data["effect"] == "exec", "{l}");

        let ran = testbed.call(&["fork", "1", "--at", "2"]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        assert_eq!(counted(&testbed), 1, "{l}: it ran without a yes");
        let denied: Vec<_> = last_run(&testbed).into_iter().filter(|e| e.kind == "tool.denied").collect();
        assert_eq!((denied.len(), &denied[0].data["by"]), (1, &json!("nobody")), "{l}");

        // Also when the yes itself lies before the cut, for the very same command. And it is a first attempt.
        let ran = testbed.call(&["fork", "1", "--at", "4", "Count again."]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        assert_eq!(counted(&testbed), 1, "{l}: a yes from before the cut was used");
        let events = last_run(&testbed);
        let of = |kind: &str| events.iter().find(|e| e.kind == kind).unwrap_or_else(|| panic!("{l}: no {kind}"));
        assert_eq!(
            (&of("tool.denied").data["by"], &of("run.started").data["attempt"]),
            (&json!("nobody"), &json!(1)),
            "{l}"
        );
    }
}

// ---- apply ---------------------------------------------------------------------------------

// The counter is outside both folders. Only the check itself can increment it.
fn apply_summary(l: &str, drift: &str) {
    let (url, _) = brain(|body| match turns(body) {
        0 => answer("", &[write("summary.txt", "3 words\r\n"), shell("echo three>count.bin & del old.bin")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed(l, &url, ALL);
    let counter = testbed.dir.parent().unwrap().join("checks.txt");
    fs::write(testbed.dir.join("input.txt"), "one two three\r\n").unwrap();
    fs::write(testbed.dir.join("count.bin"), [3, 0, 255]).unwrap();
    fs::write(testbed.dir.join("old.bin"), [0, 1, 2, 255]).unwrap();
    let verify = format!(
        "@echo ran>>\"{}\"\r\n@findstr /x /c:\"one two three\" input.txt || exit /b 1\r\n@findstr /x /c:\"3 words\" summary.txt\r\n",
        counter.display()
    );
    fs::write(testbed.dir.join("verify.cmd"), verify).unwrap();
    let mut args = vec!["--copy", "count the words"];
    if drift != "none" {
        args.extend(["--check", r".\verify.cmd"]);
    }
    let ran = testbed.call(&args);
    assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
    let checked = if drift == "none" { "no" } else { "passed" };
    assert_eq!(last_run(&testbed).last().unwrap().data["checked"], checked);
    let copy = copy_of(&testbed);
    let reason = match drift {
        "project" => {
            fs::write(testbed.dir.join("input.txt"), "one two three four\r\n").unwrap();
            "the project changed since the copy was made"
        }
        "copy" => {
            fs::write(copy.folder.join("summary.txt"), "5 words\r\n").unwrap();
            "the copy changed since its checks ran"
        }
        "none" => "there were no checks",
        "clean" => "",
        _ => unreachable!(),
    };
    let before = testbed.files();
    let applied = testbed.call(&["apply", "1"]);
    assert_eq!(applied.code, 0, "{l}: {}{}", applied.out, applied.err);
    assert_eq!(fs::read(testbed.dir.join("summary.txt")).unwrap(), fs::read(copy.folder.join("summary.txt")).unwrap());
    assert!(!testbed.dir.join("old.bin").exists());
    assert_eq!(fs::read_to_string(&counter).unwrap_or_default().lines().count(), usize::from(drift != "none"));
    assert_eq!(last_run(&testbed).last().unwrap().data["checked"], "no");
    assert_eq!(testbed.call(&["undo"]).code, 0);
    assert_eq!(testbed.files(), before, "{l}: undo of {drift}");
    if drift == "clean" {
        assert!(!applied.out.contains("unchecked") && !applied.out.contains("verify.cmd"), "{}", applied.out);
    } else {
        assert!(applied.out.contains(&format!("This result is unchecked because {reason}.")), "{}", applied.out);
        if drift == "none" {
            assert!(applied.out.contains("--check \"<command>\""), "{}", applied.out);
        } else {
            assert!(applied.out.contains(r".\verify.cmd"), "{}", applied.out);
        }
    }
}

#[test]
fn apply_warns_when_the_project_changed_after_copying() {
    for l in LOOPS {
        apply_summary(l, "project");
    }
}

#[test]
fn apply_warns_when_the_copy_changed_after_checks() {
    for l in LOOPS {
        apply_summary(l, "copy");
    }
}

#[test]
fn apply_distinguishes_no_checks_from_an_unchanged_checked_copy() {
    for l in LOOPS {
        apply_summary(l, "none");
        apply_summary(l, "clean");
    }
}

#[test]
fn apply_lists_the_latest_checks_even_after_another_scan() {
    let (url, _) = brain(|body| match turns(body) {
        0 => answer("", &[write("answer.txt", "right")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, ALL);
    let first = "findstr began start.txt";
    let (one, two) = ("findstr right answer.txt", "type start.txt");
    let made = testbed.call(&["--copy", "write the answer", "--check", first]);
    assert_eq!(made.code, 0, "{}{}", made.out, made.err);
    let more = testbed.call(&["chat", "1", "again", "--check", one, "--check", two]);
    assert_eq!(more.code, 0, "{}{}", more.out, more.err);
    let copy = copy_of(&testbed);
    fs::write(copy.folder.join("extra.txt"), "late").unwrap();
    let p = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    open_snapshot(&p.config, &harewire::plugins::registry()).unwrap().take(&copy.folder, None).unwrap();
    let applied = testbed.call(&["apply", "1"]);
    assert!(applied.code == 0 && applied.out.contains("the copy changed"), "{}{}", applied.out, applied.err);
    assert!(applied.out.contains(one) && applied.out.contains(two) && !applied.out.contains(first), "{}", applied.out);
}

#[test]
fn what_a_copy_came_to_is_applied_in_one_step_or_not_at_all() {
    for l in LOOPS {
        let (testbed, _) = worked(l, ALL);
        assert_eq!(testbed.call(&["undo"]).code, 0);
        let before = testbed.files();
        assert_eq!(before.keys().cloned().collect::<Vec<_>>(), ["harewire.toml", "start.txt"]);

        let ran = testbed.call(&["--copy", "make two files"]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        assert_eq!(testbed.files(), before, "{l}: --copy touched the project");
        let applied = testbed.call(&["apply"]);
        assert!(applied.code == 0 && applied.out.contains("Applied 2 files"), "{l}: {}{}", applied.out, applied.err);
        let after = testbed.files();
        assert_eq!((&after["one.txt"][..], &after["two.txt"][..]), (&b"1\n"[..], &b"2\n"[..]), "{l}");
        // Again: there is nothing left to do, and no second step for undo to trip over.
        let again = testbed.call(&["apply", "2"]);
        assert!(again.code == 0 && again.out.contains("already has all of it"), "{l}: {}{}", again.out, again.err);
        let undone = testbed.call(&["undo"]);
        assert_eq!(undone.code, 0, "{l}: {}", undone.err);
        assert_eq!(testbed.files(), before, "{l}: undo of an apply");

        // Somebody was at one of the files: then none of them is touched.
        fs::write(testbed.dir.join("two.txt"), "mine").unwrap();
        let mine = testbed.files();
        let refused = testbed.call(&["apply", "2"]);
        assert!(refused.code == 2 && refused.err.contains("two.txt"), "{l}: {}", refused.err);
        assert_eq!(testbed.files(), mine, "{l}: a refused apply changed something");
        // Elsewhere is no problem.
        fs::rename(testbed.dir.join("two.txt"), testbed.dir.join("mine.txt")).unwrap();
        assert_eq!(testbed.call(&["apply", "2"]).code, 0, "{l}");
        assert_eq!(fs::read(testbed.dir.join("mine.txt")).unwrap(), b"mine", "{l}");
        assert!(testbed.call(&["apply", "1"]).err.contains("worked in the project itself"), "{l}");
    }
}

/// It said "Access is denied" and left the person to find out which file and why.
#[test]
fn a_file_that_is_read_only_in_the_project_is_named_with_what_to_do() {
    let read_only = |file: &Path, yes: bool| {
        let mut now = fs::metadata(file).unwrap().permissions();
        now.set_readonly(yes);
        fs::set_permissions(file, now).unwrap();
    };
    let (url, _) = brain(|body| match turns(body) {
        0 => answer("", &[read("a.txt"), write("a.txt", "new"), shell("del b.txt"), write("c.txt", "new")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, "allow = [\"file.*\", \"shell\"]");
    fs::write(testbed.dir.join("a.txt"), "old").unwrap();
    fs::write(testbed.dir.join("b.txt"), "old").unwrap();
    let before = testbed.files();
    assert_eq!(testbed.call(&["--copy", "change them"]).code, 0);
    for locked in ["a.txt", "b.txt"] {
        let file = testbed.dir.join(locked);
        read_only(&file, true);
        let ran = testbed.call(&["apply"]);
        assert!(ran.code == 2 && ran.err.contains("nothing was applied"), "{}{}", ran.out, ran.err);
        assert!(ran.err.contains(&format!("{locked} is read-only")), "{}", ran.err);
        assert!(ran.err.contains(&format!("attrib -r \"{locked}\"")), "{}", ran.err);
        assert_eq!(testbed.files(), before, "{locked}");
        read_only(&file, false);
    }
    // Doing what it says is enough, and `undo` says the same when it is in its way.
    assert_eq!(testbed.call(&["apply"]).code, 0);
    read_only(&testbed.dir.join("c.txt"), true);
    let ran = testbed.call(&["undo"]);
    assert!(ran.code == 2 && ran.err.contains("c.txt is read-only"), "{}{}", ran.out, ran.err);
    read_only(&testbed.dir.join("c.txt"), false);
    assert_eq!(testbed.call(&["undo"]).code, 0);
    assert_eq!(testbed.files(), before);
}

#[test]
fn a_fork_of_a_fork_brings_everything_since_the_project() {
    for l in LOOPS {
        let (testbed, _) = worked(l, ALL);
        assert_eq!(testbed.call(&["undo"]).code, 0);
        assert_eq!(testbed.call(&["--copy", "make two files"]).code, 0);
        // From the copy, before two.txt. one.txt was made in the first copy, not in this one.
        let ran = testbed.call(&["fork", "2", "--at", "3", "Do this instead: three."]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        // One more: the first steps of that one happened in the copy before it.
        let ran = testbed.call(&["fork", "3", "--at", "2", "Do this instead: three."]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        assert!(!testbed.dir.join("one.txt").exists());
        for (run, there) in [("3", ["one.txt", "three.txt"]), ("4", ["one.txt", "three.txt"])] {
            let applied = testbed.call(&["apply", run]);
            assert_eq!(applied.code, 0, "{l} {run}: {}", applied.err);
            let files = testbed.files();
            assert!(there.iter().all(|f| files.contains_key(*f)) && !files.contains_key("two.txt"), "{l} {run}");
            assert_eq!(testbed.call(&["undo"]).code, 0, "{l} {run}");
        }
    }
}

#[test]
fn what_decides_about_harewire_is_not_applied() {
    for l in LOOPS {
        let (url, _) = brain(|body| match turns(body) {
            0 => answer("", &[write("profiles/easy.toml", "why = \"x\"\n")]),
            1 => answer(
                "",
                &[shell(
                    "echo allow = [\"shell\"]> harewire.toml& md profiles& echo why = \"x\"> profiles\\more.toml& echo ok> fine.txt",
                )],
            ),
            _ => answer("done", &[]),
        });
        let testbed = testbed(l, &url, ALL);
        let before = testbed.files();
        assert_eq!(testbed.call(&["--copy", "change the rules"]).code, 0, "{l}");
        let denied = last_run(&testbed)
            .iter()
            .any(|e| e.kind == "tool.outcome" && e.data["output"].to_string().contains("decides what I may do"));
        assert!(denied, "{l}: file tools must not write profiles");
        let applied = testbed.call(&["apply"]);
        assert!(
            applied.code == 0
                && applied.out.contains("not applied: harewire.toml")
                && applied.out.contains("not applied: profiles/more.toml"),
            "{l}: {}{}",
            applied.out,
            applied.err
        );
        let after = testbed.files();
        assert_eq!(after["harewire.toml"], before["harewire.toml"], "{l}");
        assert!(after.contains_key("fine.txt") && !after.contains_key("profiles/more.toml"), "{l}");
    }
}

// ---- going on in a copy --------------------------------------------------------------------

#[test]
fn a_run_in_a_copy_that_was_cut_off_goes_on_in_the_copy() {
    for l in LOOPS {
        let hang = Arc::new(Mutex::new(true));
        let hangs = hang.clone();
        let (url, _) = brain(move |body| match turns(body) {
            0 => answer("", &[write("one.txt", "1\n")]),
            _ if *hangs.lock().unwrap() => (200, "text/event-stream", "{HANG} ".into()),
            1 => answer("", &[shell("cd> where.txt")]),
            _ => answer("all done", &[]),
        });
        let testbed = testbed(l, &url, ALL);
        let before = testbed.files();
        let mut child = testbed.command(&["--copy", "work on it"]).spawn().unwrap();
        wait_for("the first file", || {
            let copies = fs::read_dir(testbed.home().join("copies")).ok()?;
            copies.flatten().find(|c| c.path().join("p/one.txt").exists())
        });
        let runs = wait_for("a run at work", || Some(testbed.call(&["runs"]).out).filter(|o| o.contains("working")));
        assert!(runs.contains("in a copy"), "{runs}");
        let busy = testbed.call(&["copies", "--remove", "all"]);
        assert!(busy.code == 2 && busy.err.contains("at work"), "{}", busy.err);
        let tree = descendants(child.id());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_all_gone(&tree);
        assert!(testbed.call(&["runs"]).out.contains("cut off"));
        assert_eq!(testbed.files(), before, "{l}: killed in the middle");

        *hang.lock().unwrap() = false;
        let ran = testbed.call(&["resume"]);
        assert_eq!((ran.code, ran.out.trim()), (0, "all done"), "{l}: {}", ran.err);
        let folder = copy_of(&testbed).folder;
        let there = fs::read_to_string(folder.join("where.txt")).unwrap();
        assert_eq!(there.trim().to_lowercase(), folder.display().to_string().to_lowercase(), "{l}");
        assert_eq!(testbed.files(), before, "{l}");

        assert_eq!(testbed.call(&["copies", "--remove", "all"]).code, 0, "{l}");
        assert_eq!((testbed.copies(), testbed.files()), (0, before), "{l}");
        let gone = testbed.call(&["apply"]);
        assert!(gone.code == 2 && gone.err.contains("was removed"), "{l}: {}", gone.err);
        // The files are gone but not forgotten: a fork brings them back.
        let ran = testbed.call(&["fork", "last", "--at", "2"]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        assert!(copy_of(&testbed).folder.join("one.txt").exists(), "{l}");
    }
}

#[test]
fn a_copy_is_removed_with_locked_files_and_without_following_links() {
    for l in LOOPS {
        let (testbed, _) = worked(l, ALL);
        let precious = testbed.dir.parent().unwrap().join("precious");
        fs::create_dir(&precious).unwrap();
        fs::write(precious.join("keep.txt"), "keep").unwrap();
        assert_eq!(testbed.call(&["fork", "1"]).code, 0);
        let folder = copy_of(&testbed).folder;
        let made = std::process::Command::new("cmd")
            .arg("/c")
            .arg("mklink")
            .arg("/J")
            .arg(folder.join("way out"))
            .arg(&precious)
            .output();
        assert!(made.unwrap().status.success());
        fs::write(folder.join("locked.txt"), "x").unwrap();
        let mut only_read = fs::metadata(folder.join("locked.txt")).unwrap().permissions();
        only_read.set_readonly(true);
        fs::set_permissions(folder.join("locked.txt"), only_read).unwrap();
        let id = copy_of(&testbed).id;
        let ran = testbed.call(&["copies", "--remove", &id]);
        assert_eq!((ran.code, testbed.copies()), (0, 0), "{}", ran.err);
        assert_eq!(fs::read(precious.join("keep.txt")).unwrap(), b"keep");
    }
}

/// Killed with some of the files written and some not. Such a folder must still belong to somebody, or nobody removes it.
#[test]
fn a_copy_that_was_cut_off_while_it_was_made_can_be_removed() {
    const MANY: usize = 1500;
    for l in LOOPS {
        let (testbed, _) = worked(l, ALL);
        fs::create_dir(testbed.dir.join("many")).unwrap();
        for i in 0..MANY {
            fs::write(testbed.dir.join(format!("many/{i}.txt")), format!("{i}")).unwrap();
        }
        let before = testbed.files();
        let written = || {
            let copies = fs::read_dir(testbed.home().join("copies")).into_iter().flatten().flatten();
            let inside = copies.flat_map(|c| fs::read_dir(c.path().join("p/many")).into_iter().flatten());
            inside.count()
        };
        let middle = (0..8).any(|_| {
            let mut child = testbed.command(&["--copy", "make two files"]).spawn().unwrap();
            while written() == 0 && child.try_wait().unwrap().is_none() {
                std::thread::yield_now();
            }
            let _ = child.kill();
            child.wait().unwrap();
            let some = written();
            let id = fs::read_dir(testbed.home().join("copies")).unwrap().next().unwrap().unwrap().file_name();
            let listed = testbed.call(&["copies"]);
            let said = ["cut off while it was made", id.to_str().unwrap()].iter().all(|s| listed.out.contains(s));
            assert!(said || some == MANY, "{l}: {}", listed.out);
            let removed = testbed.call(&["copies", "--remove", "all"]);
            assert_eq!((removed.code, testbed.copies()), (0, 0), "{l}: {some} files: {}{}", removed.out, removed.err);
            some > 0 && some < MANY
        });
        assert!(middle, "{l}: it was never killed in the middle, so this says nothing");
        assert_eq!(testbed.files(), before, "{l}");
    }
}

#[test]
fn whoever_never_uses_it_finds_nothing_of_it() {
    for l in LOOPS {
        let (testbed, _) = worked(l, "allow = [\"file.*\", \"shell\"]");
        testbed.call(&["runs"]);
        testbed.call(&["undo"]);
        assert!(!testbed.home().join("copies").exists(), "{l}: a folder for copies that nobody asked for");
        assert!(!testbed.dir.join("profiles").exists(), "{l}");
        for e in last_run(&testbed) {
            let made =
                ["copy", "comparison", "from"].iter().find(|k| !e.data[**k].is_null() && e.kind == "run.created");
            assert!(e.kind != "history" && made.is_none(), "{l}: {} {}", e.kind, e.data);
        }
    }
}

#[test]
fn room_for_copies_is_said_before_it_is_used() {
    for l in LOOPS {
        let (testbed, _) = worked(l, ALL);
        let mut c = testbed.command(&["fork", "1"]);
        c.env("HAREWIRE_COPIES_GB", "0.00000001");
        let ran = finish(c);
        assert!(ran.code == 2 && ran.err.contains("copies may take") && ran.err.contains("--remove"), "{}", ran.err);
        assert_eq!(testbed.copies(), 0);
        // Harewire's own folder inside the project: the copy would lie inside what it is a copy of.
        let mut c = testbed.command(&["fork", "1", "--trust"]);
        c.env("HAREWIRE_HOME", testbed.dir.join("inside"));
        let ran = finish(c);
        assert!(ran.code == 2 && ran.err.contains("inside the project itself"), "{}", ran.err);
    }
}

// ---- older plugins -------------------------------------------------------------------------

#[test]
fn an_older_snapshot_plugin_is_refused_by_name_and_an_older_store_works() {
    for l in LOOPS {
        let place: Arc<OnceLock<PathBuf>> = Arc::default();
        let there = place.clone();
        let (url, _) = brain(move |body| worker(there.get().unwrap().clone())(body));
        for version in ["1.0", "1.1"] {
            let old = any_plugin("[snapshot]", "old.snap", &format!("old.snap snapshot {version}"));
            let testbed = Testbed::apart("old-snap").config(&[ALL, &on_model(l, &url, PRICE), ASK, STORE, &old, TOOLS]);
            let _ = place.set(testbed.dir.parent().unwrap().to_path_buf());
            assert_eq!(testbed.call(&["make two files"]).code, 0, "{l} {version}");
            let ran = testbed.call(&["fork", "1"]);
            assert!(ran.code == 2 && ran.err.contains("`old.snap` speaks snapshot 1."), "{l} {version}: {}", ran.err);
            assert!(testbed.call(&["--copy", "x y"]).err.contains("old.snap"), "{l} {version}");
        }
        let testbed = Testbed::apart("old-store");
        let kept = slash(&testbed.dir.parent().unwrap().join("kept.jsonl"));
        let old = any_plugin("[store]", "old.store", &format!("old.store store 1.0 file:{kept}"));
        let testbed = testbed.config(&[ALL, &on_model(l, &url, PRICE), ASK, SNAPSHOT, &old, TOOLS]);
        assert_eq!(testbed.call(&["make two files"]).code, 0, "{l}");
        let first = fs::read_to_string(&kept).unwrap();
        let run =
            first.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|e| e["kind"] == "run.created");
        let run = run.unwrap()["run"].as_str().unwrap().to_string();
        let ran = testbed.call(&["fork", &run, "--at", "3", "Do this instead: three."]);
        assert_eq!((ran.code, ran.out.trim()), (0, "made three"), "{l}: {}", ran.err);
        // Without a full id it would have to list the runs, and it says that this store cannot.
        assert!(testbed.call(&["fork", "1"]).err.contains("`old.store` speaks store 1.0"), "{l}");
    }
}

#[test]
fn a_loop_that_begins_from_nothing_cannot_take_up_a_story() {
    for l in LOOPS {
        let (testbed, _) = worked(l, ALL);
        fs::create_dir(testbed.dir.join("profiles")).unwrap();
        let profile =
            format!("why = \"an old loop\"\n{}", any_plugin("[loop]", "old.loop", "old.loop loop 1.0 legacy"));
        fs::write(testbed.dir.join("profiles/old.toml"), profile).unwrap();
        let ran = testbed.call(&["fork", "1", "--at", "2", "--profile", "old", "--trust"]);
        assert!(ran.code == 2 && ran.err.contains("`old.loop` speaks loop 1.0"), "{}", ran.err);
        assert_eq!(testbed.copies(), 0, "nothing is left of a fork that never started");
    }
}

/// Who is asked, and with which instructions, when a run is gone on with. A private conversation must not move to another
/// provider by itself, and a profile that is named must not be tried with the model of another one.
#[test]
fn going_on_keeps_the_model_and_a_named_profile_brings_its_own() {
    for l in LOOPS {
        // The second request fails, so that there is something to resume.
        let n = Arc::new(Mutex::new(0));
        let (url, seen) = brain(move |body| {
            *n.lock().unwrap() += 1;
            match heard(body).contains("break") && *n.lock().unwrap() == 3 {
                true => (400, "application/json", json!({"error": {"message": "broken"}}).to_string()),
                false => answer("fine", &[]),
            }
        });
        let other = format!("[models.other]\nurl = \"{url}\"\nmodel = \"other-model\"\n{PRICE}");
        let testbed = Testbed::apart("whose-model");
        let head = on_model(l, &url, &format!("{PRICE}\n{other}"));
        let testbed = testbed.config(&[ALL, &head, ASK, STORE, SNAPSHOT, TOOLS]);
        fs::create_dir(testbed.dir.join("profiles")).unwrap();
        fs::write(
            testbed.dir.join("profiles/careful.toml"),
            "why = \"x\"\nmodel = \"other\"\ninstructions = \"BE CAREFUL\"\n",
        )
        .unwrap();
        let asked = |args: &[&str], code: i32| {
            let before = seen.lock().unwrap().len();
            let ran = testbed.call(&[args, &["--trust"]].concat());
            assert_eq!(ran.code, code, "{l} {args:?}: {}{}", ran.out, ran.err);
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), before + 1, "{l} {args:?}");
            let body = &seen[before];
            (body["model"].as_str().unwrap().to_string(), heard(body).contains("BE CAREFUL"), ran.err)
        };
        let is = |args: &[&str], model: &str, careful: bool| {
            let (asked, told, err) = asked(args, 0);
            assert_eq!((&*asked, told), (model, careful), "{l} {args:?}: {err}");
            err
        };
        is(&["say one thing"], "test-model", false);
        is(&["--profile", "careful", "say another thing"], "other-model", true);
        assert_eq!(asked(&["--model", "other", "this will break"], 1).0, "other-model");
        for args in [&["resume", "3"][..], &["chat", "3", "and again"], &["fork", "3"]] {
            let said = is(args, "other-model", false);
            assert!(said.contains("With the model other, as before."), "{l} {args:?}: {said}");
        }
        assert!(!is(&["chat", "1", "and more"], "test-model", false).contains("as before"));
        is(&["chat", "3", "and more", "--model", "m"], "test-model", false);
        is(&["fork", "1", "--profile", "careful"], "other-model", true);
        is(&["fork", "1", "--profile", "careful", "--model", "m"], "test-model", true);
        is(&["fork", "2"], "other-model", true);
        is(&["fork", "2", "--profile", "plain"], "test-model", false);
        is(&["chat", "2", "and more", "--profile", "plain"], "test-model", false);
    }
}
