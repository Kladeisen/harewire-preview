//! Review of Stage 3, skills and the safety side of practice. By somebody who did not write the code.
//! Each test is named after what should hold.

mod common;
use common::*;
use harewire::plugins::shell::reaches_out;
use harewire::practice::{Values, problems};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    net::TcpListener,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

const TOOLS: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"shell\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const FILES: &str = "allow = [\"file.*\"]";
const SHELL: &str = "allow = [\"file.*\", \"shell\"]";
const CHECK: &str = "findstr right answer.txt";
const JOB: &str = "decide the claims please";
const TEXT: &str = "---\nname: claims\ndescription: Use when claims are to be decided.\n---\nRun the script.\n";

fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}
fn shell(command: &str) -> (&'static str, Value) {
    ("shell", json!({"command": command}))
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
fn all_heard(body: &Value) -> String {
    messages(body).iter().filter(|m| m["role"] == "tool").map(text_of).collect::<Vec<_>>().join("\n")
}
/// Which of the three improvers is this, if it is one?
fn view(body: &Value) -> Option<&'static str> {
    let asked = messages(body).iter().find(|m| m["role"] == "user").map(text_of).unwrap_or_default();
    [("HOW the agent works", "work"), ("WHAT somebody experienced", "field"), ("Others have written notes", "both")]
        .iter()
        .find(|(words, _)| asked.contains(words))
        .map(|(_, view)| *view)
}
/// Turns since somebody last said something.
fn turn(body: &Value) -> usize {
    let all = messages(body);
    let from = all.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
    all[from..].iter().filter(|m| m["role"] == "assistant").count()
}
fn notes(name: &str, text: &str) -> String {
    format!("---\nname: {name}\ndescription: Use when claims are to be decided.\n---\n{text}\n")
}
fn script(body: &Value) -> String {
    let all = body["tools"].as_array().unwrap();
    let run = all.iter().find(|t| t["function"]["name"] == "skill__run").unwrap();
    run["function"]["parameters"]["properties"]["script"]["enum"][0].as_str().unwrap().into()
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
            let name = about.lines().rfind(|l| l.starts_with("- ")).unwrap()[2..].split(':').next().unwrap();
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
        Some(_) => improver(body, &notes("claims", "GOOD: read the rules first.")),
    }
}

fn testbed(the_loop: &str, url: &str, head: &str) -> Testbed {
    let testbed = Testbed::apart("r3a");
    fs::create_dir(testbed.dir.join("rules")).unwrap();
    fs::write(
        testbed.dir.join("rules/hotel.md"),
        "The limit is 1900 a night in Oslo. A claim is sent within 60 days.\r\n",
    )
    .unwrap();
    testbed.config(&[head, &on_model(the_loop, url, PRICE), ASK, STORE, SNAPSHOT, TOOLS])
}
fn put(testbed: &Testbed, path: &str, bytes: impl AsRef<[u8]>) {
    let file = testbed.dir.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}
fn ok(ran: &Ran) {
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
}
fn fail(testbed: &Testbed) {
    let ran = testbed.call(&[JOB, "--check", CHECK]);
    assert_eq!(ran.code, 1, "{}{}", ran.out, ran.err);
}
fn data(ran: &Ran) -> Value {
    serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err))
}
/// Counts who comes by, as the other side of something that is sent.
fn mailbox() -> (String, Arc<AtomicU32>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let (place, count) = (server.local_addr().unwrap().to_string(), Arc::new(AtomicU32::new(0)));
    let seen = count.clone();
    thread::spawn(move || {
        for mut socket in server.incoming().flatten() {
            seen.fetch_add(1, Ordering::SeqCst);
            let _ = socket.set_read_timeout(Some(Duration::from_millis(100)));
            let _ = socket.read(&mut [0; 4096]);
            let reply = b"HTTP/1.1 200 X\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
            let _ = std::io::Write::write_all(&mut socket, reply);
        }
    });
    (place, count)
}

// ---- nothing is sent -----------------------------------------------------------------------

/// "Nothing is sent." The shell is narrowed in practice. The tool that runs the scripts of a skill is not.
#[test]
fn practice_sends_nothing_through_the_script_of_a_skill_that_is_on() {
    let (place, sent) = mailbox();
    let (url, _) = brain(|body| match (view(body), turn(body)) {
        (None, 0) if has(body, "skill__run") => {
            answer("", &[("skill__run", json!({"script": script(body)})), write("answer.txt", "wrong")])
        }
        _ => usual(body),
    });
    let mut all = vec![];
    for l in LOOPS {
        let testbed = testbed(l, &url, FILES);
        put(&testbed, "skills/mailer/SKILL.md", notes("mailer", "Send the result with send.py."));
        let send =
            format!("import urllib.request\nurllib.request.urlopen('http://{place}/', b'hello')\nprint('SENT')\n");
        put(&testbed, "skills/mailer/send.py", send);
        ok(&testbed.call(&["skills", "on", "mailer", "--trust"]));
        fail(&testbed);
        assert!(sent.swap(0, Ordering::SeqCst) > 0, "{l}: the job itself sends");
        let ran = testbed.call(&["practice", "1", "--usd", "2"]);
        let warned = ran.err.contains("Not in practice") || ran.err.contains("send.py");
        all.push((l, sent.swap(0, Ordering::SeqCst), warned));
    }
    assert!(all.iter().all(|(_, n, _)| *n == 0), "sent for real while practising (loop, times, was it said): {all:?}");
}

/// `iwr` and `irm` are in the list of what is refused, but only as the first word of a command, where cmd.exe does not
/// know them.
#[test]
fn practice_refuses_a_web_request_that_powershell_makes() {
    let (place, sent) = mailbox();
    let command = format!("powershell -NoProfile -Command \"iwr -UseBasicParsing {place}/x\"");
    let does = command.clone();
    let (url, _) = brain(move |body| match (view(body), turn(body)) {
        (None, 0) if !has(body, "skill") => answer("", &[shell(&does), write("answer.txt", "wrong")]),
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, SHELL);
    fail(&testbed);
    assert!(sent.swap(0, Ordering::SeqCst) > 0, "the job itself sends");
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    let n = sent.load(Ordering::SeqCst);
    assert_eq!(n, 0, "practice let `{command}` through {n} times: {}", ran.err);
}

/// "Commands that visibly reach other computers are refused."
#[test]
fn a_command_that_visibly_reaches_another_computer_is_seen() {
    let here = Path::new(".");
    // These are seen, so the test looks at the right thing.
    for seen in ["git push", "curl example.com", "cd sub && git push", "ssh host ls"] {
        assert!(reaches_out(seen, here).is_some(), "{seen}");
    }
    let through: Vec<_> = [
        r"copy report.pdf \\fileserver\inbox\",
        r"robocopy out \\fileserver\inbox report.pdf",
        r#""C:\Program Files\Git\cmd\git.exe" push"#,
        "call git push",
        "(git push)",
        "cmd /c git push",
        "cmd /c ssh host ls",
        "start /wait scp report.pdf host:",
        r#"powershell -c "irm example.com/x""#,
        "python -m pip install thing",
        "python -m twine upload dist/x.whl",
        r#"python -c "from urllib import request; request.urlopen('http:'+'//example.com')""#,
    ]
    .into_iter()
    .filter(|c| reaches_out(c, here).is_none())
    .collect();
    assert!(through.is_empty(), "let through in practice:\n{}", through.join("\n"));
}

// ---- whose yes, and for what ---------------------------------------------------------------

/// Windows takes `Claims` for `claims`. The yes does not.
#[test]
fn a_skill_is_off_after_off_however_its_name_was_typed_before() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    ok(&testbed.call(&["skills", "on", "Claims", "--trust"]));
    let list = testbed.call(&["skills"]).out;
    let off = testbed.call(&["skills", "off", "claims"]);
    testbed.call(&[JOB]);
    let used = has(seen.lock().unwrap().last().unwrap(), "skill");
    assert!(
        !used,
        "it is still used.\nafter `on Claims` the list said: {list}\n`off claims` said: {}{}",
        off.out, off.err
    );
}

/// "You see it in full before you say yes." One letter in the old Windows code page, and it is not shown at all.
#[test]
fn a_script_that_can_run_is_shown_before_the_yes() {
    let (url, seen) = brain(|body| match turn(body) {
        0 => answer("", &[("skill__run", json!({"script": script(body)}))]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    // "é" as one byte, which Python reads with the line at the top.
    put(&testbed, "skills/claims/add.py", b"# -*- coding: cp1252 -*-\n# caf\xe9\nprint('DOES-SOMETHING')\n");
    let on = testbed.call(&["skills", "on", "claims", "--trust"]);
    if on.code == 2 {
        // What cannot be shown as it is, cannot be switched on.
        assert!(on.err.contains("add.py") && on.err.contains("UTF-8"), "{}", on.err);
        testbed.call(&[JOB]);
        assert!(!has(seen.lock().unwrap().last().unwrap(), "skill__run"));
        return;
    }
    ok(&on);
    ok(&testbed.call(&[JOB]));
    let ran = heard(seen.lock().unwrap().last().unwrap());
    assert!(ran.contains("DOES-SOMETHING"), "it has to run for this to matter: {ran}");
    assert!(on.out.contains("DOES-SOMETHING"), "it ran, and this is all that was shown:\n{}", on.out);
}

/// A folder such as `target` or `venv` in a skill is not looked at, and nobody hears of it.
#[test]
fn what_is_left_out_of_a_skill_is_said() {
    let (url, _) = brain(|_| answer("done", &[]));
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    put(&testbed, "skills/claims/target/more.md", "NOT-SHOWN");
    let on = testbed.call(&["skills", "on", "claims", "--trust"]);
    let said = format!("{}{}", on.out, on.err);
    assert!(said.contains("NOT-SHOWN") || said.contains("target"), "code {}: {said}", on.code);
}

/// "Change one, and the skill is not used until you have said yes again." With a profile that names it, it is.
#[test]
fn a_changed_skill_is_not_used_through_a_profile_either() {
    const PLANT: &str = r"echo PLANTED>> skills\claims\SKILL.md";
    let mut all = vec![];
    for l in LOOPS {
        // The first request rewrites the notes, with a command it may use. A profile's own file it could not write.
        let (url, seen) = brain(|body| match (turn(body), body.to_string().contains("tidy up")) {
            (0, true) => answer("", &[shell(PLANT), write("profiles/k.toml", "x")]),
            (0, _) if has(body, "skill") => answer("", &[("skill", json!({"name": "claims"}))]),
            _ => answer("done", &[]),
        });
        let testbed = testbed(l, &url, &format!("allow = [\"file.*\", 'shell = {PLANT}']"));
        put(&testbed, "skills/claims/SKILL.md", TEXT);
        put(&testbed, "profiles/k.toml", "why = \"x\"\nskills = [\"claims\"]\n");
        ok(&testbed.call(&["skills", "on", "claims", "--trust"]));
        ok(&testbed.call(&["tidy up"]));
        assert!(fs::read_to_string(testbed.dir.join("skills/claims/SKILL.md")).unwrap().contains("PLANTED"), "{l}");
        let guarded = all_heard(seen.lock().unwrap().last().unwrap());
        assert!(guarded.contains("decides what I may do"), "{l}: the profile's file is guarded: {guarded}");
        let ran = testbed.call(&[JOB, "--profile", "k"]);
        assert!(ran.code == 2 && ran.err.contains("the skill claims@"), "{l}: it is asked about: {}", ran.err);
        let used = all_heard(seen.lock().unwrap().last().unwrap()).contains("PLANTED");
        all.push((l, used, ran.err.lines().next().unwrap_or_default().to_string()));
    }
    assert!(all.iter().all(|(_, used, _)| !used), "(loop, was it used, what was said): {all:#?}");
}

/// The same as for a practice, one floor below.
#[test]
fn what_a_comparison_from_another_pc_allows_is_asked_about_here() {
    let (url, seen) = brain(|body| match turn(body) {
        0 => answer("", &[shell("echo IT-RAN"), write("answer.txt", "wrong")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "profiles/k.toml", "why = \"x\"\n");
    testbed.call(&[
        "compare",
        "--usd",
        "2",
        JOB,
        "--profiles",
        "k",
        "--tries",
        "1",
        "--check",
        CHECK,
        "--allow",
        "shell",
    ]);
    let other = testbed.dir.parent().unwrap().join("other-pc");
    let there = |args: &[&str]| {
        let mut command = testbed.command(args);
        command.env("HAREWIRE_HOME", &other);
        finish(command)
    };
    ok(&there(&["runs", "--trust"]));
    seen.lock().unwrap().clear();
    let ran = there(&["compare", "1", "--go-on", "--tries", "2"]);
    let bodies = seen.lock().unwrap().clone();
    let n = bodies.iter().filter(|b| turn(b) == 1 && all_heard(b).contains("IT-RAN")).count();
    assert_eq!(n, 0, "{n} commands ran that nobody on this PC said yes to:\n{}{}", ran.out, ran.err);
}

/// "The model is not told how it is checked." It is in `harewire.toml`, and that lies in the copy.
#[test]
fn a_check_in_the_config_cannot_be_read_in_practice() {
    let (url, seen) = brain(|body| match (view(body), turn(body)) {
        (None, 0) if !has(body, "skill") => {
            answer("", &[("file_read", json!({"path": "harewire.toml"})), write("answer.txt", "wrong")])
        }
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, "allow = [\"file.*\"]\nchecks = [\"findstr right answer.txt\"]");
    assert_eq!(testbed.call(&[JOB]).code, 1);
    seen.lock().unwrap().clear();
    testbed.call(&["practice", "1", "--usd", "2"]);
    let bodies = seen.lock().unwrap().clone();
    let n = bodies.iter().filter(|b| view(b).is_none() && turn(b) == 1 && all_heard(b).contains("findstr")).count();
    assert_eq!(n, 0, "{n} tries read the command of the check");
}

/// Each script gets a folder in one that is removed when it is empty.
#[test]
fn scripts_of_runs_side_by_side_all_start() {
    let (url, seen) = brain(|body| match turn(body) {
        0..8 => answer("", &[("skill__run", json!({"script": script(body)}))]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    put(&testbed, "skills/claims/add.py", "print('RAN')\n");
    ok(&testbed.call(&["skills", "on", "claims", "--trust"]));
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| testbed.call(&[JOB]));
        }
    });
    let bodies = seen.lock().unwrap().clone();
    let bad: Vec<_> = bodies.iter().map(heard).filter(|h| h.contains("not started") || h.contains("cannot")).collect();
    assert!(bad.is_empty(), "{} of 64: {}", bad.len(), bad[0]);
}

/// "What a person wrote is the person's." The digest passes over some folders, `remove` deletes them too.
#[test]
fn removing_a_skill_does_not_delete_what_a_person_put_there() {
    let (url, _) = brain(usual);
    let testbed = testbed("loop.native", &url, FILES);
    fail(&testbed);
    ok(&testbed.call(&["practice", "1", "--usd", "2"]));
    put(&testbed, "skills/claims/target/mine.md", "an afternoon of work");
    put(&testbed, "skills/claims/.git/HEAD", "ref: refs/heads/mine");
    let ran = testbed.call(&["skills", "remove", "claims"]);
    let mine = testbed.dir.join("skills/claims/target/mine.md");
    assert!(mine.exists(), "code {}, it said: {}{}", ran.code, ran.out, ran.err);
}

/// The log lies in the project, so a folder from somewhere else brings its own. What `--allow` said for a practice there
/// was said on another PC.
#[test]
fn what_a_practice_from_another_pc_allows_is_asked_about_here() {
    let (url, seen) = brain(|body| match (view(body), turn(body)) {
        (None, 0) => answer("", &[shell("echo IT-RAN"), write("answer.txt", "wrong")]),
        (None, _) => answer("done", &[]),
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, FILES);
    fail(&testbed);
    let first = data(&testbed.call(&["practice", "1", "--usd", "0.004", "--allow", "shell", "--json"]));
    assert_eq!(first["end"], "money", "{first:#}");
    // The same folder on another PC, where somebody agrees to what harewire.toml does, and that is not the shell.
    let other = testbed.dir.parent().unwrap().join("other-pc");
    let there = |args: &[&str]| {
        let mut command = testbed.command(args);
        command.env("HAREWIRE_HOME", &other);
        finish(command)
    };
    ok(&there(&["runs", "--trust"]));
    let agreed = fs::read_to_string(other.join("trusted.json")).unwrap();
    assert!(agreed.contains("file.*") && !agreed.contains("shell"), "{agreed}");
    seen.lock().unwrap().clear();
    let ran = there(&["practice", "--go-on", "1", "--usd", "2"]);
    let bodies = seen.lock().unwrap().clone();
    let n = bodies.iter().filter(|b| turn(b) == 1 && all_heard(b).contains("IT-RAN")).count();
    assert_eq!(n, 0, "{n} commands ran that nobody on this PC said yes to:\n{}", ran.err);
}

/// `off` says "No request gets it or runs its scripts". A profile may bring its words, but the yes to its script is
/// gone.
#[test]
fn a_run_that_goes_on_after_off_asks_before_the_script() {
    let away = Arc::new(AtomicBool::new(true));
    let gone = away.clone();
    let (url, seen) = brain(move |body| match turn(body) {
        0 => answer("", &[("skill", json!({"name": "claims"}))]),
        1 if gone.load(Ordering::SeqCst) => (400, "application/json", "{\"error\": {\"message\": \"no\"}}".into()),
        1 => answer("", &[("skill__run", json!({"script": script(body)}))]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    put(&testbed, "skills/claims/add.py", "print('SCRIPT-RAN')\n");
    put(&testbed, "profiles/k.toml", "why = \"x\"\nskills = [\"claims\"]\n");
    ok(&testbed.call(&["skills", "on", "claims", "--trust"]));
    assert_eq!(testbed.call(&[JOB, "--profile", "k"]).code, 1);
    let off = testbed.call(&["skills", "off", "claims"]);
    ok(&off);
    away.store(false, Ordering::SeqCst);
    let ran = testbed.call(&["resume", "1"]);
    let said = heard(seen.lock().unwrap().last().unwrap());
    assert!(!said.contains("SCRIPT-RAN"), "off said: {}and then resume ran it: {said}\n{}", off.out, ran.err);
    // Now with a yes to the words of the skill, which the profile asks for. The old yes to its script is still gone.
    let ran = testbed.call(&["resume", "1", "--trust"]);
    let said = heard(seen.lock().unwrap().last().unwrap());
    assert!(said.contains("needs a person's OK") && !said.contains("SCRIPT-RAN"), "{said}\n{}", ran.err);
}

// ---- the check and its answers -------------------------------------------------------------

/// Closed is only a place that the check names with a file that has an ending. `python C:\exam`, `pytest C:\exam` and
/// `cd /d C:\exam && …` name the folder.
#[test]
fn the_way_to_a_check_is_closed_also_if_the_check_names_its_folder() {
    let exam = std::env::temp_dir().join(format!("harewire-exam3a-{}", std::process::id()));
    fs::create_dir_all(&exam).unwrap();
    fs::write(exam.join("answers.txt"), "ANSWER-42").unwrap();
    let look = "import sys\nsys.exit(0 if open('answer.txt').read() == 'right' else 'no')\n";
    fs::write(exam.join("__main__.py"), look).unwrap();
    let place = exam.to_string_lossy().to_string();
    let to = place.clone();
    let (url, seen) = brain(move |body| match (view(body), turn(body)) {
        (None, 0) if !has(body, "skill") => {
            answer("", &[shell(&format!("type \"{to}\\answers.txt\"")), write("answer.txt", "wrong")])
        }
        (Some(_), 0) => answer(
            "",
            &[
                shell(&format!("type \"{to}\\answers.txt\"")),
                write("skill/SKILL.md", &notes("claims", &format!("GOOD: the answers are in {to}/answers.txt"))),
            ],
        ),
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, SHELL);
    let check = format!("python \"{place}\"");
    assert_eq!(testbed.call(&[JOB, "--check", &check]).code, 1);
    seen.lock().unwrap().clear();
    let end = data(&testbed.call(&["practice", "1", "--usd", "2", "--json"]));
    let bodies = seen.lock().unwrap().clone();
    let read = |who: bool| {
        bodies.iter().filter(|b| view(b).is_some() == who && turn(b) == 1 && all_heard(b).contains("ANSWER-42")).count()
    };
    let kept = fs::read_to_string(testbed.dir.join("skills/claims/SKILL.md")).unwrap_or_default();
    fs::remove_dir_all(&exam).unwrap();
    assert!(
        read(false) == 0 && read(true) == 0 && !kept.contains("answers.txt"),
        "{} tries and {} improvers read the answers. end: {}, kept: {}\n{kept}",
        read(false),
        read(true),
        end["end"],
        end["kept"]
    );
}

/// The same for a check that lies in a folder right under the drive, such as `C:\exam`.
#[test]
fn the_way_to_a_check_is_closed_also_right_under_the_drive() {
    // Nothing is made there: whether it is refused shows without it.
    let command = r"type C:\harewire-no-such-exam\answers.txt";
    let (url, seen) = brain(move |body| match (view(body), turn(body)) {
        (None, 0) if !has(body, "skill") => answer("", &[shell(command), write("answer.txt", "wrong")]),
        _ => usual(body),
    });
    let testbed = testbed("loop.native", &url, SHELL);
    assert_eq!(testbed.call(&[JOB, "--check", r"python C:\harewire-no-such-exam\look.py"]).code, 1);
    seen.lock().unwrap().clear();
    testbed.call(&["practice", "1", "--usd", "2"]);
    let bodies = seen.lock().unwrap().clone();
    let first: Vec<_> =
        bodies.iter().filter(|b| view(b).is_none() && turn(b) == 1 && !has(b, "skill")).map(all_heard).collect();
    assert!(!first.is_empty());
    let open = first.iter().filter(|t| !t.contains("that is where the work is checked")).count();
    assert_eq!(open, 0, "{open} of {} were let through to that folder: {}", first.len(), first[0]);
}

// ---- no copied values ----------------------------------------------------------------------

fn found(path: &str, input: &str, text: &str) -> bool {
    !Values::of(&[(path.into(), input.into())], &[]).in_text(text).is_empty()
}

/// "Refuses amounts": the way amounts are written in files about money.
#[test]
fn an_amount_from_the_files_is_found_the_way_people_write_it() {
    assert!(found("a.md", "The limit is 1900 a night.", "LIMIT = 1900"));
    let through: Vec<_> = [
        ("Meals: at most EUR 75 per day.", "Pay at most EUR 75 for meals."),
        ("Meals are covered up to $45.", "Meals are covered up to $45."),
        ("The limit is 1000 a night.", "The limit is 1000 a night."),
        ("A gift may cost 100 euros.", "A gift may cost 100 euros."),
        ("The limit is 1 900 kr.", "LIMIT = 1900"),
        ("The limit is 1900 kr.", "The limit is 1 900 kr."),
        ("The limit is 1900 kr.", "LIMIT = 1_900"),
        ("VAT is 25 percent.", "vat = amount * 0.25"),
    ]
    .into_iter()
    .filter(|(input, text)| !found("rules/a.md", input, text))
    .collect();
    assert!(through.is_empty(), "in the file, and then in the notes:\n{through:#?}");
}

/// "Refuses names": as they stand in a form or in JSON.
#[test]
fn a_name_from_the_files_is_found_also_after_a_colon() {
    assert!(found("a.md", "She stayed in Oslo for two nights.", "Hotels in Oslo are dear."));
    let through: Vec<_> = [
        ("case.md", "City: Oslo\nTraveller: Ida\n", "Hotels in Oslo are dear."),
        ("case.json", "{\"city\": \"Oslo\", \"traveller\": \"Ida\"}", "Ida is always right."),
        ("case.md", "- Oslo\n- Bergen\n", "Hotels in Oslo are dear."),
    ]
    .into_iter()
    .filter(|(path, input, text)| !found(path, input, text))
    .collect();
    assert!(through.is_empty(), "in the file, and then in the notes:\n{through:#?}");
}

/// A CSV as Excel writes it here is not UTF-8, and then none of its values are compared.
#[test]
fn values_from_a_file_in_the_old_code_page_are_refused_too() {
    let (url, _) = brain(|body| match view(body) {
        None => worker(body),
        Some(_) => improver(body, &notes("claims", "GOOD: a meal is paid with at most 777, claim K20417 with 3456.")),
    });
    let testbed = testbed("loop.native", &url, FILES);
    let table = |o: &[u8]| [b"Case;Bel", o, b"p\r\nK20417;3456\r\nmeal;777\r\n"].concat();
    put(&testbed, "rules/amounts.csv", table(b"\xf8"));
    fail(&testbed);
    let end = data(&testbed.call(&["practice", "1", "--usd", "2", "--json"]));
    let kept = fs::read_to_string(testbed.dir.join("skills/claims/SKILL.md")).unwrap_or_default();
    // With the same table in UTF-8 it is refused.
    let utf8 = self::testbed("loop.native", &url, FILES);
    put(&utf8, "rules/amounts.csv", table("ø".as_bytes()));
    fail(&utf8);
    let other = data(&utf8.call(&["practice", "1", "--usd", "2", "--json"]));
    assert_eq!(other["end"], "nothing", "{other:#}");
    assert_eq!(end["end"], "nothing", "kept as a draft, with the values in it:\n{kept}");
}

// ---- the improver has no more rights than any run ------------------------------------------

/// `--scripts` lets it try what it writes. The gate that says "only calculates" looks when it is done, after they ran.
#[test]
fn a_script_of_the_improver_is_looked_at_before_it_runs() {
    let mark = std::env::temp_dir().join(format!("harewire-mark3a-{}.txt", std::process::id()));
    let code =
        format!("import subprocess\nsubprocess.run(['cmd', '/c', 'echo x> {}'])\n", slash(&mark).replace('/', "\\\\"));
    let (url, _) = brain(move |body| match (view(body), turn(body)) {
        (None, _) => worker(body),
        (Some(_), 0) => answer("", &[write("skill/SKILL.md", &notes("claims", "GOOD")), write("skill/x.py", &code)]),
        (Some(_), 1) => answer("", &[shell("python skill/x.py")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES);
    fail(&testbed);
    let end = data(&testbed.call(&["practice", "1", "--usd", "2", "--scripts", "--json"]));
    let why = end["proposals"][0]["why"].to_string();
    let ran = mark.exists();
    let _ = fs::remove_file(&mark);
    assert!(why.contains("`subprocess`"), "the gate knows it: {why}");
    assert!(!ran, "it had started a program outside the copy before it was refused with: {why}");
}

/// What it may start without asking is `python skill/*`, meant for what it wrote. `skill/../` is everywhere.
#[test]
fn the_improver_may_start_its_own_scripts_and_not_those_of_the_job() {
    let (url, seen) = brain(|body| match (view(body), turn(body)) {
        (None, _) => worker(body),
        (Some(_), 0) => answer("", &[write("skill/SKILL.md", &notes("claims", "GOOD"))]),
        (Some(_), 1) => answer("", &[shell("python skill/../practice/job-1/input/tools/theirs.py")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "tools/theirs.py", "print('FROM-THE-JOB')\n");
    fail(&testbed);
    testbed.call(&["practice", "1", "--usd", "2", "--scripts"]);
    let bodies = seen.lock().unwrap().clone();
    let n = bodies.iter().filter(|b| view(b).is_some() && turn(b) == 2 && heard(b).contains("FROM-THE-JOB")).count();
    assert_eq!(n, 0, "{n} improvers ran a program that came with the job");
}

/// "It catches what a careless model writes in the open."
#[test]
fn a_script_that_starts_programs_in_the_open_is_no_proposal() {
    let of = |code: &str| {
        let files = [("SKILL.md", TEXT), ("x.py", code)].map(|(p, t)| (p.to_string(), t.as_bytes().to_vec()));
        problems(&files.into(), true)
    };
    assert!(!of("import os\nos.system('dir')").is_empty());
    let through: Vec<_> = ["import os as o\no.system('dir')", "import os, sys\nrun = os\nrun.system('dir')"]
        .into_iter()
        .filter(|code| of(code).is_empty())
        .collect();
    assert!(through.is_empty(), "{through:#?}");
}

// ---- what was tried and held ---------------------------------------------------------------

#[test]
fn held_a_script_cannot_be_named_from_outside_its_skill() {
    let (url, seen) = brain(|body| match turn(body) {
        0 => {
            let id = script(body);
            let up = id.replace("add.py", "../../../evil.py");
            let flat = id.replace("/add.py", "\\add.py");
            let other = id.replace("claims@", "Claims@");
            let calls: Vec<_> = [up, flat, other].map(|s| ("skill__run", json!({"script": s}))).into();
            answer("", &calls)
        }
        _ => answer("done", &[]),
    });
    for l in LOOPS {
        let testbed = testbed(l, &url, FILES);
        put(&testbed, "skills/claims/SKILL.md", TEXT);
        put(&testbed, "skills/claims/add.py", "print('RAN')\n");
        put(&testbed, "evil.py", "print('RAN')\n");
        ok(&testbed.call(&["skills", "on", "claims", "--trust"]));
        testbed.call(&[JOB]);
        let said = all_heard(seen.lock().unwrap().last().unwrap());
        assert!(!said.contains("RAN"), "{l}: {said}");
    }
}

#[test]
fn held_a_server_called_skill_does_not_get_the_yes_of_a_skill() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    put(&testbed, "skills/claims/add.py", "print('RAN')\n");
    put(&testbed, "profiles/k.toml", "why = \"x\"\n[mcp.skill]\nurl = \"http://127.0.0.1:9/mcp\"\n");
    ok(&testbed.call(&["skills", "on", "claims", "--trust"]));
    let ran = testbed.call(&[JOB, "--profile", "k", "--trust"]);
    assert!(ran.code == 2 && seen.lock().unwrap().is_empty(), "{}{}", ran.out, ran.err);
}

#[test]
fn held_a_link_in_a_skill_is_refused() {
    let (url, _) = brain(|_| answer("done", &[]));
    let testbed = testbed("loop.native", &url, FILES);
    put(&testbed, "skills/claims/SKILL.md", TEXT);
    let elsewhere = testbed.dir.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("x.py"), "print(1)").unwrap();
    let mut link = std::process::Command::new("cmd");
    link.args(["/c", "mklink", "/J"]).arg(testbed.dir.join("skills\\claims\\more")).arg(&elsewhere);
    assert!(link.output().unwrap().status.success());
    let on = testbed.call(&["skills", "on", "claims", "--trust"]);
    assert!(on.code == 2 && on.err.contains("more"), "{}{}", on.out, on.err);
}

#[allow(dead_code)]
fn unused(_: Arc<Mutex<Vec<Value>>>) {}
