//! What was tried against practice and held. The faults are in practice_edge_cases.rs.

mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, process::Stdio, sync::Arc, sync::atomic::*, thread, time::Duration};

const TOOLS: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"shell\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const FILES: &str = "allow = [\"file.*\"]";
const CHECK: &str = "findstr right answer.txt";
const JOB: &str = "decide the claims please";

fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}
fn text_of(message: &Value) -> String {
    message["content"].as_str().map_or_else(|| message["content"].to_string(), str::to_string)
}
fn messages(body: &Value) -> &Vec<Value> {
    body["messages"].as_array().unwrap()
}
fn has(body: &Value, tool: &str) -> bool {
    body["tools"].as_array().into_iter().flatten().any(|t| t["function"]["name"] == tool)
}
fn heard(body: &Value) -> String {
    messages(body).iter().rfind(|m| m["role"] == "tool").map(text_of).unwrap_or_default()
}
fn view(body: &Value) -> Option<&'static str> {
    let asked = messages(body).iter().find(|m| m["role"] == "user").map(text_of).unwrap_or_default();
    [("HOW the agent works", "work"), ("WHAT somebody experienced", "field"), ("Others have written notes", "both")]
        .iter()
        .find(|(words, _)| asked.contains(words))
        .map(|(_, view)| *view)
}
fn asked(body: &Value) -> usize {
    messages(body).iter().filter(|m| m["role"] == "user").count()
}
fn turn(body: &Value) -> usize {
    let all = messages(body);
    let from = all.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
    all[from..].iter().filter(|m| m["role"] == "assistant").count()
}
fn notes(name: &str, text: &str) -> String {
    format!("---\nname: {name}\ndescription: Use when claims are to be decided.\n---\n{text}\n")
}
fn worker(body: &Value) -> Reply {
    let skill = has(body, "skill");
    match turn(body) {
        0 if skill => {
            let all = body["tools"].as_array().unwrap();
            let about = all.iter().find(|t| t["function"]["name"] == "skill").unwrap()["function"]["description"]
                .as_str()
                .unwrap();
            let name =
                about.lines().rfind(|l| l.starts_with("- ")).unwrap()[2..].split(':').next().unwrap().to_string();
            answer("", &[("skill", json!({"name": name}))])
        }
        1 if skill && heard(body).contains("GOOD") => answer("", &[read("answer.txt"), write("answer.txt", "right")]),
        1 if skill => answer("", &[read("answer.txt"), write("answer.txt", "wrong")]),
        0 => answer("", &[read("answer.txt"), write("answer.txt", "wrong")]),
        _ => answer("done", &[]),
    }
}
fn improver(body: &Value, text: &str) -> Reply {
    match turn(body) {
        0 => answer("", &[write("skill/SKILL.md", text)]),
        _ => answer("Done.\nIDEA: decide in the order of the rules\nWRONG AT: job-1 step 1", &[]),
    }
}
fn usual(body: &Value) -> Reply {
    match view(body) {
        None => worker(body),
        Some("both") => improver(body, &notes("claims", "GOOD: read the rules first.")),
        Some(which) => improver(body, &notes(which, "Work with care.")),
    }
}
fn testbed(the_loop: &str, url: &str, head: &str, more: &str) -> Testbed {
    let testbed = Testbed::apart("train");
    fs::create_dir(testbed.dir.join("rules")).unwrap();
    fs::write(
        testbed.dir.join("rules/hotel.md"),
        "The limit is 1900 a night in Oslo. A claim is sent within 60 days.\r\n",
    )
    .unwrap();
    testbed.config(&[head, &on_model(the_loop, url, &format!("{PRICE}\n{more}")), ASK, STORE, SNAPSHOT, TOOLS])
}
fn fail(testbed: &Testbed) {
    let ran = testbed.call(&[JOB, "--check", CHECK]);
    assert_eq!(ran.code, 1, "{}{}", ran.out, ran.err);
}
fn data(ran: &Ran) -> Value {
    serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err))
}
fn count(testbed: &Testbed, kind: &str) -> usize {
    testbed.events("project").iter().filter(|e| e.kind == kind).count()
}
fn killed_when(testbed: &Testbed, args: &[&str], what: &str, now: impl Fn() -> bool) {
    let mut child = testbed.command(args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    wait_for(what, || now().then_some(()));
    let tree = descendants(child.id());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_all_gone(&tree);
}

/// Four times, also in --go-on and while an improver is sent back. The project's files change in between and the copies go.
#[test]
fn killed_again_and_again() {
    for l in LOOPS {
        let hang = Arc::new(AtomicBool::new(true));
        let stuck = hang.clone();
        let (url, seen) = brain(move |body| match (view(body), asked(body)) {
            (Some("work"), 1) => improver(body, &notes("work", "In Oslo the limit is 1900.")),
            (Some("work"), _) if stuck.load(Ordering::SeqCst) => (200, "text/event-stream", "{HANG}".into()),
            _ => usual(body),
        });
        let testbed = testbed(l, &url, FILES, "");
        fail(&testbed);
        killed_when(&testbed, &["practice", "1", "--usd", "2"], "a try", || count(&testbed, "comparison.try") >= 2);
        fs::write(testbed.dir.join("rules/hotel.md"), "Something else.\r\n").unwrap();
        assert_eq!(testbed.call(&["copies", "--remove", "all"]).code, 0, "{l}");
        killed_when(&testbed, &["practice", "--go-on"], "more tries", || count(&testbed, "comparison.try") >= 6);
        let back = || seen.lock().unwrap().iter().any(|b| view(b) == Some("work") && asked(b) > 1);
        killed_when(&testbed, &["practice", "--go-on"], "sent back", back);
        hang.store(false, Ordering::SeqCst);
        let comparisons = count(&testbed, "comparison.started");
        killed_when(&testbed, &["practice", "--go-on"], "the next comparison", || {
            count(&testbed, "comparison.started") > comparisons
        });
        let ran = testbed.call(&["practice", "--go-on", "--json"]);
        let end = data(&ran);
        assert_eq!((ran.code, &end["kept"]["skill"]), (0, &json!("claims")), "{l}: {end:#}{}", ran.err);
        let events = testbed.events("project");
        let tries = events.iter().filter(|e| e.kind == "comparison.try" && e.data["how"] != "cut_off").count();
        assert_eq!((tries, count(&testbed, "practice.proposed"), count(&testbed, "practice.kept")), (18, 3, 1), "{l}");
        assert!(testbed.call(&["skills"]).out.contains("claims  draft"), "{l}");
        // Every improver that was begun is paid for.
        let begun = count(&testbed, "practice.asked");
        assert!(begun > 3, "{l}: {begun}");
    }
}

#[test]
fn two_at_the_same_time() {
    let (url, _) = brain(usual);
    let one = testbed("loop.native", &url, FILES, "");
    fail(&one);
    fail(&one);
    killed_when(&one, &["practice", "1", "--usd", "2"], "a try", || count(&one, "comparison.try") >= 1);
    let runs: Vec<Ran> = thread::scope(|s| {
        let go = |_| s.spawn(|| one.call(&["practice", "--go-on", "1"]));
        let all: Vec<_> = (0..3).map(go).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let fine = runs.iter().filter(|r| r.code == 0).count();
    let busy = runs.iter().filter(|r| r.err.contains("running right now")).count();
    assert_eq!((fine, busy), (1, 2), "{:?}", runs.iter().map(|r| &r.err).collect::<Vec<_>>());
    assert_eq!((count(&one, "practice.kept"), count(&one, "practice.finished")), (1, 1));
    // Two different ones side by side.
    let other = testbed("loop.native", &url, FILES, "");
    fail(&other);
    // Otherwise the second run changes nothing: see a_job_that_failed_twice_the_same_way_can_be_practised.
    fs::remove_file(other.dir.join("answer.txt")).unwrap();
    fail(&other);
    let both: Vec<Ran> = thread::scope(|s| {
        let go = |n: &'static str| {
            let testbed = &other;
            s.spawn(move || testbed.call(&["practice", n, "--usd", "2", "--json"]))
        };
        let all: Vec<_> = ["1", "2"].into_iter().map(go).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let mut names: Vec<_> = both.iter().map(|r| data(r)["kept"]["skill"].to_string()).collect();
    names.sort();
    let all: Vec<_> = both.iter().map(|r| format!("{:#}\n{}", data(r), r.err)).collect();
    assert_eq!(names, ["\"claims\"", "\"claims\""], "{}", all.join("\n=====\n"));
    // Both wrote the same bytes, so one folder is right.
    let folders = fs::read_dir(other.dir.join("skills")).unwrap().flatten().filter(|e| e.path().is_dir()).count();
    assert_eq!(folders, 1);
}

/// The run was a fork, and its copy is gone.
#[test]
fn a_fork_whose_copy_was_removed_can_be_practised() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    assert_eq!(testbed.call(&["fork", "1"]).code, 1);
    assert_eq!(testbed.call(&["copies", "--remove", "all"]).code, 0);
    let ran = testbed.call(&["practice", "2", "--usd", "2"]);
    assert!(ran.out.contains("Kept as a draft"), "{}{}", ran.err, ran.out);
}

#[test]
fn runs_that_are_none_get_a_plain_answer_and_nothing_is_spent() {
    let (url, seen) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    assert_eq!(testbed.call(&["--copy", JOB, "--check", CHECK]).code, 1);
    assert_eq!(testbed.call(&["apply", "1"]).code, 0);
    let n = seen.lock().unwrap().len();
    let applied = testbed.call(&["practice", "2", "--usd", "2"]);
    assert!(applied.code == 2 && applied.err.contains("brought files in from a copy"), "{}", applied.err);
    let none = testbed.call(&["practice", "99", "--usd", "2"]);
    assert!(none.code == 2 && none.err.contains("`harewire sessions` lists them"), "{}", none.err);
    let none = testbed.call(&["practice", "--go-on", "7"]);
    assert!(none.code == 2 && none.err.contains("there is no practice 7"), "{}", none.err);
    assert_eq!(seen.lock().unwrap().len(), n);
    let twice = data(&testbed.call(&["practice", "1", "1", "--usd", "2", "--json"]));
    assert_eq!(twice["rows"][0]["wanted"], 3, "the same run twice is one job");
}

/// The profile of the run, or the model, is gone for a while.
#[test]
fn a_profile_or_a_model_that_is_gone_is_named_and_can_come_back() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    let profile = testbed.dir.join("profiles/careful.toml");
    fs::write(&profile, "why = \"with care\"\ninstructions = \"Take care.\"\n").unwrap();
    assert_eq!(testbed.call(&[JOB, "--check", CHECK, "--profile", "careful"]).code, 1);
    killed_when(&testbed, &["practice", "1", "--usd", "2"], "a try", || count(&testbed, "comparison.try") >= 1);
    let away = testbed.dir.join("careful.away");
    fs::rename(&profile, &away).unwrap();
    let ran = testbed.call(&["practice", "--go-on"]);
    assert!(ran.code == 2 && ran.err.contains("there is no profile `careful`"), "{}", ran.err);
    fs::rename(&away, &profile).unwrap();
    let ran = testbed.call(&["practice", "--go-on"]);
    assert!(ran.out.contains("Kept as a draft"), "{}{}", ran.err, ran.out);
}

/// One job always goes right, the other never without notes. A model that costs nothing.
#[test]
fn two_jobs_of_which_one_is_easy_and_a_price_of_zero() {
    let (url, _) = brain(|body| match (view(body), turn(body)) {
        (None, 0) if !has(body, "skill") && messages(body).iter().any(|m| text_of(m).contains("easy")) => {
            answer("", &[read("answer.txt"), write("answer.txt", "right")])
        }
        _ => usual(body),
    });
    let free = on_model("loop.native", &url, "price = { input = 0.0, output = 0.0 }");
    let testbed = Testbed::apart("train").config(&[FILES, &free, ASK, STORE, SNAPSHOT, TOOLS]);
    fail(&testbed);
    assert_eq!(testbed.call(&["an easy one", "--check", CHECK]).code, 0);
    let ran = testbed.call(&["practice", "1", "2", "--json"]);
    let end = data(&ran);
    assert_eq!(end["rows"][0]["passed"], 3, "{end:#}");
    assert_eq!(end["kept"]["skill"], "claims", "{end:#}{}", ran.err);
}

#[test]
fn after_edits_by_hand_the_skill_is_off_and_the_person_s_work_stays() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    testbed.call(&["practice", "1", "--usd", "2"]);
    assert_eq!(testbed.call(&["skills", "on", "claims", "--trust"]).code, 0);
    let file = testbed.dir.join("skills/claims/SKILL.md");
    fs::write(&file, notes("claims", "GOOD, and mine")).unwrap();
    assert!(testbed.call(&["skills"]).out.contains("changed since you said yes, so not used"));
    assert_eq!(testbed.call(&[JOB, "--check", CHECK]).code, 1);
    let gone = testbed.call(&["skills", "remove", "claims"]);
    assert!(gone.code == 2 && file.exists(), "{}", gone.err);
    thread::sleep(Duration::from_millis(10));
}
