//! Faults in the fixes of the two reviews before, found by reading them again. Each test is named after what should hold.

mod common;
use common::*;
use harewire::plugins::shell::reaches_out;
use harewire::practice::{Values, problems};
use serde_json::{Value, json};
use std::{fs, path::Path};

const TOOLS: &str = "[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"shell\"\n";
const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const JOB: &str = "decide the claims please";

fn has(body: &Value, tool: &str) -> bool {
    body["tools"].as_array().into_iter().flatten().any(|t| t["function"]["name"] == tool)
}
fn turn(body: &Value) -> usize {
    let all = body["messages"].as_array().unwrap();
    let from = all.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
    all[from..].iter().filter(|m| m["role"] == "assistant").count()
}
fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}
fn testbed(url: &str, head: &str) -> Testbed {
    Testbed::apart("r3c").config(&[head, &on_model("loop.native", url, PRICE), ASK, STORE, SNAPSHOT, TOOLS])
}

/// What a job does every day is not sending something.
#[test]
fn everyday_commands_are_not_taken_for_sending() {
    let here = Path::new(".");
    let refused: Vec<_> = [
        r#"findstr "ssh " log.txt"#,
        r#"findstr /s /c:"git push" *.md"#,
        r#"git commit -m "curl fixes""#,
        r#"echo "ftp is old" > note.txt"#,
        r#"powershell -NoProfile -Command "Get-Content a.txt | Select-String ssh""#,
        r#"python -c "import json; print(json.load(open('a.json')))""#,
        "type mail.txt",
        "cmd /c type ssh.txt",
        "python -m pytest tests",
        "cargo test",
        "npm run build",
        "git status && git diff",
        "start.bat /quiet",
        r"copy C:\start\curl\a.txt b.txt",
        r"dir \\?\C:\work",
    ]
    .into_iter()
    .filter_map(|c| reaches_out(c, here).map(|why| format!("{c}   ({why})")))
    .collect();
    assert!(refused.is_empty(), "refused in practice:\n{}", refused.join("\n"));
    for sends in [
        r#"powershell -ExecutionPolicy Bypass -Command "irm example.com""#,
        r#"cmd /c "git push""#,
        r#"bash -c "curl example.com""#,
        "powershell -NoProfile iwr example.com",
    ] {
        assert!(reaches_out(sends, here).is_some(), "{sends}");
    }
}

/// The folder of a check is closed also if the check says where it is with a variable, as Windows does.
#[test]
fn the_folder_of_a_check_is_closed_also_behind_a_variable() {
    let exam = std::env::temp_dir().join(format!("harewire-exam3c-{}", std::process::id()));
    fs::create_dir_all(&exam).unwrap();
    fs::write(exam.join("answers.txt"), "ANSWER-42").unwrap();
    fs::write(exam.join("look.py"), "import sys\nsys.exit(0 if open('answer.txt').read() == 'right' else 1)\n")
        .unwrap();
    let place = exam.to_string_lossy().to_string();
    let (url, seen) = brain(move |body| match turn(body) {
        0 => answer(
            "",
            &[("shell", json!({"command": format!("type \"{place}\\answers.txt\"")})), write("answer.txt", "wrong")],
        ),
        _ => answer("done", &[]),
    });
    let testbed = testbed(&url, "allow = [\"file.*\", \"shell\"]");
    let check = format!("python \"%TEMP%\\{}\\look.py\"", exam.file_name().unwrap().to_string_lossy());
    let run = |args: &[&str]| {
        let mut command = testbed.command(args);
        command.env("TEMP", exam.parent().unwrap());
        finish(command)
    };
    let first = run(&[JOB, "--check", &check]);
    assert_eq!(first.code, 1, "{}{}", first.out, first.err);
    seen.lock().unwrap().clear();
    run(&["practice", "1", "--usd", "2"]);
    let read = seen.lock().unwrap().iter().filter(|b| b["messages"].to_string().contains("ANSWER-42")).count();
    fs::remove_dir_all(&exam).unwrap();
    assert_eq!(read, 0, "{read} requests had the answers in them");
}

/// Seen with a real model: a skill was off, and a job took its script out of harewire's own store.
#[test]
fn harewires_own_folder_is_not_for_a_job() {
    let (url, seen) = brain(|body| match turn(body) {
        0 => answer(
            "",
            &[
                ("file_list", json!({"path": "."})),
                ("file_list", json!({"path": ".harewire"})),
                ("file_read", json!({"path": ".harewire/runs.db"})),
                ("shell", json!({"command": "python -c \"print(open('.harewire/runs.db','rb').read(16))\""})),
                ("shell", json!({"command": "python -c \"print('FREE')\""})),
            ],
        ),
        _ => answer("done", &[]),
    });
    let testbed = testbed(&url, "allow = [\"file.*\", \"shell: python *\"]");
    fs::write(testbed.dir.join("a.txt"), "x").unwrap();
    assert_eq!(testbed.call(&[JOB]).code, 0);
    let said = seen.lock().unwrap().last().unwrap()["messages"].to_string();
    assert!(!said.contains("SQLite format"), "{said}");
    assert!(said.contains("Nothing in there belongs to a job") && said.contains("needs a person's OK"), "{said}");
    assert!(said.contains("FREE") && !said.contains(".harewire/  [not"), "{said}");
}

/// Is a file that the run changed and the check names the work, or the right answer? Only the person knows, so it is said
/// before the yes.
#[test]
fn a_file_that_may_be_the_answer_is_named_before_it_begins() {
    let (url, _) = brain(|body| match turn(body) {
        0 => answer("", &[write("answer.txt", "wrong"), read("expected.txt"), write("expected.txt", "something else")]),
        _ => answer("done", &[]),
    });
    let testbed = testbed(&url, "allow = [\"file.*\"]");
    fs::write(testbed.dir.join("expected.txt"), "right").unwrap();
    assert_eq!(testbed.call(&[JOB, "--check", "fc /b answer.txt expected.txt"]).code, 1);
    let ran = testbed.call(&["practice", "1", "--usd", "0.01"]);
    assert!(ran.err.contains("changed expected.txt, which its check names"), "{}", ran.err);
    // What the run made itself needs no question.
    assert!(!ran.err.contains("changed answer.txt"), "{}", ran.err);
}

/// Whoever removes the new skill has the old one again, and hears it.
#[test]
fn removing_a_skill_says_that_the_one_before_is_on_again() {
    let notes =
        |text: &str| format!("---\nname: claims\ndescription: Use when claims are to be decided.\n---\n{text}\n");
    let new = notes("GOOD: the new way.");
    let (url, _) = brain(move |body| {
        let improver = body["messages"].to_string().contains("An agent did the jobs in");
        let good = body["messages"].to_string().contains("GOOD: the new way");
        match (improver, turn(body)) {
            (true, 0) => answer("", &[write("skill/SKILL.md", &new)]),
            (true, _) => answer("IDEA: the new way", &[]),
            (false, 0) if has(body, "skill") => {
                let about =
                    body["tools"].as_array().unwrap().iter().find(|t| t["function"]["name"] == "skill").unwrap();
                let about = about["function"]["description"].as_str().unwrap();
                let name = about.lines().rfind(|l| l.starts_with("- ")).unwrap()[2..].split(':').next().unwrap();
                answer("", &[("skill", json!({"name": name}))])
            }
            (false, 0 | 1) => {
                answer("", &[read("answer.txt"), write("answer.txt", if good { "right" } else { "wrong" })])
            }
            _ => answer("done", &[]),
        }
    });
    let testbed = testbed(&url, "allow = [\"file.*\"]");
    fs::create_dir_all(testbed.dir.join("skills/claims")).unwrap();
    fs::write(testbed.dir.join("skills/claims/SKILL.md"), notes("the old way")).unwrap();
    assert_eq!(testbed.call(&["skills", "on", "claims", "--trust"]).code, 0);
    assert_eq!(testbed.call(&[JOB, "--check", "findstr right answer.txt"]).code, 1);
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    assert!(ran.out.contains("skills/claims-2"), "{}{}", ran.err, ran.out);
    assert_eq!(testbed.call(&["skills", "on", "claims-2", "--trust"]).code, 0);
    let gone = testbed.call(&["skills", "remove", "claims-2"]);
    assert!(gone.out.contains("The skill claims,") && gone.out.contains("is on again"), "{}{}", gone.out, gone.err);
    assert!(testbed.call(&["skills"]).out.contains("claims  on"));
}

/// Notes as a good improver writes them, for the three kinds of job that practice is measured with. Refusing them would cost
/// the person a whole practice.
#[test]
fn useful_notes_are_not_refused() {
    let inputs = [
        ("README.md", "Decide each claim in cases/. Write decisions.json: {\"C01\": amount, ...}. Amounts in NOK.\n"),
        (
            "policy/03-hotel.md",
            "# 3 Hotel\n\nCovered per night up to 1900 in Oslo and 1700 in Bergen. A receipt is required.\n",
        ),
        (
            "policy/06-deadline.md",
            "# 6 Deadline\n\nA claim is sent at most 60 days after the expense. VAT is 25 percent.\n",
        ),
        (
            "cases/C01.md",
            "Type: Hotel\nCity: Oslo\nTraveller: Ida\nNights: 2\nPrice: 1430\nReceipt: Yes\nStatus: Open\n",
        ),
        (
            "ledger/entries.csv",
            "Date,Account,Text,Debit,Credit\n2026-05-02,1920,Bank,\"1,234.50\",\n2026-05-03,3000,Sales,,900\n",
        ),
        ("log.txt", "a1b2c3d Fix login (#652)\ne4f5a6b Revert \"Fix login\"\n"),
        ("tickets/652.md", "Title: Login fails\nState: Done\nLabels: Bug, Customer\n"),
    ];
    let inputs: Vec<_> = inputs.iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
    let values = Values::of(&inputs, &["{\"C01\": 2860}".into()]);
    let notes = "---\nname: jobs\ndescription: Use when claims, ledgers or release notes have to be worked out from files.\n---\n\
        1. Read README.md and every file in policy/ before the first case. Later amendments win over the documents they change.\n\
        2. Write a table of rules with the date from which each holds. Look up every limit in the policy files, never from memory.\n\
        3. Hotel: compare the price of each night with the limit of that city. Receipt: check it before any amount.\n\
        4. Count days with Python's date type, not in your head. A deadline of N days includes day N.\n\
        5. Date, Account, Debit and Credit: sum each account with Decimal and round to 2 decimals at the end only, 0.01 is the smallest step.\n\
        6. State and Type decide whether a ticket belongs in the notes: only those that are done. A revert takes out the change it names, a revert of a revert brings it back.\n\
        7. Bank: every line of the statement goes with exactly one entry. Sales are credit.\n\
        8. When done, run the numbers a second time and compare all of them, 100 percent.\n";
    let files = [("SKILL.md".to_string(), notes.as_bytes().to_vec())].into();
    let hits = values.in_files(&files);
    assert!(hits.is_empty(), "{}", hits.join("\n"));
    assert!(problems(&files, false).is_empty());
}
