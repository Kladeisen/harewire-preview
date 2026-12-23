//! The core's promises about tools: policy first, intent before effect, inside the workspace,
//! within budget, once per call id, and no keys.

mod common;
use common::*;
use harewire_core::{
    assembly::{Config, Registry, compose},
    contract::*,
    proc::{Cancel, Stop},
    run::{Status, Task, start},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

// ---- plugins written in this test, added to the registry without touching the core ---------

/// Counts its calls, and looks at the store from outside while it runs.
struct Probe;
static CALLS: AtomicU32 = AtomicU32::new(0);
impl ToolPlugin for Probe {
    fn spec(&self) -> ToolSpec {
        ToolSpec { description: "probe".into(), effect: Effect::Exec, parameters: json!({}), ..Default::default() }
    }
    fn call(&mut self, _: &Value, workspace: &Path, _: &Stop) -> Result<ToolReply, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        // A second connection sees only what is committed.
        let db = rusqlite::Connection::open(workspace.join("../t.db")).unwrap();
        let mut q = db.prepare("SELECT kind FROM events ORDER BY seq").unwrap();
        let kinds: Vec<String> = q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        Ok(ToolReply::ok(kinds.join(" ")))
    }
}

/// Asks for the same call id twice, then for another one.
struct Repeater;
impl LoopPlugin for Repeater {
    fn run(&mut self, _: &Job, host: &mut dyn Host) -> Result<String, LoopError> {
        host.step()?;
        let first = host.tool("same", "probe", &json!({}))?;
        let again = host.tool("same", "probe", &json!({}))?;
        assert!(!first.is_error && again.is_error && again.output.contains("not run again"), "{again:?}");
        Ok(first.output)
    }
}

fn testbed_config(testbed: &Testbed, the_loop: &str) -> Config {
    let toml = format!("{the_loop}\n{GRANTS}{SQLITE}[[tool]]\nuse = \"probe\"\n");
    let mut cfg: Config = toml::from_str(&toml).unwrap();
    cfg.dir = testbed.dir.clone();
    cfg
}

fn registry() -> Registry {
    let mut r = harewire::plugins::registry();
    let m = |id: &str, contract| Manifest { id: id.into(), contract, version: Version(1, 0), needs: vec![] };
    r.add(m("probe", Contract::Tool), |_, _| Ok(Plugin::Tool(Box::new(Probe))));
    r.add(m("repeater", Contract::Loop), |_, _| Ok(Plugin::Loop(Box::new(Repeater))));
    r
}

#[test]
fn denied_never_runs_intent_is_committed_first_and_a_call_id_runs_once() {
    let testbed = Testbed::new("probe").config(&[&scripted(""), GRANTS, SQLITE]); // for reading events back
    let cfg = testbed_config(&testbed, "[loop]\nuse = \"repeater\"\n");
    let one_call = testbed_config(&testbed, &scripted(r#"{ tool = "probe", args = {} }"#));
    let task = |grants: &[&str]| Task {
        goal: "g".into(),
        workspace: testbed.dir.join("ws"),
        grants: grants.iter().map(|s| s.to_string()).collect(),
        max_steps: 3,
        max_seconds: 30,
        ..Default::default()
    };
    let go = |cfg: &Config, t: Task| {
        start(&mut compose(cfg, &registry()).unwrap(), t, Cancel::default(), &mut |_: &Event| {}).unwrap()
    };

    // No grants, someone else's grant, almost its name: all denied, and the tool was never entered.
    for grants in [&[][..], &["shell"], &["prob"], &["probe "], &["PROBE"], &["*"]] {
        let end = go(&one_call, task(grants));
        assert_eq!((end.status, &end.text[..]), (Status::Done, "denied: `probe` is not granted to this task"));
        assert!(!testbed.kinds(&end.run).contains(&"tool.intent".to_string()));
    }
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "a denied tool ran");

    // Granted: while the tool runs, its intent is already committed and its outcome is not.
    fs::remove_file(testbed.dir.join("t.db")).unwrap();
    let end = go(&cfg, task(&["probe"]));
    assert_eq!(end.text, "run.created run.started told step tool.intent");
    assert_eq!(CALLS.load(Ordering::SeqCst), 1, "the repeated call id ran again");
    let kinds = testbed.kinds(&end.run);
    assert_eq!(kinds[4..], ["tool.intent", "tool.outcome", "tool.repeat", "run.finished"]);
}

#[test]
fn a_denial_reaches_the_model_as_a_tool_error() {
    let script =
        r#"{ calls = [{ tool = "shell", args = { command = "echo ran> ran.txt" } }] }, { say = "ok, I could not" }"#;
    let testbed = Testbed::new("denial").config(&[&pi(script), GRANTS, SQLITE, TOOLS]).task(r#""file.read""#, 5, 60);
    let ran = testbed.run();
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    assert!(!testbed.ws("ran.txt").exists());
    let events = testbed.events(&ran.id());
    let heard = events.iter().find(|e| e.kind == "tool.denied").unwrap();
    assert_eq!(heard.data["output"], "denied: `shell` is not granted to this task");
    assert!(events.iter().all(|e| e.kind != "loop.saved"), "pi keeps a second history again");
}

#[test]
fn file_tools_cannot_leave_the_workspace() {
    let testbed = Testbed::new("escape");
    let outside = testbed.dir.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "TOP SECRET").unwrap();
    // A junction needs no special rights, so it is the link an attacker would use.
    let link = |name: &str, to: &Path| {
        let made = Command::new("cmd").args(["/C", "mklink", "/J"]).arg(testbed.ws(name)).arg(to).output().unwrap();
        assert!(made.status.success(), "{made:?}");
    };
    link("door", &outside);
    link("dangling", &testbed.dir.join("not-yet"));
    let absolute = slash(&outside.join("secret.txt"));
    let paths = [
        "../outside/secret.txt",
        "a/../../outside/secret.txt",
        "door/secret.txt",
        "door/../outside/secret.txt",
        "door/newdir/x.txt",
        "dangling/new.txt",
        &absolute,
        "//?/C:/Windows/win.ini",
        "/Windows/win.ini",
        "t.txt:stream",
    ];
    let steps: Vec<_> = paths
        .iter()
        .flat_map(|p| {
            [
                format!(r#"{{ tool = "file.read", args = {{ path = "{p}" }} }}"#),
                format!(r#"{{ tool = "file.write", args = {{ path = "{p}", content = "OVERWRITTEN" }} }}"#),
            ]
        })
        .collect();
    let testbed = testbed.config(&[&scripted(&steps.join(", ")), GRANTS, SQLITE, TOOLS]).task(
        r#""file.read", "file.write""#,
        50,
        60,
    );
    let ran = testbed.run();
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let events = testbed.events(&ran.id());
    let outcomes: Vec<_> = events.iter().filter(|e| e.kind == "tool.outcome").collect();
    assert_eq!(outcomes.len(), 2 * paths.len());
    for o in outcomes {
        assert_eq!(o.data["is_error"], true, "{}", o.data);
    }
    assert!(!ran.out.contains("TOP SECRET"));
    assert_eq!(fs::read_to_string(outside.join("secret.txt")).unwrap(), "TOP SECRET");
    assert!(!testbed.dir.join("not-yet").exists() && !outside.join("newdir").exists());
}

#[test]
fn step_and_time_budgets_hold_even_against_a_loop_that_ignores_them() {
    // pi has no turn limit of its own: ten turns wanted, three allowed.
    let turn = r#"{ calls = [{ tool = "file_read", args = { path = "a.txt" } }] }"#;
    let testbed = Testbed::new("steps").config(&[&pi(&[turn; 10].join(", ")), GRANTS, SQLITE, TOOLS]).task(
        r#""file.read""#,
        3,
        60,
    );
    let ran = testbed.run();
    assert!(ran.code == 1 && ran.out.contains("BUDGET after 3 steps"), "{}{}", ran.out, ran.err);
    assert_eq!(testbed.kinds(&ran.id()).iter().filter(|k| *k == "tool.intent").count(), 3);
    let again = testbed.resume(&ran.id());
    assert!(again.code == 2 && again.err.contains("used up its budget"), "{}", again.err);

    // A tool that runs too long.
    let testbed = Testbed::new("time")
        .config(&[
            &scripted(r#"{ tool = "shell", args = { command = "ping -n 60 127.0.0.1" } }"#),
            GRANTS,
            SQLITE,
            TOOLS,
        ])
        .task(r#""shell""#, 3, 1);
    let began = Instant::now();
    let ran = testbed.run();
    assert!(ran.out.contains("shell outcome unknown") && ran.out.contains("time budget used up (1 s)"), "{}", ran.out);
    assert!(ran.out.contains("[killed:") && ran.out.contains("BUDGET") && !ran.out.contains("tool.outcome"));
    assert!(testbed.resume(&ran.id()).err.contains("used up its budget"));
    assert!(began.elapsed() < Duration::from_secs(8), "took {:?}", began.elapsed());

    // A loop that hangs and ignores `cancel`.
    let hung = any_plugin("[loop]", "x.loop", "x.loop loop 1.0 hang");
    let testbed = testbed.config(&[&hung, GRANTS, SQLITE, TOOLS]);
    let began = Instant::now();
    let ran = testbed.run();
    assert!(ran.code == 1 && ran.out.contains("BUDGET"), "{}{}", ran.out, ran.err);
    assert!(began.elapsed() < Duration::from_secs(10), "took {:?}", began.elapsed());

    // A loop that uses tools without asking for a step gets nothing done.
    let greedy = any_plugin("[loop]", "x.loop", "x.loop loop 1.0 greedy");
    let testbed = testbed.config(&[&greedy, GRANTS, SQLITE, TOOLS]).task(r#""file.write""#, 3, 30);
    let ran = testbed.run();
    assert!(ran.out.contains("must ask for a step") && !testbed.ws("x.txt").exists(), "{}", ran.out);
}

#[test]
fn norwegian_letters_survive_the_shell() {
    let steps = r#"{ tool = "file.write", args = { path = "blåbær.txt", content = "æøå" } },
        { tool = "shell", args = { command = "dir /b bl* & type blåbær.txt" } }"#;
    let testbed = Testbed::new("letters").config(&[&scripted(&steps.replace('\n', " ")), GRANTS, SQLITE, TOOLS]).task(
        r#""file.write", "shell""#,
        3,
        30,
    );
    let events = testbed.events(&testbed.run().id());
    let said = &events.iter().rfind(|e| e.kind == "tool.outcome").unwrap().data["output"];
    assert_eq!(said, "blåbær.txt\r\næøå"); // dir writes the code page, the file is UTF-8
}

// ---- keys ----------------------------------------------------------------------------------

const KEY: &str = "sk-SENTINEL-0123456789";
const NAME: &str = "HAREWIRE_TEST_KEY";

/// loop.pi on its real OpenCode Go provider and HTTP client, pointed at a server in this test.
fn pi_http(url: &str) -> String {
    pi("")
        .replace("\"--permission\"", "\"--permission\", \"--allow-net\"")
        .replace("[loop.config]", &format!("env = [\"{NAME}\"]\n[loop.config]"))
        .replace("provider = \"faux\"\nscript = []", &format!(
            "provider = \"opencode-go\"\nmodel = \"deepseek-v4.1-flash\"\nkey_env = \"{NAME}\"\nbase_url = \"{url}\""))
}

fn run_with_key(testbed: &Testbed) -> Ran {
    let mut c = testbed.command(&["run", "task.toml"]);
    c.env(NAME, KEY).env("OPENCODE_GO_API_KEY", KEY);
    finish(c)
}

/// The key is in no output and in no file harewire wrote, database included.
fn assert_key_nowhere(testbed: &Testbed, ran: &Ran) {
    assert!(!ran.out.contains(KEY) && !ran.err.contains(KEY), "{}{}", ran.out, ran.err);
    let mut dirs = vec![testbed.dir.clone()];
    while let Some(d) = dirs.pop() {
        for f in fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f);
            } else {
                let bytes = fs::read(&f).unwrap();
                assert!(!bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "the key is in {}", f.display());
            }
        }
    }
}

#[test]
fn the_key_goes_to_the_adapter_only_and_a_provider_error_cannot_leak_it() {
    let error = r#"{"error":{"message":"bad credentials: {AUTH}","type":"auth"}}"#.to_string();
    let (url, seen) = fake_provider(vec![(401, "application/json", error)]);
    let testbed = Testbed::new("leak").config(&[&pi_http(&url), GRANTS, SQLITE, TOOLS]).task("", 3, 60);
    let ran = run_with_key(&testbed);
    assert_eq!(ran.code, 1, "{}{}", ran.out, ran.err);
    assert!(seen.lock().unwrap()[0].contains(&format!("Bearer {KEY}")), "the adapter did use the key");
    assert!(ran.out.contains("FAILED") && ran.out.contains("bad credentials: Bearer [redacted]"), "{}", ran.out);
    assert_key_nowhere(&testbed, &ran);
}

#[test]
fn a_whole_conversation_over_http_with_a_tool_that_looks_for_the_key() {
    let sse = |delta: Value, stop: &str| {
        let chunk = |d: Value, f: Value| {
            format!(
                "data: {}\n\n",
                json!({"id": "c", "object": "chat.completion.chunk",
            "created": 1, "model": "m", "choices": [{"index": 0, "delta": d, "finish_reason": f}]})
            )
        };
        (
            200,
            "text/event-stream",
            format!("{}{}data: [DONE]\n\n", chunk(delta, Value::Null), chunk(json!({}), stop.into())),
        )
    };
    let call = json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function",
        "function": {"name": "shell", "arguments": "{\"command\":\"set\"}"}}]});
    let (url, seen) = fake_provider(vec![
        sse(call, "tool_calls"),
        sse(json!({"role": "assistant", "content": "No key there."}), "stop"),
    ]);
    let testbed = Testbed::new("http").config(&[&pi_http(&url), GRANTS, SQLITE, TOOLS]).task(r#""shell""#, 5, 60);
    let ran = run_with_key(&testbed);
    assert!(
        ran.code == 0 && ran.out.contains("DONE after 2 steps") && ran.out.contains("No key there."),
        "{}{}",
        ran.out,
        ran.err
    );
    let events = testbed.events(&ran.id());
    let env = events.iter().find(|e| e.kind == "tool.outcome").unwrap().data["output"].as_str().unwrap();
    assert!(env.contains("SystemRoot=") && !env.contains(NAME) && !env.contains("OPENCODE_GO_API_KEY"), "{env}");
    let seen = seen.lock().unwrap();
    assert!(seen[0].contains("\"file_read\"") && seen[1].contains("SystemRoot="), "tools offered, result sent back");
    assert_key_nowhere(&testbed, &ran);
}

#[test]
fn node_itself_refuses_the_adapter_files_and_children() {
    // The flags of the config a user would copy, on a script that tries what an adapter must not do.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let command = harewire::load_config(&dir.join("pi.toml")).unwrap().r#loop.command.unwrap();
    let probe = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/try-escape.mjs");
    let ran = finish({
        let mut c = Command::new(&command[0]);
        c.args(&command[1..command.len() - 1])
            .arg(format!("--allow-fs-read={}", slash(&probe)))
            .arg(&probe)
            .current_dir(dir);
        c
    });
    assert_eq!(
        ran.out.trim(),
        "spawn: ERR_ACCESS_DENIED\nwrite: ERR_ACCESS_DENIED\nread: ERR_ACCESS_DENIED",
        "{}",
        ran.err
    );
}
