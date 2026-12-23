//! Cancel, hard kill and resume, against real process trees.

mod common;
use common::*;
use std::{fs, os::windows::process::CommandExt, process::Child, time::Duration};
use windows_sys::Win32::System::{
    Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent},
    Threading::CREATE_NEW_PROCESS_GROUP,
};

/// Leaves a line in ran.txt each time it really runs, then sits there with a child of a child.
const SLOW: &str = r#"command = "echo x>>ran.txt& cmd /c ping -n 60 127.0.0.1""#;

fn both_loops() -> [(&'static str, String); 2] {
    [
        (
            "scripted",
            scripted(&format!(
                r#"{{ say = "starting" }}, {{ tool = "shell", args = {{ {SLOW} }} }}, {{ say = "the end" }}"#
            )),
        ),
        ("pi", pi(&format!(r#"{{ calls = [{{ tool = "shell", args = {{ {SLOW} }} }}] }}, {{ say = "the end" }}"#))),
    ]
}

/// Start a run and wait until its shell command is really going. Returns it with its process tree.
fn midway(testbed: &Testbed) -> (Child, Vec<Seen>, String) {
    let mut c = testbed.command(&["run", "task.toml"]);
    let mut child = c.creation_flags(CREATE_NEW_PROCESS_GROUP).spawn().unwrap();
    let out = follow(&mut child);
    let tree = tree_with(child.id(), "ping.exe");
    let id = wait_for("run id", || run_id(&out.lock().unwrap()));
    (child, tree, id)
}

fn times_run(testbed: &Testbed) -> usize {
    fs::read_to_string(testbed.ws("ran.txt")).unwrap_or_default().lines().count()
}

fn testbed(name: &str, the_loop: &str) -> Testbed {
    Testbed::new(name).config(&[the_loop, GRANTS, SQLITE, TOOLS]).task(r#""shell""#, 5, 120)
}

#[test]
fn ctrl_break_cancels_kills_the_tree_and_can_be_resumed() {
    for (name, the_loop) in both_loops() {
        let testbed = testbed("cancel", &the_loop);
        let (mut child, tree, id) = midway(&testbed);
        assert_eq!(tree.iter().any(|p| p.exe == "node.exe"), name == "pi", "{name}: the adapter is part of the tree");
        assert_ne!(
            unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) },
            0,
            "no console to send Ctrl+Break in"
        );
        let status = child.wait().unwrap();
        assert_all_gone(&tree);
        assert_eq!(status.code(), Some(1), "{name}: cancelled, not killed");

        // We know the process was killed. We cannot know how far the command got.
        let events = testbed.events(&id);
        assert!(!events.iter().any(|e| e.kind == "tool.outcome"), "{name}");
        let unknown = events.iter().find(|e| e.kind == "tool.unknown").unwrap();
        assert_eq!(unknown.data["killed"], true, "{name}");
        assert!(unknown.data["output"].as_str().unwrap().contains("outcome unknown"));
        assert_eq!(events.last().unwrap().data["status"], "cancelled", "{name}");

        let ran = testbed.resume(&id);
        assert!(ran.err.contains("shell  outcome unknown"), "{name}: {}", ran.err);
        assert_eq!(testbed.kinds(&id).iter().filter(|k| *k == "tool.unknown").count(), 1);
        assert!(
            ran.code == 0 && ran.out.contains("the end") && !ran.out.contains("tool.intent"),
            "{name}: {}{}",
            ran.out,
            ran.err
        );
        assert_eq!(times_run(&testbed), 1, "{name}: resume ran the command again");
    }
}

#[test]
fn a_hard_kill_leaves_no_process_and_resume_says_unknown_without_rerunning() {
    for (name, the_loop) in both_loops() {
        let testbed = testbed("kill", &the_loop);
        let (mut child, tree, id) = midway(&testbed);
        assert!(
            tree.len() >= if name == "pi" { 4 } else { 3 },
            "{name}: {:?}",
            tree.iter().map(|p| &p.exe).collect::<Vec<_>>()
        );

        // While it is alive nobody else may resume it: its open intent is not a crash.
        let early = testbed.resume(&id);
        assert!(early.code == 2 && early.err.contains("still active in another process"), "{name}: {}", early.err);

        child.kill().unwrap(); // TerminateProcess: harewire gets no chance to clean up
        child.wait().unwrap();
        assert_all_gone(&tree);
        assert_eq!(testbed.kinds(&id).last().unwrap(), "tool.intent", "{name}");

        let ran = testbed.resume(&id);
        assert_eq!(ran.code, 0, "{name}: {}{}", ran.out, ran.err);
        // The person is told that nobody knows, on the same screen as for any other request.
        assert!(ran.err.contains("shell  outcome unknown"), "{name}: {}", ran.err);
        assert_eq!(ran.out.trim(), "the end", "{name}");
        let kinds = testbed.kinds(&id);
        let count = |kind: &str| kinds.iter().filter(|k| *k == kind).count();
        assert_eq!((count("run.started"), count("tool.intent"), count("tool.unknown")), (2, 1, 1), "{name}: {kinds:?}");
        assert_eq!(times_run(&testbed), 1, "{name}: resume ran the command again");
        // The model is told, in the conversation, that nobody knows.
        let heard = testbed.events(&id).into_iter().find(|e| e.kind == "tool.unknown").unwrap();
        assert!(heard.data["output"].as_str().unwrap().starts_with("outcome unknown"), "{name}: {}", heard.data);
        let done = testbed.resume(&id);
        assert!(done.code == 2 && done.err.contains("already done"), "{name}: {}", done.err);
    }
}

#[test]
fn what_a_command_leaves_in_the_background_dies_with_the_call() {
    // `start /b` returns at once; ping would run on for a minute and hold the output pipe open.
    let steps = r#"{ tool = "shell", args = { command = "start /b ping -n 60 127.0.0.1 & echo left" } },
        { tool = "shell", args = { command = "exit 3" } }"#;
    let testbed = testbed("background", &scripted(&steps.replace('\n', " ")));
    let began = std::time::Instant::now();
    let mut child = testbed.command(&["run", "task.toml"]).spawn().unwrap();
    let mut seen = vec![];
    while child.try_wait().unwrap().is_none() {
        for p in descendants(child.id()) {
            if !seen.iter().any(|s: &Seen| s.pid == p.pid) {
                seen.push(p);
            }
        }
    }
    assert!(began.elapsed() < Duration::from_secs(20), "waited for the background process");
    assert_all_gone(&seen);
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut out).unwrap();
    assert!(out.contains("left") && out.contains("[exit code 3]"), "{out}");
}
