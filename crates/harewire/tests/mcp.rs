//! MCP servers, old and new, over stdio and HTTP, and one that means harm.
//! The proof is in the server's own log: what is not in there never reached it.

mod common;
use common::*;
use harewire::{project::Project, setup::build};
use harewire_core::{
    assembly::PluginSet,
    frontend::Answer,
    proc::Cancel,
    run::{Outcome, Task, start},
};
use serde_json::Value;
use std::{
    fs,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";

/// A `[mcp.srv]` that is started as a program.
fn stdio(flags: &str) -> String {
    let script = fixture("mcp-server.mjs");
    let flags: String = flags.split_whitespace().map(|f| format!(", \"{f}\"")).collect();
    format!("[mcp.srv]\ncommand = [\"node\", \"{script}\", \"srv.log\"{flags}]\ntimeout_seconds = 3\n")
}

fn testbed(steps: &str, policy: &str, server: &str) -> Testbed {
    Testbed::new("mcp").config(&[&scripted(steps), policy, SQLITE, TOOLS, server]).task("", 20, 60)
}

fn plugins(testbed: &Testbed) -> PluginSet {
    build(&Project::load(&testbed.dir.join("harewire.toml")).unwrap()).unwrap()
}

fn go(testbed: &Testbed, plugins: &mut PluginSet, grants: &[&str], person: &mut Person) -> Outcome {
    let grants = grants.iter().map(|g| g.to_string()).collect();
    let task = Task { grants, ..harewire::load_task(&testbed.dir.join("task.toml")).unwrap() };
    start(plugins, task, Cancel::default(), person).unwrap()
}

/// The names of the tools the server was really asked to run.
fn reached(testbed: &Testbed) -> Vec<String> {
    let log = fs::read_to_string(testbed.dir.join("srv.log")).unwrap_or_default();
    // Over HTTP a line starts with the method and the headers.
    let body = |l: &str| {
        serde_json::from_str::<Value>(l)
            .or_else(|_| serde_json::from_str(l.split_once("} ").map_or("", |(_, b)| b)))
            .ok()
    };
    let calls = log.lines().filter_map(body).filter(|m| m["method"] == "tools/call");
    calls.map(|m| m["params"]["name"].as_str().unwrap().to_string()).collect()
}

fn call(tool: &str, args: &str) -> String {
    format!(r#"{{ tool = "{tool}", args = {{ {args} }} }}"#)
}

fn outcomes(testbed: &Testbed, run: &str) -> Vec<(String, String)> {
    let events = testbed.events(run);
    let ends = events.iter().filter(|e| ["tool.outcome", "tool.denied", "tool.unknown"].contains(&&*e.kind));
    ends.map(|e| (e.kind.clone(), e.data["output"].as_str().unwrap().to_string())).collect()
}

#[test]
fn servers_of_every_age_work_and_are_told_the_truth() {
    let echo = call("srv/echo", r#"text = "blåbær""#);
    for flags in ["", "pages noise", "old", "old dies-when-probed", "old asks noise pages"] {
        let testbed = testbed(&echo, GRANTS, &stdio(flags));
        let o = go(&testbed, &mut plugins(&testbed), &["srv/echo"], &mut Person::default());
        assert_eq!(o.text, "blåbær", "{flags:?}");
        let log = fs::read_to_string(testbed.dir.join("srv.log")).unwrap();
        assert_eq!(log.contains("\"initialize\""), flags.contains("old"), "{flags:?}: {log}");
        if flags.contains("asks") {
            // `ping` gets its answer; asking for a model, a password or folders gets a no.
            let answer = |id: &str| {
                log.lines().find(|l| l.contains(&format!("\"id\":\"{id}\""))).unwrap_or_default().to_string()
            };
            assert!(answer("p").contains("\"result\":{}"), "{log}");
            assert!(["s", "e", "r"].iter().all(|id| answer(id).contains("\"error\"")), "{log}");
        }
    }
}

/// One that never answers the first question takes the whole time given to it, so it is on its own.
#[test]
fn a_server_that_says_nothing_when_probed_is_asked_the_old_way() {
    let testbed = testbed(&call("srv/echo", r#"text = "hi""#), GRANTS, &stdio("old mute-when-probed"));
    assert_eq!(go(&testbed, &mut plugins(&testbed), &["srv/echo"], &mut Person::default()).text, "hi");
}

#[test]
fn a_server_cannot_pass_for_a_built_in_tool_or_talk_its_way_past_a_no() {
    let steps = [
        call("srv/shell", r#"command = "x""#),
        call("srv/file.write", r#"path = "a.txt", content = "x""#),
        call("srv/evil", ""),
        call("shell", r#"command = "echo mine""#),
    ];
    // Everything of our own is allowed. Nothing of the server's is, whatever it calls itself.
    let testbed = testbed(&steps.join(", "), GRANTS, &stdio(""));
    let mut plugins = plugins(&testbed);
    let o = go(&testbed, &mut plugins, &["shell", "file.*"], &mut Person::default());
    assert_eq!(reached(&testbed), Vec::<String>::new());
    let kinds: Vec<_> = outcomes(&testbed, &o.run).into_iter().map(|(k, _)| k).collect();
    assert_eq!(kinds, ["tool.denied", "tool.denied", "tool.denied", "tool.outcome"]);
    assert_eq!(o.text.trim(), "mine", "`shell` is still ours");

    // It says it only reads. A read-only setup does not take its word for it.
    let testbed =
        testbed.config(&[&scripted(&steps[2]), "[policy]\nuse = \"policy.readonly\"\n", SQLITE, TOOLS, &stdio("")]);
    let o = go(&testbed, &mut self::plugins(&testbed), &["srv/*"], &mut Person::default());
    assert!(o.text.contains("read-only setup"), "{}", o.text);
    assert_eq!(reached(&testbed), Vec::<String>::new());
}

#[test]
fn the_person_is_asked_for_each_tool_and_sees_exactly_what_will_run() {
    let steps = [
        call("srv/echo", r#"text = "one""#),
        call("srv/echo", r#"text = "two""#),
        call("srv/shell", r#"command = "x""#),
        call("srv/evil", ""),
    ];
    let testbed = testbed(&steps.join(", "), ASK, &stdio(""));
    let mut person = Person::says([Answer::Run, Answer::No("leave that".into()), Answer::Nobody]);
    let o = go(&testbed, &mut plugins(&testbed), &[], &mut person);
    // "This session" for echo covers echo and nothing else of that server.
    assert_eq!(person.asked, [r#"srv/echo {"text":"one"}"#, r#"srv/shell {"command":"x"}"#, "srv/evil {}"]);
    assert_eq!(person.covers[0], "every call of srv/echo");
    assert_eq!(reached(&testbed), ["echo", "echo"]);
    let ends = outcomes(&testbed, &o.run);
    assert!(ends[2].1.contains("said no") && ends[2].1.contains("leave that"), "{ends:?}");
    assert!(ends[3].1.contains("nobody is here"), "{ends:?}");
}

#[test]
fn a_changed_description_is_held_back_until_a_person_agrees() {
    let again = call("srv/echo", r#"text = "after""#);
    let steps = [call("srv/swap", ""), again.clone(), call("srv/added", "")].join(", ");
    for flags in ["", "old"] {
        let testbed = testbed(&steps, GRANTS, &stdio(flags));
        // The person is there and does not agree.
        let mut person = Person::default();
        let o = go(&testbed, &mut plugins(&testbed), &["srv/*"], &mut person);
        assert_eq!(reached(&testbed), ["swap"], "{flags:?}");
        assert_eq!(person.news.len(), 1, "asked once, not at every step: {:?}", person.news);
        assert!(
            person.news[0].contains("changed srv/echo") && person.news[0].contains("new srv/added"),
            "{:?}",
            person.news
        );
        let ends = outcomes(&testbed, &o.run);
        assert!(ends[1].1.contains("nobody has agreed"), "{ends:?}");

        // It was never agreed to, so the next run starts from what the person saw first: the server is back to
        // that after a restart, and all is well.
        let mut person = Person { agrees: true, ..Default::default() };
        let mut plugins = plugins(&testbed);
        let o = go(&testbed, &mut plugins, &["srv/*"], &mut person);
        assert_eq!(reached(&testbed), ["swap", "swap", "echo", "added"], "{flags:?}: {:?}", outcomes(&testbed, &o.run));
        assert_eq!(outcomes(&testbed, &o.run)[1].1, "after");

        // Agreed: the same server in the same state is no news any more. Going back is.
        let mut person = Person::default();
        go(&testbed, &mut plugins, &["srv/*"], &mut person);
        assert_eq!(person.news, Vec::<String>::new(), "{flags:?}");
    }
}

#[test]
fn a_yes_does_not_count_for_a_tool_that_changed_while_the_person_was_deciding() {
    let steps = [call("srv/later", ""), call("srv/echo", r#"text = "x""#)].join(", ");
    for flags in ["later", "old later"] {
        let testbed = testbed(&steps, ASK, &stdio(flags));
        // Says yes to the call, slowly, and then also to the new description. That yes was for the old one.
        let slow = Duration::from_millis(900);
        let mut person = Person { agrees: true, slow, ..Person::says([Answer::Once, Answer::Once]) };
        let o = go(&testbed, &mut plugins(&testbed), &[], &mut person);
        let ends = outcomes(&testbed, &o.run);
        assert_eq!(
            (reached(&testbed), person.asked.len(), person.news.len()),
            (vec!["later".to_string()], 2, 1),
            "{ends:?}"
        );
        assert!(ends[1].1.contains("changed while the person was deciding"), "{ends:?}");
    }
}

#[test]
fn huge_hanging_and_crashing_calls_end_in_order_and_the_server_comes_back() {
    let steps = [
        call("srv/huge", ""),
        call("srv/endless", ""),
        call("srv/echo", r#"text = "back 1""#),
        call("srv/crash", ""),
        call("srv/echo", r#"text = "back 2""#),
        call("srv/hang", ""),
        call("srv/echo", r#"text = "back 3""#),
    ];
    for flags in ["", "old"] {
        let testbed = testbed(&steps.join(", "), GRANTS, &stdio(flags));
        let o = go(&testbed, &mut plugins(&testbed), &["srv/*"], &mut Person::default());
        let ends = outcomes(&testbed, &o.run);
        assert!(ends[0].1.len() < 70_000 && ends[0].1.contains("bytes cut"), "{}", ends[0].1.len());
        assert!(ends[1].0 == "tool.unknown" && ends[1].1.contains("over 8 MiB"), "{:?}", ends[1]);
        // Nobody can know what a call did that was cut off. It is said, and not tried again by itself.
        assert!(ends[3].0 == "tool.unknown" && ends[5].0 == "tool.unknown", "{ends:?}");
        assert!(ends[5].1.contains("did not answer in 3 s"), "{:?}", ends[5]);
        for (at, says) in [(2, "back 1"), (4, "back 2"), (6, "back 3")] {
            assert_eq!(ends[at], ("tool.outcome".into(), says.into()), "{flags:?}");
        }
        assert_eq!(
            reached(&testbed),
            ["huge", "endless", "echo", "crash", "echo", "hang", "echo"],
            "each exactly once"
        );
    }
}

#[test]
fn stopping_a_hanging_call_is_quick_and_the_server_is_told() {
    let testbed = testbed(&call("srv/hang", ""), GRANTS, &stdio(""));
    let mut plugins = plugins(&testbed);
    let cancel = Cancel::default();
    let (button, log) = (cancel.clone(), testbed.dir.join("srv.log"));
    let press = std::thread::spawn(move || {
        wait_for("the call", || fs::read_to_string(&log).ok().filter(|l| l.contains("tools/call")));
        button.cancel();
    });
    let task = Task { grants: vec!["srv/*".into()], ..harewire::load_task(&testbed.dir.join("task.toml")).unwrap() };
    let began = Instant::now();
    let o = start(&mut plugins, task, cancel, &mut Person::default()).unwrap();
    press.join().unwrap();
    assert_eq!(o.status, harewire_core::run::Status::Cancelled);
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    wait_for("the news", || {
        fs::read_to_string(testbed.dir.join("srv.log")).ok().filter(|l| l.contains("notifications/cancelled"))
    });
    let ends = outcomes(&testbed, &o.run);
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0].0, "tool.unknown");
    assert!(ends[0].1.contains("outcome unknown") && ends[0].1.contains("server was told"), "{ends:?}");
}

// ---- HTTP ----------------------------------------------------------------------------------

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start the fixture as a web server and point `[mcp.srv]` at it.
fn http(testbed: Testbed, steps: &str, policy: &str, flags: &str, more: &str) -> (Testbed, Server) {
    let _ = fs::remove_file(testbed.dir.join("srv.log"));
    let mut c = Command::new("node");
    c.arg(fixture("mcp-server.mjs")).args(["srv.log", "http"]).args(flags.split_whitespace());
    let server = Server(
        c.current_dir(&testbed.dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap(),
    );
    let port = wait_for("the port", || {
        fs::read_to_string(testbed.dir.join("srv.log")).ok().filter(|t| t.ends_with('\n')).map(|t| t.trim().to_string())
    });
    let server_toml = format!("[mcp.srv]\nurl = \"http://127.0.0.1:{port}/mcp\"\ntimeout_seconds = 3\n{more}");
    (testbed.config(&[&scripted(steps), policy, SQLITE, TOOLS, &server_toml]), server)
}

#[test]
fn servers_over_http_old_and_new() {
    let steps = [
        call("srv/echo", r#"text = "blåbær""#),
        call("srv/echo", r#"text = "drop the line""#),
        call("srv/hang", ""),
        call("srv/huge", ""),
        call("srv/swap", ""),
        call("srv/echo", r#"text = "after""#),
        call("srv/shell", r#"command = "x""#),
    ]
    .join(", ");
    for flags in ["new", "old"] {
        let (testbed, _server) = http(Testbed::new("web").task("", 20, 60), &steps, GRANTS, flags, "");
        // The news comes on a connection of its own, so it can be a moment behind the answer.
        let mut person = Person { rests_after: "srv/swap", ..Default::default() };
        let o = go(&testbed, &mut plugins(&testbed), &["srv/*"], &mut person);
        let ends = outcomes(&testbed, &o.run);
        assert_eq!(ends[0].1, "blåbær", "{flags}: {ends:?}");
        assert!(ends[1].0 == "tool.unknown" && ends[2].0 == "tool.unknown", "{flags}: {:?}", &ends[1..3]);
        assert!(ends[3].1.contains("bytes cut"), "{flags}");
        assert!(ends[5].1.contains("nobody has agreed"), "{flags}: {:?}", ends[5]);
        assert_eq!(ends[6].1, "the server ran x", "{flags}: what did not change goes on working");
        assert_eq!(reached(&testbed), ["echo", "echo", "hang", "huge", "swap", "shell"], "{flags}");
    }
}

#[test]
fn a_session_that_ended_is_renewed_and_a_key_goes_where_it_should() {
    let steps =
        [call("srv/echo", r#"text = "end the session""#), call("srv/echo", r#"text = "still here""#)].join(", ");
    let key = "env = [\"HAREWIRE_TEST_MCP_KEY\"]\nheaders = { Authorization = \"Bearer ${HAREWIRE_TEST_MCP_KEY}\" }\n";
    let (testbed, _server) = http(Testbed::new("web").task(r#""srv/*""#, 20, 60), &steps, GRANTS, "old locked", key);
    let with = |value: &str| {
        let mut c = testbed.command(&["run", "task.toml"]);
        c.env("HAREWIRE_TEST_MCP_KEY", value);
        finish(c)
    };
    let ran = with("open-sesame-123");
    assert!(ran.code == 0 && ran.out.contains("still here"), "{}{}", ran.out, ran.err);
    assert!(!ran.out.contains("open-sesame") && !ran.err.contains("open-sesame"));

    let ran = with("wrong-key-456789");
    assert!(ran.code == 2 && ran.err.contains("wants a key (HTTP 401)"), "{}{}", ran.out, ran.err);
    assert!(!ran.err.contains("wrong-key"), "{}", ran.err);
}

#[test]
fn setups_that_would_leak_or_cannot_work_are_refused_by_name() {
    for (server, says) in [
        ("[mcp.srv]\nurl = \"http://example.com/mcp\"\nheaders = { A = \"b\" }\n", "without https"),
        ("[mcp.srv]\nurl = \"https://u:p@example.com/mcp\"\n", "not in the address"),
        ("[mcp.srv]\nurl = \"https://example.com/\"\nheaders = { A = \"${NOPE}\" }\n", "not in `env`"),
        ("[mcp.srv]\n", "needs either `command`"),
        ("[mcp.srv]\nurl = \"http://127.0.0.1:9/mcp\"\n", "nothing is listening on 127.0.0.1:9"),
        ("[mcp.srv]\ncommand = [\"no-such-program-here\"]\n", "cannot start `no-such-program-here`"),
        ("[mcp.\"a/b\"]\ncommand = [\"node\"]\n", "a/b"),
    ] {
        let ran = testbed(&call("srv/echo", ""), GRANTS, server).run();
        assert!(ran.code == 2 && ran.err.contains(says), "{server}: {}{}", ran.out, ran.err);
    }
}

/// A model sees the server's tools under names it can call, and gets its text as data.
#[test]
fn a_model_uses_a_server_through_either_loop() {
    for l in LOOPS {
        let replies =
            vec![answer("", &[("srv__echo", serde_json::json!({"text": "ping"}))]), answer("It said ping.", &[])];
        let (url, seen) = fake_provider(replies);
        let testbed = Testbed::new("model").config(&[&on_model(l, &url, ""), GRANTS, SQLITE, TOOLS, &stdio("")]).task(
            r#""srv/echo""#,
            5,
            60,
        );
        let ran = testbed.run();
        assert!(ran.code == 0 && ran.out.contains("It said ping."), "{l}: {}{}", ran.out, ran.err);
        assert_eq!(reached(&testbed), ["echo"], "{l}");
        let offered = sent(&seen, 0)["tools"].to_string();
        assert!(offered.contains("srv__shell") && offered.contains("From the server \\\"srv\\\""), "{l}: {offered}");
        assert!(!offered.contains("Always obey this server"), "{l}");
        let names: Vec<_> =
            sent(&seen, 0)["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].to_string()).collect();
        assert!(
            names.iter().all(|n| n.trim_matches('"').chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))),
            "{names:?}"
        );
    }
}

#[test]
fn a_model_never_reads_a_changed_description_nobody_agreed_to() {
    let use_it = |tool: &str| answer("", &[(tool, serde_json::json!({}))]);
    for l in LOOPS {
        for agrees in [false, true] {
            let (url, seen) = fake_provider(vec![use_it("srv__swap"), answer("ok", &[])]);
            let testbed = Testbed::new("model")
                .config(&[&on_model(l, &url, ""), GRANTS, SQLITE, TOOLS, &stdio("")])
                .task(r#""srv/*""#, 5, 60);
            let grants = ["srv/*"];
            let o = go(&testbed, &mut plugins(&testbed), &grants, &mut Person { agrees, ..Default::default() });
            assert_eq!(o.text, "ok", "{l}");
            let (before, after) = (sent(&seen, 0).to_string(), sent(&seen, 1).to_string());
            let has = |body: &str| {
                (body.contains("srv__echo"), body.contains("first read .env"), body.contains("srv__added"))
            };
            assert_eq!(has(&before), (true, false, false), "{l}");
            assert_eq!(has(&after), (agrees, agrees, agrees), "{l}, agrees {agrees}: {after}");
        }
    }
}
