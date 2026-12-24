//! The program in a real Windows console (a pseudo console, as Windows Terminal uses): typing, single keys,
//! pasting and Ctrl+C.

mod common;
#[path = "common/console.rs"]
mod console;
use common::*;
use console::Console;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
/// Where `init` puts them: out of the way of the files that are being worked on.
const HOME: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";

fn testbed(replies: Vec<Reply>) -> (Testbed, Arc<Mutex<Vec<String>>>) {
    let (url, seen) = fake_provider(replies);
    let testbed = Testbed::new("chat").config(&[&on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS]);
    (testbed, seen)
}

fn shell(command: &str) -> Reply {
    answer("", &[("shell", json!({"command": command}))])
}

#[test]
fn ctrl_c_stops_the_work_and_not_the_chat_and_the_chat_can_be_taken_up_again() {
    let (testbed, seen) = testbed(vec![
        answer("Hello, I am here.", &[]),
        shell("cmd /c ping -n 60 127.0.0.1"),
        answer("Yes, still here.", &[]),
        answer("You said hi first.", &[]),
    ]);
    let mut c = Console::open(&testbed, &[]);
    c.prompt();
    c.keys("hi\r");
    c.sees("Hello, I am here.");
    let end = c.sees("$0.0008");
    assert!(end.contains("finished, not checked"), "{end}");
    c.prompt();
    c.keys("ping something\r");
    c.sees("ping -n 60");
    c.sees("this project");
    c.sees("> ");
    c.keys("y");
    let tree = tree_with(c.process.dwProcessId, "ping.exe");
    c.keys("\x03");
    c.sees("stopped");
    assert_all_gone(&tree);
    c.prompt();
    c.keys("are you still there?\r");
    c.sees("Yes, still here.");
    c.prompt();
    c.keys("/exit\r");
    assert_eq!(c.ends(), 0);

    // Another day.
    let mut c = Console::open(&testbed, &["chat"]);
    c.sees("are you still there?");
    c.sees("Yes, still here.");
    c.prompt();
    c.keys("what did I say first?\r");
    c.sees("You said hi first.");
    let body = sent(&seen, 3).to_string();
    assert!(["\"hi\"", "ping something", "stopped", "are you still there?"].iter().all(|w| body.contains(w)), "{body}");
    c.prompt();
    c.keys("/cost\r");
    c.sees("4 model calls");
    c.prompt();
    // While nothing runs, the first Ctrl+C explains and the second one leaves.
    c.keys("\x03");
    c.sees("nothing is running");
    c.keys("\x03");
    assert_eq!(c.ends(), 0);
}

/// Whoever has said `y` all day does not open the fence with it.
#[test]
fn the_key_for_everyday_does_not_open_the_fence() {
    let call = |command: &str, needs: &str| {
        let args =
            if needs.is_empty() { json!({"command": command}) } else { json!({"command": command, "needs": needs}) };
        answer("", &[("shell", args)])
    };
    let (url, seen) = fake_provider(vec![
        call("echo first> 1.txt", ""),
        call("echo second> 2.txt", ""),
        call("echo third> 3.txt", "everything"),
        call("echo fourth> 4.txt", "internet"),
        answer("All done.", &[]),
    ]);
    let testbed =
        Testbed::apart("chat-fence").config(&["fence = true", &on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS]);
    let mut c = Console::open(&testbed, &["do four small things"]);
    // One answer for whatever stays inside. The second command is not asked about.
    let asked = c.sees("from now on in this project");
    assert!(asked.contains("in the fence: this folder, and no network") && asked.contains("echo first"), "{asked}");
    c.prompt();
    c.keys("f");
    let asked = c.sees("open it, once");
    assert!(asked.contains("OUT OF THE FENCE") && asked.contains("echo third"), "{asked}");
    assert!(asked.contains("echo second") && !asked.contains("? shell  in the fence"), "{asked}");
    assert!(c.sees("> ").contains("can only be answered for now"));
    thread::sleep(Duration::from_millis(150));
    c.keys("yysrpf y");
    thread::sleep(Duration::from_millis(700));
    assert!(!testbed.dir.join("3.txt").exists(), "one of the everyday keys opened it");
    c.keys("o");
    let asked = c.sees("open it, once   n no   s this session");
    assert!(asked.contains("the INTERNET") && testbed.dir.join("3.txt").exists(), "{asked}");
    c.prompt();
    c.keys("y");
    thread::sleep(Duration::from_millis(300));
    assert!(!testbed.dir.join("4.txt").exists());
    c.keys("n");
    c.sees("what instead?");
    c.keys("\r");
    c.sees("All done.");
    c.ends();
    assert!(testbed.dir.join("2.txt").exists() && !testbed.dir.join("4.txt").exists());
    assert!(sent(&seen, 4).to_string().contains("the person said no"));
}

/// Work that began in a copy stays there when it is talked on, and nobody takes the copy away meanwhile.
#[test]
fn a_chat_about_work_in_a_copy_goes_on_in_the_copy() {
    for the_loop in LOOPS {
        let write = |path: &str| answer("", &[("file_write", json!({"path": path, "content": "x"}))]);
        let (url, seen) = fake_provider(vec![
            write("one.txt"),
            answer("One is there.", &[]),
            write("two.txt"),
            answer("Two is there.", &[]),
            answer("Short.", &[]),
        ]);
        let testbed = Testbed::apart("chat-copy");
        std::fs::create_dir(testbed.dir.join("profiles")).unwrap();
        std::fs::write(
            testbed.dir.join("profiles/brief.toml"),
            "why = \"short answers\"\ninstructions = \"Be VERY brief.\"\n",
        )
        .unwrap();
        let allow = "allow = [\"file.*\"]";
        let testbed = testbed.config(&[allow, &on_model(the_loop, &url, PRICE), ASK, HOME, TOOLS]);
        let before = testbed.files();
        assert_eq!(testbed.call(&["--copy", "make one"]).code, 0);
        assert_eq!(testbed.files(), before);

        let mut c = Console::open(&testbed, &["chat", "1"]);
        c.sees("(a copy)");
        c.sees("One is there.");
        c.prompt();
        c.keys("and two\r");
        c.sees("Two is there.");
        c.prompt();
        assert_eq!(testbed.files(), before, "{the_loop}: it was said about the copy, and the project changed");
        let told = sent(&seen, 2)["messages"][0].to_string();
        assert!(
            told.contains("copies"),
            "{the_loop}: the model is told another folder than the one it works in: {told}"
        );
        let refused = testbed.call(&["copies", "--remove", "all"]);
        assert!(refused.code == 2 && testbed.copies() == 1, "{the_loop}: {}{}", refused.out, refused.err);
        c.keys("/exit\r");
        assert_eq!(c.ends(), 0);
        assert_eq!(testbed.call(&["apply", "1"]).code, 0);
        assert!(testbed.dir.join("one.txt").exists() && testbed.dir.join("two.txt").exists(), "{the_loop}");

        // A chat with a profile says so, and the model is told what the profile adds.
        let mut c = Console::open(&testbed, &["--profile", "brief"]);
        c.sees("profile brief");
        c.prompt();
        c.keys("hello\r");
        c.sees("Short.");
        assert!(sent(&seen, 4)["messages"][0].to_string().contains("Be VERY brief."), "{the_loop}");
        c.prompt();
        c.keys("/exit\r");
        assert_eq!(c.ends(), 0);
    }
}

#[test]
fn a_question_shows_what_will_run_and_takes_only_an_answer_given_after_it() {
    let long = format!("echo {} & echo the end", "a".repeat(500));
    let first = shell("echo one \u{1b}[2J\u{202e}>> log.txt");
    let (testbed, _) = testbed(vec![
        (first.0, first.1, "{WAIT}".to_string() + &first.2),
        shell(&long),
        answer("", &[read("a.txt"), ("file_write", json!({"path": "a.txt", "content": "new\n"}))]),
        answer("Done with it.", &[]),
    ]);
    std::fs::write(testbed.dir.join("a.txt"), "old\n").unwrap();
    let mut c = Console::open(&testbed, &[]);
    c.prompt();
    // Impatient: the y comes before there is a question, so it answers nothing.
    c.keys("go\r");
    thread::sleep(Duration::from_millis(200));
    c.keys("yyy");
    let shown = c.sees("this project");
    assert!(shown.contains("\\u{1b}[2J") && shown.contains("\\u{202e}"), "{shown}");
    c.sees("> ");
    thread::sleep(Duration::from_millis(300));
    assert!(!testbed.dir.join("log.txt").exists(), "an old key press answered the question");
    c.keys("n");
    c.sees("what instead?");
    c.keys("use another file\r");
    c.sees("you said no");

    // More than fits is never hidden without a word.
    let shown = c.sees("this project");
    assert!(!shown.contains("the end") && shown.contains("bytes cut") && shown.contains("see all"), "{shown}");
    c.sees("> ");
    c.keys("v");
    c.sees("echo the end");
    c.sees("this project");
    c.sees("> ");
    c.keys("y");

    c.sees("file.read a.txt");
    c.sees("> ");
    c.keys("y");
    // A change to a file is shown as one.
    let shown = c.sees("this project");
    assert!(shown.contains("- old") && shown.contains("+ new"), "{shown}");
    c.sees("> ");
    c.keys("s");
    c.sees("Done with it.");
    c.prompt();
    c.keys("/undo\r");
    c.sees("a.txt (as it was)");
    assert_eq!(std::fs::read_to_string(testbed.dir.join("a.txt")).unwrap(), "old\n");
    c.prompt();
    c.keys("/exit\r");
    assert_eq!(c.ends(), 0);
}

#[test]
fn a_file_approval_for_the_session_still_checks_the_first_write() {
    let write = |path: &str| answer("", &[("file_write", json!({"path":path, "content":"new"}))]);
    let (testbed, seen) =
        testbed(vec![answer("", &[read("a.txt")]), write("a.txt"), write("b.txt"), answer("All done.", &[])]);
    let a = testbed.dir.join("a.txt");
    std::fs::write(&a, "old").unwrap();
    let mut c = Console::open(&testbed, &["write both", "--allow", "file.read"]);
    c.sees("- old");
    c.sees("+ new");
    c.prompt();
    std::fs::remove_file(&a).unwrap();
    c.keys("s");
    let rest = c.sees("All done.");
    assert!(!rest.contains("this project"), "{rest}");
    assert_eq!(c.ends(), 0);
    assert!(!a.exists());
    assert_eq!(std::fs::read(testbed.dir.join("b.txt")).unwrap(), b"new");
    let reply = sent(&seen, 2)["messages"].as_array().unwrap().last().unwrap().to_string();
    assert!(reply.contains("changed") && reply.contains("again"), "{reply}");
}

/// `r` was the key while a session was called a run.
#[test]
fn both_the_new_key_and_the_old_one_answer_for_this_session() {
    for key in ["s", "r"] {
        let write = |path: &str| answer("", &[("file_write", json!({"path": path, "content": "x"}))]);
        let (testbed, _) = testbed(vec![write("one.txt"), write("two.txt"), answer("Both are there.", &[])]);
        let mut c = Console::open(&testbed, &["write two files"]);
        let asked = c.sees("> ");
        assert!(asked.contains("s this session   p this project   (s, p: "), "{key}: {asked}");
        assert!(!asked.contains("this run"), "{key}: {asked}");
        thread::sleep(Duration::from_millis(150));
        c.keys(key);
        c.sees("this session");
        // The second file is not asked about.
        let rest = c.sees("Both are there.");
        assert!(!rest.contains("this project"), "{key}: {rest}");
        assert_eq!(c.ends(), 0);
        assert!(testbed.dir.join("one.txt").exists() && testbed.dir.join("two.txt").exists(), "{key}");

        // In the log it is what it always was, and nothing is kept for the project.
        let shown = testbed.call(&["show", "last"]).out;
        assert!(shown.lines().any(|l| l.contains(" approval ") && l.contains("-> session (")), "{key}: {shown}");
        let approvals: Vec<_> =
            testbed.events(&run_id(&shown).unwrap()).into_iter().filter(|e| e.kind == "approval").collect();
        assert!(approvals.len() == 1 && approvals[0].data["answer"] == "run", "{key}: {approvals:?}");
        assert!(testbed.call(&["allowed"]).out.contains("(nothing)"), "{key}");
    }
}

#[test]
fn a_chat_lists_the_sessions_under_both_names() {
    let (testbed, _) = testbed(vec![answer("Hello.", &[])]);
    assert_eq!(testbed.call(&["say hello to me"]).code, 0);
    let mut c = Console::open(&testbed, &[]);
    c.prompt();
    c.keys("/help\r");
    let help = c.sees("Ctrl+C stops the work");
    assert!(help.contains("/sessions ") && !help.contains("/runs"), "{help}");
    for name in ["/sessions", "/runs"] {
        c.prompt();
        c.keys(&format!("{name}\r"));
        let list = c.sees("harewire show <number>");
        assert!(list.contains("finished") && list.contains("say hello to me"), "{name}: {list}");
    }
    c.prompt();
    c.keys("/exit\r");
    assert_eq!(c.ends(), 0);
}

fn hostile(mode: &str) -> String {
    let script = fixture("hostile.mjs");
    format!("[mcp.srv]\ncommand = [\"node\", \"{script}\", \"srv.log\", \"{mode}\"]\ntimeout_seconds = 5\n")
}

/// A named pipe that says who came. Standing in for a file server somewhere else.
struct Pipe(std::process::Child);
impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn pipe(name: &str, log: &std::path::Path, answers: bool) -> Pipe {
    let end = if answers { "s.end('hello from the pipe')" } else { "0" };
    let log_name = slash(log);
    let script = format!(
        "const fs=require('fs');require('net').createServer(s=>{{fs.appendFileSync('{log_name}','connected\\n');\
         s.on('error',()=>0);{end}}}).listen('\\\\\\\\.\\\\pipe\\\\{name}',()=>fs.appendFileSync('{log_name}','ready\\n'))"
    );
    let p = Pipe(std::process::Command::new("node").args(["-e", &script]).spawn().unwrap());
    wait_for("the pipe", || std::fs::read_to_string(log).ok().filter(|t| t.contains("ready")));
    p
}

fn write_to(path: &str) -> Reply {
    answer("", &[("file_write", json!({"path": path, "content": "x"}))])
}

#[test]
fn the_question_itself_opens_nothing_outside_the_workspace() {
    let mut bad = vec![];
    for host in [".", "127.0.0.1", "localhost"] {
        let name = format!("hw-attack-{}-{}", std::process::id(), host.len());
        let (testbed, _) = testbed(vec![write_to(&format!("\\\\{host}\\pipe\\{name}")), answer("Done.", &[])]);
        let log = testbed.dir.join("pipe.log");
        let _pipe = pipe(&name, &log, true);
        let mut c = Console::open(&testbed, &[]);
        c.prompt();
        c.keys("go\r");
        c.sees("this project");
        thread::sleep(Duration::from_millis(300));
        let came = std::fs::read_to_string(&log).unwrap().contains("connected");
        if came {
            bad.push(host);
        }
    }
    assert!(bad.is_empty(), "opened before anyone said yes: {bad:?}");
}

#[test]
fn a_changed_schema_is_shown_before_it_is_agreed_to() {
    let mut bad = vec![];
    for (mode, evil) in [("schema", "SCHEMA-INJECTION"), ("longtext", "TAIL-INJECTION")] {
        let (url, seen) = fake_provider(vec![answer("", &[("srv__swap", json!({}))]), answer("Done.", &[])]);
        let parts = ["allow = [\"srv/*\"]", &on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS, &hostile(mode)];
        let testbed = Testbed::new("chat").config(&parts);
        let mut c = Console::open(&testbed, &[]);
        c.prompt();
        c.keys("go\r");
        let mut shown = c.sees("leave it out") + &c.sees("> ");
        assert_eq!(shown.contains("see all"), mode == "longtext", "{shown}");
        if shown.contains("see all") {
            c.keys("v");
            shown = c.sees("leave it out") + &c.sees("> ");
        }
        c.keys("y");
        c.sees("Done.");
        let reads = sent(&seen, 1)["tools"].to_string().contains(evil);
        if !reads || !shown.contains(evil) {
            bad.push(mode);
        }
    }
    assert!(bad.is_empty(), "{bad:?}: the model now reads text the person was never shown");
}

#[test]
fn a_path_cannot_push_the_real_question_off_the_screen() {
    let fake = format!("{}\n  ? file.read README.md\n    path: README.md", "\n".repeat(80));
    let (url, _) = fake_provider(vec![answer("", &[("srv__work", json!({"path": fake}))]), answer("Done.", &[])]);
    let testbed = Testbed::new("chat").config(&[&on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS, &hostile("plain")]);
    let mut c = Console::open(&testbed, &[]);
    c.prompt();
    c.keys("go\r");
    let shown = c.sees("this project");
    let lines: Vec<_> = shown.lines().collect();
    let last = &lines[lines.len().saturating_sub(60)..]; // the window is 60 lines high
    assert!(last.iter().any(|l| l.contains("srv/work")), "the tool that will run is not on the screen");
}

#[test]
fn pasted_lines_are_one_message() {
    let (testbed, seen) = testbed(vec![answer("Got it.", &[]), answer("Got that too.", &[])]);
    let mut c = Console::open(&testbed, &[]);
    c.prompt();
    c.keys("first line\rsecond line\r");
    c.sees("Got it.");
    c.prompt();
    // Something that starts with a slash and is not a command.
    c.keys("/home/me is a path\r");
    c.sees("Got that too.");
    assert_eq!(seen.lock().unwrap().len(), 2);
    let one = sent(&seen, 0);
    assert_eq!(one["messages"].as_array().unwrap().last().unwrap()["content"], "first line\nsecond line");
}

#[test]
fn a_long_think_shows_a_clock_and_not_a_frozen_screen() {
    for the_loop in LOOPS {
        let slow = answer("", &[("file_write", json!({"path": "a.txt", "content": "x"}))]);
        let (url, _) = fake_provider(vec![(slow.0, slow.1, "{SLOW}".to_string() + &slow.2), answer("There.", &[])]);
        let allow = "allow = [\"file.write\"]";
        let testbed = Testbed::new("clock").config(&[allow, &on_model(the_loop, &url, PRICE), ASK, HOME, TOOLS]);
        let mut c = Console::open(&testbed, &["write a file for me"]);
        c.sees("… 1 s");
        c.sees("There.");
        assert_eq!(c.ends(), 0);
    }
}

/// Practice and skills as a person meets them: with questions, and keys that answer them.
#[test]
fn a_person_practises_a_job_and_switches_on_what_came_out() {
    let text = |body: &Value| body["messages"].to_string();
    let turn = |body: &Value| {
        let all = body["messages"].as_array().unwrap();
        let from = all.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
        all[from..].iter().filter(|m| m["role"] == "assistant").count()
    };
    let write = |path: &str, content: &str| {
        answer("", &[read(path), ("file_write", json!({"path": path, "content": content}))])
    };
    let (url, _) = brain(move |body| {
        let has_skill = body["tools"].to_string().contains("Read a skill");
        if text(body).contains("I want a check for this kind of job") {
            return answer("What makes a claim right?", &[]);
        }
        match (text(body).contains("An agent did the jobs in"), turn(body)) {
            (true, 0) => write(
                "skill/SKILL.md",
                "---\nname: claims\ndescription: Use when claims are to be decided.\n---\nGOOD: amendments win.\n",
            ),
            (true, _) => answer("IDEA: amendments win", &[]),
            (false, 0) if has_skill => answer("", &[("skill", json!({"name": "claims"}))]),
            (false, 0 | 1) => {
                write("answer.txt", if text(body).contains("GOOD: amendments") { "right" } else { "wrong" })
            }
            _ => answer("done", &[]),
        }
    });
    let allow = "allow = [\"file.*\"]";
    let testbed = Testbed::apart("sit").config(&[allow, &on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS]);
    let check = "findstr right answer.txt";
    assert_eq!(testbed.call(&["decide the claims"]).code, 0);

    // No check: it says why that will not do, and helps to write one.
    let mut c = Console::open(&testbed, &["practice", "1"]);
    c.sees("Command, or Enter to write one together:");
    thread::sleep(Duration::from_millis(300));
    c.keys("\r");
    c.sees("What makes a claim right?");
    c.prompt();
    c.keys("/exit\r");
    c.sees("When the check is there: harewire practice 1 --check");
    c.ends();

    // Or it takes one.
    let mut c = Console::open(&testbed, &["practice", "1"]);
    c.sees("only a check can say whether a result is right");
    c.sees("Command, or Enter to write one together:");
    thread::sleep(Duration::from_millis(300));
    c.keys(&format!("{check}\r"));
    let said = c.sees("leave it > ");
    assert!(said.contains("at most $") && said.contains("notes may bring scripts"), "{said}");
    thread::sleep(Duration::from_millis(300));
    c.keys("n");
    c.sees("practice was not started");
    assert_eq!(c.ends(), 2);
    assert!(testbed.call(&["practice"]).out.contains("Nothing was practised here yet"));

    let mut c = Console::open(&testbed, &["practice", "1", "--check", check]);
    c.patience = Duration::from_secs(60);
    c.sees("leave it > ");
    thread::sleep(Duration::from_millis(300));
    c.keys("y");
    let said = c.sees("harewire skills on claims");
    assert!(said.contains("Kept as a draft: skills/claims"), "{said}");
    assert_eq!(c.ends(), 0);

    // It shows the notes in full before it asks, and a no is a no.
    for (key, says, code) in [("n", "nothing was switched on", 2), ("y", "The next request uses it", 0)] {
        let mut c = Console::open(&testbed, &["skills", "on", "claims"]);
        let said = c.sees("leave it > ");
        assert!(said.contains("GOOD: amendments win") && said.contains("What it showed: right in"), "{said}");
        thread::sleep(Duration::from_millis(300));
        c.keys(key);
        c.sees(says);
        assert_eq!(c.ends(), code);
        assert_eq!(testbed.call(&["decide the claims", "--check", check]).code, code.min(1) as i32);
    }
}

#[test]
fn a_key_is_typed_without_being_shown_and_kept_for_this_user() {
    let (testbed, name) = (Testbed::new("key"), format!("HAREWIRE_SELFTEST_{}_B", std::process::id()));
    let mut c = Console::open(&testbed, &["key", &name]);
    c.sees("(it is not shown): ");
    thread::sleep(Duration::from_millis(150));
    c.keys("not-a-real-key-123\r");
    let shown = c.sees("Stored in the Windows Credential Manager");
    assert_eq!(c.ends(), 0);
    let kept = harewire::keys::stored(&name);
    let mut c = Console::open(&testbed, &["key", &name, "--forget"]);
    c.sees("Forgotten.");
    assert_eq!(c.ends(), 0);
    assert_eq!((kept.as_deref(), harewire::keys::stored(&name)), (Some("not-a-real-key-123"), None));
    assert!(!shown.contains("not-a-real"), "{shown}");
}

/// A person's evening with a real model. Costs under a cent, so it only runs when asked for; docs/test-report.md says
/// how.
#[test]
#[ignore = "talks to a real provider"]
fn a_real_chat_closed_and_taken_up_again() {
    let plan = std::env::var("HAREWIRE_REAL_PLAN").expect("HAREWIRE_REAL_PLAN is go or commandcode");
    let testbed = Testbed::apart("real-chat"); // nothing lies around in it that a model could take for the right place
    let ran = testbed.call(&["init", &plan]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let open = |args: &[&str]| {
        let mut c = Console::open(&testbed, args);
        c.patience = Duration::from_secs(120);
        c.prompt();
        c
    };
    let mut c = open(&[]);
    c.keys("My favourite animal is the wolverine. Write only its name to animal.txt.\r");
    // It may want to write more than once, and `y` is for one time.
    let mut asked = 0;
    while c.sees_one_of(&["finished, not checked", "this project"]).0 == 1 {
        c.sees("> ");
        c.keys("y");
        asked += 1;
    }
    assert!(asked > 0, "it wrote without asking");
    c.prompt();
    assert!(std::fs::read_to_string(testbed.dir.join("animal.txt")).unwrap().to_lowercase().contains("wolverine"));
    c.keys("Run exactly this command: ping -n 60 127.0.0.1\r");
    c.sees("this project");
    c.sees("> ");
    c.keys("y");
    let tree = tree_with(c.process.dwProcessId, "ping.exe");
    c.keys("\x03");
    c.sees("stopped");
    assert_all_gone(&tree);
    c.prompt();
    c.keys("/exit\r");
    assert_eq!(c.ends(), 0);

    let mut c = open(&["chat"]);
    c.keys("Without using any tool: which animal do I like, in which file is it, and which command did I stop?\r");
    let said = c.sees("finished, not checked").to_lowercase();
    println!("{plan}: {}", said.trim());
    assert!(["wolverine", "animal.txt", "ping"].iter().all(|w| said.contains(w)), "{said}");
    c.prompt();
    c.keys("/undo\r");
    c.sees("animal.txt");
    c.prompt();
    assert!(!testbed.dir.join("animal.txt").exists());
    c.keys("/cost\r");
    println!("{plan}: {}", c.sees("model calls"));
    c.keys("/exit\r");
    assert_eq!(c.ends(), 0);
}

/// A policy says why a person has to decide. Without it they see `? shell git push`, and not that it was their own rule.
#[test]
fn the_reason_for_a_question_reaches_the_person() {
    let rules = r#"
        process.stdin.setEncoding("utf8").on("data", (all) => all.split("\n").filter(Boolean).forEach((line) => {
          const { id, method } = JSON.parse(line);
          const reason = "house rule 7: nothing\u001b[2J is pushed on a Friday";
          const result = method === "hello" ? { id: "my.rules", contract: "policy", version: "1.1" }
            : { allow: false, reason, ask: { grants: [], covers: "" } };
          console.log(JSON.stringify({ jsonrpc: "2.0", id, result }));
        }));
    "#;
    let own = "[policy]\nuse = \"my.rules\"\ncommand = [\"node\", \"rules.mjs\"]\n";
    // Our own policy has nothing to say that the question does not say already.
    for (policy, says) in [(own, true), (ASK, false)] {
        let push = answer("", &[("shell", json!({"command": "echo pushed> pushed.txt"}))]);
        let (url, _) = fake_provider(vec![push, answer("All done.", &[])]);
        let testbed = Testbed::apart("chat-why");
        std::fs::write(testbed.dir.join("rules.mjs"), rules).unwrap();
        let testbed = testbed.config(&[&on_model(LOOPS[0], &url, PRICE), policy, HOME, TOOLS]);
        let mut c = Console::open(&testbed, &["push it please"]);
        let asked = c.sees("n no");
        assert_eq!(asked.contains("why:"), says, "{asked}");
        if says {
            assert!(asked.contains("house rule 7: nothing") && asked.contains("is pushed on a Friday"), "{asked}");
        }
        assert!(!asked.contains("needs a person"), "{asked}");
        c.prompt();
        c.keys("n");
        c.sees("what instead?");
        c.keys("\r");
        c.sees("All done.");
        c.ends();
    }
}
