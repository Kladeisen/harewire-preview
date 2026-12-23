//! What a person's answer covers, and taking file changes back.

mod common;
use common::*;
use harewire::{history::take_back, project::Project, setup::build};
use harewire_core::{
    assembly::PluginSet,
    contract::*,
    frontend::Answer,
    log::{forget_grant, read_project},
    proc::Cancel,
    run::{Outcome, Status, Task, resume, say, start},
};
use std::{fs, os::windows::process::CommandExt, path::Path, time::Duration};

const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \"files.db\" }\n";

fn testbed(steps: &[&str]) -> Testbed {
    let tools = format!("{TOOLS}[[tool]]\nuse = \"file.edit\"\n");
    Testbed::new("ask").config(&[&scripted(&steps.join(", ")), ASK, SQLITE, SNAPSHOT, &tools]).task("", 20, 60)
}

fn project(testbed: &Testbed) -> Project {
    Project::load(&testbed.dir.join("harewire.toml")).unwrap()
}
fn plugins(testbed: &Testbed) -> PluginSet {
    build(&project(testbed)).unwrap()
}
fn task(testbed: &Testbed) -> Task {
    harewire::load_task(&testbed.dir.join("task.toml")).unwrap()
}
fn go(testbed: &Testbed, person: &mut Person) -> Outcome {
    start(&mut plugins(testbed), task(testbed), Cancel::default(), person).unwrap()
}

const ECHO_A: &str = r#"{ tool = "shell", args = { command = "echo a>>log.txt" } }"#;
const ECHO_B: &str = r#"{ tool = "shell", args = { command = "echo a>>log.txt& echo b>>log.txt" } }"#;
const WRITE: &str = r#"{ tool = "file.write", args = { path = "f.txt", content = "x" } }"#;
const EDIT: &str = r#"{ tool = "file.edit", args = { path = "f.txt", old = "x", new = "y" } }"#;

fn log(testbed: &Testbed) -> usize {
    fs::read_to_string(testbed.ws("log.txt")).unwrap_or_default().lines().count()
}

#[test]
fn once_is_this_call_and_no_other_not_even_the_same_again() {
    let testbed = testbed(&[ECHO_A, ECHO_A]);
    let mut person = Person::says([Answer::Once, Answer::No(String::new())]);
    let o = go(&testbed, &mut person);
    assert_eq!((person.asked.len(), log(&testbed)), (2, 1));
    // What was shown is what ran, to the letter.
    let events = testbed.events(&o.run);
    let intent = events.iter().find(|e| e.kind == "tool.intent").unwrap();
    assert_eq!(person.asked[0], format!("shell {}", intent.data["args"]));
    let denied = events.iter().find(|e| e.kind == "tool.denied").unwrap();
    assert_eq!(denied.data["by"], "person");
}

#[test]
fn this_run_covers_the_same_command_only_and_ends_with_the_run() {
    let testbed = testbed(&[ECHO_A, ECHO_A, ECHO_B, WRITE]);
    let mut person = Person::says([Answer::Run, Answer::No(String::new()), Answer::No(String::new())]);
    go(&testbed, &mut person);
    assert_eq!(
        person.covers,
        ["exactly this command", "exactly this command", "any change to files in this folder with these tools"]
    );
    assert_eq!(log(&testbed), 2, "the longer command starts the same way and was still asked about");
    assert!(!testbed.ws("f.txt").exists());
    // Another run, and it asks again.
    let mut person = Person::default();
    go(&testbed, &mut person);
    assert_eq!((person.asked.len(), log(&testbed)), (4, 2));
}

#[test]
fn this_project_lasts_until_it_is_taken_away() {
    let testbed = testbed(&[WRITE, EDIT, ECHO_A]);
    let mut person = Person::says([Answer::Project, Answer::Nobody]);
    go(&testbed, &mut person);
    // One yes for file changes covers both, and the shell is another matter.
    assert_eq!(person.asked.len(), 2, "{:?}", person.asked);
    // A new file every time: over one that is there it would not write.
    let made = || fs::read_to_string(testbed.ws("f.txt")).unwrap();
    assert_eq!((made(), log(&testbed)), ("y".into(), 0));
    fs::remove_file(testbed.ws("f.txt")).unwrap();

    let mut person = Person::default();
    go(&testbed, &mut person);
    assert_eq!((person.asked.len(), made()), (1, "y".into()), "{:?}", person.asked);
    fs::remove_file(testbed.ws("f.txt")).unwrap();

    let mut store = harewire::history::store(&project(&testbed)).unwrap();
    assert_eq!(read_project(&mut *store).unwrap().grants, ["file.*"]);
    forget_grant(&mut *store, "file.*").unwrap();
    let mut person = Person::default();
    go(&testbed, &mut person);
    assert_eq!(person.asked.len(), 3, "{:?}", person.asked);
}

#[test]
fn nobody_there_means_no_and_an_answer_is_not_a_time_budget() {
    // Through the real program, which has no terminal here.
    let testbed = testbed(&[WRITE, ECHO_A]);
    let ran = testbed.run();
    assert!(ran.out.matches("(by nobody)").count() == 2 && !ran.out.contains("tool.intent"), "{}{}", ran.out, ran.err);
    assert!(!testbed.ws("f.txt").exists() && log(&testbed) == 0);

    // A person who thinks for longer than the whole run may take.
    let mut person = Person { slow: Duration::from_millis(1500), ..Person::says([Answer::Once, Answer::Once]) };
    let short = Task { max_seconds: 1, ..task(&testbed) };
    let o = start(&mut plugins(&testbed), short, Cancel::default(), &mut person).unwrap();
    assert_eq!((o.status, log(&testbed)), (Status::Done, 1), "{}", o.text);
}

#[test]
fn stopping_while_the_question_stands_runs_nothing() {
    let testbed = testbed(&[ECHO_A]);
    let cancel = Cancel::default();
    let mut person = Person { stops: Some(cancel.clone()), ..Person::says([Answer::Once]) };
    let o = start(&mut plugins(&testbed), task(&testbed), cancel, &mut person).unwrap();
    assert_eq!((o.status, log(&testbed)), (Status::Cancelled, 0));
}

#[test]
fn an_answer_for_this_run_also_holds_later_in_the_chat() {
    let cmd = || answer("", &[("shell", serde_json::json!({"command": "echo a>>log.txt"}))]);
    let (url, _) = fake_provider(vec![cmd(), answer("1", &[]), cmd(), answer("2", &[])]);
    let testbed = Testbed::new("ask").config(&[&on_model(LOOPS[0], &url, ""), ASK, SQLITE, TOOLS]).task("", 20, 60);
    let mut person = Person::says([Answer::Run]);
    let o = go(&testbed, &mut person);
    say(&mut plugins(&testbed), &o.run, task(&testbed), Cancel::default(), &mut person).unwrap();
    assert_eq!((person.asked.len(), log(&testbed)), (1, 2));
}

// ---- undo ----------------------------------------------------------------------------------

fn all_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for f in fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            let name = f.strip_prefix(dir).unwrap().display().to_string();
            match f.is_dir() {
                true => {
                    todo.push(f);
                    out.push((name + "/", vec![]));
                }
                false => out.push((name, fs::read(f).unwrap())),
            }
        }
    }
    out.sort();
    out
}

fn yes(n: usize) -> Person {
    Person::says(vec![Answer::Once; n])
}

/// Files of every awkward kind, and a run that changes, makes, deletes and moves them, with file tools and a command.
fn messy() -> Testbed {
    let shell = r#"{ tool = "shell", args = { command = "del gone.bin & rmdir /s /q old & mkdir new\\a & echo n>new\\a\\n.txt & move moved.txt new >nul & type nul>empty.txt" } }"#;
    let edit = r#"{ tool = "file.edit", args = { path = "crlf.txt", old = "one", new = "1" } }"#;
    let write = r#"{ tool = "file.write", args = { path = "deep/er/blåbær.txt", content = "ny" } }"#;
    let testbed = testbed(&[edit, shell, write, EDIT]);
    fs::write(testbed.ws("crlf.txt"), b"\xef\xbb\xbfone\r\ntwo\n\r\nno newline at the end").unwrap();
    fs::write(testbed.ws("gone.bin"), (0..=255).cycle().take(5000).collect::<Vec<u8>>()).unwrap();
    fs::create_dir_all(testbed.ws("old/deep")).unwrap();
    fs::write(testbed.ws("old/deep/x.txt"), "x").unwrap();
    fs::write(testbed.ws("moved.txt"), "m").unwrap();
    fs::write(testbed.ws("empty.txt"), "not empty").unwrap();
    fs::write(testbed.ws("f.txt"), "x").unwrap();
    testbed
}

#[test]
fn undo_brings_back_the_exact_bytes_of_everything() {
    let testbed = messy();
    let before = all_files(&testbed.ws(""));
    let o = go(&testbed, &mut yes(4));
    let after = all_files(&testbed.ws(""));
    assert!(
        o.status == Status::Done
            && after != before
            && testbed.ws("new/moved.txt").exists()
            && !testbed.ws("gone.bin").exists()
    );
    let said = take_back(&project(&testbed), &o.run, false).unwrap();
    assert_eq!(all_files(&testbed.ws("")), before, "{said}");
    // Once is enough.
    assert!(take_back(&project(&testbed), &o.run, false).unwrap_err().contains("no file changes"));
}

#[test]
fn undo_refuses_when_the_person_changed_something_since() {
    let testbed = messy();
    let o = go(&testbed, &mut yes(4));
    fs::write(testbed.ws("f.txt"), "my own words").unwrap();
    let after = all_files(&testbed.ws(""));
    let why = take_back(&project(&testbed), &o.run, false).unwrap_err();
    assert!(why.contains("f.txt was changed since"), "{why}");
    assert_eq!(all_files(&testbed.ws("")), after, "nothing was touched");
    // What the person did next to it is not in the way, and stays.
    fs::write(testbed.ws("f.txt"), "y").unwrap();
    fs::write(testbed.ws("mine.txt"), "mine").unwrap();
    take_back(&project(&testbed), &o.run, false).unwrap();
    assert_eq!(fs::read_to_string(testbed.ws("mine.txt")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(testbed.ws("f.txt")).unwrap(), "x");
}

#[test]
fn what_the_person_did_between_two_calls_is_not_taken_for_the_models_work() {
    struct Busy<'a>(&'a Testbed);
    impl harewire_core::frontend::Frontend for Busy<'_> {
        fn event(&mut self, e: &Event) {
            // Just after the first tool, the person saves a file of their own.
            if e.kind == "tool.outcome" && e.data["tool"] == "file.write" {
                fs::write(self.0.ws("mine.txt"), "mine").unwrap();
            }
        }
        fn ask(&mut self, _: &harewire_core::frontend::Question, _: &harewire_core::proc::Stop) -> Answer {
            Answer::Once
        }
    }
    let testbed = testbed(&[WRITE, ECHO_A]);
    let o = start(&mut plugins(&testbed), task(&testbed), Cancel::default(), &mut Busy(&testbed)).unwrap();
    let said = take_back(&project(&testbed), &o.run, false).unwrap();
    assert!(!said.contains("mine.txt"), "{said}");
    assert_eq!(fs::read_to_string(testbed.ws("mine.txt")).unwrap(), "mine");
    assert!(!testbed.ws("f.txt").exists() && !testbed.ws("log.txt").exists());
}

#[test]
fn undo_goes_back_one_request_at_a_time_and_the_model_is_told() {
    let write = |text: &str| answer("", &[("file_write", serde_json::json!({"path": "f.txt", "content": text}))]);
    let (url, seen) =
        fake_provider(vec![write("one"), answer("1", &[]), write("two"), answer("2", &[]), answer("3", &[])]);
    let testbed = Testbed::new("ask").config(&[&on_model(LOOPS[0], &url, ""), GRANTS, SQLITE, SNAPSHOT, TOOLS]).task(
        r#""file.write""#,
        20,
        60,
    );
    let o = go(&testbed, &mut Person::default());
    say(&mut plugins(&testbed), &o.run, task(&testbed), Cancel::default(), &mut Person::default()).unwrap();
    let text = || fs::read_to_string(testbed.ws("f.txt")).ok();
    assert_eq!(text().as_deref(), Some("two"));
    take_back(&project(&testbed), &o.run, false).unwrap();
    assert_eq!(text().as_deref(), Some("one"));
    take_back(&project(&testbed), &o.run, false).unwrap();
    assert_eq!(text(), None);
    say(&mut plugins(&testbed), &o.run, task(&testbed), Cancel::default(), &mut Person::default()).unwrap();
    assert!(sent(&seen, 4).to_string().contains("were taken back"));
}

#[test]
fn after_a_hard_kill_undo_says_what_it_is_not_sure_about() {
    let slow = r#"{ tool = "shell", args = { command = "echo x>made.txt& cmd /c ping -n 60 127.0.0.1" } }"#;
    let testbed =
        testbed(&[slow]).config(&[&scripted(slow), GRANTS, SQLITE, SNAPSHOT, TOOLS]).task(r#""shell""#, 5, 60);
    let mut child = testbed.command(&["run", "task.toml"]).creation_flags(0x200).spawn().unwrap();
    let out = follow(&mut child);
    let tree = tree_with(child.id(), "ping.exe");
    let id = wait_for("run id", || run_id(&out.lock().unwrap()));
    child.kill().unwrap();
    child.wait().unwrap();
    assert_all_gone(&tree);
    // Before anyone looks, the person makes a file too. It cannot be told apart from what the command made.
    fs::write(testbed.ws("mine.txt"), "mine").unwrap();
    resume(&mut plugins(&testbed), &id, Cancel::default(), &mut Person::default()).unwrap();
    let why = take_back(&project(&testbed), &id, false).unwrap_err();
    assert!(why.contains("made.txt") && why.contains("mine.txt") && why.contains("--unsure"), "{why}");
    assert!(testbed.ws("mine.txt").exists() && testbed.ws("made.txt").exists());
    take_back(&project(&testbed), &id, true).unwrap();
    assert!(!testbed.ws("made.txt").exists());
}

#[test]
fn file_tools_do_not_touch_what_decides_over_them() {
    let write =
        |path: &str| format!(r#"{{ tool = "file.write", args = {{ path = "{path}", content = "allow = ['*']" }} }}"#);
    let steps: Vec<_> =
        ["harewire.toml", "sub/HAREWIRE.TOML", ".git/hooks/pre-commit", ".harewire/runs.db", "a/.git/config"]
            .map(write)
            .into();
    let testbed =
        Testbed::new("ask").config(&[&scripted(&steps.join(", ")), GRANTS, SQLITE, TOOLS]).task(r#""file.*""#, 9, 60);
    fs::write(testbed.ws("harewire.toml"), "mine").unwrap();
    let ran = testbed.run();
    assert_eq!(ran.out.matches("refused: ").count(), 6, "{}", ran.out); // five calls, and the last one is the answer
    assert_eq!(all_files(&testbed.ws("")), [("harewire.toml".to_string(), b"mine".to_vec())]);
}
