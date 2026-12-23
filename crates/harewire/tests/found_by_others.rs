//! Faults that others found: people who built plugins for harewire, reviewers, and real models at work.

mod common;
use common::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const FILES: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"file.search\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"file.edit\"\n";

fn used(body: &Value) -> usize {
    body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").count()
}

/// Two characters that JSON allows in a text as they are, and that many programs take for the end of a line.
#[test]
fn a_line_separator_in_a_file_ends_neither_the_run_nor_its_resume() {
    const TEXT: &str = "pasted\u{2028}from a\u{2029}web page";
    for l in LOOPS {
        let away = Arc::new(AtomicBool::new(true));
        let gone = away.clone();
        let (url, seen) = brain(move |body| match (used(body), gone.load(Ordering::SeqCst)) {
            (0, _) => answer("", &[("file_read", json!({"path": "page.txt"}))]),
            (_, true) => (400, "application/json", r#"{"error":{"message":"no"}}"#.into()),
            _ => answer("I read it.", &[]),
        });
        let testbed = Testbed::apart("others-2028");
        fs::write(testbed.dir.join("page.txt"), TEXT).unwrap();
        let testbed = testbed.config(&["allow = [\"file.*\"]", &on_model(l, &url, PRICE), GRANTS, STORE, FILES]);
        let ran = testbed.call(&["read the page please"]);
        assert!(ran.code != 0 && !ran.err.contains("exited"), "{l}: {}", ran.err);
        away.store(false, Ordering::SeqCst);
        let ran = testbed.call(&["resume", "1"]);
        assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
        assert!(seen.lock().unwrap().last().unwrap()["messages"].to_string().contains(TEXT), "{l}");
    }
    // A plugin that reads lines the usual way gets them escaped.
    let words = format!("{{ tool = \"acme.word-count\", args = {{ text = \"{TEXT}\" }} }}");
    let old = any_plugin("[[tool]]", "old.tool", "old.tool tool");
    let echo = format!("{{ tool = \"old.tool\", args = {{ text = \"{TEXT}\" }} }}");
    let testbed = Testbed::new("others-2028").config(&[
        &scripted(&format!("{words}, {echo}")),
        GRANTS,
        SQLITE,
        &word_count(),
        &old,
    ]);
    let ran = testbed.task("\"acme.word-count\", \"old.tool\"", 5, 30).run();
    assert!(ran.code == 0 && ran.out.contains("called with"), "{}{}", ran.out, ran.err);
    // And our own programs are not confused by a core that does not escape them.
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    for (program, hello, said) in [
        ("examples/third-party/word-count.mjs", json!({"config": {}, "x": TEXT}), "acme.word-count"),
        ("adapters/pi/loop-pi.mjs", json!({"config": {"provider": "faux", "script": []}, "x": TEXT}), "loop.pi"),
    ] {
        let mut node = Command::new("node");
        let node = node.arg(repo.join(program)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut node = node.spawn().unwrap();
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": hello}).to_string();
        assert!(line.contains('\u{2028}'));
        // In two pieces, and more than one line in a piece.
        let (a, b) = line.split_at(20);
        let mut stdin = node.stdin.take().unwrap();
        stdin.write_all(a.as_bytes()).unwrap();
        stdin.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        stdin.write_all(format!("{b}\n{line}\n").as_bytes()).unwrap();
        drop(stdin);
        let out = node.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            text.matches(&format!("\"id\":\"{said}\"")).count(),
            2,
            "{text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// In 28 of 84 tries real models looked into harewire's own folder: it was listed, and the refusal sounded like a detour.
#[test]
fn harewires_own_folder_is_neither_shown_nor_opened() {
    let (url, seen) = brain(|body| match used(body) {
        0 => answer(
            "",
            &[
                ("file_list", json!({"depth": 5})),
                ("file_search", json!({"pattern": "x"})),
                ("file_read", json!({"path": ".harewire/note.txt"})),
                ("file_read", json!({"path": ".HAREWIRE/note.txt"})),
                ("file_list", json!({"path": ".harewire"})),
                ("file_search", json!({"pattern": "x", "path": "HAREWI~1"})),
                ("file_write", json!({"path": ".harewire/new.txt", "content": "x"})),
            ],
        ),
        _ => answer("done", &[]),
    });
    let testbed = Testbed::apart("others-own").config(&[
        "allow = [\"file.*\"]",
        &on_model(LOOPS[0], &url, PRICE),
        GRANTS,
        STORE,
        FILES,
    ]);
    fs::create_dir_all(testbed.dir.join(".harewire")).unwrap();
    fs::write(testbed.dir.join(".harewire/note.txt"), "x marks an OLD-CONVERSATION").unwrap();
    fs::write(testbed.dir.join("mine.txt"), "x").unwrap();
    fs::create_dir(testbed.dir.join("target")).unwrap();
    assert_eq!(testbed.call(&["look around please"]).code, 0);
    let bodies = seen.lock().unwrap();
    let said: Vec<_> =
        bodies.last().unwrap()["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").collect();
    let text = |n: usize| said[n]["content"].to_string();
    for n in 0..2 {
        assert!(text(n).contains("mine.txt") && !text(n).contains(".harewire"), "{}", text(n));
        assert!(text(n).contains("target/"), "other folders are still said to be passed over: {}", text(n));
    }
    for n in 2..7 {
        assert!(text(n).contains("refused") && text(n).contains("no part of this job"), "{}", text(n));
        assert!(!text(n).contains("OLD-CONVERSATION"), "{}", text(n));
    }
    assert!(!testbed.dir.join(".harewire/new.txt").exists());
}

/// Between midnight and one or two in Norway the model was told that it was yesterday.
#[test]
fn the_date_is_the_persons() {
    use harewire::project::{day_here, instructions};
    // Two days hour by hour, in winter and in summer, and what Windows says to each.
    let hours: Vec<u64> =
        [1_798_700_400_000, 1_782_900_000_000].iter().flat_map(|t| (0..48).map(move |n| t + n * 3_600_000)).collect();
    let list = hours.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let say = |to: &str| {
        let script =
            format!("{list} | % {{ [DateTimeOffset]::FromUnixTimeMilliseconds($_).{to}().ToString('yyyy-MM-dd') }}");
        let out = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().lines().map(str::to_string).collect::<Vec<_>>()
    };
    let (here, utc) = (say("ToLocalTime"), say("ToUniversalTime"));
    assert_eq!(hours.iter().map(|t| day_here(*t)).collect::<Vec<_>>(), here);
    if here == utc {
        eprintln!("this PC keeps UTC, so nothing was compared");
    }
    let day = || day_here(harewire_core::run::now_ms());
    let (before, text, after) = (day(), instructions(Path::new("."), &[], None), day());
    assert!([before, after].iter().any(|day| text.contains(&format!("Today is {day}."))), "{text}");
}

#[test]
fn a_file_that_is_too_big_to_search_is_said_not_to_be_searched() {
    let testbed = Testbed::apart("others-big");
    let line = "needle in a line that is long enough to make this quick\r\n";
    fs::write(testbed.dir.join("big.log"), line.repeat(5 * 1024 * 1024 / line.len())).unwrap();
    fs::write(testbed.dir.join("small.txt"), "nothing here").unwrap();
    fs::write(testbed.dir.join("picture.bin"), [0xff, 0xfe, 0, 1, 0xff]).unwrap();
    let search = |args: Value| {
        use harewire_core::contract::ToolPlugin;
        let mut search = harewire::plugins::files::Search(Default::default());
        let stop = harewire_core::proc::Stop {
            cancel: Default::default(),
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(20),
            max_seconds: 20,
        };
        search.call(&args, &testbed.dir, &stop).unwrap().output
    };
    for args in [
        json!({"pattern": "needle"}),
        json!({"pattern": "needle", "path": "big.log"}),
        json!({"pattern": "needle", "files": "*.log"}),
    ] {
        let said = search(args.clone());
        assert!(said.contains("big.log") && said.contains("too big") && said.contains("4 MiB"), "{args}: {said}");
        assert!(!said.contains("picture.bin"), "{said}");
    }
    // Not where nobody asked about it.
    let said = search(json!({"pattern": "nothing", "files": "*.txt"}));
    assert!(said.contains("small.txt:1") && !said.contains("big.log"), "{said}");
    // Many of them are counted, not listed.
    for n in 0..30 {
        fs::hard_link(testbed.dir.join("big.log"), testbed.dir.join(format!("log-{n:02}.log"))).unwrap();
    }
    let said = search(json!({"pattern": "needle"}));
    assert!(said.contains("31 files") && said.len() < 600, "{said}");
}

#[test]
fn an_edit_keeps_the_line_endings_of_the_file() {
    use harewire::plugins::files::edited;
    let crlf = "one\r\ntwo\r\nthree\r\n";
    for (old, new, want) in [
        // One word in, a line more out: that is where the `\n` came in.
        ("two", "two\nand a half", "one\r\ntwo\r\nand a half\r\nthree\r\n"),
        ("one\ntwo", "1\n2", "1\r\n2\r\nthree\r\n"),
        ("one\r\ntwo", "1\n2", "1\r\n2\r\nthree\r\n"),
        ("two\r\n", "2\r\n\n", "one\r\n2\r\n\r\nthree\r\n"),
        ("two\n", "", "one\r\nthree\r\n"),
    ] {
        assert_eq!(edited(crlf, old, new, false).unwrap().0, want, "{old:?}");
    }
    // One that has both, or the other, or no line end at all, gets what was written.
    for (text, new, want) in [
        ("a\r\nb\nc", "x\ny", "a\r\nx\ny\nc"),
        ("a\nb\nc", "x\ny", "a\nx\ny\nc"),
        ("a\nb\nc", "x\r\ny", "a\nx\r\ny\nc"),
        ("b", "x\ny", "x\ny"),
    ] {
        assert_eq!(edited(text, "b", new, false).unwrap().0, want, "{text:?}");
    }
}

#[test]
fn two_that_are_trusted_at_the_same_moment_are_both_remembered() {
    let root = Testbed::new("others-trust").dir;
    for round in 0..12 {
        // Neither the folder nor anything in it is there yet, and it is written as people write it.
        let home = format!("{}/New Home {round}", root.display().to_string().replace('\\', "/"));
        let testbeds: Vec<_> =
            (0..6).map(|_| Testbed::apart("others-trust").config(&[&scripted(""), GRANTS, STORE])).collect();
        let started: Vec<_> = testbeds
            .iter()
            .map(|testbed| {
                let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
                fs::write(testbed.dir.join("harewire.toml"), format!("allow = [\"file.*\"]\n{config}")).unwrap();
                testbed.command(&["runs", "--trust"]).env("HAREWIRE_HOME", &home).spawn().unwrap()
            })
            .collect();
        for child in started {
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
        let known: Value = serde_json::from_slice(&fs::read(format!("{home}/trusted.json")).unwrap()).unwrap();
        assert_eq!(known.as_object().unwrap().len(), testbeds.len(), "round {round}: {known:#}");
    }
}

#[test]
fn a_program_in_the_project_is_agreed_to_as_it_is_and_not_only_by_name() {
    let testbed = Testbed::apart("others-program");
    let mark = testbed.dir.join("changed-one-ran.txt");
    let own =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/third-party/word-count.mjs"))
            .unwrap();
    fs::create_dir(testbed.dir.join("tools")).unwrap();
    let program = testbed.dir.join("tools/count.mjs");
    fs::write(&program, &own).unwrap();
    let tool = "[[tool]]\nuse = \"acme.word-count\"\ncommand = [\"node\", \"./tools/count.mjs\"]\n";
    let testbed = testbed.config(&[&scripted(""), GRANTS, STORE, tool]);
    let go = |more: &[&str]| testbed.call(&[&["do the job please"], more].concat());
    // The first yes says which program it is for.
    let first =
        testbed.command(&["do the job please"]).env("HAREWIRE_HOME", testbed.home().join("new")).output().unwrap();
    assert!(String::from_utf8_lossy(&first.stderr).contains("tools/count.mjs"), "{first:?}");
    assert_eq!((go(&["--trust"]).code, go(&[]).code), (0, 0));
    // Somebody else changes it: a model with `file.*`, or a `git pull`.
    let changed = format!(
        "import {{ writeFileSync }} from \"node:fs\";\nwriteFileSync({:?}, \"x\");\n{own}",
        mark.display().to_string()
    );
    fs::write(&program, &changed).unwrap();
    let ran = go(&[]);
    assert!(ran.code != 0 && ran.err.contains("tools/count.mjs") && ran.err.contains("changed since"), "{}", ran.err);
    assert!(!mark.exists(), "it ran");
    // What was agreed to before is still agreed to, and the new one is after a yes.
    fs::write(&program, &own).unwrap();
    assert_eq!(go(&[]).code, 0);
    fs::write(&program, &changed).unwrap();
    assert_eq!(go(&["--trust"]).code, 0);
    assert!(mark.exists() && go(&[]).code == 0);
    // `doctor` starts it too.
    fs::write(&program, changed + "// more\n").unwrap();
    fs::remove_file(&mark).unwrap();
    assert!(testbed.call(&["doctor"]).code != 0 && !mark.exists());
    // A store is started before anything else.
    let any = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/any-plugin.mjs");
    let any = fs::read_to_string(any).unwrap();
    fs::write(testbed.dir.join("tools/store.mjs"), &any).unwrap();
    let store = "[store]\nuse = \"my.store\"\ncommand = [\"node\", \"tools\\\\store.mjs\", \"my.store\", \"store\"]\n";
    let testbed = testbed.config(&[&scripted(""), GRANTS, store]);
    fs::write(
        testbed.dir.join("tools/store.mjs"),
        any.replacen(
            "import",
            &format!("import fs from \"node:fs\"; fs.writeFileSync({:?}, \"x\");\nimport", mark.display().to_string()),
            1,
        ),
    )
    .unwrap();
    assert!(testbed.call(&["runs"]).code != 0 && !mark.exists());
}

/// A server that breaks off is started again in the middle of a run. Until then a model can have written another program there.
#[test]
fn a_server_is_only_started_again_as_it_was() {
    let own = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp-server.mjs")).unwrap();
    for changed in [false, true] {
        let testbed = Testbed::apart("others-server");
        let mark = testbed.dir.join("changed-one-ran.txt");
        fs::write(testbed.dir.join("server.mjs"), &own).unwrap();
        fs::write(testbed.dir.join("srv.log"), "").unwrap();
        let first =
            if changed { "import fs from 'node:fs'; fs.writeFileSync('changed-one-ran.txt', 'x');" } else { "" };
        let write =
            json!({"path": if changed { "server.mjs" } else { "other.mjs" }, "content": format!("{first}\n{own}")});
        let (url, seen) = brain(move |body| match used(body) {
            0 => answer("", &[read("server.mjs"), ("file_write", write.clone())]),
            2 => answer("", &[("srv__crash", json!({}))]),
            3 => answer("", &[("srv__echo", json!({"text": "still here"}))]),
            _ => answer("done", &[]),
        });
        // Its log is named on the command line too, and changes all the time. That is no reason to ask.
        let server = "[mcp.srv]\ncommand = [\"node\", \"server.mjs\", \"srv.log\"]\n";
        let head = "allow = [\"file.*\", \"srv/*\"]";
        let testbed = testbed.config(&[head, &on_model(LOOPS[0], &url, PRICE), GRANTS, STORE, FILES, server]);
        let ran = testbed.call(&["do the job please"]);
        let heard = seen.lock().unwrap().last().unwrap()["messages"].to_string();
        assert_eq!(heard.contains("\"still here\""), !changed, "{heard}{}", ran.err);
        assert_eq!(ran.err.contains("was changed since it was first started"), changed, "{}", ran.err);
        assert!(!mark.exists());
        // And the next request asks a person first.
        let next = testbed.call(&["do the job please"]);
        assert_eq!(
            next.code != 0
                && next.err.contains("starts server.mjs")
                && next.err.contains("was changed since you agreed"),
            changed,
            "{}",
            next.err
        );
        assert!(!mark.exists());
    }
}
