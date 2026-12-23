//! Stage 1 review at be239a8. These assert the intended behavior, including at commit boundaries.
mod common;

use common::*;
use harewire::{
    history::take_back,
    project::{Project, check},
    setup::build,
};
use harewire_core::{
    assembly::PluginSet,
    contract::{Event, StorePlugin},
    frontend::Answer,
    log::{Spent, touched},
    proc::Cancel,
    run::{Checked, Outcome, Status, Task, resume, say, start},
};
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    sync::{Arc, Mutex},
    time::{Duration, UNIX_EPOCH},
};

const SNAP: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \"files.db\" }\n";
const NATIVE: &str = "loop.native";
const PI: &str = "loop.pi";
type Requests = Arc<Mutex<Vec<String>>>;

fn configure(testbed: Testbed, engine: &str, url: &str, model: &str) -> Testbed {
    testbed.config(&[&on_model(engine, url, model), GRANTS, SQLITE, SNAP, TOOLS])
}

fn given(engine: &str, replies: Vec<Reply>) -> (Testbed, Requests) {
    let (url, requests) = fake_provider(replies);
    (configure(Testbed::new("review"), engine, &url, PRICE), requests)
}

fn project(testbed: &Testbed) -> Project {
    Project::load(&testbed.dir.join("harewire.toml")).unwrap()
}

fn switch(testbed: Testbed, engine: &str) -> Testbed {
    let url = project(&testbed).models["m"].url.clone();
    configure(testbed, engine, &url, PRICE)
}

fn plugins(testbed: &Testbed) -> PluginSet {
    build(&project(testbed)).unwrap()
}

fn task(testbed: &Testbed, goal: &str) -> Task {
    Task {
        workspace: testbed.ws(""),
        goal: goal.into(),
        grants: vec!["file.*".into(), "shell".into()],
        max_steps: 12,
        max_seconds: 30,
        ..Task::default()
    }
}

fn go(testbed: &Testbed, task: Task) -> Outcome {
    start(&mut plugins(testbed), task, Cancel::default(), &mut Person::default()).unwrap()
}

fn again(testbed: &Testbed, id: &str) -> Outcome {
    resume(&mut plugins(testbed), id, Cancel::default(), &mut Person::default()).unwrap()
}

fn more(testbed: &Testbed, id: &str, task: Task) -> Outcome {
    say(&mut plugins(testbed), id, task, Cancel::default(), &mut Person::default()).unwrap()
}

fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}

fn refusal() -> Reply {
    (400, "application/json", json!({"error":{"message":"request failed"}}).to_string())
}

// Inject a persistent outage immediately before an append. SQLite and the filesystem
// contain exactly the prefix a process exit at that boundary would have left.
struct Interrupted {
    inner: Box<dyn StorePlugin>,
    before: fn(&str, &Value) -> bool,
    down: bool,
}

impl StorePlugin for Interrupted {
    fn append(&mut self, run: &str, ts: u64, kind: &str, data: &Value) -> Result<u64, String> {
        self.down |= (self.before)(kind, data);
        if self.down {
            return Err("review interruption".into());
        }
        self.inner.append(run, ts, kind, data)
    }

    fn events(&mut self, run: &str) -> Result<Vec<Event>, String> {
        self.inner.events(run)
    }
}

fn interrupt(testbed: &Testbed, task: Task, before: fn(&str, &Value) -> bool) -> String {
    let mut k = plugins(testbed);
    k.store = Box::new(Interrupted { inner: k.store, before, down: false });
    let mut id = String::new();
    let err = start(&mut k, task, Cancel::default(), &mut |e: &Event| {
        if e.kind == "run.created" {
            id = e.data["run"].as_str().unwrap().to_owned();
        }
    })
    .unwrap_err();
    assert!(err.contains("review interruption"), "{err}");
    id
}

#[test]
fn resume_rechecks_a_finished_answer_without_asking_again() {
    let (testbed, seen) = given(NATIVE, vec![answer("finished", &[])]);
    let mut t = task(&testbed, "check my work");
    t.checks.push(check("echo visit>>visits.txt"));
    let id = interrupt(&testbed, t, |k, _| k == "run.finished");
    let last = testbed.events(&id).pop().unwrap();
    assert_eq!(last.kind, "check.finished");
    assert_eq!(last.data["passed"], true);
    let out = again(&testbed, &id);
    assert_eq!((out.status, out.checked), (Status::Done, Checked::Passed));
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(
        fs::read_to_string(testbed.ws("visits.txt")).unwrap().lines().count(),
        2,
        "the check must run again even if only the finish event was lost"
    );
}

#[test]
fn resume_marks_the_unresolved_check_unknown_then_repeats_it() {
    let (testbed, _) = given(NATIVE, vec![answer("finished", &[])]);
    let mut t = task(&testbed, "check my work");
    t.checks.push(check("echo visit>>visits.txt"));
    let id = interrupt(&testbed, t, |k, _| k == "check.finished");
    let prefix = testbed.events(&id);
    let [.., start, change] = prefix.as_slice() else { panic!("missing check") };
    assert_eq!(start.kind, "check.started");
    assert_eq!(change.kind, "files.changed");
    assert_eq!(change.data["check"], start.data["n"]);
    assert_eq!(change.data["changes"][0]["path"], "visits.txt");
    assert!(testbed.ws("visits.txt").exists());
    let out = again(&testbed, &id);
    let count = fs::read_to_string(testbed.ws("visits.txt")).unwrap().lines().count();
    assert_eq!((out.status, out.checked, count), (Status::Done, Checked::Passed, 2));
    let events = testbed.events(&id);
    let checks: Vec<_> = events.iter().filter(|e| e.kind.starts_with("check.")).map(|e| e.kind.as_str()).collect();
    assert_eq!(checks, ["check.started", "check.unknown", "check.started", "check.finished"]);
    assert_eq!(events.iter().filter(|e| e.kind == "files.changed").count(), 2);
    assert!(touched(&events)[0].unsure.is_empty());
}

#[test]
fn resume_repeats_failed_checks_then_checks_the_new_answer() {
    let (testbed, seen) = given(NATIVE, vec![answer("first", &[]), answer("second", &[])]);
    let mut t = task(&testbed, "test both");
    t.max_fixes = 1;
    t.checks = vec![check("echo visit>>visits.txt & exit /b 1"), check("echo other")];
    let id = interrupt(&testbed, t, |k, d| k == "check.started" && d["n"] == 2);
    let out = again(&testbed, &id);
    assert_eq!((out.status, out.checked), (Status::Failed, Checked::Failed));
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(testbed.ws("visits.txt")).unwrap().lines().count(), 3);
    let events = testbed.events(&id);
    assert_eq!(events.iter().filter(|e| e.kind == "check.finished").count(), 5);
}

#[test]
fn resume_finds_the_change_even_if_the_snapshot_committed_first() {
    let (testbed, _) = given(NATIVE, vec![answer("", &[read("draft"), write("draft", "after")]), answer("done", &[])]);
    fs::write(testbed.ws("draft"), "before").unwrap();
    let id = interrupt(&testbed, task(&testbed, "revise"), |k, _| k == "files.changed");
    let last = testbed.events(&id).pop().unwrap();
    assert_eq!(last.kind, "tool.intent");
    assert!(last.data["at"].is_number());
    assert_eq!(fs::read(testbed.ws("draft")).unwrap(), b"after");
    assert_eq!(again(&testbed, &id).status, Status::Done);
    let events = testbed.events(&id);
    let writes = |e: &&Event| e.kind == "tool.intent" && e.data["tool"] == "file.write";
    assert_eq!(events.iter().filter(writes).count(), 1);
    assert_eq!(events.iter().filter(|e| e.kind == "tool.unknown").count(), 1);
    let changes = touched(&events).pop().unwrap();
    let back = take_back(&project(&testbed), &id, true);
    assert!(
        back.is_ok() && fs::read(testbed.ws("draft")).unwrap() == b"before",
        "lost the change at the commit boundary: {:?}, {:?}, {back:?}",
        changes.changes,
        changes.unsure
    );
}

#[test]
fn resume_does_not_duplicate_a_committed_change_when_only_the_outcome_is_lost() {
    let (testbed, _) = given(NATIVE, vec![answer("", &[write("draft", "after")]), answer("done", &[])]);
    let id = interrupt(&testbed, task(&testbed, "write"), |k, _| k == "tool.outcome");
    assert_eq!(again(&testbed, &id).status, Status::Done);
    let changes = touched(&testbed.events(&id)).pop().unwrap();
    assert!(changes.unsure.is_empty());
    assert_eq!(changes.changes.len(), 1);
    take_back(&project(&testbed), &id, false).unwrap();
    assert!(!testbed.ws("draft").exists());
}

#[test]
fn pi_resumes_a_committed_answer() {
    let (testbed, seen) = given(PI, vec![answer("first answer", &[]), answer("next request", &[])]);
    let mut t = task(&testbed, "answer once");
    t.checks.push(check("echo verified>>visits.txt"));
    let id = interrupt(&testbed, t, |k, _| k == "check.started");
    let last = testbed.events(&id).pop().unwrap();
    assert_eq!(last.kind, "said");
    assert_eq!(last.data["text"], "first answer");
    assert_eq!(last.data["wants"], 0);
    let out = again(&testbed, &id);
    assert_eq!((out.status, out.text.as_str(), seen.lock().unwrap().len()), (Status::Done, "first answer", 1));
    assert_eq!(out.checked, Checked::Passed);
    assert_eq!(fs::read_to_string(testbed.ws("visits.txt")).unwrap().lines().count(), 1);
    let follow = more(&testbed, &id, task(&testbed, "now continue"));
    assert_eq!(follow.text, "next request");
    let body = sent(&seen, 1);
    let history = body["messages"].as_array().unwrap();
    assert_eq!(history.iter().filter(|m| m["content"] == "first answer").count(), 1);
}

#[test]
fn undo_restores_the_bytes_immediately_before_this_run() {
    let (testbed, _) = given(
        NATIVE,
        vec![
            answer("", &[("shell", json!({"command":"echo ok"}))]),
            answer("one", &[]),
            answer("", &[read("source"), write("source", "generated")]),
            answer("two", &[]),
        ],
    );
    let path = testbed.ws("source");
    let save = |bytes| {
        fs::write(&path, bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
    };
    save(b"old!");
    assert_eq!(go(&testbed, task(&testbed, "first run")).status, Status::Done);
    save(b"mine"); // e.g. a copy that preserves the source timestamp
    let out = go(&testbed, task(&testbed, "second run"));
    assert_eq!(fs::read(&path).unwrap(), b"generated");
    take_back(&project(&testbed), &out.run, false).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
}

#[test]
fn failed_undo_changes_neither_file() {
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
    let both = [read("a"), write("a", "new"), read("b"), write("b", "new")];
    let (testbed, _) = given(NATIVE, vec![answer("", &both), answer("done", &[])]);
    for f in ["a", "b"] {
        fs::write(testbed.ws(f), "old").unwrap();
    }
    let out = go(&testbed, task(&testbed, "edit both"));
    let contents = || ["a", "b"].map(|f| fs::read_to_string(testbed.ws(f)).unwrap());
    assert_eq!(contents(), ["new", "new"]);
    // b can be read and verified, but Windows will refuse to replace it.
    let _open =
        fs::File::options().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(testbed.ws("b")).unwrap();
    let back = take_back(&project(&testbed), &out.run, false);
    let expected = if back.is_err() { ["new", "new"] } else { ["old", "old"] };
    assert_eq!(contents(), expected, "{back:?}");
}

// Model requests, including retries and request-local budgets.
fn without_usage(mut r: Reply) -> Reply {
    let mut body = String::new();
    for block in r.2.split("\n\n").filter(|b| !b.is_empty()) {
        if let Some(raw) = block.strip_prefix("data: ").filter(|raw| *raw != "[DONE]") {
            let mut chunk: Value = serde_json::from_str(raw).unwrap();
            chunk.as_object_mut().unwrap().remove("usage");
            body += &format!("data: {chunk}\n\n");
        } else {
            body += &format!("{block}\n\n");
        }
    }
    r.2 = body;
    r
}

#[test]
fn native_counts_both_billed_answers_on_retry() {
    let (testbed, seen) = given(NATIVE, vec![answer("", &[]), answer("valid", &[])]);
    let out = go(&testbed, task(&testbed, "try again if empty"));
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert_eq!(out.text, "valid");
    let total = Spent::of(&testbed.events(&out.run));
    assert_eq!(out.spent, total);
    assert!(
        out.steps == 2 && total.calls == 2 && total.tokens() == 2200 && (total.usd - 0.00168).abs() < 1e-9,
        "two replies reported 1100 tokens each; got {} steps and {total:?}",
        out.steps
    );
}

#[test]
fn native_has_to_afford_the_retry() {
    let (testbed, seen) = given(NATIVE, vec![answer("", &[]), answer("extra", &[])]);
    let mut t = task(&testbed, "one call only");
    t.max_steps = 1;
    t.max_tokens = Some(1100);
    let out = go(&testbed, t);
    assert_eq!((seen.lock().unwrap().len(), out.status), (1, Status::Budget));
}

#[test]
fn usage_reported_before_a_stream_break_is_still_counted() {
    for engine in LOOPS {
        let mut broken = answer("partial", &[write("broken", "x")]);
        broken.2 = broken
            .2
            .replace(r#""finish_reason":"tool_calls""#, r#""finish_reason":null"#)
            .replace("data: [DONE]", "data: {CUT}");
        let (testbed, seen) = given(engine, vec![broken, answer("ok", &[])]);
        let out = go(&testbed, task(&testbed, "try"));
        assert_eq!((out.spent.tokens(), out.steps, out.status), (2200, 2, Status::Done), "{engine}: {}", out.text);
        assert!(!testbed.ws("broken").exists());
        assert_eq!(sent(&seen, 0)["messages"], sent(&seen, 1)["messages"]);
        assert_eq!(out.spent, Spent::of(&testbed.events(&out.run)));
    }
}

#[test]
fn every_transport_retry_needs_a_step() {
    for engine in LOOPS {
        for max_steps in [1, 2] {
            let transient = (503, "application/json", r#"{"error":{"message":"overloaded"}}"#.to_string());
            let (testbed, seen) = given(engine, vec![transient, answer("ok", &[])]);
            let out = go(&testbed, Task { max_steps, ..task(&testbed, "try") });
            let status = if max_steps == 1 { Status::Budget } else { Status::Done };
            assert_eq!(
                (out.status, out.steps, seen.lock().unwrap().len()),
                (status, max_steps, max_steps as usize),
                "{engine}: {}",
                out.text
            );
        }
    }
}

/// The second request is the first one and one sentence from harewire. Nothing of the failed answer is in it.
fn only_told_why(seen: &Requests, why: &str) {
    let (first, mut second) = (sent(seen, 0)["messages"].clone(), sent(seen, 1)["messages"].clone());
    let told = second.as_array_mut().unwrap().pop().unwrap();
    assert_eq!(first, second);
    assert!(told["role"] == "user" && told["content"].to_string().contains(why), "{told}");
}

#[test]
fn an_empty_reply_reduces_the_next_allowance_and_stays_out_of_history() {
    for engine in LOOPS {
        let (testbed, seen) = given(engine, vec![answer("   ", &[]), answer("done", &[])]);
        let out = go(&testbed, Task { max_tokens: Some(1500), ..task(&testbed, "question") });
        assert_eq!((out.status, out.steps, out.spent.tokens()), (Status::Done, 2, 2200), "{engine}: {}", out.text);
        assert_eq!(sent(&seen, 1)["max_tokens"], 400);
        only_told_why(&seen, "was empty");
        assert_eq!(out.spent, Spent::of(&testbed.events(&out.run)));
    }
}

#[test]
fn pi_missing_usage_does_not_buy_unlimited_free_turns() {
    let call = without_usage(answer("working", &[("file_read", json!({"path": "input"}))]));
    let (testbed, seen) = given(PI, vec![call, without_usage(answer("finished", &[]))]);
    fs::write(testbed.ws("input"), "some input").unwrap();
    let mut t = task(&testbed, "read input");
    t.max_usd = Some(0.0000001); // less than one uncached input token at PRICE
    let out = go(&testbed, t);
    assert!(
        out.status == Status::Budget && seen.lock().unwrap().len() <= 1 && out.spent.cost() != Some(0.0),
        "{:?} after {} calls, {:?}, cost {:?}",
        out.status,
        seen.lock().unwrap().len(),
        out.spent,
        out.spent.cost()
    );
}

#[test]
fn pi_accounts_for_unreported_input_and_tool_arguments() {
    let (testbed, seen) = given(PI, vec![without_usage(answer("", &[write("large", &"x".repeat(1200))]))]);
    let mut t = task(&testbed, &"g".repeat(1600));
    t.max_tokens = Some(100);
    let out = go(&testbed, t);
    assert_eq!(out.status, Status::Budget);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(out.spent.estimated && out.spent.input >= 400 && out.spent.output >= 300 && out.spent.usd > 0.0);
    assert_eq!(Spent::of(&testbed.events(&out.run)), out.spent);
    assert!(!testbed.ws("large").exists());
}

#[test]
fn an_over_budget_answer_is_kept_but_never_authorizes_writes() {
    let mut bad = vec![];
    for engine in LOOPS {
        for (tokens, dollars) in [(Some(1000), None), (None, Some(0.0008))] {
            for tool in [false, true] {
                let calls = if tool { vec![write("over", "effect")] } else { vec![] };
                let (testbed, seen) = given(engine, vec![answer("answer", &calls)]);
                let mut t = task(&testbed, "stay within the cap");
                (t.max_tokens, t.max_usd) = (tokens, dollars);
                let out = go(&testbed, t);
                assert_eq!(out.spent.tokens(), 1100);
                assert!((out.spent.usd - 0.00084).abs() < 1e-9);
                let wrote = testbed.ws("over").exists();
                let expected = if tool { Status::Budget } else { Status::Done };
                assert_eq!(seen.lock().unwrap().len(), 1);
                let end = testbed.events(&out.run).pop().unwrap();
                assert!(end.data["overrun"].is_string());
                assert!(harewire::show::line(&end, 0).unwrap().contains("over budget"));
                if !tool {
                    assert_eq!(out.text, "answer");
                }
                if wrote || out.status != expected {
                    bad.push((engine, tokens, dollars, out.status, wrote));
                }
            }
        }
    }
    assert!(bad.is_empty(), "(loop, tokens, dollars, status, wrote): {bad:?}");
}

#[test]
fn over_budget_checks_can_finish_but_cannot_start_repairs() {
    for (code, expected, checked) in [(0, Status::Done, Checked::Passed), (1, Status::Budget, Checked::Failed)] {
        let (testbed, seen) = given(NATIVE, vec![answer("finished", &[])]);
        let mut t = task(&testbed, "check");
        t.max_tokens = Some(1000);
        t.max_fixes = 1;
        t.checks.push(check(&format!("exit /b {code}")));
        let out = go(&testbed, t);
        assert_eq!((out.status, out.checked), (expected, checked));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(!testbed.events(&out.run).iter().any(|e| e.kind == "message"));
    }
}

#[test]
fn approval_wait_is_still_free_after_reopening() {
    let (url, seen) = fake_provider(vec![answer("", &[write("draft", "ok")]), refusal(), answer("resumed", &[])]);
    let testbed = Testbed::new("review").config(&[
        &on_model(NATIVE, &url, PRICE),
        "[policy]\nuse = \"policy.ask\"",
        SQLITE,
        TOOLS,
    ]);
    let mut t = task(&testbed, "write draft");
    t.grants.clear();
    t.max_seconds = 2;
    let mut person = Person::says([Answer::Once]);
    person.slow = Duration::from_millis(2200);
    let out = start(&mut plugins(&testbed), t, Cancel::default(), &mut person).unwrap();
    assert_eq!(out.status, Status::Failed);
    assert_eq!(person.asked.len(), 1);
    assert!(out.seconds <= 2.0, "summary includes the wait: {}s", out.seconds);
    assert_eq!(seen.lock().unwrap().len(), 2);
    let resumed = again(&testbed, &out.run);
    assert_eq!((resumed.status, resumed.text.as_str()), (Status::Done, "resumed"));
    assert!(resumed.seconds <= 2.0, "replay includes the wait: {}s", resumed.seconds);
}

#[test]
fn a_new_chat_request_gets_fresh_limits_but_the_total_includes_both() {
    for engine in LOOPS {
        let (testbed, seen) = given(engine, vec![answer("first", &[]), answer("second", &[])]);
        let short = |goal| Task { max_steps: 1, max_tokens: Some(1400), max_usd: Some(0.001), ..task(&testbed, goal) };
        let a = go(&testbed, short("one"));
        let b = more(&testbed, &a.run, short("two"));
        for x in [&a, &b] {
            assert_eq!((x.status, x.steps, x.spent.tokens()), (Status::Done, 1, 1100), "{engine}");
        }
        let all = Spent::of(&testbed.events(&a.run));
        assert_eq!((all.calls, all.tokens(), all.cached), (2, 2200, 800), "{engine}");
        assert!((all.cost().unwrap() - 0.00168).abs() < 1e-9, "{engine}");
        assert_eq!(seen.lock().unwrap().len(), 2);
    }
}

#[test]
fn native_marks_missing_usage_as_an_estimate() {
    let (testbed, _) = given(NATIVE, vec![without_usage(answer("answer", &[]))]);
    let out = go(&testbed, task(&testbed, "question"));
    assert!(out.spent.estimated && out.spent.input > 0 && out.spent.output > 0 && out.spent.usd > 0.0);
}

// End states and interrupted conversations.
fn limited(text: &str) -> Reply {
    let mut r = answer(text, &[]);
    r.2 = r.2.replace(r#""finish_reason":"stop""#, r#""finish_reason":"length""#);
    assert!(r.2.contains(r#""finish_reason":"length""#));
    r
}

#[test]
fn output_limit_is_not_a_successful_answer() {
    let mut results = vec![];
    for engine in LOOPS {
        let (testbed, _) = given(engine, vec![limited("half a sentence and"), limited("still partial")]);
        let testbed = testbed.task("", 4, 30);
        let ran = testbed.run();
        let last = testbed.events(&ran.id()).pop().unwrap();
        assert_eq!(last.kind, "run.finished");
        assert!(ran.out.contains("half a sentence"), "{engine}: {}", ran.out);
        assert!(ran.out.contains("partial: output limit") && ran.out.contains("still partial"), "{}", ran.out);
        assert_eq!(last.data["steps"], 2);
        assert_eq!(last.data["tokens"], 2200);
        results.push((engine, ran.code, last.data));
    }
    assert!(results.iter().all(|(_, code, end)| *code != 0 && end["status"] != "done"), "{results:?}");
}

#[test]
fn an_output_limit_during_a_tool_batch_does_not_dispatch_it() {
    let mut stopped = answer("starting", &[write("partial", "one")]);
    stopped.2 = stopped.2.replace(r#""finish_reason":"tool_calls""#, r#""finish_reason":"length""#);
    assert!(stopped.2.contains(r#""finish_reason":"length""#));
    let mut ran = vec![];
    for engine in LOOPS {
        let (testbed, _) = given(engine, vec![stopped.clone(), answer("finished", &[])]);
        let out = go(&testbed, task(&testbed, "write both files"));
        if testbed.ws("partial").exists() {
            ran.push((engine, out.status));
        }
    }
    assert!(ran.is_empty(), "tools executed from truncated model replies: {ran:?}");
}

#[test]
fn resume_cannot_promote_an_empty_length_failure_to_done() {
    let mut results = vec![];
    for engine in LOOPS {
        let (testbed, seen) = given(engine, vec![limited(""), limited(""), answer("recovered", &[])]);
        let first = go(&testbed, task(&testbed, "write a reply"));
        assert_eq!(first.status, Status::Failed, "{engine}: {}", first.text);
        let out = again(&testbed, &first.run);
        results.push((engine, out.status, out.text, seen.lock().unwrap().len()));
    }
    assert!(
        results.iter().all(|(_, status, text, n)| *status != Status::Done || text == "recovered" && *n == 3),
        "(loop, status, text, requests): {results:?}"
    );
}

#[test]
fn a_length_limit_gets_one_budgeted_new_request() {
    for engine in LOOPS {
        let (testbed, seen) = given(engine, vec![limited("part"), answer("complete", &[])]);
        let out = go(&testbed, task(&testbed, "finish"));
        assert_eq!((out.status, out.text.as_str(), out.steps), (Status::Done, "complete", 2), "{engine}: {}", out.text);
        assert_eq!(seen.lock().unwrap().len(), 2);
        only_told_why(&seen, "cut off");
        let (testbed, seen) = given(engine, vec![limited("part"), answer("extra", &[])]);
        let t = Task { max_steps: 1, ..task(&testbed, "once") };
        assert_eq!(go(&testbed, t).status, Status::Budget);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}

#[test]
fn both_loops_default_to_32000_and_obey_the_smaller_limit() {
    for engine in LOOPS {
        for (max_output, balance, expected) in
            [(None, None, 32_000), (Some(45_000), None, 45_000), (None, Some(5000), 5000)]
        {
            let (url, seen) = fake_provider(vec![answer("ok", &[])]);
            let model = on_model(engine, &url, PRICE)
                .replace("max_output = 1000", &max_output.map(|n| format!("max_output = {n}")).unwrap_or_default());
            let testbed = Testbed::new("output").config(&[&model, GRANTS, SQLITE, TOOLS]);
            let out = go(&testbed, Task { max_tokens: balance, ..task(&testbed, "reply") });
            assert_eq!(out.status, Status::Done, "{engine}: {}", out.text);
            assert_eq!(sent(&seen, 0)["max_tokens"], expected, "{engine}");
        }
    }
}

#[test]
fn empty_stop_is_retried_or_fails() {
    let mut results = vec![];
    for engine in LOOPS {
        let (testbed, _) = given(engine, vec![answer("", &[]), answer("whole", &[])]);
        let out = go(&testbed, task(&testbed, "say something"));
        results.push((engine, out.status, out.text));
    }
    assert!(results.iter().all(|(_, status, text)| *status != Status::Done || text == "whole"), "{results:?}");
}

#[test]
fn clean_http_eof_without_stream_completion_cannot_run_a_tool() {
    let mut partial = answer("partial", &[write("partial", "oops")]);
    // Valid HTTP Content-Length, SSE ends just BEFORE the chunk with the finish reason.
    let before_done = partial.2.strip_suffix("data: [DONE]\n\n").unwrap();
    partial.2 = before_done.rsplit_once("data: ").unwrap().0.to_owned();
    assert!(partial.2.contains("file_write") && !partial.2.contains(r#""finish_reason":""#));
    let mut results = vec![];
    for engine in LOOPS {
        let (testbed, _) = given(engine, vec![partial.clone(), answer("complete", &[])]);
        let out = go(&testbed, task(&testbed, "one complete answer"));
        results.push((engine, out.status, out.text, testbed.ws("partial").exists()));
    }
    assert!(
        results.iter().all(|(_, state, text, wrote)| !wrote && *state == Status::Done && text == "complete"),
        "(loop, status, text, wrote): {results:?}"
    );
}

#[test]
fn a_check_that_cannot_start_does_not_consume_model_repairs() {
    let (testbed, seen) = given(NATIVE, vec![answer("ready", &[]), answer("ready again", &[])]);
    let mut t = task(&testbed, "check");
    t.checks.push(check("echo check"));
    t.max_fixes = 1;
    let out = start(&mut plugins(&testbed), t, Cancel::default(), &mut |e: &Event| {
        // Lose the empty working directory immediately before spawning the first check.
        if e.kind == "check.started" && e.data["try"] == 1 {
            fs::remove_dir(testbed.ws("")).unwrap();
        }
    })
    .unwrap();
    let events = testbed.events(&out.run);
    let end = events.iter().find(|e| e.kind == "check.finished").unwrap();
    let output = end.data["output"].as_str().unwrap();
    assert_eq!(end.data["unavailable"], true);
    assert!(output.contains("cannot start cmd.exe"), "{end:?}");
    assert!(
        out.status == Status::Failed && out.checked == Checked::No && seen.lock().unwrap().len() == 1,
        "{output} became {:?}, {:?}, {} after {} requests",
        out.status,
        out.checked,
        out.text,
        seen.lock().unwrap().len()
    );
}

#[test]
fn cancellation_at_the_final_answer_prevents_success() {
    let (testbed, _) = given(NATIVE, vec![answer("done", &[])]);
    let cancel = Cancel::default();
    let out = start(&mut plugins(&testbed), task(&testbed, "answer"), cancel.clone(), &mut |e: &Event| {
        if e.kind == "said" {
            cancel.cancel();
        }
    })
    .unwrap();
    assert_eq!(out.status, Status::Cancelled);
    assert_eq!(out.spent.tokens(), 1100);
}

#[test]
fn cancellation_before_dispatch_blocks_the_effect() {
    let (testbed, _) = given(NATIVE, vec![answer("", &[write("late", "too late")])]);
    let cancel = Cancel::default();
    let out = start(&mut plugins(&testbed), task(&testbed, "write"), cancel.clone(), &mut |e: &Event| {
        if e.kind == "tool.intent" {
            cancel.cancel();
        }
    })
    .unwrap();
    assert_eq!(out.status, Status::Cancelled);
    assert!(testbed.events(&out.run).iter().any(|e| e.kind == "tool.denied" && e.data["by"] == "core"));
    assert!(!testbed.ws("late").exists(), "file.write started after cancellation: {:?}", testbed.kinds(&out.run));
}

#[test]
fn pi_does_not_log_replayed_history_as_new_answers() {
    let (testbed, seen) = given(
        NATIVE,
        vec![
            answer("alpha", &[]),
            answer("writing", &[write("a", "x")]),
            refusal(),
            answer("beta", &[]),
            answer("gamma", &[]),
        ],
    );
    let first = go(&testbed, task(&testbed, "one"));
    let interrupted = more(&testbed, &first.run, task(&testbed, "two"));
    assert_eq!(interrupted.status, Status::Failed);
    let testbed = switch(testbed, PI);
    let next = again(&testbed, &first.run);
    assert_eq!(next.text, "beta");
    let testbed = switch(testbed, NATIVE);
    let last = more(&testbed, &first.run, task(&testbed, "three"));
    assert_eq!(last.text, "gamma");
    let messages = sent(&seen, 4)["messages"].clone();
    let prior: Vec<_> = messages
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "assistant")
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    let total = Spent::of(&testbed.events(&first.run));
    assert_eq!((prior, next.spent.calls, total.calls), (vec!["alpha", "writing", "beta"], 2, 4));
}

#[test]
fn switching_mid_request_keeps_a_call_rejected_by_pi_and_its_result() {
    let bad_call = ("file_write", json!({"path":"missing-content"}));
    let (testbed, seen) = given(PI, vec![answer("trying", &[bad_call]), refusal(), answer("continued", &[])]);
    let first = go(&testbed, task(&testbed, "write a file"));
    assert_eq!(first.status, Status::Failed);
    assert!(!testbed.ws("missing-content").exists());
    let events = testbed.events(&first.run);
    assert!(!events.iter().any(|e| e.kind == "tool.intent"));
    let denied = events.iter().find(|e| e.kind == "tool.denied").unwrap();
    assert_eq!(denied.data["by"], "loop");
    assert_eq!(denied.data["args"]["path"], "missing-content");
    let testbed = switch(testbed, NATIVE);
    assert_eq!(again(&testbed, &first.run).text, "continued");
    let exchange = |n| {
        let body = sent(&seen, n);
        let messages = body["messages"].as_array().unwrap();
        let call = messages.iter().find(|m| m["tool_calls"].is_array())?;
        let result = messages.iter().find(|m| m["role"] == "tool")?;
        assert_eq!(call["tool_calls"][0]["id"], result["tool_call_id"]);
        Some((call["tool_calls"][0]["function"]["name"].clone(), result["content"].clone()))
    };
    let original = exchange(1).expect("pi told the provider about the rejection");
    assert_eq!(exchange(2), Some(original), "the next loop lost this exchange");
}

#[test]
fn mixed_calls_stay_paired_on_switch_in_both_directions() {
    for (from, to) in [(PI, NATIVE), (NATIVE, PI)] {
        let invalid = if from == PI { json!({"path":"missing-content"}) } else { json!("bad arguments") };
        let batch = [write("first", "1"), ("file_write", invalid), write("third", "3")];
        let (testbed, seen) = given(from, vec![answer("", &batch), refusal(), answer("continued", &[])]);
        let out = go(&testbed, task(&testbed, "write"));
        assert_eq!(out.status, Status::Failed);
        let testbed = switch(testbed, to);
        assert_eq!(again(&testbed, &out.run).text, "continued");
        let body = sent(&seen, 2);
        assert_paired(&body);
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.iter().filter(|m| m["role"] == "tool").count(), 3);
        let events = testbed.events(&out.run);
        assert_eq!(events.iter().filter(|e| e.kind == "tool.intent").count(), 2);
        assert_eq!(events.iter().filter(|e| e.kind == "tool.denied").count(), 1);
    }
}

fn assert_paired(body: &Value) {
    let mut pending = std::collections::VecDeque::new();
    let mut n = 0;
    for m in body["messages"].as_array().unwrap() {
        if m["role"] == "tool" {
            assert_eq!(pending.pop_front(), Some(&m["tool_call_id"]));
            n += 1;
        } else {
            assert!(pending.is_empty(), "missing tool result");
            for c in m["tool_calls"].as_array().into_iter().flatten() {
                pending.push_back(&c["id"]);
            }
        }
    }
    assert!(pending.is_empty() && n >= 2);
}

#[test]
fn trimming_for_a_failed_check_keeps_the_current_human_request() {
    let read = ("file_read", json!({"path":"notes"}));
    let pair = [read.clone(), read];
    let mut replies = vec![answer("hello", &[])];
    for _ in 0..4 {
        replies.push(answer(&"word ".repeat(670), &pair));
    }
    replies.push(answer("last tools", &pair));
    replies.push(answer("ready", &[]));
    // The first repair request needs trimming. Omit usage to keep the size estimator stable.
    replies.push((400, "application/json", r#"{"error":{"message":"maximum context length"}}"#.into()));
    replies.push(answer("second try", &[]));
    let (testbed, seen) =
        given(NATIVE, replies.into_iter().map(|r| if r.0 == 200 { without_usage(r) } else { r }).collect());
    fs::write(testbed.ws("notes"), "short").unwrap();
    let first = go(&testbed, task(&testbed, "old topic"));
    let current = "revise the second paragraph only";
    let mut t = task(&testbed, current);
    t.max_fixes = 1;
    t.checks.push(check("exit 7"));
    let last = more(&testbed, &first.run, t);
    assert_eq!(last.checked, Checked::Failed, "{}", last.text);
    let people = |n| {
        let body = sent(&seen, n);
        assert_paired(&body);
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["role"] == "user")
            .map(|m| m["content"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(people(7).iter().any(|m| m == current));
    let after = people(8);
    assert!(after.iter().any(|m| m == "old topic") && after.iter().any(|m| m.contains("exit 7")));
    assert!(after.iter().any(|m| m == current), "only these user messages survived: {after:?}");
}

#[test]
fn separate_runs_undo_in_reverse_order_with_the_original_bytes() {
    let rename = ("shell", json!({"command":"ren old.bin moved.bin"}));
    let delete = ("shell", json!({"command":"del gone.bin"}));
    let (testbed, _) = given(
        NATIVE,
        vec![
            answer("", &[rename, delete, read("doc"), write("doc", "æ\r\nø\nå")]),
            answer("first", &[]),
            answer("", &[read("doc"), write("doc", "second version"), write("new", "new")]),
            answer("second", &[]),
        ],
    );
    let utf16 = b"\xff\xfeA\0\r\0\n\0";
    let binary: Vec<u8> = (0..=255).collect();
    fs::write(testbed.ws("doc"), utf16).unwrap();
    fs::write(testbed.ws("old.bin"), &binary).unwrap();
    fs::write(testbed.ws("gone.bin"), b"\xef\xbb\xbfone\r\ntwo\nend").unwrap();
    let a = go(&testbed, task(&testbed, "first"));
    assert_eq!(fs::read(testbed.ws("moved.bin")).unwrap(), binary);
    assert!(!testbed.ws("old.bin").exists() && !testbed.ws("gone.bin").exists());
    let b = go(&testbed, task(&testbed, "second"));
    // It was UTF-16 before the first of them, so it is after both.
    let wide = |text| harewire::encoding::Encoding::Utf16 { big: false, marked: true }.write(text).unwrap();
    assert_eq!(fs::read(testbed.ws("doc")).unwrap(), wide("second version"));
    assert!(testbed.ws("new").exists());
    take_back(&project(&testbed), &b.run, false).unwrap();
    assert_eq!(fs::read(testbed.ws("doc")).unwrap(), wide("æ\r\nø\nå"));
    assert!(!testbed.ws("new").exists());
    take_back(&project(&testbed), &a.run, false).unwrap();
    assert!(!testbed.ws("moved.bin").exists());
    assert_eq!(fs::read(testbed.ws("old.bin")).unwrap(), binary);
    assert_eq!(fs::read(testbed.ws("doc")).unwrap(), utf16);
    assert_eq!(fs::read(testbed.ws("gone.bin")).unwrap(), b"\xef\xbb\xbfone\r\ntwo\nend");
}

#[test]
fn an_oversized_original_is_named_and_undo_refuses_the_entire_set() {
    // By a command: file.write does not replace what is too long to be read.
    let tiny = ("shell", json!({"command": "echo tiny>big"}));
    let (testbed, _) = given(NATIVE, vec![answer("", &[write("a", "small"), tiny]), answer("ok", &[])]);
    fs::File::create(testbed.ws("big")).unwrap().set_len((8 << 20) + 1).unwrap();
    let out = go(&testbed, task(&testbed, "replace"));
    let changes = touched(&testbed.events(&out.run)).pop().unwrap();
    assert!(changes.skipped.iter().any(|s| s.contains("big")));
    let err = take_back(&project(&testbed), &out.run, false).unwrap_err();
    assert!(err.contains("big") && err.contains("not remembered"), "{err}");
    assert_eq!(fs::read(testbed.ws("a")).unwrap(), b"small");
    assert_eq!(fs::read(testbed.ws("big")).unwrap(), b"tiny\r\n");
}

#[test]
fn resume_without_a_loop_switch_preserves_spend_steps_and_tool_outcomes() {
    for engine in LOOPS {
        let (testbed, seen) = given(
            engine,
            vec![answer("", &[write("a", "first"), write("b", "second")]), refusal(), answer("resumed", &[])],
        );
        let mut t = task(&testbed, "two writes");
        t.max_steps = 3;
        t.max_tokens = Some(2500);
        t.max_usd = Some(0.002);
        let first = go(&testbed, t);
        assert_eq!((first.status, first.steps, first.spent.tokens()), (Status::Failed, 2, 1100));
        let out = again(&testbed, &first.run);
        assert_eq!((out.status, out.steps, out.spent.tokens()), (Status::Done, 3, 2200));
        assert!((out.spent.cost().unwrap() - 0.00168).abs() < 1e-9);
        let events = testbed.events(&first.run);
        for kind in ["tool.intent", "tool.outcome"] {
            assert_eq!(events.iter().filter(|e| e.kind == kind).count(), 2, "{engine} {kind}");
        }
        assert_paired(&sent(&seen, 2));
    }
}
