//! The same demands on every loop that talks to a model: `loop.native` and `loop.pi`, against a provider
//! in this test that streams, stumbles, hangs up and refuses.

mod common;
use common::*;
use harewire::{project::Project, setup::build};
use harewire_core::{
    assembly::PluginSet,
    contract::*,
    proc::Cancel,
    run::{Checked, Outcome, Status, Task, resume, say, start},
};
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::process::CommandExt,
    time::{Duration, Instant},
};

fn read(path: &str) -> (&'static str, Value) {
    ("file_read", json!({"path": path}))
}
fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}

/// A test project whose loop talks to `replies`.
fn testbed(
    the_loop: &str,
    more: &str,
    replies: Vec<Reply>,
) -> (Testbed, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let (url, seen) = fake_provider(replies);
    let testbed = Testbed::new("loops").config(&[&on_model(the_loop, &url, more), GRANTS, SQLITE, TOOLS]).task(
        r#""file.read", "file.write", "shell""#,
        10,
        60,
    );
    (testbed, seen)
}

fn plugins(testbed: &Testbed) -> PluginSet {
    build(&Project::load(&testbed.dir.join("harewire.toml")).unwrap()).unwrap()
}

fn task(testbed: &Testbed, goal: &str) -> Task {
    Task { goal: goal.into(), ..harewire::load_task(&testbed.dir.join("task.toml")).unwrap() }
}

fn quiet(_: &Event) {}

fn go(plugins: &mut PluginSet, task: Task) -> Outcome {
    start(plugins, task, Cancel::default(), &mut quiet).unwrap()
}

/// Every request is a conversation a strict provider takes: each call answered once, in order, and nothing else.
fn assert_well_formed(body: &Value) {
    let mut open: Vec<String> = vec![];
    for m in body["messages"].as_array().unwrap() {
        if m["role"] == "tool" {
            assert_eq!(Some(m["tool_call_id"].as_str().unwrap()), open.first().map(String::as_str), "{body:#}");
            open.remove(0);
            continue;
        }
        assert!(open.is_empty(), "unanswered {open:?} in {body:#}");
        let calls = m["tool_calls"].as_array().into_iter().flatten();
        open = calls.map(|c| c["id"].as_str().unwrap().to_string()).collect();
    }
    assert!(open.is_empty(), "unanswered {open:?} in {body:#}");
}

#[test]
fn work_is_done_counted_and_priced() {
    for l in LOOPS {
        let first = answer("Writing.", &[write("a.txt", "blåbær 🐇"), read("a.txt")]);
        let (testbed, seen) = testbed(l, PRICE, vec![first, answer("All done: blåbær 🐇.", &[])]);
        let ran = testbed.run();
        assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
        assert_eq!(fs::read_to_string(testbed.ws("a.txt")).unwrap(), "blåbær 🐇", "{l}");

        let (one, two) = (sent(&seen, 0), sent(&seen, 1));
        assert_well_formed(&one);
        assert_well_formed(&two);
        assert_eq!(one["model"], "test-model");
        assert_eq!(one["max_tokens"], 1000, "{l}");
        assert!(
            two.to_string().contains("wrote 13 bytes") && two.to_string().contains(r#""blåbær 🐇\n[1 line, 2 words]""#),
            "{l}: {two:#}"
        );
        // DeepSeek refuses a tool turn that comes back without its thinking.
        assert!(two.to_string().contains("\"reasoning_content\":\"hm \""), "{l}: {two:#}");
        // One id for the whole conversation, which some providers require.
        let id = ran.id();
        for request in seen.lock().unwrap().iter() {
            let header = request.lines().find(|h| h.to_lowercase().starts_with("x-session:")).unwrap_or_default();
            assert!(header.ends_with(&id), "{l}: {header:?}");
        }

        let events = testbed.events(&id);
        let used: Vec<Used> = events
            .iter()
            .filter(|e| e.kind == "said")
            .map(|e| serde_json::from_value(e.data["used"].clone()).unwrap())
            .collect();
        assert_eq!(used.len(), 2, "{l}");
        for u in used {
            assert_eq!((u.input, u.cached, u.output, u.estimated), (1000, 400, 100, false), "{l}");
            assert!((u.usd.unwrap() - 0.00084).abs() < 1e-9, "{l}: {:?}", u.usd);
        }
        let end = &events.last().unwrap().data;
        assert_eq!((end["text"].as_str(), end["tokens"].as_u64()), (Some("All done: blåbær 🐇."), Some(2200)), "{l}");
        assert_eq!(end["checked"], "no", "{l}: nobody checked, and it says so");
    }
}

#[test]
fn a_chat_goes_on_after_closing_and_with_the_other_loop() {
    for (l, other) in [(LOOPS[0], LOOPS[1]), (LOOPS[1], LOOPS[0])] {
        let (testbed, seen) = testbed(
            l,
            "",
            vec![
                answer("", &[write("code.txt", "the word is marmalade")]),
                answer("Saved.", &[]),
                answer("It is marmalade.", &[]),
                answer("Still marmalade.", &[]),
                answer("", &[read("code.txt")]),
                answer("I looked again.", &[]),
            ],
        );
        let first = go(&mut plugins(&testbed), task(&testbed, "remember the word"));
        assert_eq!((first.status, &first.text[..]), (Status::Done, "Saved."), "{l}");

        // Closed and opened again: new plugins, a new adapter, only the log is left.
        let mut again = plugins(&testbed);
        let speak = |plugins: &mut PluginSet, text: &str| {
            let o = say(plugins, &first.run, task(&testbed, text), Cancel::default(), &mut quiet).unwrap();
            assert_eq!(o.status, Status::Done, "{l}: {}", o.text);
            o.text
        };
        assert_eq!(speak(&mut again, "which word?"), "It is marmalade.", "{l}");
        let body = sent(&seen, 2);
        assert_well_formed(&body);
        let text = body.to_string();
        assert!(
            ["remember the word", "the word is marmalade", "Saved.", "which word?"].iter().all(|w| text.contains(w)),
            "{l}: {text}"
        );

        // The same process, a second message.
        assert_eq!(speak(&mut again, "sure?"), "Still marmalade.", "{l}");
        assert!(sent(&seen, 3).to_string().contains("It is marmalade."), "{l}");

        // Another loop takes over and knows all of it, tool calls included.
        let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
        let url = config.split("url = \"").nth(1).unwrap().split('"').next().unwrap().to_string();
        let testbed = testbed.config(&[&on_model(other, &url, ""), GRANTS, SQLITE, TOOLS]);
        let o = say(&mut plugins(&testbed), &first.run, task(&testbed, "look again"), Cancel::default(), &mut quiet)
            .unwrap();
        assert_eq!((o.status, &o.text[..]), (Status::Done, "I looked again."), "{l} to {other}: {}", o.text);
        for n in [4, 5] {
            let body = sent(&seen, n);
            assert_well_formed(&body);
            let text = body.to_string();
            let known = ["remember the word", "the word is marmalade", "which word?", "Still marmalade.", "look again"];
            assert!(known.iter().all(|w| text.contains(w)), "{l} to {other}: {text}");
        }
    }
}

#[test]
fn hiccups_are_retried_and_nothing_is_done_twice() {
    for l in LOOPS {
        let full = answer("This one is complete.", &[]);
        let half = |r: &Reply, end: &str| {
            (r.0, r.1, r.2.replacen("\"finish_reason\":\"", &format!("{end}\"finish_reason\":\""), 1))
        };
        // The call is complete, but the answer it is in is not: it must not run on half an answer.
        let broken_call = half(&answer("", &[write("twice.txt", "x")]), "{CUT}");
        let (testbed, seen) = testbed(
            l,
            "",
            vec![
                (429, "application/json\r\nRetry-After: 0", r#"{"error":{"message":"rate limit, slow down"}}"#.into()),
                (503, "application/json", r#"{"error":{"message":"overloaded"}}"#.into()),
                answer("", &[write("once.txt", "x")]),
                broken_call,
                half(&full, "{CUT}"),
                full,
            ],
        );
        let ran = testbed.run();
        assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
        assert!(ran.out.contains("This one is complete."), "{l}: {}", ran.out);
        let events = testbed.events(&ran.id());
        let count = |kind: &str| events.iter().filter(|e| e.kind == kind).count();
        assert_eq!((count("tool.intent"), count("said")), (1, 2), "{l}: {}", ran.out);
        assert!(testbed.ws("once.txt").exists() && !testbed.ws("twice.txt").exists(), "{l}");
        assert_eq!(seen.lock().unwrap().len(), 6, "{l}");
        assert_well_formed(&sent(&seen, 5));
    }
}

#[test]
fn a_provider_that_says_when_to_come_back_is_not_asked_before() {
    for l in LOOPS {
        let busy = (429, "application/json\r\nRetry-After: 2", r#"{"error":{"message":"slow down"}}"#.to_string());
        let (testbed, seen) = testbed(l, "", vec![busy, answer("Hello.", &[])]);
        let began = Instant::now();
        let o = go(&mut plugins(&testbed), task(&testbed, "hi"));
        assert_eq!((o.status, &o.text[..], seen.lock().unwrap().len()), (Status::Done, "Hello.", 2), "{l}");
        assert!(began.elapsed() >= Duration::from_secs(2), "{l} came back after {:?}", began.elapsed());
    }
}

#[test]
fn a_model_that_was_cut_off_hears_why_before_it_tries_again() {
    for l in LOOPS {
        let long = answer("", &[("file_write", json!({"path": "a.txt", "content": "x"}))]);
        let cut = (long.0, long.1, long.2.replace("\"finish_reason\":\"tool_calls\"", "\"finish_reason\":\"length\""));
        assert_ne!(cut.2, long.2);
        let (testbed, seen) = testbed(l, "", vec![cut, answer("In small pieces.", &[])]);
        let o = go(&mut plugins(&testbed), task(&testbed, "write something long"));
        assert_eq!((o.status, &o.text[..]), (Status::Done, "In small pieces."), "{l}");
        assert!(!testbed.ws("a.txt").exists(), "{l}: half a thought was carried out");
        let told = sent(&seen, 1)["messages"].as_array().unwrap().last().unwrap().clone();
        assert!(told["role"] == "user" && told["content"].to_string().contains("smaller pieces"), "{l}: {told}");
    }
}

#[test]
fn a_provider_that_wants_a_long_wait_ends_the_run_instead_of_hanging() {
    for l in LOOPS {
        let busy = (429, "application/json\r\nRetry-After: 600", r#"{"error":{"message":"slow down"}}"#.to_string());
        let (testbed, seen) = testbed(l, "", vec![busy]);
        let o = go(&mut plugins(&testbed), task(&testbed, "hi"));
        assert_eq!((o.status, seen.lock().unwrap().len()), (Status::Failed, 1), "{l}");
        assert!(o.text.contains("wait 10 minutes"), "{l}: {}", o.text);
    }
}

#[test]
fn a_provider_that_says_no_ends_the_run_and_it_can_go_on_later() {
    for l in LOOPS {
        let no = |status, text: &str| (status, "application/json", json!({"error": {"message": text}}).to_string());
        for (status, text) in [(401, "invalid key"), (400, "nonsense in the request"), (402, "please pay")] {
            let (testbed, seen) = testbed(
                l,
                "",
                vec![answer("", &[write("a.txt", "x")]), no(status, text), answer("Now it worked.", &[])],
            );
            let ran = testbed.run();
            assert!(
                ran.code == 1 && ran.out.contains("FAILED") && ran.out.contains(text),
                "{l} {status}: {}{}",
                ran.out,
                ran.err
            );
            assert_eq!(seen.lock().unwrap().len(), 2, "{l} {status}: it was tried again");
            let again = testbed.resume(&ran.id());
            assert!(
                again.code == 0 && again.out.contains("Now it worked."),
                "{l} {status}: {}{}",
                again.out,
                again.err
            );
            assert!(!again.out.contains("tool.intent"), "{l} {status}");
            assert_well_formed(&sent(&seen, 2));
        }
    }
}

#[test]
fn token_and_money_budgets_stop_a_run() {
    for l in LOOPS {
        let busy = || (0..10).map(|n| answer("", &[write("a.txt", &format!("{n}"))])).collect::<Vec<_>>();
        for (limit, says, answers) in [
            ("max_tokens = 2500", "token budget used up (2500 tokens)", 3),
            ("max_usd = 0.002", "money budget used up ($0.002)", 3),
        ] {
            let (testbed, seen) = testbed(l, PRICE, busy());
            let file = testbed.dir.join("task.toml");
            fs::write(&file, fs::read_to_string(&file).unwrap() + limit).unwrap();
            let ran = testbed.run();
            assert!(
                ran.code == 1 && ran.out.contains("BUDGET") && ran.out.contains(says),
                "{l} {limit}: {}{}",
                ran.out,
                ran.err
            );
            assert_eq!(seen.lock().unwrap().len(), answers, "{l} {limit}");
        }
        // 1100 of 1500 are gone, so the second answer may only be 400 long.
        let (testbed, seen) = testbed(l, PRICE, busy());
        let file = testbed.dir.join("task.toml");
        fs::write(&file, fs::read_to_string(&file).unwrap() + "max_tokens = 1500").unwrap();
        testbed.run();
        assert_eq!(sent(&seen, 1)["max_tokens"], 400, "{l}");

        // A price nobody knows cannot be kept to. It says so instead of counting it as free.
        let (testbed, _) = self::testbed(l, "", busy());
        let file = testbed.dir.join("task.toml");
        fs::write(&file, fs::read_to_string(&file).unwrap() + "max_usd = 1.0").unwrap();
        let ran = testbed.run();
        assert!(ran.code == 1 && ran.out.contains("price of `test-model` is not known"), "{l}: {}{}", ran.out, ran.err);
        assert!(ran.out.contains("price unknown"), "{l}: {}", ran.out);
    }
}

fn checked(testbed: &Testbed, check: &str, fixes: u32) -> Task {
    Task { checks: vec![harewire::project::check(check)], max_fixes: fixes, ..task(testbed, "make ok.txt say right") }
}

#[test]
fn a_failed_check_goes_back_to_the_model_until_it_passes() {
    for l in LOOPS {
        let (testbed, seen) = testbed(
            l,
            "",
            vec![
                answer("", &[write("ok.txt", "wrong")]),
                answer("Finished!", &[]),
                answer("", &[write("ok.txt", "right")]),
                answer("Fixed.", &[]),
            ],
        );
        let o = go(&mut plugins(&testbed), checked(&testbed, "type ok.txt & findstr right ok.txt", 2));
        assert_eq!((o.status, o.checked, &o.text[..]), (Status::Done, Checked::Passed, "Fixed."), "{l}");
        let told = sent(&seen, 2);
        assert_well_formed(&told);
        let last = told["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(last["role"], "user", "{l}");
        let text = last["content"].to_string();
        assert!(text.contains("findstr right ok.txt") && text.contains("wrong"), "{l}: {text}");
    }
}

#[test]
fn work_that_never_passes_its_check_is_failed_whatever_the_model_says() {
    for l in LOOPS {
        let claims = (0..5).map(|n| answer(&format!("Definitely done now, try {n}."), &[])).collect();
        let (testbed, seen) = testbed(l, "", claims);
        let o = go(&mut plugins(&testbed), checked(&testbed, "exit 7", 2));
        assert_eq!((o.status, o.checked), (Status::Failed, Checked::Failed), "{l}");
        assert!(o.text.contains("`exit 7` still fails after 3 tries"), "{l}: {}", o.text);
        assert_eq!(seen.lock().unwrap().len(), 3, "{l}");
        // Resuming is asking for more tries, and the model hears about the last failure too.
        let o = resume(&mut plugins(&testbed), &o.run, Cancel::default(), &mut |_: &Event| {}).unwrap();
        assert_eq!((o.status, seen.lock().unwrap().len()), (Status::Failed, 5), "{l}: {}", o.text);
    }
}

/// Leaves a line in ran.txt each time it really runs, then sits there with a child of a child.
const SLOW: &str = "echo x>>ran.txt& cmd /c ping -n 60 127.0.0.1";

#[test]
fn a_hard_kill_in_the_middle_of_a_command_is_survived() {
    for l in LOOPS {
        let slow = answer("", &[("shell", json!({"command": SLOW})), read("ran.txt")]);
        let (testbed, seen) = testbed(l, "", vec![slow, answer("I checked.", &[])]);
        let mut child = testbed.command(&["run", "task.toml"]).creation_flags(0x200).spawn().unwrap();
        let out = follow(&mut child);
        let tree = tree_with(child.id(), "ping.exe");
        let id = wait_for("run id", || run_id(&out.lock().unwrap()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_all_gone(&tree);

        let ran = testbed.resume(&id);
        assert!(ran.code == 0 && ran.out.contains("I checked."), "{l}: {}{}", ran.out, ran.err);
        assert_eq!(fs::read_to_string(testbed.ws("ran.txt")).unwrap().lines().count(), 1, "{l}: it ran again");
        let body = sent(&seen, 1);
        assert!(body.to_string().contains("outcome unknown"), "{l}: {body:#}");
        // The second call was never reached. Whichever way a loop says that, the conversation has to be whole.
        assert_well_formed(&body);
    }
}

#[test]
fn stopping_ends_a_model_call_that_hangs_and_the_chat_goes_on() {
    for l in LOOPS {
        let mut hang = answer("I will think about this for a long time", &[]);
        hang.2 = hang.2.replacen("\"finish_reason\":\"", "{HANG}\"finish_reason\":\"", 1);
        let (testbed, seen) = testbed(l, "", vec![hang, answer("Here again.", &[])]);
        let mut plugins = plugins(&testbed);
        let cancel = Cancel::default();
        let (button, began) = (cancel.clone(), Instant::now());
        let press = std::thread::spawn(move || {
            wait_for("the request", || (!seen.lock().unwrap().is_empty()).then_some(()));
            std::thread::sleep(Duration::from_millis(300));
            button.cancel();
            seen
        });
        let o = start(&mut plugins, task(&testbed, "think"), cancel, &mut quiet).unwrap();
        let seen = press.join().unwrap();
        assert_eq!(o.status, Status::Cancelled, "{l}: {}", o.text);
        assert!(began.elapsed() < Duration::from_secs(8), "{l}: took {:?}", began.elapsed());
        let o = say(&mut plugins, &o.run, task(&testbed, "are you there?"), Cancel::default(), &mut quiet).unwrap();
        assert_eq!((o.status, &o.text[..]), (Status::Done, "Here again."), "{l}: {}", o.text);
        assert_well_formed(&sent(&seen, 1));
        assert!(sent(&seen, 1).to_string().contains("are you there?"), "{l}");
    }
}

#[test]
fn a_run_that_failed_in_the_middle_can_be_resumed_with_the_other_loop() {
    let no = (401, "application/json", r#"{"error":{"message":"no"}}"#.to_string());
    let (testbed, seen) =
        testbed(LOOPS[0], "", vec![answer("", &[write("a.txt", "x")]), no, answer("Taken over.", &[])]);
    let ran = testbed.run();
    let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
    let url = config.split("url = \"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let testbed = testbed.config(&[&on_model(LOOPS[1], &url, ""), GRANTS, SQLITE, TOOLS]);
    let o = resume(&mut plugins(&testbed), &ran.id(), Cancel::default(), &mut quiet).unwrap();
    assert_eq!((o.status, &o.text[..]), (Status::Done, "Taken over."), "{}", o.text);
    assert_well_formed(&sent(&seen, 2));
}
