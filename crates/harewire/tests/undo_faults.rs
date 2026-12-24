//! Regression tests for taking back only the changes a run made.

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::io::{BufRead, BufReader};

const FILES: &str = r#"
tools = ["file.read", "file.write", "file.edit", "shell"]
allow = ["file.*"]
"#;
const HISTORY: &str = r#"
[store]
use = "store.sqlite"
config = { path = ".harewire/log.db" }
[snapshot]
use = "snapshot.local"
config = { path = ".harewire/snap.db" }
"#;

fn wait_script(testbed: &Testbed) {
    fs::write(
        testbed.dir.join("wait.py"),
        "from pathlib import Path\nimport time\nPath('.harewire/ready').touch()\n\
         for _ in range(3000):\n    if Path('.harewire/finish').exists(): break\n    time.sleep(.01)\n",
    )
    .unwrap();
}

#[test]
fn idle_run_cannot_take_back_another_runs_work() {
    let (url, _) = fake_provider(vec![
        answer("", &[("shell", json!({"command":"python wait.py"}))]),
        answer(
            "",
            &[
                ("file_write", json!({"path":"other.txt","content":"independent"})),
                ("file_edit", json!({"path":"draft.txt","old":"before","new":"my edit"})),
            ],
        ),
        answer("done", &[]),
        answer("done", &[]),
    ]);
    let testbed = Testbed::apart("two").config(&[FILES, &on_model("loop.native", &url, ""), GRANTS, HISTORY]);
    wait_script(&testbed);
    let draft = testbed.dir.join("draft.txt");
    fs::write(&draft, "before").unwrap();
    let first = testbed.command(&["wait only", "--allow", "shell = python wait.py"]).spawn().unwrap();
    wait_for("the idle command", || testbed.dir.join(".harewire/ready").exists().then_some(()));
    let mut second = testbed.command(&["make my changes"]).spawn().unwrap();
    let mut output = BufReader::new(second.stderr.take().unwrap());
    let waiting = (&mut output).lines().any(|l| l.unwrap().contains("Waiting for another session"));
    fs::write(testbed.dir.join(".harewire/finish"), "").unwrap();
    for child in [first, second] {
        let ran = child.wait_with_output().unwrap();
        assert!(ran.status.success(), "{ran:?}");
    }
    let diff = testbed.call(&["diff", "1"]);
    let undo = testbed.call(&["undo", "1"]);
    assert_eq!(fs::read(&draft).unwrap(), b"my edit", "{}{}", diff.out, undo.out);
    assert_eq!(fs::read(testbed.dir.join("other.txt")).unwrap(), b"independent");
    assert!(!diff.out.contains("draft.txt") && !diff.out.contains("other.txt"), "{}", diff.out);
    assert_ne!(undo.code, 0);
    assert!(waiting);
    assert_eq!(testbed.call(&["undo", "2"]).code, 0);
    assert_eq!(fs::read(&draft).unwrap(), b"before");
}

const SLOW: &str = "echo changed>draft.txt & python wait.py";

fn interrupted(check: bool) -> Testbed {
    let step = if check {
        r#"{ say = "done" }"#.into()
    } else {
        format!(r#"{{ tool = "shell", args = {{ command = "{SLOW}" }} }}, {{ say = "finished" }}"#)
    };
    let testbed = Testbed::apart("interrupted").config(&[FILES, &scripted(&step), GRANTS, HISTORY]);
    wait_script(&testbed);
    fs::write(testbed.dir.join("draft.txt"), "before").unwrap();
    let grant = format!("shell = {SLOW}");
    let args = if check { ["verify this", "--check", SLOW] } else { ["edit then wait", "--allow", &grant] };
    let mut child = testbed.command(&args).spawn().unwrap();
    wait_for("the command to write", || testbed.dir.join(".harewire/ready").exists().then_some(()));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(fs::read(testbed.dir.join("draft.txt")).unwrap().starts_with(b"changed"));
    testbed
}

#[test]
fn undo_recovers_a_crash_without_resuming_the_run() {
    let testbed = interrupted(false);
    let undo = testbed.call(&["undo", "1", "--unsure"]);
    assert_eq!(undo.code, 0, "{}{}", undo.out, undo.err);
    assert_eq!(fs::read(testbed.dir.join("draft.txt")).unwrap(), b"before");
    let trace = testbed.call(&["show", "1"]).out;
    for kind in ["tool.unknown", "files.changed", "run.started"] {
        assert_eq!(trace.matches(kind).count(), 1, "{trace}");
    }
}

#[test]
fn recovered_paths_are_named_on_resume_in_diff_and_on_refusal() {
    let testbed = interrupted(false);
    let resumed = testbed.resume("1");
    assert_eq!(resumed.code, 0, "{}", resumed.err);
    let diff = testbed.call(&["diff", "1"]);
    assert!(diff.out.contains("before") && diff.out.contains("changed"), "{}", diff.out);
    for text in [&resumed.err, &diff.out] {
        assert!(text.to_lowercase().contains("unsure") && text.contains("draft.txt"), "{text}");
        assert!(!text.contains("No files were changed") && !text.lines().any(|s| s.trim() == "files:"), "{text}");
    }
    let refused = testbed.call(&["undo", "1"]);
    assert!(
        refused.code != 0 && refused.err.contains("draft.txt") && refused.err.contains("--unsure"),
        "{}",
        refused.err
    );
    assert_eq!(testbed.call(&["undo", "1", "--unsure"]).code, 0);
    assert_eq!(fs::read(testbed.dir.join("draft.txt")).unwrap(), b"before");
}

#[test]
fn check_writes_are_visible_and_reversible_even_on_failure() {
    for fail in [false, true] {
        let testbed = Testbed::apart("checks").config(&[FILES, &scripted(r#"{ say = "done" }"#), GRANTS, HISTORY]);
        let draft = testbed.dir.join("draft.txt");
        fs::write(&draft, "my draft").unwrap();
        let last = if fail { "echo generated>draft.txt & exit /b 1" } else { "echo generated>draft.txt" };
        let ran = testbed.call(&["verify the output", "--check", "echo first>other.txt", "--check", last]);
        assert_eq!(ran.code, i32::from(fail), "{}{}", ran.out, ran.err);
        assert!(fs::read(&draft).unwrap().starts_with(b"generated"));
        let diff = testbed.call(&["diff", "1"]);
        for word in ["draft.txt", "other.txt", "my draft", "generated"] {
            assert!(diff.out.contains(word), "missing {word}: {}", diff.out);
        }
        let undo = testbed.call(&["undo", "1"]);
        assert_eq!(undo.code, 0, "{}", undo.err);
        assert_eq!(fs::read(&draft).unwrap(), b"my draft");
        assert!(!testbed.dir.join("other.txt").exists());
    }
}

#[test]
fn a_check_killed_after_writing_can_be_undone_without_running_it_again() {
    let testbed = interrupted(true);
    let refused = testbed.call(&["undo", "1"]);
    assert!(refused.err.contains("draft.txt") && refused.err.contains("--unsure"), "{}", refused.err);
    let undo = testbed.call(&["undo", "1", "--unsure"]);
    assert_eq!(undo.code, 0, "{}", undo.err);
    assert_eq!(fs::read(testbed.dir.join("draft.txt")).unwrap(), b"before");
    let trace = testbed.call(&["show", "1"]).out;
    assert_eq!(trace.matches("check.started").count(), 1, "{trace}");
    assert_eq!(trace.matches("files.changed").count(), 1, "{trace}");
}

#[test]
fn mixed_case_edits_follow_the_spelling_on_disk() {
    let steps = r#"
        { tool = "file.read", args = { path = "Reports/Report.txt" } },
        { tool = "file.edit", args = { path = "Reports/Report.txt", old = "draft", new = "part" } },
        { tool = "file.edit", args = { path = "reports/report.txt", old = "part", new = "ready" } },
        { tool = "file.write", args = { path = "REPORTS/More/extra.txt", content = "new" } }
    "#;
    let testbed = Testbed::apart("casing").config(&[FILES, &scripted(steps), GRANTS, HISTORY]);
    fs::create_dir(testbed.dir.join("Reports")).unwrap();
    let file = testbed.dir.join("Reports/Report.txt");
    fs::write(&file, "draft").unwrap();
    let before = testbed.files();
    let ran = testbed.call(&["finish this report"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(fs::read(&file).unwrap(), b"ready");
    let diff = testbed.call(&["diff", "1"]).out;
    let undo = testbed.call(&["undo", "1"]);
    assert_eq!(undo.code, 0, "{}\n{diff}", undo.err);
    assert_eq!(diff.to_lowercase().matches("report.txt").count(), 1, "{diff}");
    assert!(diff.contains("Reports/Report.txt") && diff.contains("Reports/More/extra.txt"), "{diff}");
    assert_eq!(testbed.files(), before);
}

fn save_during_restore(take: bool, name: &str, operation: &str) {
    let steps = r#"{ tool = "shell", args = { command = "python batch.py" } }"#;
    let testbed = Testbed::apart("save").config(&[FILES, &scripted(steps), GRANTS, HISTORY]);
    let file = testbed.dir.join(name);
    if operation != "create" {
        fs::write(&file, "original").unwrap();
    }
    for i in 0..160 {
        fs::write(testbed.dir.join(format!("f{i:03}.txt")), "old").unwrap();
    }
    let change = if operation == "remove" { "unlink()" } else { "write_text('changed')" };
    fs::write(testbed.dir.join("batch.py"), format!(
        "from pathlib import Path\nfor p in Path('.').glob('f*.txt'): p.write_text('changed')\nPath('{name}').{change}\n"
    )).unwrap();
    let mut args = vec!["change all files", "--allow", "shell = python batch.py"];
    if take {
        args.push("--copy");
    }
    let ran = testbed.call(&args);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let mut expected = testbed.files();
    let action = if take { "apply" } else { "undo" };
    let mut child = testbed.command(&[action, "1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    let marker = testbed.dir.join(".harewire/undo/restore-2");
    while !marker.exists() {
        assert!(child.try_wait().unwrap().is_none(), "missed the staging of {action}");
        std::thread::yield_now();
    }
    let fresh = b"fresh editor save";
    fs::write(&file, fresh).unwrap();
    assert_eq!(fs::read(&file).unwrap(), fresh);
    expected.insert(name.into(), fresh.to_vec());
    if name == "z.txt" {
        // This save comes after the first replacement, before the conflict on the last one.
        let first = testbed.dir.join("f000.txt");
        wait_for("the first replacement", || fs::read(&first).ok().filter(|b| b == b"changed"));
        fs::write(&first, "another save").unwrap();
        expected.insert("f000.txt".into(), b"another save".to_vec());
    }
    let result = child.wait_with_output().unwrap();
    let why = String::from_utf8(result.stderr).unwrap();
    assert_eq!(fs::read(&file).ok().as_deref(), Some(&fresh[..]), "{action} {operation}: {why}");
    assert!(!result.status.success() && why.contains(name), "{action} {operation}: {why}");
    assert_eq!(testbed.files(), expected, "the rest of the batch must roll back");
    if take {
        assert_ne!(testbed.call(&["undo", "2"]).code, 0);
        assert_eq!(testbed.files(), expected);
    }
}

#[test]
fn undo_preserves_a_save_during_staging() {
    save_during_restore(false, "a.txt", "edit");
}

#[test]
fn apply_preserves_a_save_during_staging() {
    save_during_restore(true, "a.txt", "edit");
}

#[test]
fn rollback_leaves_a_save_made_after_the_first_replacement() {
    save_during_restore(true, "z.txt", "edit");
}

#[test]
fn removals_preserve_a_save_during_staging() {
    save_during_restore(false, "a.txt", "create");
    save_during_restore(true, "a.txt", "remove");
}

#[test]
fn a_new_arrival_during_staging_cannot_be_replaced() {
    save_during_restore(false, "a.txt", "remove");
    save_during_restore(true, "a.txt", "create");
}

fn duplicate_command(command: &str, in_copy: bool) {
    let finish = if command == "resume" {
        (404, "application/json", r#"{"error":{"message":"offline"}}"#.into())
    } else {
        answer("done", &[])
    };
    let (url, requests) = fake_provider(vec![
        answer("", &[("file_edit", json!({"path":"draft.txt","old":"before","new":"after"}))]),
        finish,
        answer("", &[("file_write", json!({"path":"answer.txt","content":"from duplicate"}))]),
        answer("done", &[]),
    ]);
    let mut testbed = Testbed::apart("duplicate").config(&[FILES, &on_model("loop.native", &url, ""), GRANTS, HISTORY]);
    let original = testbed.dir.clone();
    fs::write(original.join("draft.txt"), "before").unwrap();
    let ran = testbed.call(if in_copy { &["--copy", "edit this"] } else { &["edit this"] });
    assert_eq!(ran.code, i32::from(command == "resume"), "{}{}", ran.out, ran.err);
    let copies = testbed.copies();
    let before = testbed.files();
    testbed.dir = original.with_file_name("duplicate");
    fs::create_dir_all(testbed.dir.join(".harewire")).unwrap();
    for file in ["harewire.toml", "draft.txt"] {
        fs::copy(original.join(file), testbed.dir.join(file)).unwrap();
    }
    for entry in fs::read_dir(original.join(".harewire")).unwrap().flatten() {
        if entry.path().is_file() {
            fs::copy(entry.path(), testbed.dir.join(".harewire").join(entry.file_name())).unwrap();
        }
    }
    let mut args = vec!["--trust", command, "1"];
    if command == "chat" {
        args.push("add answer.txt");
    }
    let ran = testbed.call(&args);
    assert_eq!(files(&original), before, "{command}: {}{}", ran.out, ran.err);
    assert_eq!(testbed.files(), before);
    assert_eq!(testbed.copies(), copies, "{command} made a copy");
    assert_eq!(requests.lock().unwrap().len(), 2, "{command} contacted the provider");
    assert_eq!(ran.code, 2, "{command}: {}{}", ran.out, ran.err);
    for path in [&original, &testbed.dir] {
        assert!(ran.err.contains(&path.display().to_string()), "{command}: {}", ran.err);
    }
    assert!(testbed.call(&["diff", "1"]).out.contains("draft.txt"));
    // A log from before the project was recorded still has the workspace or the origin of a copy.
    if command == "undo" {
        let db = rusqlite::Connection::open(testbed.dir.join(".harewire/log.db")).unwrap();
        assert_eq!(
            db.execute("UPDATE events SET data=json_remove(data,'$.project') WHERE kind='run.created'", []).unwrap(),
            1
        );
        drop(db);
        let legacy = testbed.call(&args);
        assert_eq!(legacy.code, 2, "{}{}", legacy.out, legacy.err);
        assert!(legacy.err.contains(&original.display().to_string()), "{}", legacy.err);
        assert_eq!(files(&original), before);
        assert!(testbed.call(&["diff", "1"]).out.contains("draft.txt"));
    }
}

#[test]
fn duplicate_project_refuses_undo() {
    duplicate_command("undo", false);
    duplicate_command("undo", true);
}

#[test]
fn duplicate_project_refuses_chat() {
    duplicate_command("chat", false);
}

#[test]
fn duplicate_project_refuses_resume() {
    duplicate_command("resume", false);
}

#[test]
fn duplicate_project_refuses_fork() {
    duplicate_command("fork", false);
}

#[test]
fn a_task_below_the_project_can_still_continue_and_undo() {
    let (url, _) = fake_provider(vec![
        answer("", &[("file_write", json!({"path":"a.txt","content":"first"}))]),
        answer("done", &[]),
        answer("", &[("file_write", json!({"path":"b.txt","content":"second"}))]),
        answer("done", &[]),
    ]);
    let testbed = Testbed::new("subfolder").config(&[FILES, &on_model("loop.native", &url, ""), GRANTS, HISTORY]).task(
        r#""file.*""#,
        10,
        30,
    );
    let ran = testbed.run();
    assert_eq!(ran.code, 0, "{}", ran.err);
    let chat = testbed.call(&["chat", "1", "add another file"]);
    assert_eq!(chat.code, 0, "{}", chat.err);
    assert_eq!(fs::read(testbed.ws("b.txt")).unwrap(), b"second");
    assert_eq!(testbed.call(&["undo", "1"]).code, 0);
    assert!(!testbed.ws("b.txt").exists());
    assert_eq!(fs::read(testbed.ws("a.txt")).unwrap(), b"first");
    let start = &testbed.events(&ran.id())[0].data;
    assert_eq!(start["project"], json!(testbed.dir));
    assert_eq!(start["task"]["workspace"], json!(testbed.dir.join("ws")));
}
