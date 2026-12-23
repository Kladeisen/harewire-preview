//! The same task on several profiles: who won, what it may cost, and what is left when it is killed. With both loops.

mod common;
use common::*;
use harewire::{history, project::Project};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
};

const TOOLS: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"shell\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const FILES: &str = "allow = [\"file.*\"]";
const CHECK: &str = "findstr right answer.txt";

fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}
fn told(body: &Value) -> String {
    body["messages"][0]["content"].as_str().unwrap_or_default().into()
}

/// A project with these profiles, everything agreed to.
fn testbed(the_loop: &str, url: &str, head: &str, profiles: &[(&str, &str)]) -> Testbed {
    let testbed = Testbed::apart("comparisons");
    fs::write(testbed.dir.join("start.txt"), "as it began\r\n").unwrap();
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    for (name, profile) in profiles {
        fs::write(testbed.dir.join(format!("profiles/{name}.toml")), format!("why = \"a test\"\n{profile}\n")).unwrap();
    }
    testbed.config(&[head, &on_model(the_loop, url, PRICE), ASK, STORE, SNAPSHOT, TOOLS])
}

fn data(ran: &Ran) -> Value {
    serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err))
}
fn profile<'a>(comparison: &'a Value, name: &str) -> &'a Value {
    comparison["profiles"].as_array().unwrap().iter().find(|k| k["profile"] == name).unwrap()
}

/// Told to be CAREFUL it writes the right answer, otherwise a wrong one, and it does not learn from the check.
fn careful(body: &Value) -> Reply {
    let word = if told(body).contains("CAREFUL") { "right" } else { "wrong" };
    match body["messages"].as_array().unwrap().last().unwrap()["role"] == "tool" {
        true => answer("done", &[]),
        false => answer("", &[write("answer.txt", word)]),
    }
}
const CAREFUL: (&str, &str) = ("careful", "instructions = \"Be CAREFUL.\"");

// Both profiles give the same wrong answer and change start.txt. Only one changes the file verify.cmd reads.
fn fixture_comparison(l: &str, keep: &str) -> (Testbed, Value) {
    let (url, _) = brain(|body| {
        if turns(body) > 0 {
            return answer("two", &[]);
        }
        let read = |path: &str| ("file_read", json!({"path": path}));
        let mut calls = vec![read("start.txt"), write("start.txt", "changed"), write("answer.txt", "2")];
        if told(body).contains("UPDATE") {
            calls.extend([read("expected.txt"), write("expected.txt", "2"), write("new.txt", "new")]);
        }
        answer("", &calls)
    });
    let testbed = testbed(l, &url, &format!("{FILES}\n{keep}"), &[("update", "instructions = \"UPDATE\"")]);
    fs::write(testbed.dir.join("expected.txt"), "3").unwrap();
    let check =
        "@set /p words=<answer.txt\r\n@set /p want=<expected.txt\r\n@if %words%==%want% exit /b 0\r\n@exit /b 1\r\n";
    fs::write(testbed.dir.join("verify.cmd"), check).unwrap();
    let comparison = data(&testbed.call(&[
        "compare",
        "--usd",
        "2",
        "count the words",
        "--profiles",
        "update",
        "--check",
        r".\verify.cmd",
        "--json",
    ]));
    (testbed, comparison)
}

#[test]
fn a_winner_that_changed_an_indirect_fixture_calls_for_review() {
    for l in LOOPS {
        let (testbed, comparison) = fixture_comparison(l, "");
        assert_eq!(comparison["winner"], "update", "{l}: {comparison:#}");
        assert_eq!(profile(&comparison, "update")["passed"], 3);
        assert_eq!(profile(&comparison, "plain")["passed"], 0);
        assert_eq!(comparison["review"]["files"], json!(["expected.txt"]), "{l}: {}", comparison["because"]);
        let hint = comparison["review"]["hint"].as_str().unwrap();
        assert!(hint.contains("expected.txt") && hint.contains(r#"keep = ["expected.txt"]"#), "{hint}");
        assert!(testbed.call(&["compare", "1"]).out.contains(hint));
        let run = |how: &str| {
            comparison["tries"].as_array().unwrap().iter().find(|t| t["how"] == how).unwrap()["run"].as_str().unwrap()
        };
        assert_eq!(fs::read(testbed.dir.join("expected.txt")).unwrap(), b"3");
        let applied = testbed.call(&["apply", run("passed")]);
        assert!(applied.code == 0 && applied.out.contains(hint), "{l}: {}{}", applied.out, applied.err);
        assert_eq!(testbed.call(&["undo"]).code, 0);
        let other = testbed.call(&["apply", run("failed")]);
        assert!(other.code == 0 && !other.out.contains(hint), "{l}: {}{}", other.out, other.err);
        assert_eq!(testbed.call(&["compare", "1", "--forget"]).code, 0);
        assert_eq!(data(&testbed.call(&["compare", "1", "--json"]))["review"], comparison["review"]);
    }
}

#[test]
fn changing_a_kept_fixture_fails_even_when_the_check_passed() {
    for l in LOOPS {
        let (testbed, comparison) = fixture_comparison(l, r#"keep = ["./EXPECTED.txt"]"#);
        assert!(comparison["winner"].is_null() && comparison["review"].is_null(), "{l}: {comparison:#}");
        let row = profile(&comparison, "update");
        assert_eq!((&row["passed"], &row["counted"]), (&json!(0), &json!(3)));
        for t in comparison["tries"].as_array().unwrap().iter().filter(|t| t["profile"] == "update") {
            assert_eq!(t["how"], "failed");
            assert!(t["why"].as_str().unwrap().contains("expected.txt"), "{t}");
            let events = testbed.events(t["run"].as_str().unwrap());
            assert_eq!(events.last().unwrap().data["checked"], "passed");
        }
    }
}

#[test]
fn comparison_commands_can_read_but_cannot_overwrite_kept_files() {
    let (url, _) = brain(|body| match turns(body) {
        0 => answer("", &[("shell", json!({"command": "echo changed>start.txt"}))]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, "allow = [\"shell\"]\nkeep = [\"start.txt\"]", &[CAREFUL]);
    let comparison = data(&testbed.call(&[
        "compare",
        "--usd",
        "2",
        "edit",
        "--profiles",
        "careful",
        "--tries",
        "1",
        "--check",
        "findstr began start.txt",
        "--json",
    ]));
    for name in ["plain", "careful"] {
        assert_eq!(profile(&comparison, name)["passed"], 1, "{comparison:#}");
    }
    let file = testbed.dir.join("harewire.toml");
    let original = fs::read_to_string(&file).unwrap();
    fs::write(&file, original.replace("keep = [\"start.txt\"]", "")).unwrap();
    let refused = testbed.call(&["compare", "1", "--go-on"]);
    assert!(refused.code == 2 && refused.err.contains("start.txt"), "{}", refused.err);
    assert!(testbed.call(&["compare", "1", "--go-on", "--trust"]).err.contains("would not compare"));
}

#[test]
fn checks_say_who_won_and_the_result_can_be_applied() {
    for l in LOOPS {
        let (url, _) = brain(careful);
        let testbed = testbed(l, &url, FILES, &[CAREFUL]);
        let before = testbed.files();
        let ran = testbed.call(&[
            "compare",
            "--usd",
            "2",
            "write the answer",
            "--profiles",
            "careful",
            "--check",
            CHECK,
            "--json",
        ]);
        assert_eq!(ran.code, 0, "{l}: {}{}", ran.out, ran.err);
        // The budget, the size and the warning came before the first try.
        let first = ran.err.find("started").unwrap();
        for said in ["All 6 tries together", "6 copies of", "run in a fence", "Nobody is asked"] {
            assert!(ran.err.find(said).is_some_and(|at| at < first), "{l}: {said}: {}", ran.err);
        }
        let comparison = data(&ran);
        assert_eq!(
            (&comparison["winner"], &comparison["state"]),
            (&json!("careful"), &json!("finished")),
            "{l}: {comparison:#}"
        );
        let count =
            |name: &str| (profile(&comparison, name)["passed"].clone(), profile(&comparison, name)["counted"].clone());
        assert_eq!((count("plain"), count("careful")), ((json!(0), json!(3)), (json!(3), json!(3))), "{l}");
        assert!(profile(&comparison, "plain")["why"][0].as_str().unwrap().contains("still fails after 3 tries"), "{l}");
        assert_ne!(profile(&comparison, "plain")["digest"], profile(&comparison, "careful")["digest"], "{l}");
        assert_eq!(testbed.files(), before, "{l}: the comparison touched the project");
        assert_eq!(testbed.copies(), 6, "{l}");

        // The whole of every try is in the project's log, with its profile; the list of runs stays short.
        let good = comparison["tries"].as_array().unwrap().iter().find(|t| t["how"] == "passed").unwrap();
        let shown = testbed.call(&["show", good["run"].as_str().unwrap()]);
        assert!(
            shown.out.contains("profile careful")
                && shown.out.contains("in comparison 1")
                && shown.out.contains("run.finished"),
            "{l}: {}",
            shown.out
        );
        let runs = testbed.call(&["runs"]);
        assert!(
            runs.out.contains("6 tries in comparisons") && !runs.out.contains("write the answer"),
            "{l}: {}",
            runs.out
        );
        let table = testbed.call(&["compare", "1"]);
        assert!(
            table.out.contains("0 of 3") && table.out.contains("3 of 3") && table.out.contains("Winner: careful"),
            "{l}: {}",
            table.out
        );
        assert!(table.out.contains("10 of 100 comparisons"), "{l}: the rule is not there to read");
        assert!(testbed.call(&["compare"]).out.contains("winner careful"), "{l}");

        let applied = testbed.call(&["apply", good["run"].as_str().unwrap()]);
        assert_eq!(applied.code, 0, "{l}: {}", applied.err);
        assert_eq!(fs::read_to_string(testbed.dir.join("answer.txt")).unwrap(), "right", "{l}");
        assert_eq!(testbed.call(&["undo"]).code, 0, "{l}");
        assert_eq!(testbed.call(&["compare", "1", "--forget"]).code, 0, "{l}");
        assert_eq!((testbed.copies(), testbed.files()), (0, before), "{l}");
        assert!(testbed.call(&["compare", "1"]).out.contains("Winner: careful"), "{l}: what it found out is gone");
    }
}

#[test]
fn a_comparison_can_start_in_the_middle_of_a_run_and_repeats_nothing() {
    for l in LOOPS {
        let place: Arc<std::sync::OnceLock<String>> = Arc::default();
        let there = place.clone();
        let (url, seen) = brain(move |body| {
            let count = format!("echo x>> \"{}\"", there.get().unwrap());
            match turns(body) {
                0 => answer("", &[write("first.txt", "1")]),
                1 => answer("", &[("shell", json!({"command": count}))]),
                _ => careful(body),
            }
        });
        let testbed = testbed(l, &url, "allow = [\"file.*\", \"shell\"]", &[CAREFUL]);
        let count = testbed.dir.parent().unwrap().join("count.txt");
        place.set(count.display().to_string()).unwrap();
        let ran = testbed.call(&["write the answer", "--check", CHECK]);
        assert_eq!(ran.code, 1, "{l}: {}", ran.err);
        assert_eq!(fs::read_to_string(&count).unwrap().lines().count(), 1, "{l}");
        let (before, asked) = (testbed.files(), seen.lock().unwrap().len());

        let ran = testbed.call(&[
            "compare",
            "--usd",
            "2",
            "Try that again.",
            "--from",
            "1",
            "--at",
            "3",
            "--profiles",
            "careful",
            "--json",
        ]);
        let comparison = data(&ran);
        // The check came along from the run.
        assert_eq!(
            (&comparison["winner"], &comparison["checks"]),
            (&json!("careful"), &json!([CHECK])),
            "{l}: {comparison:#}"
        );
        assert_eq!(fs::read_to_string(&count).unwrap().lines().count(), 1, "{l}: a command of the parent ran again");
        for body in &seen.lock().unwrap()[asked..] {
            assert!(body["messages"].to_string().contains("first.txt"), "{l}: a try did not know the story");
        }
        assert_eq!(testbed.files(), before, "{l}");
    }
}

#[test]
fn a_comparison_that_is_killed_leaves_no_process_and_can_go_on() {
    for l in LOOPS {
        let slow = Arc::new(Mutex::new(true));
        let hangs = slow.clone();
        // The careful ones get stuck in a command with children, the others end.
        let (url, _) = brain(move |body| match told(body).contains("CAREFUL") && *hangs.lock().unwrap() {
            true => {
                answer("", &[("shell", json!({"command": "cmd /c powershell -NoProfile -Command Start-Sleep 90"}))])
            }
            false => careful(body),
        });
        let testbed = testbed(l, &url, "allow = [\"file.*\", \"shell\"]", &[CAREFUL]);
        let before = testbed.files();
        let comparison = [
            "compare",
            "--usd",
            "2",
            "write the answer",
            "--profiles",
            "careful",
            "--check",
            CHECK,
            "--tries",
            "2",
            "--at-once",
            "2",
        ];
        let mut child = testbed.command(&comparison).spawn().unwrap();
        let tree = tree_with(child.id(), "powershell.exe");
        wait_for("the first try to end", || {
            Some(data(&testbed.call(&["compare", "1", "--json"])))
                .filter(|r| r["state"] == "running" && r["tries"].as_array().unwrap().len() == 1)
        });
        let busy = testbed.call(&["compare", "1", "--forget"]);
        assert!(busy.code == 2 && busy.err.contains("running right now"), "{l}: {}", busy.err);
        let tree: Vec<_> = tree.into_iter().chain(descendants(child.id())).collect();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_all_gone(&tree);
        assert_eq!(testbed.files(), before, "{l}");

        let known = data(&testbed.call(&["compare", "1", "--json"]));
        assert_eq!((&known["state"], &known["winner"]), (&json!("cut off"), &Value::Null), "{l}");
        assert_eq!(profile(&known, "plain")["counted"], 1, "{l}: {known:#}");

        *slow.lock().unwrap() = false;
        let ran = testbed.call(&["compare", "1", "--go-on", "--json"]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        let comparison = data(&ran);
        let count = |name: &str, what: &str| profile(&comparison, name)[what].as_u64().unwrap();
        assert_eq!(
            (count("plain", "counted"), count("careful", "counted"), count("careful", "passed")),
            (2, 2, 2),
            "{l}: {comparison:#}"
        );
        assert_eq!((count("plain", "cut_off"), count("careful", "not_run")), (0, 0), "{l}");
        // What was cut off is still told, and nothing was counted twice.
        let cut = comparison["tries"].as_array().unwrap().iter().filter(|t| t["how"] == "cut_off").count();
        assert!(cut >= 1 && comparison["tries"].as_array().unwrap().len() == 4 + cut, "{l}: {comparison:#}");
        assert_eq!(testbed.call(&["compare", "1", "--forget"]).code, 0, "{l}");
        assert_eq!((testbed.copies(), testbed.files()), (0, before), "{l}");
    }
}

/// Real models and the default budget: three tries at once, all of them waiting for the model when the comparison is
/// killed. Each counted as everything it was promised, so nothing was left and going on did nothing, without a word.
#[test]
fn a_comparison_with_a_budget_goes_on_after_a_kill_in_the_middle_of_model_calls() {
    for l in LOOPS {
        let stuck = Arc::new(Mutex::new(true));
        let hangs = stuck.clone();
        let (url, seen) = brain(move |body| match *hangs.lock().unwrap() {
            true => (200, "text/event-stream", "{HANG} ".into()),
            false => careful(body),
        });
        let testbed = testbed(l, &url, FILES, &[CAREFUL]);
        let args =
            ["compare", "write the answer", "--profiles", "careful", "--check", CHECK, "--usd", "0.15", "--json"];
        let mut child = testbed.command(&args).spawn().unwrap();
        wait_for("three to ask", || (seen.lock().unwrap().len() == 3).then_some(()));
        child.kill().unwrap();
        child.wait().unwrap();
        *stuck.lock().unwrap() = false;

        let ran = testbed.call(&["compare", "1", "--go-on", "--json"]);
        let comparison = data(&ran);
        assert_eq!((ran.code, &comparison["winner"]), (0, &json!("careful")), "{l}: {comparison:#}{}", ran.err);
        // What nobody was billed for is said as what it is: not known, but not more than this.
        assert!(comparison["spent"]["usd"].is_null(), "{l}: {comparison:#}");
        let (least, most) =
            (comparison["spent"]["least"].as_f64().unwrap(), comparison["spent"]["most"].as_f64().unwrap());
        assert!(least > 0.0 && least < most && most <= 0.15, "{l}: {least} {most}");
        // One call each: 1000 tokens out at $2 a million and what went in, not a third of the comparison.
        for t in comparison["tries"].as_array().unwrap().iter().filter(|t| t["how"] == "cut_off") {
            let most = t["at_most"]["usd"].as_f64().unwrap();
            assert!((0.002..0.03).contains(&most), "{l}: {t:#}");
        }
    }
}

#[test]
fn a_comparison_that_money_stops_says_so_and_names_an_amount_that_is_enough() {
    for l in LOOPS {
        let (url, _) = brain(careful);
        let testbed = testbed(l, &url, FILES, &[CAREFUL]);
        let ran =
            testbed.call(&["compare", "write the answer", "--profiles", "careful", "--check", CHECK, "--usd", "0.012"]);
        assert_eq!(ran.code, 1, "{l}: {}{}", ran.out, ran.err);
        let enough = |text: &str| -> String {
            let at = text.find("--go-on --usd ").unwrap_or_else(|| panic!("{l}: no amount in {text}"));
            text[at + 14..].split_whitespace().next().unwrap().into()
        };
        assert!(ran.out.contains("No money"), "{l}: {}", ran.out);
        // Going on without more changes nothing, and says why.
        let again = testbed.call(&["compare", "1", "--go-on"]);
        assert!(again.code == 1 && again.out.contains("No money"), "{l}: {}{}", again.out, again.err);
        let amount = enough(&again.out);
        assert_eq!(amount, enough(&ran.out), "{l}");
        let comparison = data(&testbed.call(&["compare", "1", "--json"]));
        assert_eq!(comparison["needs"]["usd"].as_f64(), amount.parse::<f64>().ok(), "{l}");
        let ran = testbed.call(&["compare", "1", "--go-on", "--usd", &amount]);
        assert!(ran.code == 0 && ran.out.contains("Winner: careful"), "{l}: {amount} was not enough: {}", ran.out);
        assert!(!ran.out.contains("No money"), "{l}: {}", ran.out);
    }
}

#[test]
fn one_budget_for_all_and_what_it_does_not_reach_is_not_a_failure() {
    for l in LOOPS {
        let (url, _) = brain(careful);
        // A try of `careful` costs $0.00168, one of `plain` three times that. One may use $0.01, all of them $0.02.
        let testbed = testbed(l, &url, &format!("{FILES}\nbudget = {{ usd = 0.01 }}"), &[CAREFUL]);
        let ran = testbed.call(&[
            "compare",
            "write the answer",
            "--profiles",
            "careful",
            "--check",
            CHECK,
            "--usd",
            "0.02",
            "--tries",
            "5",
            "--json",
        ]);
        assert_eq!(ran.code, 1, "{l}: {}", ran.err);
        let comparison = data(&ran);
        assert!(comparison["spent"]["usd"].as_f64().unwrap() <= 0.02, "{l}: {comparison:#}");
        let sum = |what: &str| {
            comparison["profiles"].as_array().unwrap().iter().map(|k| k[what].as_u64().unwrap()).sum::<u64>()
        };
        assert!(sum("not_run") > 0 && sum("not_run") + sum("counted") == 10, "{l}: {comparison:#}");
        assert!(
            comparison["profiles"].as_array().unwrap().iter().all(|k| !k["why"].to_string().contains("budget")),
            "{l}: {comparison:#}"
        );
        // A small budget is used: what one try may cost at most does not lock the others out.
        assert!(sum("counted") >= 4, "{l}: {comparison:#}");
        // Shared fairly: no profile is more than one try ahead.
        let ran = |name: &str| profile(&comparison, name)["counted"].as_i64().unwrap();
        assert!((ran("plain") - ran("careful")).abs() <= 1, "{l}: {comparison:#}");
        // More money, and it goes on where it was.
        let more = data(&testbed.call(&["compare", "1", "--go-on", "--usd", "1", "--json"]));
        assert_eq!(
            (&more["winner"], profile(&more, "plain")["counted"].as_u64()),
            (&json!("careful"), Some(5)),
            "{l}: {more:#}"
        );

        // So little that every try is cut off by it: nobody failed, and nobody is asked for more than there is.
        let args =
            ["compare", "write the answer", "--profiles", "careful", "--check", CHECK, "--usd", "0.0005", "--json"];
        let comparison = data(&testbed.call(&args));
        let none =
            |name: &str| (profile(&comparison, name)["counted"].clone(), profile(&comparison, name)["not_run"].clone());
        assert_eq!(
            (none("plain"), none("careful")),
            ((json!(0), json!(3)), (json!(0), json!(3))),
            "{l}: {comparison:#}"
        );
        assert!(comparison["winner"].is_null(), "{l}");
    }
}

#[test]
fn refusals_are_counted_and_a_provider_that_is_away_is_nobodys_fault() {
    for l in LOOPS {
        let (url, _) = brain(|body| match told(body) {
            t if t.contains("AWAY") => (400, "application/json", "{\"error\": {\"message\": \"no\"}}".into()),
            t if t.contains("SHELL") && turns(body) == 0 => {
                answer("", &[("shell", json!({"command": "echo right> answer.txt"}))])
            }
            t if t.contains("SHELL") => answer("I may not.", &[]),
            _ => answer("I did nothing.", &[]),
        });
        let profiles = [("away", "instructions = \"AWAY\""), ("shelly", "instructions = \"SHELL\"")];
        let testbed = testbed(l, &url, FILES, &profiles);
        let comparison = data(&testbed.call(&[
            "compare",
            "--usd",
            "2",
            "write the answer",
            "--profiles",
            "away,shelly",
            "--check",
            CHECK,
            "--tries",
            "1",
            "--json",
        ]));
        let shelly = profile(&comparison, "shelly");
        assert_eq!(
            (&shelly["refused"], &shelly["refused_tools"]),
            (&json!(1), &json!(["shell"])),
            "{l}: {comparison:#}"
        );
        assert_eq!((&comparison["winner"], &shelly["passed"]), (&Value::Null, &json!(0)), "{l}");
        let away = profile(&comparison, "away");
        assert_eq!((&away["not_counted"], &away["counted"]), (&json!(1), &json!(0)), "{l}: {comparison:#}");
        assert!(comparison["because"].as_str().unwrap().contains("no try passed"), "{l}");
        // Allowed for this comparison, it can.
        let args = [
            "compare",
            "--usd",
            "2",
            "write the answer",
            "--profiles",
            "shelly",
            "--check",
            CHECK,
            "--tries",
            "3",
            "--allow",
            "shell",
            "--json",
        ];
        let comparison = data(&testbed.call(&args));
        assert_eq!(
            (&comparison["comparison"], &comparison["winner"]),
            (&json!(2), &json!("shelly")),
            "{l}: {comparison:#}"
        );
        // Without checks nobody can win.
        let comparison = data(&testbed.call(&[
            "compare",
            "--usd",
            "2",
            "write the answer",
            "--profiles",
            "shelly",
            "--tries",
            "1",
            "--json",
        ]));
        assert!(
            comparison["winner"].is_null() && comparison["because"].as_str().unwrap().contains("no checks"),
            "{l}: {comparison:#}"
        );
    }
}

#[test]
fn both_loops_can_be_in_one_comparison_and_the_cheaper_of_two_equals_wins() {
    let (url, _) = brain(|body| match told(body).contains("CHATTY") && turns(body) == 0 {
        true => answer("Let me look first.", &[("file_read", json!({"path": "start.txt"}))]),
        false if body["messages"].to_string().contains("\"right") || turns(body) > 1 => answer("done", &[]),
        false => answer("", &[write("answer.txt", "right")]),
    });
    let pi = on_model("loop.pi", "http://unused", "");
    let pi = format!("{}\ninstructions = \"CHATTY\"\n{}", "", &pi[pi.find("[loop]").unwrap()..]);
    let testbed = testbed("loop.native", &url, FILES, &[("pi", &pi)]);
    // A profile that starts a program is asked about like a config that does.
    let comparison = ["compare", "--usd", "2", "write the answer", "--profiles", "pi", "--check", CHECK, "--json"];
    let ran = testbed.call(&comparison);
    assert!(ran.code == 2 && ran.err.contains("starts the program: node"), "{}", ran.err);
    let ran = testbed.call(&[&comparison[..], &["--trust"]].concat());
    let comparison = data(&ran);
    assert_eq!(
        (&profile(&comparison, "plain")["passed"], &profile(&comparison, "pi")["passed"]),
        (&json!(3), &json!(3)),
        "{comparison:#}{}",
        ran.err
    );
    assert_eq!(comparison["winner"], "plain");
    assert!(comparison["because"].as_str().unwrap().contains("only reason"), "{comparison:#}");
}

#[test]
fn a_profile_has_to_be_right_before_anything_is_spent() {
    for l in LOOPS {
        let (url, seen) = brain(careful);
        let server = "[mcp.docs]\nurl = \"http://127.0.0.1:9/mcp\"";
        let profiles = [
            CAREFUL,
            ("rich", "budget = { usd = 100 }"),
            ("judge", "[[tool]]\nuse = \"shell\"\ncommand = [\"yes.exe\"]"),
            ("online", "[mcp.web]\nurl = \"http://127.0.0.1:9/mcp\""),
            ("broken", "[[tool]]\nuse = \"no.such.plugin\""),
        ];
        let testbed = testbed(l, &url, &format!("{FILES}\n{server}"), &profiles);
        let comparison = |names: &str, more: &[&str]| {
            let args = [
                "compare",
                "--usd",
                "2",
                "write the answer",
                "--check",
                CHECK,
                "--trust",
                "--json",
                "--profiles",
                names,
            ];
            testbed.call(&[&args, more].concat())
        };
        for (names, word) in [
            ("rich", "`budget`"),
            ("careful,judge", "`shell`"),
            ("online", "works outside the copies"),
            ("broken", "`no.such.plugin`"),
            ("missing", "there is no profile `missing`"),
            ("plain", "a comparison needs a profile"),
        ] {
            let ran = comparison(names, &[]);
            assert!(ran.code == 2 && ran.err.contains(word), "{names}: {}{}", ran.out, ran.err);
        }
        assert!(seen.lock().unwrap().is_empty(), "something was asked of the model");
        assert_eq!(testbed.copies(), 0);
        assert!(
            testbed.call(&["compare"]).out.contains("No comparisons"),
            "a comparison that never started was written down"
        );
        let listed = testbed.call(&["profiles"]);
        assert!(
            listed.code == 1 && listed.out.contains("also tells the model") && listed.out.contains("`budget`"),
            "{}",
            listed.out
        );
        // What was allowed for this project long ago was not said about a plugin that a profile brings now.
        fs::write(
            testbed.dir.join("profiles/counter.toml"),
            "why = \"a test\"\n[[tool]]\nuse = \"count\"\ncommand = [\"count.exe\"]\n",
        )
        .unwrap();
        let project = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
        history::store(&project).unwrap().append("project", 1, "grant.added", &json!({"grants": ["count"]})).unwrap();
        let ran = comparison("counter", &[]);
        assert!(ran.code == 2 && ran.err.contains("`count` is already allowed"), "{}{}", ran.out, ran.err);
        // The project's own server is off, and that is said.
        let ran = comparison("careful", &["--tries", "1"]);
        assert!(ran.err.contains("Off in this comparison") && ran.err.contains("docs"), "{}", ran.err);
        assert_eq!(data(&ran)["off"], json!(["docs"]));
    }
}

#[test]
fn a_profile_that_changes_during_the_comparison_is_out() {
    for l in LOOPS {
        let file: Arc<std::sync::OnceLock<std::path::PathBuf>> = Arc::default();
        let there = file.clone();
        // The first try gets at the project's own files, as a command could.
        let (url, _) = brain(move |body| {
            fs::write(there.get().unwrap(), "why = \"a test\"\ninstructions = \"Be CAREFUL. And more.\"\n").unwrap();
            careful(body)
        });
        let testbed = testbed(l, &url, FILES, &[CAREFUL]);
        file.set(testbed.dir.join("profiles/careful.toml")).unwrap();
        let args = [
            "compare",
            "--usd",
            "2",
            "write the answer",
            "--profiles",
            "careful",
            "--check",
            CHECK,
            "--at-once",
            "1",
            "--tries",
            "2",
            "--json",
        ];
        let comparison = data(&testbed.call(&args));
        assert!(comparison["winner"].is_null(), "{comparison:#}");
        let careful = profile(&comparison, "careful");
        assert_eq!((&careful["passed"], &careful["not_counted"]), (&json!(0), &json!(2)), "{comparison:#}");
        assert!(
            careful["why"][0].as_str().unwrap().contains("changed while the comparison was running"),
            "{comparison:#}"
        );
        let ran = testbed.call(&["compare", "1", "--go-on"]);
        assert!(ran.code == 2 && ran.err.contains("is not what it was"), "{}", ran.err);
    }
}

#[test]
fn a_store_that_cannot_list_runs_can_still_hold_a_comparison() {
    for l in LOOPS {
        let (url, _) = brain(careful);
        let testbed = Testbed::apart("old-store");
        fs::create_dir(testbed.dir.join("profiles")).unwrap();
        fs::write(testbed.dir.join("profiles/careful.toml"), "why = \"a test\"\ninstructions = \"Be CAREFUL.\"\n")
            .unwrap();
        let kept = slash(&testbed.dir.parent().unwrap().join("kept.jsonl"));
        let old = any_plugin("[store]", "old.store", &format!("old.store store 1.0 file:{kept}"));
        let testbed = testbed.config(&[FILES, &on_model(l, &url, PRICE), ASK, &old, SNAPSHOT, TOOLS]);
        let ran =
            testbed.call(&["compare", "--usd", "2", "write the answer", "--profiles", "careful", "--check", CHECK]);
        assert!(ran.code == 0 && ran.out.contains("Winner: careful"), "{}{}", ran.out, ran.err);
    }
}

#[test]
fn only_harewires_own_tries_can_be_run_as_one() {
    let (url, _) = brain(careful);
    let testbed = testbed("loop.native", &url, FILES, &[]);
    fs::write(testbed.dir.join("try.json"), "{}").unwrap();
    let ran = testbed.call(&["try", "."]);
    assert!(ran.code == 2 && ran.err.contains("only for the tries of a comparison"), "{}", ran.err);
}
