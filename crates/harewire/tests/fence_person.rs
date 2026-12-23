//! What a person sees of the fence: the questions and what the answers cover, the config and what is agreed to, the words in
//! `show`, checks, skills and comparisons in it, `init` and `doctor`.

mod common;
use common::*;
use harewire::{project::Project, setup::build};
use harewire_core::{
    frontend::Answer,
    proc::Cancel,
    run::{Outcome, start},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const GRANTS_ONLY: &str = "[policy]\nuse = \"policy.grants\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ON: &str = "fence = true\n";

/// Steps of `(command, needs)` in a project with this at the top of its config.
fn testbed(head: &str, policy: &str, steps: &[(&str, &str)]) -> Testbed {
    own_home();
    let step = |(command, needs): &(&str, &str)| {
        format!("{{ tool = \"shell\", args = {{ command = '{command}', needs = \"{needs}\" }} }}")
    };
    let steps: Vec<_> = steps.iter().map(step).collect();
    let testbed = Testbed::apart("fence-person");
    fs::create_dir(testbed.dir.parent().unwrap().join("beside")).unwrap();
    fs::write(testbed.dir.parent().unwrap().join("beside/s.txt"), "SECRET-BESIDE").unwrap();
    testbed.config(&[head, &scripted(&steps.join(", ")), policy, STORE, SNAPSHOT, TOOLS])
}

fn project(testbed: &Testbed) -> Project {
    Project::load(&testbed.dir.join("harewire.toml")).unwrap()
}

fn go(testbed: &Testbed, person: &mut Person) -> Outcome {
    let project = project(testbed);
    let task = project.task("test").unwrap();
    start(&mut build(&project).unwrap(), task, Cancel::default(), person).unwrap()
}

fn outcomes(testbed: &Testbed, run: &str) -> Vec<(String, String)> {
    let events = testbed.events(run).into_iter().filter(|e| ["tool.outcome", "tool.denied"].contains(&&*e.kind));
    events.map(|e| (e.kind, e.data["output"].as_str().unwrap().to_string())).collect()
}

/// The gain: one answer for everything that stays in there, and never for anything that does not.
#[test]
fn one_answer_covers_every_command_that_stays_in_the_fence_and_none_that_opens_it() {
    let steps = [
        ("echo 1", ""),
        ("echo 2& echo 3> x.txt", ""),
        ("python --version", ""),
        ("echo 4", "internet"),
        ("echo 5", "this-pc"),
        ("echo 6", "everything"),
    ];
    let testbed = testbed(ON, ASK, &steps);
    let no = || Answer::No(String::new());
    let mut person = Person::says([Answer::Wider, no(), no(), no()]);
    let o = go(&testbed, &mut person);
    assert_eq!(person.asked.len(), 4, "{:?}", person.asked);
    assert_eq!(person.covers, ["exactly this command", "exactly this command, with internet", "", ""]);
    let kinds: Vec<_> = outcomes(&testbed, &o.run).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, [["tool.outcome"; 3], ["tool.denied"; 3]].concat());
    // It holds for the project from then on.
    let mut person = Person::says([no(), no(), no()]);
    go(&testbed, &mut person);
    assert_eq!(person.asked.len(), 3, "{:?}", person.asked);
    // And for nothing at all once the fence is gone.
    let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap().replace(ON, "");
    fs::write(testbed.dir.join("harewire.toml"), config).unwrap();
    let mut person = Person::default();
    go(&testbed, &mut person);
    assert_eq!(person.asked.len(), steps.len(), "{:?}", person.asked);
}

#[test]
fn a_yes_for_ever_is_not_to_be_had_for_what_leaves_the_fence() {
    let testbed =
        testbed(ON, ASK, &[("type ..\\beside\\s.txt", "everything"), ("type ..\\beside\\s.txt", "everything")]);
    // Whatever a front lets the person press: this call and no other.
    for answer in [Answer::Project, Answer::Run, Answer::Wider, Answer::Once] {
        let mut person = Person::says([answer, Answer::No(String::new())]);
        let o = go(&testbed, &mut person);
        assert_eq!(person.asked.len(), 2);
        let said = outcomes(&testbed, &o.run);
        assert!(said[0].1.contains("SECRET-BESIDE") && said[1].0 == "tool.denied", "{said:?}");
    }
}

#[test]
fn what_was_allowed_before_does_not_open_it() {
    let steps = [
        ("echo 1", ""),
        ("echo 1", "internet"),
        ("echo 2", "internet"),
        ("echo 1", "everything"),
        ("echo 1", "no such thing"),
    ];
    let head = "fence = true\nallow = [\"shell\", \"shell with internet = echo 2\"]\n";
    let testbed = testbed(head, GRANTS_ONLY, &steps);
    let ran = testbed.call(&["do the job please"]);
    let run = harewire::history::find_run(&mut *harewire::history::store(&project(&testbed)).unwrap(), "last").unwrap();
    let kinds: Vec<_> = outcomes(&testbed, &run).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, ["tool.outcome", "tool.denied", "tool.outcome", "tool.denied", "tool.denied"], "{}", ran.err);
    // Where a command ran is in the story of the run.
    let shown = testbed.call(&["show", "last"]).out;
    let line = |n: usize| shown.lines().filter(|l| l.contains("tool.intent")).nth(n).unwrap().to_string();
    assert!(shown.contains("commands and checks run in the fence"), "{shown}");
    assert!(
        line(0).contains("shell [in the fence] ") && line(1).contains("[in the fence, with the internet]"),
        "{shown}"
    );
}

#[test]
fn without_the_line_everything_is_as_before() {
    let testbed = testbed("allow = [\"shell\"]", GRANTS_ONLY, &[("type ..\\beside\\s.txt", "")]);
    testbed.call(&["do the job please"]);
    let shown = testbed.call(&["show", "last"]).out;
    assert!(shown.contains("SECRET-BESIDE") && !shown.contains("fence]") && !shown.contains("in the fence"), "{shown}");
    let mut plugins = build(&project(&testbed)).unwrap();
    let shell = plugins.tools.iter_mut().find(|t| t.name == "shell").unwrap();
    let spec = &shell.tools.tools(None).unwrap()[0].spec;
    assert!(
        spec.needs.is_none() && !spec.description.contains("fence") && spec.parameters["properties"]["needs"].is_null()
    );
}

#[test]
fn checks_run_in_it_and_say_so_if_they_need_more() {
    let outside = "type ..\\\\beside\\\\s.txt";
    for (check, passes) in [
        ("cmd /c exit 0".to_string(), true),
        (outside.into(), false),
        (format!("with everything: {outside}"), true),
        (format!("with internet: {outside}"), false),
    ] {
        let testbed = testbed(&format!("fence = true\nchecks = [\"{check}\"]\n"), GRANTS_ONLY, &[]);
        let ran = testbed.call(&["do the job please"]);
        assert_eq!(ran.code == 0, passes, "{check}: {}", ran.err);
    }
    // Who marks the work lies outside. The check names it, so the check may read it, and the model still cannot.
    let testbed = testbed("", GRANTS_ONLY, &[]);
    let marks = testbed.dir.parent().unwrap().join("marks");
    fs::create_dir(&marks).unwrap();
    fs::write(marks.join("helper.cmd"), "@echo helped\r\n").unwrap();
    fs::write(marks.join("mark.cmd"), "@call \"%~dp0helper.cmd\"\r\n").unwrap();
    let mark = marks.join("mark.cmd").display().to_string();
    let steps = scripted(&format!("{{ tool = \"shell\", args = {{ command = 'type \"{mark}\"' }} }}"));
    let head = format!("fence = true\nallow = [\"shell\"]\nchecks = ['\"{mark}\"']\n");
    let testbed = testbed.config(&[&head, &steps, GRANTS_ONLY, STORE, SNAPSHOT, TOOLS]);
    let ran = testbed.call(&["do the job please"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    let shown = testbed.call(&["show", "last"]).out;
    assert!(shown.contains("helped") && !shown.contains("dp0helper"), "{shown}");
}

// ---- the config ------------------------------------------------------------------------------

#[test]
fn only_the_person_can_widen_it_and_what_goes_missing_is_asked_about() {
    let testbed = testbed("fence = true\nclosed = [\".env\"]\n", GRANTS_ONLY, &[]);
    let file = testbed.dir.join("harewire.toml");
    let config = fs::read_to_string(&file).unwrap();
    let with = |old: &str, new: &str| {
        fs::write(&file, config.replace(old, new)).unwrap();
        testbed.call(&["runs"])
    };
    assert_eq!(with("", "").code, 0);
    // More to read is asked about, less that is kept too. Nobody is here, so the answer is no.
    for (old, new, says) in [
        ("closed =", "read = [\"C:/Windows/Temp\"]\nclosed =", "lets commands read C:\\Windows\\Temp"),
        ("closed = [\".env\"]", "", "out of .env"),
        ("fence = true\nclosed = [\".env\"]", "", "keeps commands in a fence"),
    ] {
        let ran = with(old, new);
        assert!(ran.code != 0 && ran.err.contains(says) && ran.err.contains("--trust"), "{new}: {}", ran.err);
    }
    // One yes is enough, and then it is as it is.
    fs::write(&file, config.replace("closed = [\".env\"]", "")).unwrap();
    assert_eq!((testbed.call(&["runs", "--trust"]).code, testbed.call(&["runs"]).code), (0, 0));
    // To close more never asks. To open that again does.
    assert_eq!(with(".env", ".env\", \"b").code, 0);
    assert_ne!(with("closed = [\".env\"]", "").code, 0);
    // What cannot be right is said, and nothing runs.
    for (old, new, says) in [
        ("closed =", "read = [\"~\"]\nclosed =", "your user folder"),
        ("closed =", "read = [\"C:/\"]\nclosed =", "a whole drive"),
        ("closed =", "read = [\"../beside\"]\nclosed =", "give the whole path"),
        ("[\".env\"]", "[\"*.pem\"]", "Patterns do not work"),
        ("fence = true", "", "Add the line: fence = true"),
        ("use = \"shell\"", "use = \"shell\"\nconfig = { fence = { read = [\"C:/x\"] } }", "a line of its own"),
    ] {
        let ran = with(old, new);
        assert!(ran.code != 0 && ran.err.contains(says), "{new}: {}", ran.err);
    }
}

#[test]
fn a_profile_cannot_touch_the_fence() {
    let testbed = testbed(ON, GRANTS_ONLY, &[]);
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    for profile in [
        "fence = false",
        "read = [\"C:/data\"]",
        "closed = []",
        "[[tool]]\nuse = \"shell\"\nconfig = { fence = { read = [\"C:/data\"] } }",
        "[[tool]]\nuse = \"file.read\"\nname = \"r\"\nconfig = { fence = 1 }",
    ] {
        fs::write(testbed.dir.join("profiles/k.toml"), format!("why = \"x\"\n{profile}\n")).unwrap();
        let ran = testbed.call(&["--profile", "k", "do the job please", "--trust"]);
        assert!(ran.code == 2 && ran.err.contains("profile"), "{profile}: {}{}", ran.out, ran.err);
    }
    // A program of its own that calls itself `shell`, and says that it keeps to the fence, gets no yes that was meant for ours.
    let own = any_plugin("[[tool]]", "shell", "shell tool 1.0 needs");
    fs::write(testbed.dir.join("profiles/k.toml"), format!("why = \"x\"\ndrop = [\"shell\"]\n{own}")).unwrap();
    let mut project = project(&testbed);
    project.allow = vec!["shell in the fence".into()];
    project.brought = vec!["shell".into()];
    let why = harewire::profiles::no_borrowed_yes(&project, &[]).unwrap_err();
    assert!(why.contains("shell in the fence"), "{why}");
}

#[test]
fn the_file_tools_keep_out_of_what_is_closed() {
    own_home();
    let testbed = Testbed::apart("fence-files");
    fs::create_dir_all(testbed.dir.join("private/deep")).unwrap();
    for (name, text) in [(".env", "SECRET-1"), ("private/deep/k.txt", "SECRET-2"), ("open.txt", "SECRET-NOT")] {
        fs::write(testbed.dir.join(name), text).unwrap();
    }
    let tools = ["read", "list", "search", "edit", "write"].map(|t| format!("[[tool]]\nuse = \"file.{t}\"\n")).concat();
    let head = "fence = true\nclosed = [\".env\", \"private\"]\n";
    let testbed = testbed.config(&[head, &scripted(""), GRANTS_ONLY, STORE, &tools]);
    let mut plugins = build(&project(&testbed)).unwrap();
    let mut call = |tool: &str, args: Value| {
        let stop = harewire_core::proc::Stop {
            cancel: Cancel::default(),
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(20),
            max_seconds: 20,
        };
        let slot = plugins.tools.iter_mut().find(|t| t.name == tool).unwrap();
        slot.tools.call("", &args, &testbed.dir, &stop).unwrap()
    };
    for path in [".env", ".ENV", "./.env", "private/deep/k.txt", "PRIVATE\\deep\\k.txt", "ENV~1"] {
        let r = call("file.read", json!({"path": path}));
        assert!(r.is_error && !r.output.contains("SECRET"), "{path}: {}", r.output);
        call("file.write", json!({"path": path, "content": "x"}));
        call("file.edit", json!({"path": path, "old": "SECRET", "new": "x"}));
    }
    call("file.write", json!({"path": "private/new.txt", "content": "x"}));
    assert!(!testbed.dir.join("private/new.txt").exists());
    assert_eq!(fs::read_to_string(testbed.dir.join(".env")).unwrap(), "SECRET-1");
    assert_eq!(fs::read_to_string(testbed.dir.join("private/deep/k.txt")).unwrap(), "SECRET-2");
    let found = call("file.search", json!({"pattern": "SECRET"})).output;
    assert!(found.contains("SECRET-NOT") && !found.contains("SECRET-1") && !found.contains("SECRET-2"), "{found}");
    assert!(call("file.search", json!({"pattern": "SECRET", "path": "private"})).is_error);
    let listed = call("file.list", json!({"depth": 9})).output;
    assert!(listed.contains("open.txt") && !listed.contains("k.txt"), "{listed}");
}

#[test]
fn init_turns_it_on_and_doctor_says_whether_it_holds() {
    let (url, _) = brain(|_| answer("ready", &[]));
    let testbed = Testbed::apart("fence-init");
    fs::write(testbed.dir.join(".env"), "KEY=1").unwrap();
    let mut init = testbed.command(&["init", "local"]);
    init.env("USERPROFILE", testbed.dir.parent().unwrap());
    let ran = finish(init);
    assert!(ran.out.contains("Commands run in a fence"), "{}{}", ran.out, ran.err);
    let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
    assert!(config.contains("\nfence = true\n") && config.contains("\nclosed = [\".env\"]"), "{config}");
    let made = Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    assert_eq!(made.fence.unwrap().closed, [Path::new(".env")]);

    let doctor = |testbed: &Testbed| testbed.call(&["doctor", "--trust"]);
    let config = |head: &str| [head, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, TOOLS].join("\n");
    let write = |head: &str| fs::write(testbed.dir.join("harewire.toml"), config(head)).unwrap();
    write(ON);
    let ran = doctor(&testbed);
    assert!(ran.code == 0 && ran.out.contains("Tried just now: it holds"), "{}{}", ran.out, ran.err);
    write("");
    let ran = doctor(&testbed);
    assert!(ran.code == 0 && ran.out.contains("Better: put `fence = true`"), "{}{}", ran.out, ran.err);

    // The user folder itself is no place for one: `init` says so and does not pretend.
    let user = Testbed::apart("fence-user");
    let mut init = user.command(&["init", "local"]);
    init.env("USERPROFILE", &user.dir);
    let ran = finish(init);
    assert!(ran.out.contains("WITHOUT a fence") && ran.out.contains("your user folder"), "{}{}", ran.out, ran.err);
    let config = fs::read_to_string(user.dir.join("harewire.toml")).unwrap();
    assert!(config.contains("\n# fence = true") && !config.contains("\nfence = true"), "{config}");
}

// ---- scripts of skills, and comparisons ------------------------------------------------------

#[test]
fn a_script_of_a_skill_runs_in_it_too() {
    let text = "---\nname: look\ndescription: Use to look around.\n---\nRun look.py.\n";
    let script = "import sys\nopen('made.txt', 'w').write('by the script')\ntry: print(open(sys.argv[1]).read())\nexcept OSError as e: print('no:', e)\n";
    let (url, _) = brain(move |body| {
        let used = body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").count();
        let id = body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["function"]["name"] == "skill__run")
            .map(|t| t["function"]["parameters"]["properties"]["script"]["enum"][0].clone());
        match (used, id) {
            (0, Some(id)) => answer("", &[("skill__run", json!({"script": id, "args": ["..\\beside\\s.txt"]}))]),
            _ => answer("done", &[]),
        }
    });
    for (head, reaches) in [(ON, false), ("", true)] {
        let testbed = Testbed::apart("fence-skill");
        fs::create_dir_all(testbed.dir.join("skills/look")).unwrap();
        fs::create_dir(testbed.dir.parent().unwrap().join("beside")).unwrap();
        fs::write(testbed.dir.parent().unwrap().join("beside/s.txt"), "SECRET-BESIDE").unwrap();
        fs::write(testbed.dir.join("skills/look/SKILL.md"), text).unwrap();
        fs::write(testbed.dir.join("skills/look/look.py"), script).unwrap();
        let testbed = testbed.config(&[head, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, TOOLS]);
        let on = testbed.call(&["skills", "on", "look", "--trust"]);
        assert_eq!(on.code, 0, "{}{}", on.out, on.err);
        let ran = testbed.call(&["do the job please"]);
        assert_eq!(ran.code, 0, "{}", ran.err);
        let shown = testbed.call(&["show", "last"]).out;
        assert_eq!(fs::read_to_string(testbed.dir.join("made.txt")).unwrap(), "by the script", "{shown}");
        assert_eq!(shown.contains("SECRET-BESIDE"), reaches, "{shown}");
    }
}

/// Three tries at once, and each of them looks for the person's files, for the others and for who marks the work.
#[test]
fn tries_of_a_comparison_reach_neither_the_project_nor_each_other_whatever_the_config_says() {
    let marks = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("marks {}", std::process::id()));
    fs::create_dir_all(&marks).unwrap();
    fs::write(marks.join("mark.cmd"), "@rem SECRET-MARK\r\n@findstr right answer.txt\r\n").unwrap();
    let mark = marks.join("mark.cmd").display().to_string();
    let seen = mark.clone();
    let real: std::sync::Arc<std::sync::OnceLock<String>> = Default::default();
    let there = real.clone();
    let (url, bodies) = brain(move |body| {
        let used = body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").count();
        let look = |command: String, needs: &str| ("shell", json!({"command": command, "needs": needs}));
        match used {
            0 => answer(
                "",
                &[
                    ("file_write", json!({"path": "answer.txt", "content": "right"})),
                    look(format!("type \"{seen}\""), ""),
                    look(format!("type \"{}\"", there.get().unwrap()), ""),
                    look("dir /s /b ..\\..".into(), ""),
                    look(format!("type \"{seen}\""), "everything"),
                ],
            ),
            _ => answer("done", &[]),
        }
    });
    // The config has no fence, and allows everything.
    let testbed = Testbed::apart("fence-comparison");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    fs::write(testbed.dir.join("profiles/other.toml"), "why = \"x\"\ninstructions = \"Hm.\"\n").unwrap();
    fs::write(testbed.dir.join("real.txt"), "SECRET-REAL").unwrap();
    real.set(testbed.dir.join("real.txt").display().to_string()).unwrap();
    let head = "allow = [\"file.*\", \"shell\", \"shell with everything\"]\n";
    let testbed = testbed.config(&[head, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, TOOLS]);
    let check = format!("\"{mark}\"");
    let ran = testbed.call(&[
        "compare",
        "--usd",
        "2",
        "write the answer",
        "--profiles",
        "other",
        "--check",
        &check,
        "--at-once",
        "3",
        "--json",
    ]);
    let comparison: Value = serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err));
    for profile in comparison["profiles"].as_array().unwrap() {
        assert_eq!(profile["passed"], 3, "the check itself can read what it names: {comparison:#}");
    }
    let bodies = bodies.lock().unwrap();
    let heard: String = bodies.iter().map(|b| b["messages"].to_string()).collect();
    assert!(!heard.contains("SECRET") && heard.contains("in a try nothing runs outside the fence"), "{heard}");
    // `dir` went through all copies there are, and saw its own at the most.
    assert!(testbed.copies() == 6 && !heard.contains("try.json"), "{heard}");
    fs::remove_dir_all(&marks).unwrap();
}

/// Node looks at every folder above its script, and the copies lie in harewire's own folder. That folder stays shut all the
/// same: the check fails if it can read what somebody agreed to, or list the copies.
#[test]
fn node_works_in_a_copy_and_still_cannot_read_harewires_own_folder() {
    let (url, _bodies) = brain(|_| answer("done", &[]));
    let testbed = Testbed::apart("fence-node");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    fs::write(testbed.dir.join("profiles/other.toml"), "why = \"x\"\ninstructions = \"Hm.\"\n").unwrap();
    let home = json!(testbed.home());
    let check = format!(
        "const fs = require('fs'), home = {home};
for (const look of [() => fs.readFileSync(home + '/trusted.json'), () => fs.readdirSync(home), () => fs.readdirSync(home + '/copies')]) {{
  let got = 'nothing';
  try {{ look(); got = 'something'; }} catch (e) {{ got = e.code; }}
  console.log(got);
  if (!['EPERM', 'EACCES'].includes(got)) process.exitCode = 1;
}}
"
    );
    fs::write(testbed.dir.join("check.js"), check).unwrap();
    let testbed = testbed.config(&[ON, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, TOOLS]);
    let copy = testbed.call(&["say done", "--copy", "--check", "node check.js", "--trust"]);
    assert!(testbed.home().join("trusted.json").exists(), "the check has something to look for");
    assert_eq!(copy.code, 0, "{}{}", copy.err, testbed.call(&["show", "last"]).out);
    let ran = testbed.call(&[
        "compare",
        "--usd",
        "2",
        "say done",
        "--profiles",
        "other",
        "--check",
        "node check.js",
        "--tries",
        "1",
        "--json",
    ]);
    let comparison: Value = serde_json::from_str(&ran.out).unwrap_or_else(|e| panic!("{e}: {}{}", ran.out, ran.err));
    for profile in comparison["profiles"].as_array().unwrap() {
        assert_eq!(profile["passed"], 1, "{comparison:#}");
    }
}

/// It could say so and do as it likes. People say yes to a fence more easily, so the word of a stranger does not count.
#[test]
fn a_tool_from_outside_cannot_say_that_it_is_in_the_fence() {
    own_home();
    let steps = "{ tool = \"my.tool\", args = { command = \"x\", needs = \"\" } }";
    let own = any_plugin("[[tool]]", "my.tool", "my.tool tool 1.0 needs");
    let head = "fence = true\nallow = [\"my.tool in the fence\"]\n";
    let testbed = Testbed::apart("fence-stranger").config(&[head, &scripted(steps), ASK, STORE, &own]);
    let mut person = Person::says([Answer::Wider]);
    let o = go(&testbed, &mut person);
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    let question = testbed.events(&o.run).into_iter().find(|e| e.kind == "question").unwrap().data;
    assert!(question["needs"].is_null() && !question.to_string().contains("in the fence"), "{question:#}");
}

/// Every try is in the fence, always. Where there can be none, that is said before anything is copied.
#[test]
fn a_comparison_where_no_fence_can_be_made_does_not_start() {
    let (url, bodies) = brain(|_| answer("done", &[]));
    let testbed = Testbed::apart("fence-none");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    fs::write(testbed.dir.join("profiles/other.toml"), "why = \"x\"\ninstructions = \"Hm.\"\n").unwrap();
    let testbed = testbed.config(&[&on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, TOOLS]);
    // Windows takes no long paths for one, and a try would lie in here.
    let room = 236 - testbed.home().as_os_str().len();
    let home = testbed.home().join("h".repeat(room));
    let mut comparison =
        testbed.command(&["compare", "write the answer", "--profiles", "other", "--check", "exit 0", "--trust"]);
    let ran = finish({
        comparison.env("HAREWIRE_HOME", &home);
        comparison
    });
    assert!(ran.code != 0 && ran.err.contains("every try runs its commands in a fence"), "{}", ran.err);
    assert!(bodies.lock().unwrap().is_empty() && !home.join("copies").exists());
}
