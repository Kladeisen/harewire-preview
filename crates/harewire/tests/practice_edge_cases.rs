//! Faults in practice that somebody else than its author proved. Each test is named after what should hold.

mod common;
#[path = "common/console.rs"]
mod console;
use common::*;
use serde_json::{Value, json};
use std::{fs, sync::Arc, sync::atomic::*, thread, time::Duration};

const TOOLS: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"shell\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const FILES: &str = "allow = [\"file.*\"]";
const CHECK: &str = "findstr right answer.txt";
const JOB: &str = "decide the claims please";

/// Exercise the proposed budget or an unknown price with a person there to agree.
fn confirmed_practice(testbed: &Testbed) -> Ran {
    let mut c = console::Console::open(testbed, &["practice", "1"]);
    c.patience = Duration::from_secs(90);
    let err = c.sees("leave it");
    c.prompt();
    c.keys("y");
    let out = c.sees("Time and money above are for one try.");
    Ran { code: c.ends() as i32, out, err }
}

// ---- the model that plays everybody, as in practice.rs ----------------------------------------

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
fn turn(body: &Value) -> usize {
    let all = messages(body);
    let from = all.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
    all[from..].iter().filter(|m| m["role"] == "assistant").count()
}
fn notes(name: &str, text: &str) -> String {
    format!("---\nname: {name}\ndescription: Use when claims are to be decided.\n---\n{text}\n")
}
/// Right with notes that say GOOD, wrong without.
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
/// Only the combined notes help.
fn usual(body: &Value) -> Reply {
    match view(body) {
        None => worker(body),
        Some("both") => improver(body, &notes("claims", "GOOD: read the rules first.")),
        Some(which) => improver(body, &notes(which, "Work with care.")),
    }
}
/// Right or wrong at once, without any notes.
fn simply(body: &Value, right: bool) -> Reply {
    match turn(body) {
        0 => answer("", &[read("answer.txt"), write("answer.txt", if right { "right" } else { "wrong" })]),
        _ => answer("done", &[]),
    }
}

/// Both, or the one that `HAREWIRE_LOOP` names: a test stops at the first that fails.
fn loops() -> Vec<&'static str> {
    let only = std::env::var("HAREWIRE_LOOP").ok();
    LOOPS.into_iter().filter(|l| only.as_ref().is_none_or(|o| o == l)).collect()
}

fn testbed(the_loop: &str, url: &str, head: &str, more: &str) -> Testbed {
    raw(&[head, &on_model(the_loop, url, &format!("{PRICE}\n{more}")), ASK, STORE, SNAPSHOT, TOOLS])
}
fn raw(parts: &[&str]) -> Testbed {
    let testbed = Testbed::apart("train");
    fs::create_dir(testbed.dir.join("rules")).unwrap();
    fs::write(
        testbed.dir.join("rules/hotel.md"),
        "The limit is 1900 a night in Oslo. A claim is sent within 60 days.\r\n",
    )
    .unwrap();
    testbed.config(parts)
}
/// The person changes harewire.toml and agrees to that.
fn edit(testbed: &Testbed, change: impl Fn(&str) -> String) {
    let file = testbed.dir.join("harewire.toml");
    fs::write(&file, change(&fs::read_to_string(&file).unwrap())).unwrap();
    let project = harewire::project::Project::load(&file).unwrap();
    harewire::trust::remember(Some(&testbed.home()), &project).unwrap();
}
fn fail(testbed: &Testbed) {
    let ran = testbed.call(&[JOB, "--check", CHECK]);
    assert_eq!(ran.code, 1, "{}{}", ran.out, ran.err);
}
fn data(ran: &Ran) -> Value {
    serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err))
}
fn row<'a>(data: &'a Value, name: &str) -> &'a Value {
    data["rows"].as_array().unwrap().iter().find(|r| r["name"] == name).unwrap_or(&Value::Null)
}
fn count(testbed: &Testbed, kind: &str) -> usize {
    testbed.events("project").iter().filter(|e| e.kind == kind).count()
}
/// Start this and kill it as soon as `kind` was written down `n` times.
fn killed_at(testbed: &Testbed, args: &[&str], kind: &str, n: usize) {
    let mut child =
        testbed.command(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    wait_for(kind, || (count(testbed, kind) >= n).then_some(()));
    let tree = descendants(child.id());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_all_gone(&tree);
}
/// The amount in "This should be enough: … --usd 0.12 (…".
fn advised(text: &str) -> String {
    text.split("--usd ").nth(1).unwrap_or_else(|| panic!("no amount: {text}")).split([' ', '"']).next().unwrap().into()
}

// ---- the flow of a person ----------------------------------------------------------------------

/// User guide, "When it keeps getting a job wrong": the job with `--allow "file.*" --check "…"`, then `harewire
/// practice last`. In a project as `harewire init` makes it: only reading is allowed there.
#[test]
fn the_two_commands_in_the_user_guide_practise_the_job_as_it_was() {
    for l in loops() {
        let (url, _) = brain(usual);
        let testbed = testbed(l, &url, "allow = [\"file.read\", \"file.list\", \"file.search\"]", "");
        let ran = testbed.call(&[JOB, "--allow", "file.*", "--check", CHECK]);
        assert_eq!(ran.code, 1, "{l}: {}{}", ran.out, ran.err);
        let ran = testbed.call(&["practice", "last", "--usd", "2"]);
        // With the same --allow said again it works, so that is all that is missing.
        let told = testbed.call(&["practice", "last", "--usd", "2", "--allow", "file.*"]);
        assert!(told.out.contains("both           3 of 3"), "{l}: {}{}", told.out, told.err);
        assert!(ran.out.contains("both           3 of 3"), "{l}: {}{}", ran.out, ran.err);
    }
}

#[test]
fn practising_a_run_that_was_right_does_not_say_that_it_failed() {
    let (url, _) = brain(|body| simply(body, true));
    let testbed = testbed("loop.native", &url, FILES, "");
    assert_eq!(testbed.call(&[JOB, "--check", CHECK]).code, 0);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    assert!(!ran.out.contains("That it failed before"), "{}{}", ran.err, ran.out);
}

#[test]
fn a_run_cut_off_in_its_first_call_does_not_make_the_price_unknown() {
    let first = AtomicU32::new(0);
    let (url, seen) = brain(move |body| match first.fetch_add(1, Ordering::SeqCst) {
        0 => (200, "text/event-stream", "{HANG}".into()),
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    let mut child = testbed.command(&[JOB, "--check", CHECK]).spawn().unwrap();
    wait_for("the first call", || (!seen.lock().unwrap().is_empty()).then_some(()));
    thread::sleep(Duration::from_millis(300));
    child.kill().unwrap();
    child.wait().unwrap();
    let ran = confirmed_practice(&testbed);
    assert!(
        ran.err.contains("All of it: at most $") && !ran.err.contains("What this model costs is not known"),
        "{}{}",
        ran.err,
        ran.out
    );
}

// ---- tries that did not count ------------------------------------------------------------------

/// The provider is away for one try of the notes that work.
#[test]
fn a_provider_that_is_away_does_not_turn_good_notes_into_nothing_was_better() {
    for l in loops() {
        let away = Arc::new(AtomicBool::new(true));
        let gone = away.clone();
        let (url, _) = brain(move |body| {
            // The last try of the combined notes, all its retries too.
            let there = view(body).is_none() && turn(body) == 1 && heard(body).contains("GOOD");
            if there && gone.load(Ordering::SeqCst) {
                return (503, "text/plain", "away".into());
            }
            usual(body)
        });
        let testbed = testbed(l, &url, FILES, "");
        fail(&testbed);
        let ran = testbed.call(&["practice", "1", "--usd", "2"]);
        away.store(false, Ordering::SeqCst);
        let again = testbed.call(&["practice", "--go-on", "1", "--json"]);
        assert!(
            again.code == 0 && data(&again)["kept"]["skill"] == "claims",
            "{l}: first: {}{}\nthen: {}{}",
            ran.err,
            ran.out,
            again.out,
            again.err
        );
    }
}

/// Many models refuse `reasoning_effort`. That setting is then no choice for writing the notes.
#[test]
fn a_setting_that_the_provider_refuses_does_not_write_the_notes() {
    for l in loops() {
        let (url, _) = brain(|body| match body["reasoning_effort"].is_string() {
            true => (
                400,
                "application/json",
                json!({"error": {"message": "Unknown parameter: reasoning_effort"}}).to_string(),
            ),
            false => usual(body),
        });
        let testbed = testbed(l, &url, FILES, "");
        fail(&testbed);
        let ran = testbed.call(&["practice", "1", "--usd", "2"]);
        let again = testbed.call(&["practice", "--go-on", "1"]);
        assert!(
            again.out.contains("Kept as a draft") || ran.out.contains("Kept as a draft"),
            "{l}: first: {}{}\nthen: {}{}",
            ran.err,
            ran.out,
            again.err,
            again.out
        );
    }
}

// ---- money --------------------------------------------------------------------------------------

/// Nine tries cost 9 x $0.00168. What is left lets each improver make its first call and no more.
#[test]
fn an_improver_that_the_money_cut_off_is_asked_again_when_there_is_more() {
    for l in loops() {
        let (url, _) = brain(usual);
        let testbed = testbed(l, &url, FILES, "");
        fail(&testbed);
        let ran = testbed.call(&["practice", "1", "--usd", "0.016", "--json"]);
        let end = data(&ran);
        assert_eq!(end["end"], "money", "{l}: {end:#}{}", ran.err);
        let ran = testbed.call(&["practice", "--go-on", "1", "--usd", "2", "--json"]);
        assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
    }
}

#[test]
fn the_amount_that_should_be_enough_is_enough_after_a_kill_in_the_first_calls() {
    let hang = Arc::new(AtomicBool::new(false));
    let stuck = hang.clone();
    let (url, seen) = brain(move |body| match stuck.load(Ordering::SeqCst) {
        true => (200, "text/event-stream", "{HANG}".into()),
        false => usual(body),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let before = seen.lock().unwrap().len();
    hang.store(true, Ordering::SeqCst);
    let mut child =
        testbed.command(&["practice", "1", "--usd", "0.005"]).stderr(std::process::Stdio::null()).spawn().unwrap();
    wait_for("three tries at work", || (seen.lock().unwrap().len() >= before + 3).then_some(()));
    thread::sleep(Duration::from_millis(300));
    child.kill().unwrap();
    child.wait().unwrap();
    hang.store(false, Ordering::SeqCst);
    let ran = testbed.call(&["practice", "--go-on", "1", "--json"]);
    let text = data(&ran)["text"].to_string();
    let enough = advised(&text);
    let ran = testbed.call(&["practice", "--go-on", "1", "--usd", &enough]);
    assert_eq!(ran.code, 0, "it said: {text}\nand ${enough} came to: {}{}", ran.out, ran.err);
}

#[test]
fn all_of_it_costs_at_most_one_call_more_than_the_person_said() {
    for l in loops() {
        let (url, _) = brain(usual);
        let mut over = vec![];
        for (at_once, usd) in [("3", 0.0026), ("9", 0.008)] {
            let testbed = testbed(l, &url, FILES, "");
            fail(&testbed);
            let end =
                data(&testbed.call(&["practice", "1", "--usd", &usd.to_string(), "--at-once", at_once, "--json"]));
            let spent = end["usd"].as_f64().unwrap();
            // One call costs $0.00084 here.
            if spent > usd + 0.00084 + 1e-9 {
                let calls = (spent - usd) / 0.00084;
                over.push(format!(
                    "{at_once} at once: at most ${usd}, and it spent ${spent:.5}, {calls:.1} calls more"
                ));
            }
        }
        assert!(over.is_empty(), "{l}: {over:#?}");
    }
}

/// Another model of the config is tried as a setting. It costs 100 times as much, and the estimate does not know that.
#[test]
fn the_limit_it_sets_itself_is_enough_also_with_a_dearer_model_in_the_config() {
    let (url, _) = brain(usual);
    let dear =
        format!("[models.dear]\nurl = \"{url}\"\nmodel = \"dear-model\"\nprice = {{ input = 100.0, output = 200.0 }}");
    let testbed = testbed("loop.native", &url, FILES, &dear);
    fail(&testbed);
    let ran = confirmed_practice(&testbed);
    let said = ran.err.lines().find(|l| l.contains("I expect about")).unwrap_or_else(|| panic!("{}", ran.err));
    assert!(!ran.out.contains("The money ended"), "it said:{said}\nand then: {}", ran.out);
}

/// "Notes could teach the cheaper setup. That costs about … more …: harewire practice --go-on 1 --teach"
#[test]
fn the_advice_to_teach_comes_with_the_money_it_needs() {
    let (url, _) = brain(|body| match (view(body), body["thinking"]["type"] == "enabled", turn(body)) {
        // Thinking helps, and takes longer.
        (None, true, 0 | 1) => answer("", &[("file_read", json!({"path": "rules/hotel.md"}))]),
        (None, true, 2) => answer("", &[read("answer.txt"), write("answer.txt", "right")]),
        (None, true, _) => answer("done", &[]),
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, FILES, "extra = { thinking = { type = \"disabled\" } }");
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "0.02"]);
    assert!(ran.out.contains("harewire practice --go-on 1 --teach"), "{}{}", ran.err, ran.out);
    if ran.out.contains("--teach --usd") {
        return;
    }
    let on = testbed.call(&["practice", "--go-on", "1", "--teach"]);
    assert!(!on.out.contains("The money ended"), "it said: {}\nand doing that: {}", ran.out, on.out);
}

#[test]
fn an_improver_without_a_price_is_refused_before_anything_is_spent() {
    // It looks around before it writes, as they do.
    let (url, _) = brain(|body| match (view(body), turn(body)) {
        (None, _) => worker(body),
        (_, 0) => answer("", &[("file_list", json!({}))]),
        (_, 1) => answer("", &[write("skill/SKILL.md", &notes("claims", "GOOD"))]),
        _ => answer("Done.\nIDEA: x", &[]),
    });
    let bare = format!("[models.bare]\nurl = \"{url}\"\nmodel = \"bare-model\"");
    let testbed = testbed("loop.native", &url, FILES, &bare);
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "2", "--improver", "bare"]);
    assert!(count(&testbed, "comparison.try") == 0 || ran.out.contains("Kept as a draft"), "{}{}", ran.err, ran.out);
}

/// Every try here uses up the tokens of one request, as a job that is too long does.
#[test]
fn when_tokens_end_it_does_not_say_money_and_what_it_advises_works() {
    let (url, _) = brain(usual);
    let model = on_model("loop.native", &url, PRICE);
    let testbed = raw(&[FILES, &model, ASK, STORE, SNAPSHOT, TOOLS, "[budget]\ntokens = 2000\n"]);
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    if !ran.out.contains("The money ended") {
        return;
    }
    let enough = advised(&ran.out);
    let then = testbed.call(&["practice", "--go-on", "1", "--usd", &enough]);
    let more = testbed.call(&["practice", "--go-on", "1", "--usd", "50"]);
    panic!("{}\n--usd {enough}: {}{}\n--usd 50: {}{}", ran.out, then.out, then.err, more.out, more.err);
}

#[test]
fn a_cost_nobody_knows_is_not_shown_as_nothing() {
    let (url, _) = brain(usual);
    let testbed = raw(&[FILES, &on_model("loop.native", &url, ""), ASK, STORE, SNAPSHOT, TOOLS]);
    fail(&testbed);
    let ran = confirmed_practice(&testbed);
    let evidence = fs::read_to_string(testbed.dir.join("skills/claims.evidence.md")).unwrap();
    let line = |text: &str| text.lines().find(|l| l.contains("Practice cost")).unwrap().to_string();
    assert!(!ran.out.contains("Practice cost $0"), "{}\nevidence: {}", ran.out, line(&evidence));
}

#[test]
fn without_a_price_it_does_not_say_which_setting_costs_less() {
    let (url, _) = brain(|body| simply(body, body["thinking"]["type"] == "enabled"));
    let model = on_model("loop.native", &url, "extra = { thinking = { type = \"disabled\" } }");
    let testbed = raw(&[FILES, &model, ASK, STORE, SNAPSHOT, TOOLS]);
    fail(&testbed);
    let ran = confirmed_practice(&testbed);
    assert!(ran.out.contains("A setting is enough"), "{}{}", ran.err, ran.out);
    assert!(!ran.out.contains("costs no less"), "{}", ran.out);
}

// ---- going on ----------------------------------------------------------------------------------

/// The person raises `max_output` between the kill and going on.
#[test]
fn after_a_change_in_the_config_there_is_a_way_on() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    killed_at(&testbed, &["practice", "1", "--usd", "2"], "comparison.try", 2);
    edit(&testbed, |text| text.replace("max_output = 1000", "max_output = 2000"));
    let on = testbed.call(&["practice", "--go-on", "1"]);
    let new = testbed.call(&["practice", "1", "--usd", "2"]);
    assert!(on.code == 0 || new.code == 0, "go on: {}\nstart again: {}", on.err, new.err);
}

/// `work` alone helps, and the money ends in the tries of the combined notes.
fn one_helps(body: &Value) -> Reply {
    match view(body) {
        None => worker(body),
        Some("work") => improver(body, &notes("claims", "GOOD")),
        Some("field") => improver(body, &notes("other", "Work with care.")),
        Some(_) if turn(body) == 0 => answer("", &[write("skill/SKILL.md", &notes("third", "Work with much care."))]),
        Some(_) => answer("IDEA: the third idea", &[]),
    }
}

/// It says two things at that point: switch the draft on, and go on with more money.
#[test]
fn both_things_it_advises_when_the_money_ends_can_be_done() {
    let (url, _) = brain(one_helps);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "0.036"]);
    for said in ["harewire skills on claims", "harewire practice --go-on 1 --usd"] {
        assert!(ran.out.contains(said), "{said}: {}{}", ran.err, ran.out);
    }
    assert_eq!(testbed.call(&["skills", "on", "claims", "--trust"]).code, 0);
    let on = testbed.call(&["practice", "--go-on", "1", "--usd", &advised(&ran.out)]);
    let list = testbed.call(&["practice"]);
    let new = testbed.call(&["practice", "1", "--usd", "2"]);
    assert_eq!(on.code, 0, "go on: {}\nthe list now: {}\nstart again: {}", on.err, list.out, new.err);
}

#[test]
fn the_evidence_is_about_all_of_the_practice_also_after_going_on() {
    let (url, _) = brain(one_helps);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "0.036"]);
    assert!(ran.out.contains("Kept as a draft: skills/claims"), "{}{}", ran.err, ran.out);
    let ran = testbed.call(&["practice", "--go-on", "1", "--usd", "2"]);
    assert!(ran.out.contains("both           0 of 3"), "{}{}", ran.err, ran.out);
    let evidence = fs::read_to_string(testbed.dir.join("skills/claims.evidence.md")).unwrap();
    assert!(evidence.contains("both           0 of 3"), "on the screen: {}\nin the evidence: {evidence}", ran.out);
}

#[test]
fn an_idea_that_was_never_tried_is_no_lesson() {
    let (url, _) = brain(one_helps);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let end = data(&testbed.call(&["practice", "1", "--usd", "0.0187", "--at-once", "1", "--json"]));
    assert_eq!(end["end"], "money", "{end:#}");
    let ran = testbed.call(&["practice", "--go-on", "1", "--usd", "2"]);
    assert_eq!(ran.code, 0, "{}{}", ran.err, ran.out);
    testbed.call(&["practice", "1", "--usd", "2"]);
    let copies = fs::read_dir(testbed.home().join("copies")).unwrap().flatten();
    let lessons =
        copies.filter_map(|d| fs::read_to_string(d.path().join("p/earlier/lessons.txt")).ok()).next().unwrap();
    assert!(!lessons.contains("0 of 0 right"), "a later improver reads: {lessons}");
}

/// Between the settings and the notes somebody adds a check to harewire.toml.
#[test]
fn plain_and_the_notes_are_judged_by_the_same_checks() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    killed_at(&testbed, &["practice", "1", "--usd", "2"], "comparison.finished", 1);
    edit(&testbed, |text| format!("checks = [\"findstr more answer.txt\"]\n{text}"));
    let ran = testbed.call(&["practice", "--go-on", "1"]);
    let events = testbed.events("project");
    let checks: Vec<_> = events.iter().filter(|e| e.kind == "comparison.started").map(|e| &e.data["checks"]).collect();
    assert!(checks.iter().all(|c| *c == checks[0]), "{checks:?} {}", ran.out);
}

#[test]
fn what_going_on_cannot_change_is_said_and_not_ignored() {
    let (url, _) = brain(usual);
    let mut ignored = vec![];
    for more in
        [&["--tries", "5"][..], &["--scripts"], &["--check", "findstr more answer.txt"], &["--allow", "shell = dir"]]
    {
        let testbed = testbed("loop.native", &url, FILES, "");
        fail(&testbed);
        killed_at(&testbed, &["practice", "1", "--usd", "2"], "comparison.try", 1);
        let ran = testbed.call(&[&["practice", "--go-on", "1", "--json"], more].concat());
        let started = testbed.events("project").into_iter().rfind(|e| e.kind == "comparison.started").unwrap().data;
        let used = ran.code != 2
            && (row(&data(&ran), "both")["wanted"] == 5
                || started["checks"].as_array().unwrap().len() > 1
                || started["allow"].to_string().contains("shell"));
        if ran.code != 2 && !used && !ran.err.contains(more[0]) {
            ignored.push(more[0]);
        }
    }
    assert!(ignored.is_empty(), "taken without a word, and without effect: {ignored:?}");
}

#[test]
fn forget_never_starts_a_practice() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "2", "--forget"]);
    assert_eq!(count(&testbed, "practice.started"), 0, "{}{}", ran.err, ran.out);
}

// ---- what is kept ------------------------------------------------------------------------------

fn with_big(url: &str) -> String {
    format!("[models.big]\nurl = \"{url}\"\nmodel = \"big-model\"\n{PRICE}")
}

/// The run was made with `--model big`. Thinking more helps that model, and only that one.
#[test]
fn a_setting_that_is_kept_is_the_one_that_was_tried() {
    let (url, _) = brain(|body| simply(body, body["model"] == "big-model" && body["reasoning_effort"] == "high"));
    let testbed = testbed("loop.native", &url, FILES, &with_big(&url));
    assert_eq!(testbed.call(&[JOB, "--check", CHECK, "--model", "big"]).code, 1);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    assert!(ran.out.contains("harewire --profile think-more"), "{}{}", ran.err, ran.out);
    let profile = fs::read_to_string(testbed.dir.join("profiles/think-more.toml")).unwrap();
    let again = testbed.call(&[JOB, "--check", CHECK, "--profile", "think-more"]);
    assert_eq!(again.code, 0, "{}\nprofiles/think-more.toml:\n{profile}\n{}", ran.out, again.err);
}

#[test]
fn a_run_with_a_profile_and_another_model_is_practised_with_that_model() {
    let (url, seen) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, &with_big(&url));
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    fs::write(
        testbed.dir.join("profiles/careful.toml"),
        "why = \"with care\"\nmodel = \"m\"\ninstructions = \"Take care.\"\n",
    )
    .unwrap();
    assert_eq!(testbed.call(&[JOB, "--check", CHECK, "--profile", "careful", "--model", "big"]).code, 1);
    let first = std::mem::take(&mut *seen.lock().unwrap());
    assert!(first.iter().all(|b| b["model"] == "big-model"));
    testbed.call(&["practice", "1", "--usd", "2"]);
    let events = testbed.events("project");
    let plain = events.iter().filter(|e| e.kind == "comparison.try" && e.data["profile"] == "plain");
    let model = |run: &str| testbed.events(run).iter().find(|e| e.kind == "run.started").unwrap().data["model"].clone();
    let models: Vec<_> = plain.map(|e| model(e.data["run"].as_str().unwrap())).collect();
    assert!(
        models.iter().all(|m| m == "big-model"),
        "the run was made with big-model, plain in practice with {models:?}"
    );
}

/// A model can have a name that a profile cannot have.
#[test]
fn the_profile_it_names_can_be_used() {
    let (url, _) = brain(|body| simply(body, body["model"] == "big-model"));
    let testbed = testbed("loop.native", &url, FILES, &with_big(&url).replace("models.big", "models.\"big-4.1\""));
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    let profile = ran.out.split("harewire --profile ").nth(1).unwrap_or_else(|| panic!("{}{}", ran.err, ran.out));
    let again = testbed.call(&[JOB, "--check", CHECK, "--profile", profile.split(' ').next().unwrap()]);
    assert_eq!(again.code, 0, "{}\n{}", ran.out, again.err);
}

#[test]
fn practising_twice_does_not_pile_up_the_same_profile() {
    let (url, _) = brain(|body| simply(body, body["reasoning_effort"] == "high"));
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    testbed.call(&["practice", "1", "--usd", "2"]);
    testbed.call(&["practice", "1", "--usd", "2"]);
    let profiles: Vec<_> =
        testbed.files().into_iter().filter(|(n, _)| n.ends_with(".toml") && n.starts_with("profiles/")).collect();
    let text: Vec<_> = profiles.iter().map(|(n, b)| format!("{n}:\n{}", String::from_utf8_lossy(b))).collect();
    assert_eq!(profiles.len(), 1, "{}", text.join("\n"));
}

/// User guide: `harewire skills off claims    # as it was before`
#[test]
fn off_is_as_it_was_before_also_when_a_skill_was_replaced() {
    let (url, _) = brain(|body| match view(body) {
        None => worker(body),
        Some(_) => improver(body, &notes("claims", "GOOD: the new way.")),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    fs::create_dir_all(testbed.dir.join("skills/claims")).unwrap();
    fs::write(testbed.dir.join("skills/claims/SKILL.md"), notes("claims", "the old way")).unwrap();
    assert_eq!(testbed.call(&["skills", "on", "claims", "--trust"]).code, 0);
    fail(&testbed);
    testbed.call(&["practice", "1", "--usd", "2"]);
    assert_eq!(testbed.call(&["skills", "on", "claims-2", "--trust"]).code, 0);
    let off = testbed.call(&["skills", "off", "claims-2"]);
    let list = testbed.call(&["skills"]).out;
    assert!(list.contains("claims  on"), "{}{}\n{list}", off.out, off.err);
}

/// The first improver hands back the skill that is in use, byte for byte. It is lucky, plain with the same bytes is not.
#[test]
fn a_copy_of_the_skill_in_use_is_no_new_skill() {
    let tries = AtomicU32::new(0);
    let old = notes("claims", "the old way");
    let copy = old.clone();
    let (url, _) = brain(move |body| match (view(body), turn(body)) {
        (None, 1) if body["reasoning_effort"].is_string() => {
            answer("", &[read("answer.txt"), write("answer.txt", "wrong")])
        }
        // Three from the job itself, three from plain, then those of the notes.
        (None, 1) => {
            let n = tries.fetch_add(1, Ordering::SeqCst);
            answer("", &[read("answer.txt"), write("answer.txt", if n < 6 { "wrong" } else { "right" })])
        }
        (None, _) => worker(body),
        (Some("work"), _) => improver(body, &copy),
        (Some(_), _) => answer("nothing would help", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    fs::create_dir_all(testbed.dir.join("skills/claims")).unwrap();
    fs::write(testbed.dir.join("skills/claims/SKILL.md"), old).unwrap();
    assert_eq!(testbed.call(&["skills", "on", "claims", "--trust"]).code, 0);
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    let same = fs::read(testbed.dir.join("skills/claims-2/SKILL.md")).ok()
        == fs::read(testbed.dir.join("skills/claims/SKILL.md")).ok();
    assert!(!same, "skills/claims-2 has the same bytes as skills/claims, which plain had too: {}{}", ran.err, ran.out);
}

/// The brief, 2.6: the evidence says which runs, how many passes, cost, date, model, digest.
#[test]
fn the_evidence_names_the_model_that_it_was_measured_with() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    testbed.call(&["practice", "1", "--usd", "2"]);
    let evidence = fs::read_to_string(testbed.dir.join("skills/claims.evidence.md")).unwrap();
    assert!(evidence.contains("test-model"), "{evidence}");
}

// ---- the choice, and what is said about it -----------------------------------------------------

/// The job was tried twice and got the same wrong answer, so the second run changed nothing. The notes put the right one in
/// answer.txt. The check names that file, and now it counts as a try that changed the check.
#[test]
fn a_job_that_failed_twice_the_same_way_can_be_practised() {
    for l in loops() {
        let (url, _) = brain(usual);
        let testbed = testbed(l, &url, FILES, "");
        fail(&testbed);
        fail(&testbed);
        let ran = testbed.call(&["practice", "last", "--usd", "2"]);
        assert!(ran.out.contains("both           3 of 3"), "{l}: {}{}", ran.err, ran.out);
        assert!(!ran.out.contains("Nothing was better than plain"), "{l}: {}", ran.out);
    }
}

/// Plain is right 1 of 3 times, a setting 3 of 3. That is not clear enough to stop, but it is not nothing.
#[test]
fn a_setting_that_was_right_every_time_is_not_denied() {
    let asked = AtomicU32::new(0);
    let (url, _) = brain(move |body| match (view(body), body["reasoning_effort"].as_str()) {
        (None, Some("high")) => simply(body, true),
        (None, None) if !has(body, "skill") && turn(body) == 0 => {
            // Three wrong ones are the job itself.
            simply(body, asked.fetch_add(1, Ordering::SeqCst) == 3)
        }
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    for said in ["think-more     3 of 3", "plain          1 of 3", "Kept as a draft"] {
        assert!(ran.out.contains(said), "{said}: {}{}", ran.err, ran.out);
    }
    assert!(!ran.out.contains("No setting was right every time"), "{}", ran.out);
}

/// The third improver hands over the notes of the first, byte for byte. They are right in 1 and then in 3 tries.
#[test]
fn the_same_notes_twice_are_counted_together() {
    let good = AtomicU32::new(0);
    let (url, _) = brain(move |body| match view(body) {
        None if has(body, "skill") && turn(body) == 1 && heard(body).contains("GOOD") => {
            let n = good.fetch_add(1, Ordering::SeqCst);
            answer("", &[read("answer.txt"), write("answer.txt", if n == 0 || n > 2 { "right" } else { "wrong" })])
        }
        None => worker(body),
        Some("field") => improver(body, &notes("other", "Work with care.")),
        Some(_) => improver(body, &notes("claims", "GOOD")),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let end = data(&testbed.call(&["practice", "1", "--usd", "2", "--json"]));
    let digest = |view: &str| {
        let all = end["proposals"].as_array().unwrap();
        all.iter().find(|p| p["view"] == view).unwrap()["digest"].clone()
    };
    assert_eq!(digest("work"), digest("both"));
    assert_eq!((&row(&end, "work")["passed"], &row(&end, "both")["passed"]), (&json!(1), &json!(3)), "{end:#}");
    let text = end["text"][0].as_str().unwrap();
    assert!(
        !text.contains("right in 3 of 3 tries"),
        "these bytes were right in 4 of 6 tries: {text}\n{:#}",
        end["table"]
    );
}

/// "If no idea made a difference, the luckiest of 3 would look this good in … of 100 practices."
#[test]
fn the_luck_it_names_is_the_luck_there_is() {
    use harewire::{compare::chance, practice};
    let t = |passed| practice::Tally { passed, counted: 3, wanted: 3, name: "x".into(), ..Default::default() };
    // All four are equally good and right with probability p. How often does the best of the three look so good?
    let ways = [1.0, 3.0, 3.0, 1.0];
    let once = |k: u32, p: f64| ways[k as usize] * p.powi(k as i32) * (1.0 - p).powi(3 - k as i32);
    let mut wrong = vec![];
    for (plain, best) in [(0, 3), (0, 2), (1, 3), (2, 3)] {
        let seen = chance((best, 3), (plain, 3));
        let real = |p: f64| -> f64 {
            let lucky =
                |b: u32| (0..=3).filter(|a| chance((*a, 3), (b, 3)) <= seen + 1e-9).map(|a| once(a, p)).sum::<f64>();
            (0..=3).map(|b| once(b, p) * (1.0 - (1.0 - lucky(b)).powi(3))).sum()
        };
        let most = (0..=1000).map(|i| real(i as f64 / 1000.0)).fold(0.0, f64::max);
        let said = practice::choose(&t(plain), &[t(best), t(0), t(0)]).odds;
        if (said - most).abs() > 0.02 {
            let (said, most) = (said * 100.0, most * 100.0);
            wrong.push(format!(
                "{best} of 3 against {plain} of 3: it says {said:.0} of 100, at the very most it is {most:.1}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// ---- which runs ---------------------------------------------------------------------------------

#[test]
fn a_try_of_an_earlier_practice_gets_an_answer_that_is_true() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    testbed.call(&["practice", "1", "--usd", "2"]);
    let events = testbed.events("project");
    let a_try = events.iter().find(|e| e.kind == "comparison.try" && e.data["profile"] == "think-more").unwrap();
    let ran = testbed.call(&["practice", a_try.data["run"].as_str().unwrap(), "--usd", "2"]);
    assert!(!ran.err.contains("there is no profile"), "{}", ran.err);
}

#[test]
fn without_snapshots_it_does_not_offer_what_cannot_be_done_or_says_what_is_missing() {
    let (url, _) = brain(usual);
    let testbed = raw(&[FILES, &on_model("loop.native", &url, PRICE), ASK, STORE, TOOLS]);
    let ran = testbed.call(&[JOB, "--check", CHECK]);
    let then = testbed.call(&["practice", "last"]);
    assert!(
        !ran.err.contains("harewire practice last") || then.code == 0 || then.err.contains("[snapshot]"),
        "first: {}\nthen: {}",
        ran.err,
        then.err
    );
}

/// The first request passed its check. The follow-up failed, and that is what is practised.
#[test]
fn the_improver_reads_about_the_request_that_is_practised() {
    use harewire_core::{contract::Event, proc::Cancel, run};
    let (url, _) = brain(|body| {
        let second = messages(body).iter().any(|m| m["role"] == "user" && text_of(m).contains("second pile"));
        match (view(body), turn(body)) {
            (None, 0) if second => answer("Now the SECOND-PILE.", &[read("answer.txt"), write("answer.txt", "wrong")]),
            (None, 0) => answer("Now the FIRST-PILE.", &[read("answer.txt"), write("answer.txt", "right")]),
            _ => usual(body),
        }
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    assert_eq!(testbed.call(&["decide the first pile", "--check", CHECK]).code, 0);
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let id = {
        let mut store = harewire::history::store(&project).unwrap();
        harewire::history::find_run(&mut *store, "1").unwrap()
    };
    let mut task = project.task("now decide the second pile").unwrap();
    task.checks = vec![harewire::project::check(CHECK)];
    let mut plugins = harewire::setup::build(&project).unwrap();
    let done = run::say(&mut plugins, &id, task, Cancel::default(), &mut |_: &Event| {}).unwrap();
    assert_eq!(done.checked, run::Checked::Failed);
    drop(plugins);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    let copies = fs::read_dir(testbed.home().join("copies")).unwrap().flatten();
    let first =
        copies.filter_map(|d| fs::read_to_string(d.path().join("p/practice/job-1/tries/first.txt")).ok()).next();
    let first = first.unwrap_or_else(|| panic!("{}{}", ran.err, ran.out));
    assert!(first.contains("SECOND-PILE"), "the goal is the second pile, and first.txt says:\n{first}");
}

/// In a fork, step 1 of the record is not step 1 of the whole story.
#[test]
fn from_step_in_a_fork_begins_where_the_improver_said() {
    let (url, _) = brain(|body| match (view(body), turn(body)) {
        (Some(_), _) => usual(body),
        (None, 0) if !has(body, "skill") => answer("", &[("file_read", json!({"path": "rules/hotel.md"}))]),
        (None, 1) if !has(body, "skill") => answer("", &[read("answer.txt"), write("answer.txt", "wrong")]),
        (None, 2) if !has(body, "skill") => answer("done", &[]),
        _ => worker(body),
    });
    let testbed = testbed("loop.native", &url, FILES, "");
    fail(&testbed);
    let ran = testbed.call(&["fork", "1", "--at", "8"]);
    assert_eq!(ran.code, 1, "{}", ran.err);
    let ran = testbed.call(&["practice", "2", "--usd", "2", "--from-step"]);
    let events = testbed.events("project");
    let from: Vec<_> =
        events.iter().filter(|e| e.kind == "comparison.started").map(|e| &e.data["from"]["step"]).collect();
    // The improvers say step 1 of the fork, which is step 8 of the whole.
    assert_eq!(from.get(1), Some(&&json!(8)), "{from:?} {}{}", ran.err, ran.out);
}
