//! The fence and practice were built side by side. What holds only if both do their part.

mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;

const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const FILES: &str = "[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"file.search\"\n";
const SKILL: &str = "---\nname: claims\ndescription: Use when claims are to be decided.\n---\nRun decide.py.\n";
const SCRIPT: &str = "open('answer.txt', 'w').write('right')\n";

fn used(body: &Value) -> usize {
    body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").count()
}

/// The first script that the model is told of, if there is one.
fn script(body: &Value) -> Option<Value> {
    let tool = body["tools"].as_array().unwrap().iter().find(|t| t["function"]["name"] == "skill__run")?;
    Some(tool["function"]["parameters"]["properties"]["script"]["enum"][0].clone())
}

/// The config has no fence. The job itself runs as the person set it up, and whatever practice starts runs in one: every try,
/// every improver, the scripts that they bring, and the checks.
#[test]
fn whatever_practice_starts_runs_in_the_fence_whatever_the_config_says() {
    let (url, _) = brain(|body| {
        let improver = body.to_string().contains("notes that make this agent do NEW jobs");
        match (improver, used(body), script(body)) {
            (true, 0, _) => answer(
                "",
                &[
                    ("file_write", json!({"path": "skill/SKILL.md", "content": SKILL})),
                    ("file_write", json!({"path": "skill/decide.py", "content": SCRIPT})),
                    ("shell", json!({"command": "python skill/decide.py"})),
                ],
            ),
            (true, ..) => answer("Done.\nIDEA: let a program decide\nWRONG AT: job-1 step 1", &[]),
            (false, 0, Some(id)) => answer("", &[("skill__run", json!({"script": id}))]),
            (false, 0, None) => answer(
                "",
                &[
                    ("file_write", json!({"path": "answer.txt", "content": "wrong"})),
                    ("shell", json!({"command": "python --version"})),
                ],
            ),
            _ => answer("done", &[]),
        }
    });
    let head = "allow = [\"file.*\", \"shell: python *\"]";
    let testbed =
        Testbed::apart("together").config(&[head, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, TOOLS]);
    let check = "findstr right answer.txt";
    assert_eq!(testbed.call(&["decide the claims please", "--check", check]).code, 1);
    let allow = ["--allow", "shell: python *", "--scripts", "--teach"];
    let ran = testbed.call(&[&["practice", "1", "--usd", "2", "--tries", "1", "--json"], &allow[..]].concat());
    let end: Value = serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err));
    assert_eq!(end["kept"]["skill"], "claims", "{end:#}{}", ran.err);

    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut store = harewire::history::store(&project).unwrap();
    let (mut tries, mut improvers, mut scripts, mut commands) = (0, 0, 0, 0);
    for run in harewire::history::all_runs(&mut *store).unwrap() {
        let events = store.events(&run).unwrap();
        let (a_try, an_improver) = (events[0].data["comparison"].is_object(), events[0].data["practice"].is_object());
        let practised = a_try || an_improver;
        (tries, improvers) = (tries + a_try as u32, improvers + an_improver as u32);
        for e in &events {
            let runs = e.data["tool"] == "shell" || e.data["tool"] == "skill/run";
            match e.kind.as_str() {
                "run.started" => assert_eq!(e.data["fence"] == true, practised, "{run}: {:#}", e.data),
                "tool.intent" if runs => {
                    assert_eq!(e.data["needs"], if practised { json!("") } else { Value::Null }, "{run}: {:#}", e.data);
                    (scripts, commands) =
                        (scripts + (e.data["tool"] == "skill/run") as u32, commands + practised as u32);
                }
                _ => {}
            }
        }
    }
    assert!(
        tries > 3 && improvers >= 2 && scripts > 0 && commands > scripts,
        "{tries} {improvers} {scripts} {commands}"
    );
}

/// Before the yes to a script a person reads what it can do. That is not the same with and without the fence.
#[test]
fn skills_on_says_what_its_scripts_can_do_here() {
    for (head, says, not) in [
        ("fence = true", "They run in the fence", "anything on this PC"),
        ("", "They can do anything on this PC", "in the fence"),
    ] {
        let testbed = Testbed::apart("together-on");
        fs::create_dir_all(testbed.dir.join("skills/claims")).unwrap();
        fs::write(testbed.dir.join("skills/claims/SKILL.md"), SKILL).unwrap();
        fs::write(testbed.dir.join("skills/claims/decide.py"), SCRIPT).unwrap();
        let testbed = testbed.config(&[head, &scripted(""), ASK, STORE, TOOLS]);
        let ran = testbed.call(&["skills", "on", "claims", "--trust"]);
        assert!(ran.code == 0 && ran.out.contains(says) && !ran.out.contains(not), "{}{}", ran.out, ran.err);
    }
}

/// A project can lie in another one. Its log is no more a part of the job than ours.
#[test]
fn the_folder_of_a_project_in_the_project_is_harewires_own_too() {
    let (url, seen) = brain(|body| match used(body) {
        0 => answer(
            "",
            &[
                ("file_list", json!({"depth": 5})),
                ("file_search", json!({"pattern": "LOG"})),
                ("file_read", json!({"path": "sub/.harewire/runs.txt"})),
                ("file_write", json!({"path": "sub/.harewire/runs.txt", "content": "x"})),
            ],
        ),
        _ => answer("done", &[]),
    });
    let testbed = Testbed::apart("together-sub");
    fs::create_dir_all(testbed.dir.join("sub/.harewire")).unwrap();
    fs::write(testbed.dir.join("sub/.harewire/runs.txt"), "THE LOG").unwrap();
    fs::write(testbed.dir.join("sub/mine.txt"), "LOG book").unwrap();
    let testbed =
        testbed.config(&["allow = [\"file.*\"]", &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, TOOLS, FILES]);
    assert_eq!(testbed.call(&["look around please"]).code, 0);
    let bodies = seen.lock().unwrap();
    let said: Vec<_> =
        bodies.last().unwrap()["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").collect();
    for (n, m) in said.iter().enumerate() {
        let text = m["content"].to_string();
        assert!(!text.contains("THE LOG"), "{text}");
        match n {
            0 | 1 => assert!(text.contains("sub/mine.txt") && !text.contains(".harewire"), "{text}"),
            _ => assert!(text.contains("refused: that folder is harewire's own bookkeeping"), "{text}"),
        }
    }
    assert_eq!(
        (said.len(), fs::read_to_string(testbed.dir.join("sub/.harewire/runs.txt")).unwrap()),
        (4, "THE LOG".into())
    );
}
