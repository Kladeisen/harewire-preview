//! Regression tests for copies, history and picking up unfinished work.
mod common;
use common::*;
use harewire_core::contract::Event;
use serde_json::json;
use std::fs;

const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";

fn testbed(url: &str) -> Testbed {
    Testbed::apart("copies").config(&[&on_model("loop.native", url, PRICE), GRANTS, STORE, SNAPSHOT, TOOLS])
}

fn interrupted() -> Reply {
    (404, "application/json", json!({"error": {"message": "offline"}}).to_string())
}

#[test]
fn resume_refuses_new_checks_and_grants_before_it_runs() {
    let (url, seen) = fake_provider(vec![interrupted(), answer("done", &[])]);
    let testbed = testbed(&url);
    assert_eq!(testbed.call(&["start the job", "--check", "exit /b 0"]).code, 1);
    for flags in [&["--allow", "file.*"][..], &["--check", "exit /b 1"], &["--check", "exit /b 1", "--allow", "file.*"]]
    {
        let r = testbed.call(&[&["resume", "1"], flags].concat());
        assert_eq!(r.code, 2, "{}{}", r.out, r.err);
        assert!(r.err.contains("harewire chat") && flags.iter().step_by(2).all(|f| r.err.contains(f)), "{}", r.err);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
    assert_eq!(testbed.resume("1").code, 0);
}

fn events(testbed: &Testbed, number: &str) -> Vec<Event> {
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut store = harewire::history::store(&project).unwrap();
    let run = harewire::history::find_run(&mut *store, number).unwrap();
    store.events(&run).unwrap()
}

// Leave exactly the prefix of the log that would survive stopping at this event.
fn stop_after(testbed: &Testbed, log: &[Event], last: &Event) {
    let db = rusqlite::Connection::open(testbed.dir.join(".harewire/runs.db")).unwrap();
    let run = log[0].data["run"].as_str().unwrap();
    assert!(db.execute("DELETE FROM events WHERE run = ?1 AND seq > ?2", (run, last.seq as i64)).unwrap() > 0);
}

#[test]
fn resume_rechecks_the_workspace_from_the_first_check() {
    let (url, _) = fake_provider(vec![answer("done", &[]); 3]);
    let testbed = testbed(&url);
    let good = testbed.dir.join("good.txt");
    fs::write(&good, "ok").unwrap();
    let first = "if not exist good.txt exit /b 1";
    assert_eq!(testbed.call(&["check the files", "--check", first, "--check", "echo second"]).code, 0);
    let log = events(&testbed, "1");
    let second = log.iter().find(|e| e.kind == "check.started" && e.data["n"] == 2).unwrap();
    stop_after(&testbed, &log, second);
    fs::remove_file(good).unwrap();
    let r = testbed.resume("1");
    assert_eq!(r.code, 1, "{}{}", r.out, r.err);
    let log = events(&testbed, "1");
    let mut results = log.iter().filter(|e| e.kind == "check.finished" && e.data["name"] == first);
    assert_eq!(results.next().unwrap().data["passed"], true);
    assert_eq!(results.next().unwrap().data["passed"], false);
    assert_eq!(log.last().unwrap().data["checked"], "failed");
}

#[test]
fn task_and_chat_describe_the_actual_grants_checks_and_folder() {
    let (url, seen) = fake_provider(vec![answer("done", &[]); 2]);
    let testbed = testbed(&url);
    fs::write(
        testbed.dir.join("task.toml"),
        r#"
goal = "add a report"
workspace = "reports"
max_steps = 10
max_seconds = 20
checks = ["echo from file"]
"#,
    )
    .unwrap();
    for args in [
        &["run", "task.toml", "--allow", "file.*", "--check", "echo from flag"][..],
        &["chat", "1", "add another", "--allow", "file.*", "--check", "echo follow-up"],
    ] {
        let r = testbed.call(args);
        assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    }
    for n in 0..2 {
        let body = sent(&seen, n);
        let told = body["messages"][0]["content"].as_str().unwrap();
        assert!(told.contains("Allowed beforehand: file.*."), "{told}");
        assert!(told.contains(&format!("The folder is {}.", testbed.dir.join("reports").display())), "{told}");
        assert_eq!(told.contains("echo from flag"), n == 0);
        assert_eq!(told.contains("echo from file"), n == 0);
        assert_eq!(told.contains("echo follow-up"), n == 1);
    }
}

#[test]
fn resume_sends_and_logs_the_selected_profiles_instructions() {
    for engine in LOOPS {
        let (url, seen) = fake_provider(vec![interrupted(), interrupted(), answer("done", &[])]);
        let alt = format!("[models.alt]\nurl = \"{url}\"\nmodel = \"model-alt\"\n{PRICE}");
        let testbed = Testbed::apart("resume-profile").config(&[
            &on_model(engine, &url, PRICE),
            &alt,
            GRANTS,
            STORE,
            SNAPSHOT,
            TOOLS,
        ]);
        fs::create_dir(testbed.dir.join("profiles")).unwrap();
        fs::write(
            testbed.dir.join("profiles/other.toml"),
            "why = \"test\"\nmodel = \"alt\"\ninstructions = \"ALT_INSTRUCTION\"",
        )
        .unwrap();
        assert_eq!(testbed.call(&["start the job", "--check", "echo saved", "--allow", "file.*"]).code, 1);
        let r = testbed.call(&["resume", "1", "--trust", "--profile", "other"]);
        assert_eq!(r.code, 1, "{}{}", r.out, r.err);
        let body = sent(&seen, 1);
        assert_eq!(body["model"], "model-alt");
        let told = body["messages"][0]["content"].as_str().unwrap();
        assert!(
            told.contains("ALT_INSTRUCTION") && told.contains("echo saved") && told.contains("file.*"),
            "{engine} {told}"
        );
        let log = events(&testbed, "1");
        assert_eq!(log.iter().rfind(|e| e.kind == "told").unwrap().data["instructions"], told);
        let r = testbed.call(&["resume", "1", "--profile", "plain"]);
        assert_eq!(r.code, 0, "{}{}", r.out, r.err);
        let body = sent(&seen, 2);
        assert_eq!(body["model"], "test-model");
        assert!(!body["messages"][0]["content"].as_str().unwrap().contains("ALT_INSTRUCTION"));
    }
}

fn write(path: &str, content: &str) -> (&'static str, serde_json::Value) {
    ("file_write", json!({"path":path, "content":content}))
}

fn run_word(testbed: &Testbed, number: &str, word: &str) {
    let runs = testbed.call(&["runs", "--all"]);
    let line = runs.out.lines().find(|line| line.split_whitespace().next() == Some(number)).unwrap();
    assert!(line.contains(word), "{line}");
}

#[test]
fn a_failed_or_cut_off_apply_is_only_a_plan() {
    let (url, _) = fake_provider(vec![answer("", &[read("a.txt"), write("a.txt", "after")]), answer("done", &[])]);
    let testbed = testbed(&url);
    let file = testbed.dir.join("a.txt");
    fs::write(&file, "before").unwrap();
    assert_eq!(testbed.call(&["--copy", "edit a file", "--allow", "file.*"]).code, 0);
    let original = fs::metadata(&file).unwrap().permissions();
    let mut ro = original.clone();
    ro.set_readonly(true);
    fs::set_permissions(&file, ro).unwrap();
    let r = testbed.call(&["apply", "1"]);
    fs::set_permissions(&file, original).unwrap();
    assert!(r.code == 2 && r.err.contains("read-only"), "{}", r.err);
    assert_eq!(fs::read(&file).unwrap(), b"before");
    run_word(&testbed, "2", "failed");
    let diff = testbed.call(&["diff", "2"]).out;
    assert!(diff.contains("plan") && diff.contains("failed") && !diff.contains("were taken back"), "{diff}");

    assert_eq!(testbed.call(&["apply", "1"]).code, 0);
    run_word(&testbed, "3", "applied");
    let log = events(&testbed, "3");
    stop_after(&testbed, &log, log.iter().find(|e| e.kind == "files.changed").unwrap());
    run_word(&testbed, "3", "cut off");
    let diff = testbed.call(&["diff", "3"]).out;
    assert!(diff.contains("plan") && diff.contains("cut off") && diff.contains("a.txt"), "{diff}");
    assert_eq!(testbed.call(&["undo", "3"]).code, 0);
    assert_eq!(fs::read(file).unwrap(), b"before");
}

fn comparison_lab(url: &str, head: &str, budget: &str) -> Testbed {
    let testbed = Testbed::apart("comparison-copy");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    fs::write(testbed.dir.join("profiles/other.toml"), "why = \"test\"\ninstructions = \"OTHER_PROFILE\"").unwrap();
    testbed.config(&[head, &on_model("loop.native", url, PRICE), GRANTS, STORE, SNAPSHOT, TOOLS, budget])
}

const INPUT: &str = "expected list.txt";

fn edit_input(head: &str, tries: &str) -> (Testbed, serde_json::Value) {
    let (url, _) = brain(|body| {
        if !body["messages"][0]["content"].as_str().unwrap().contains("OTHER_PROFILE") {
            let mut reply = answer("done", &[]);
            reply.2 = reply.2.replace("1000", "6000").replace("1100", "6100");
            return reply;
        }
        if turns(body) == 0 {
            return answer("", &[read(INPUT), write(INPUT, "edited")]);
        }
        answer("done", &[])
    });
    let testbed = comparison_lab(&url, head, "");
    fs::write(testbed.dir.join(INPUT), "first draft").unwrap();
    let r = testbed.call(&[
        "compare",
        "tidy the comments",
        "--profiles",
        "other",
        "--tries",
        tries,
        "--at-once",
        "1",
        "--check",
        r#"type ".\EXPECTED list.txt""#,
        "--allow",
        "file.*",
        "--usd",
        "0.10",
        "--json",
    ]);
    let comparison = serde_json::from_str(&r.out).unwrap_or_else(|e| panic!("{e} {}{}", r.out, r.err));
    (testbed, comparison)
}

#[test]
fn runs_and_apply_respect_the_judged_keep_failure() {
    let (testbed, comparison) = edit_input(r#"keep = ["./EXPECTED list.txt"]"#, "1");
    let t = &comparison["tries"][1];
    assert_eq!(t["how"], "failed", "{comparison}");
    assert!(t["why"].as_str().unwrap().contains(INPUT));
    let run = t["run"].as_str().unwrap();
    assert_eq!(testbed.events(run).last().unwrap().data["checked"], "passed");
    let r = testbed.call(&["apply", run]);
    assert!(r.code == 2 && r.err.contains(INPUT) && r.err.contains("keep"), "{}{}", r.out, r.err);
    assert_eq!(fs::read(testbed.dir.join(INPUT)).unwrap(), b"first draft");
    run_word(&testbed, "1", "checked");
    run_word(&testbed, "2", "failed");
}

#[test]
fn apply_checks_the_actual_plan_even_outside_a_comparison() {
    let (url, _) = fake_provider(vec![
        answer("", &[write("Fixtures/new.txt", "bad"), write("ok.txt", "ok")]),
        answer("done", &[]),
    ]);
    let testbed = comparison_lab(&url, r#"keep = ["fixtures"]"#, "");
    fs::create_dir(testbed.dir.join("Fixtures")).unwrap();
    assert_eq!(testbed.call(&["--copy", "add two files", "--allow", "file.*"]).code, 0);
    let r = testbed.call(&["apply", "1"]);
    assert!(r.code == 2 && r.err.contains("new.txt") && r.err.contains("keep"), "{}{}", r.out, r.err);
    assert!(!testbed.dir.join("ok.txt").exists());
    assert!(!testbed.dir.join("Fixtures/new.txt").exists());
}

#[test]
fn a_check_names_the_whole_quoted_path() {
    let (_, comparison) = edit_input("", "3");
    let changed: Vec<_> = comparison["tries"].as_array().unwrap().iter().filter(|t| t["profile"] == "other").collect();
    assert_eq!(changed.len(), 3);
    for t in changed {
        assert_eq!(t["how"], "passed");
        assert_eq!(t["changed"], json!([INPUT]));
        assert_eq!(t["touched"], json!([INPUT]), "{comparison}");
    }
    assert!(comparison["winner"].is_null() && comparison["because"].as_str().unwrap().contains(INPUT), "{comparison}");
}

#[test]
fn diff_and_apply_share_the_plan_for_the_whole_copy() {
    let (url, _) = fake_provider(vec![
        answer("", &[write("first.txt", "one")]),
        answer("first", &[]),
        answer("", &[write("next.txt", "two")]),
        answer("second", &[]),
    ]);
    let testbed = testbed(&url);
    assert_eq!(testbed.call(&["--copy", "make the first file", "--allow", "file.*"]).code, 0);
    assert_eq!(testbed.call(&["chat", "1", "add another file", "--allow", "file.*"]).code, 0);
    let log = events(&testbed, "1");
    let copy = harewire::copies::Copy::of_run(log.first()).unwrap();
    fs::write(copy.folder.join("harewire.toml"), "leave this out").unwrap();
    let diff = || testbed.call(&["diff", "1"]).out;
    let preview = diff();
    for word in ["first.txt", "+ one", "next.txt", "+ two", "not applied: harewire.toml"] {
        assert!(preview.contains(word), "missing {word}: {preview}");
    }

    let first = testbed.dir.join("first.txt");
    fs::write(&first, "editor").unwrap();
    let conflict = diff();
    assert!(
        conflict.contains("conflict") && conflict.contains("first.txt") && conflict.contains("next.txt"),
        "{conflict}"
    );
    assert_eq!(testbed.call(&["apply", "1"]).code, 2);
    assert!(!testbed.dir.join("next.txt").exists());
    fs::remove_file(&first).unwrap();
    let r = testbed.call(&["apply", "1"]);
    assert!(r.code == 0 && r.out.contains("Applied 2 files"), "{}{}", r.out, r.err);
    assert_eq!(fs::read(first).unwrap(), b"one");
    assert_eq!(fs::read(testbed.dir.join("next.txt")).unwrap(), b"two");
    assert!(!diff().contains("+ one"));
}

#[test]
fn continued_practice_replays_and_reports_each_original_request() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let testbed = testbed(&url);
    assert_eq!(testbed.call(&["original job", "--check", "echo first"]).code, 0);
    assert_eq!(testbed.call(&["start a conversation"]).code, 0);
    assert_eq!(testbed.call(&["chat", "2", "second job", "--check", "echo second"]).code, 0);
    testbed.call(&["practice", "1", "2", "--usd", "0", "--tries", "1", "--at-once", "1"]);
    assert_eq!(testbed.call(&["chat", "2", "brand new task"]).code, 0);
    let before = seen.lock().unwrap().len();
    let r = testbed.call(&["practice", "--go-on", "1", "--usd", "0.10"]);
    assert!(r.code != 2, "{}{}", r.out, r.err);
    let seen = seen.lock().unwrap();
    let prompts: Vec<_> = seen[before..]
        .iter()
        .map(|b| b["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap())
        .collect();
    assert!(
        prompts.contains(&"original job") && prompts.contains(&"second job") && !prompts.contains(&"brand new task"),
        "{prompts:?}"
    );
    assert!(r.out.contains("right before"), "{}{}", r.out, r.err);
    let comparisons: Vec<_> =
        testbed.events("project").into_iter().filter(|e| e.kind == "comparison.started").collect();
    assert_eq!(comparisons[1].data["goal"], "second job");
    assert_eq!(comparisons[1].data["checks"], json!(["echo second"]));
}

#[test]
fn extending_a_comparison_adds_the_tokens_for_the_extra_tries() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let testbed = comparison_lab(&url, "", "[budget]\ntokens = 1300\nsteps = 5\nminutes = 2");
    let ran = testbed.call(&[
        "compare",
        "test a job",
        "--profiles",
        "other",
        "--tries",
        "1",
        "--at-once",
        "1",
        "--usd",
        "0.10",
        "--check",
        "exit /b 0",
    ]);
    assert_eq!(seen.lock().unwrap().len(), 2, "{}{}", ran.out, ran.err);
    let more = testbed.call(&["compare", "1", "--go-on", "--tries", "3"]);
    assert_eq!(seen.lock().unwrap().len(), 6, "{}{}", more.out, more.err);
    let show = testbed.call(&["compare", "1", "--json"]);
    let comparison: serde_json::Value = serde_json::from_str(&show.out).unwrap();
    assert_eq!(comparison["total"]["tokens"], 7800);
    assert_eq!(comparison["total"]["steps"], 30);
    assert_eq!(comparison["total"]["seconds"], 720);
    assert_eq!(comparison["total"]["usd"], 0.10);
    assert!(comparison["needs"].is_null());
}

#[test]
fn unattended_paid_comparison_and_practice_need_a_dollar_limit_even_with_trust() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let testbed = comparison_lab(&url, "", "[budget]\nusd = 0.5");
    assert_eq!(testbed.call(&["start a job", "--check", "exit /b 0"]).code, 0);
    for args in [
        &["compare", "test a job", "--profiles", "other", "--tries", "1", "--trust"][..],
        &["practice", "last", "--tries", "1", "--trust"],
    ] {
        let r = testbed.call(args);
        assert!(r.code == 2 && r.err.contains("--usd"), "{}{}", r.out, r.err);
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(testbed.copies(), 0);
    }
    assert!(!testbed.events("project").iter().any(|e| e.kind == "comparison.started" || e.kind == "practice.started"));
}

const FREE: &str = "price = { input = 0, output = 0 }";

#[test]
fn unattended_work_can_start_for_zero_price_or_without_a_model() {
    let (url, seen) = brain(|_| answer("done", &[]));
    for config in [on_model("loop.native", &url, FREE), scripted("{say = \"done\"}")] {
        let testbed = Testbed::apart("free").config(&[&config, GRANTS, STORE, SNAPSHOT, TOOLS]);
        fs::create_dir(testbed.dir.join("profiles")).unwrap();
        fs::write(testbed.dir.join("profiles/other.toml"), "why = \"test\"\ninstructions = \"test\"").unwrap();
        assert_eq!(testbed.call(&["start a job", "--check", "exit /b 0"]).code, 0);
        let r = testbed.call(&["compare", "test a job", "--profiles", "other", "--tries", "1", "--check", "exit /b 0"]);
        assert!(r.code != 2 && r.out.contains("1 of 1"), "{}{}", r.out, r.err);
        let r = testbed.call(&["practice", "1", "--tries", "1"]);
        assert!(r.code != 2 && r.out.contains("1 of 1"), "{}{}", r.out, r.err);
    }
    assert!(seen.lock().unwrap().len() >= 4);
}

#[test]
fn a_free_default_does_not_authorize_a_paid_alternative() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let other =
        format!("[models.other]\nurl = \"{url}\"\nmodel = \"another\"\nprice = {{input = 0, cached = 1, output = 0}}");
    let testbed =
        Testbed::apart("mixed").config(&[&on_model("loop.native", &url, FREE), &other, GRANTS, STORE, SNAPSHOT, TOOLS]);
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    fs::write(testbed.dir.join("profiles/other.toml"), "why = \"test\"\nmodel = \"other\"").unwrap();
    assert_eq!(testbed.call(&["start a job", "--check", "exit /b 0"]).code, 0);
    for args in [
        &["practice", "last", "--tries", "1"][..],
        &["compare", "test a job", "--profiles", "other", "--tries", "1", "--trust"],
    ] {
        let r = testbed.call(args);
        assert!(r.code == 2 && r.err.contains("--usd"), "{}{}", r.out, r.err);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
