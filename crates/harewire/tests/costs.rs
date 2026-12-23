//! Not tests: what things cost here. `cargo test --test costs -- --ignored --nocapture --test-threads 1`, with nothing else going on.
//! The comparison needs only what was there before the fence, so in a clone of `775ad99` it says what one cost without.

mod common;
use common::*;
use serde_json::json;
use std::{fs, thread, time::Instant};

/// The one in the middle, and the one that 9 of 10 stay under.
fn middle(mut all: Vec<f64>) -> (f64, f64) {
    all.sort_by(f64::total_cmp);
    (all[all.len() / 2], all[all.len() * 9 / 10])
}

/// `rounds` times this command, one after the other, in ms.
fn commands(testbed: &Testbed, command: &str, needs: &str, rounds: usize) -> Vec<f64> {
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut plugins = harewire::setup::build(&project).unwrap();
    let one = |_| {
        let stop = harewire_core::proc::Stop {
            cancel: Default::default(),
            deadline: Instant::now() + std::time::Duration::from_secs(60),
            max_seconds: 60,
        };
        let args = json!({"command": command, "needs": needs});
        let began = Instant::now();
        let r = plugins.tools[0].tools.call("", &args, &testbed.dir, &stop).unwrap();
        assert!(!r.is_error, "{}", r.output);
        began.elapsed().as_secs_f64() * 1000.0
    };
    (0..rounds).map(one).collect()
}

#[test]
#[ignore = "a measurement"]
fn what_a_command_costs() {
    own_home();
    let shell = "[store]\nuse = \"store.memory\"\n[[tool]]\nuse = \"shell\"\n";
    let testbed = Testbed::apart("cost").config(&["fence = true", &scripted(""), GRANTS, shell]);
    println!("one at a time, ms: the middle one (9 of 10 under)");
    for command in ["echo hi", "python -c pass", "node -e 0", "git --version"] {
        let [with, without] = ["", "everything"].map(|needs| middle(commands(&testbed, command, needs, 30)));
        println!("  {command:16} fence {:4.0} ({:.0})   none {:4.0} ({:.0})", with.0, with.1, without.0, without.1);
    }
    println!("eight at a time, ms: the middle one (9 of 10 under), and all 80");
    for command in ["echo hi", "python -c pass"] {
        for (needs, name) in [("", "fence"), ("everything", "none")] {
            let began = Instant::now();
            let all = thread::scope(|s| {
                let hands: Vec<_> = (0..8).map(|_| s.spawn(|| commands(&testbed, command, needs, 10))).collect();
                hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
            });
            let whole = began.elapsed().as_millis();
            let (mid, most) = middle(all);
            println!("  {command:16} {name:5} {mid:4.0} ({most:.0})   all {whole}");
        }
    }
}

/// Three tries side by side, each with six commands, a file and a check. The model answers at once, so all of it is ours.
#[test]
#[ignore = "a measurement"]
fn what_a_comparison_of_three_costs() {
    let (url, _) = brain(|body| match turns(body) {
        n @ 0..6 => answer("", &[("shell", json!({"command": format!("python -c \"print({n})\"")}))]),
        6 => answer("", &[("file_write", json!({"path": "answer.txt", "content": "right"}))]),
        _ => answer("done", &[]),
    });
    let store = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
    let snapshot = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
    let head = "allow = [\"file.*\", \"shell\"]\n";
    let testbed = Testbed::apart("cost-comparison");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    for profile in ["a", "b"] {
        fs::write(testbed.dir.join(format!("profiles/{profile}.toml")), "why = \"x\"\ninstructions = \"Hm.\"\n")
            .unwrap();
    }
    let ask = "[policy]\nuse = \"policy.ask\"\n";
    let testbed = testbed.config(&[head, &on_model(LOOPS[0], &url, PRICE), ask, store, snapshot, TOOLS]);
    let all = (0..7).map(|_| {
        let began = Instant::now();
        let comparison =
            ["compare", "--usd", "2", "write the answer", "--profiles", "a,b", "--tries", "1", "--at-once", "3"];
        let ran = testbed.call(&[&comparison[..], &["--check", "findstr right answer.txt", "--json"]].concat());
        let took = began.elapsed().as_secs_f64() * 1000.0;
        let end: serde_json::Value = serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}", ran.err));
        assert!(end["profiles"].as_array().unwrap().iter().all(|k| k["passed"] == 1), "{end:#}");
        took
    });
    let (mid, most) = middle(all.collect());
    println!("a comparison of three, ms: the middle one of 7 {mid:.0}, the slowest {most:.0}");
}
