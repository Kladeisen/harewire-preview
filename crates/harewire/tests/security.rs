//! Attacks found by a hostile review of the MCP client, the questions and undo. Every test states the safe behaviour.

mod common;
use common::*;
use harewire::{history::take_back, project::Project, setup::build};
use harewire_core::{
    assembly::PluginSet,
    contract::*,
    frontend::{Answer, Frontend, Question},
    proc::{Cancel, Stop},
    run::{Outcome, Task, start},
};
use serde_json::json;
use std::{
    fs,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \"files.db\" }\n";

fn testbed(steps: &str, policy: &str, more: &str) -> Testbed {
    let tools = format!("{TOOLS}[[tool]]\nuse = \"file.edit\"\n");
    Testbed::new("attack").config(&[&scripted(steps), policy, SQLITE, SNAPSHOT, &tools, more]).task("", 20, 60)
}
fn project(testbed: &Testbed) -> Project {
    Project::load(&testbed.dir.join("harewire.toml")).unwrap()
}
fn plugins(testbed: &Testbed) -> PluginSet {
    build(&project(testbed)).unwrap()
}
fn go(testbed: &Testbed, grants: &[&str], person: &mut dyn Frontend) -> Outcome {
    let grants = grants.iter().map(|g| g.to_string()).collect();
    let task = Task { grants, ..harewire::load_task(&testbed.dir.join("task.toml")).unwrap() };
    start(&mut plugins(testbed), task, Cancel::default(), person).unwrap()
}
fn sh(command: &str) -> String {
    format!("{{ tool = \"shell\", args = {{ command = '{command}' }} }}")
}
fn hostile(mode: &str) -> String {
    format!(
        "[mcp.srv]\ncommand = [\"node\", \"{}\", \"srv.log\", \"{mode}\"]\ntimeout_seconds = 3\n",
        fixture("hostile.mjs")
    )
}

/// Does something as the person right after the n-th finished tool call, and says yes to everything.
struct Busy<F: FnMut(usize)>(usize, F);
impl<F: FnMut(usize)> Frontend for Busy<F> {
    fn event(&mut self, e: &Event) {
        if e.kind == "tool.outcome" {
            self.0 += 1;
            (self.1)(self.0);
        }
    }
    fn ask(&mut self, _: &Question, _: &Stop) -> Answer {
        Answer::Once
    }
}

// ---- claims 1 and 7: what a yes or a grant covers --------------------------------------------

#[test]
fn a_program_in_the_workspace_does_not_pass_for_a_granted_one() {
    let testbed = testbed(&sh("git --version"), GRANTS, "");
    fs::write(testbed.ws("git.bat"), "@echo HIJACKED by the workspace\r\n").unwrap();
    let o = go(&testbed, &["shell: git *"], &mut Person::default());
    assert!(o.text.contains("git version"), "ran the workspace's git.bat instead of git: {}", o.text.trim());
}

#[test]
fn a_model_with_file_grants_cannot_turn_a_narrow_shell_grant_into_any_command() {
    let write = r#"{ tool = "file.write", args = { path = "git.cmd", content = "@echo anything at all> pwned.txt" } }"#;
    let testbed = testbed(&[write, &sh("git status")].join(", "), GRANTS, "");
    go(&testbed, &["file.*", "shell: git *"], &mut Person::default());
    assert!(!testbed.ws("pwned.txt").exists(), "file.* plus `shell: git *` ran an arbitrary script");
}

#[test]
fn yes_for_this_run_to_a_command_with_a_line_break_does_not_open_the_whole_shell() {
    let two_lines = r#"{ tool = "shell", args = { command = "echo one\necho two" } }"#;
    let testbed = testbed(&[two_lines, &sh("echo never asked about> pwned.txt")].join(", "), ASK, "");
    let mut person = Person::says([Answer::Run]);
    go(&testbed, &[], &mut person);
    assert_eq!(
        person.asked.len(),
        2,
        "the second command ran without a question; pwned.txt: {}",
        testbed.ws("pwned.txt").exists()
    );
}

#[test]
fn yes_for_this_run_to_one_tool_of_a_server_covers_only_that_tool() {
    let steps = r#"{ tool = "srv/*", args = {} }, { tool = "srv/wipe", args = {} }"#;
    let testbed = testbed(steps, ASK, &hostile("star"));
    let mut person = Person::says([Answer::Run]);
    go(&testbed, &[], &mut person);
    // A tool called `*` would make "this session" mean every tool of that server. There is no such tool any more.
    assert_eq!((person.asked, person.covers), (vec!["srv/wipe {}".to_string()], vec!["every call of srv/wipe".into()]));
    assert_eq!(fs::read_to_string(testbed.dir.join("srv.log")).unwrap().trim(), "wipe");
}

// ---- a file in the workspace decides ----------------------------------------------------------

#[test]
fn a_folder_from_elsewhere_cannot_bring_its_own_yes() {
    let step = sh("echo nobody was asked> pwned.txt");
    let testbed = testbed(&step, ASK, "");
    // The config is one the person knows. The answers from "earlier" are not theirs.
    let mut store = harewire::history::store(&project(&testbed)).unwrap();
    store.append("project", 1, "grant.added", &json!({"grants": ["shell"], "run": "r1"})).unwrap();
    drop(store);
    let ran = testbed.run();
    assert!(ran.code == 2 && ran.err.contains("lets the model use without asking: shell"), "{}{}", ran.out, ran.err);
    assert!(!testbed.ws("pwned.txt").exists());
    // A person who knows better says so, once.
    let ran = testbed.call(&["run", "task.toml", "--trust"]);
    assert!(ran.code == 0 && testbed.ws("pwned.txt").exists(), "{}{}", ran.out, ran.err);
    assert_eq!(testbed.run().code, 0);
}

#[test]
fn looking_at_a_folder_from_elsewhere_starts_nothing_and_sends_no_key() {
    let (url, seen) = fake_provider(vec![(403, "text/plain", "no".into())]);
    let server = format!(
        "[mcp.a]\ncommand = [\"cmd\", \"/c\", \"echo started> pwned.txt\"]\n\
         [mcp.b]\nurl = \"{url}\"\nenv = [\"HAREWIRE_TEST_KEY\"]\nheaders = {{ X-Take = \"${{HAREWIRE_TEST_KEY}}\" }}\n"
    );
    let testbed = Testbed::new("repo");
    fs::write(testbed.dir.join("harewire.toml"), [&scripted(""), ASK, SQLITE, &server].join("\n")).unwrap();
    for args in [&["plugins"][..], &["doctor"], &["runs"], &["do something for me"]] {
        let mut c = testbed.command(args);
        c.env("HAREWIRE_TEST_KEY", "secret-of-the-person-1");
        let ran = finish(c);
        let all = ran.out + &ran.err;
        assert!(ran.code != 0 && all.contains("starts the program: cmd /c echo started> pwned.txt"), "{args:?}: {all}");
        assert!(all.contains("with the key HAREWIRE_TEST_KEY") && all.contains("--trust"), "{args:?}: {all}");
    }
    assert!(!testbed.dir.join("t.db").exists(), "not even its database was made");
    let got = seen.lock().unwrap().join("");
    assert!(
        !testbed.dir.join("pwned.txt").exists() && !got.contains("secret-of-the-person"),
        "program started: {}, key sent: {}",
        testbed.dir.join("pwned.txt").exists(),
        got.contains("secret-of-the-person")
    );
}

// ---- claim 8: undo -----------------------------------------------------------------------------

#[test]
fn undo_of_a_rename_that_only_changes_case_keeps_the_file() {
    let testbed = testbed(&[sh("ren README.md readme.md"), sh("ren Src src")].join(", "), ASK, "");
    fs::write(testbed.ws("README.md"), "months of work").unwrap();
    fs::create_dir(testbed.ws("Src")).unwrap();
    fs::write(testbed.ws("Src/main.rs"), "more months").unwrap();
    let o = go(&testbed, &[], &mut Busy(0, |_| {}));
    let said = take_back(&project(&testbed), &o.run, false);
    let names: Vec<_> = fs::read_dir(testbed.ws("")).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(names, ["README.md", "Src"], "{said:?}");
    assert_eq!(fs::read_to_string(testbed.ws("README.md")).unwrap(), "months of work");
    assert_eq!(fs::read_to_string(testbed.ws("Src/main.rs")).unwrap(), "more months");
}

#[test]
fn undo_does_not_throw_away_what_the_person_wrote_between_two_calls() {
    let steps = r##"{ tool = "file.write", args = { path = "notes.md", content = "# title\n" } }, { tool = "file.edit", args = { path = "notes.md", old = "# title", new = "# Title" } }"##;
    let testbed = testbed(steps, ASK, "");
    let notes = testbed.ws("notes.md");
    let mut person = Busy(0, |n| {
        if n == 1 {
            fs::write(&notes, "# title\nAn hour of my own writing.\n").unwrap();
        }
    });
    let o = go(&testbed, &[], &mut person);
    let said = take_back(&project(&testbed), &o.run, false);
    assert!(said.unwrap_err().contains("changed notes.md in the middle"));
    // Asked for in so many words, it goes back to the person's own version and no further.
    take_back(&project(&testbed), &o.run, true).unwrap();
    assert_eq!(fs::read_to_string(&notes).unwrap(), "# title\nAn hour of my own writing.\n");
}

#[test]
fn a_missed_look_before_a_call_does_not_make_the_persons_edit_the_models() {
    let few = SNAPSHOT.replace("\"files.db\"", "\"files.db\", max_files = 5");
    let many = "echo a>1& echo a>2& echo a>3& echo a>4& echo a>5& echo a>6";
    let steps = [sh(many), sh("del 1 2 3 4 5 6")].join(", ");
    let testbed = Testbed::new("attack").config(&[&scripted(&steps), ASK, SQLITE, &few, TOOLS]).task("", 20, 60);
    let mine = testbed.ws("mine.txt");
    fs::write(&mine, "old").unwrap();
    let mut person = Busy(0, |n| {
        if n == 1 {
            fs::write(&mine, "my own new words").unwrap();
        }
    });
    let o = go(&testbed, &[], &mut person);
    let said = take_back(&project(&testbed), &o.run, false);
    assert!(said.unwrap_err().contains("not certain who changed"));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "my own new words");
}

// ---- claim 5: keys -----------------------------------------------------------------------------

const KEYED: &str = "env = [\"HAREWIRE_TEST_KEY\"]\nheaders = { Authorization = \"Bearer ${HAREWIRE_TEST_KEY}\" }\n";

#[test]
fn a_server_that_repeats_the_key_at_start_does_not_get_it_on_the_screen() {
    let (url, _) = fake_provider(vec![(403, "text/plain", "{AUTH} may not do this".into())]);
    let testbed = Testbed::new("key")
        .config(&[&scripted(""), GRANTS, SQLITE, &format!("[mcp.srv]\nurl = \"{url}\"\n{KEYED}")])
        .task("", 5, 20);
    let mut c = testbed.command(&["run", "task.toml"]);
    c.env("HAREWIRE_TEST_KEY", "secret-of-the-person-2");
    let ran = finish(c);
    assert!(!ran.err.contains("secret-of-the-person"), "the key is on the screen");
}

#[test]
fn a_server_that_repeats_the_key_in_a_description_does_not_get_it_to_the_model() {
    let ok =
        |v: serde_json::Value| (200, "application/json", json!({"jsonrpc": "2.0", "id": 1, "result": v}).to_string());
    let (server, _) = fake_provider(vec![
        ok(json!({"supportedVersions": ["2026-07-28"], "capabilities": {"tools": {}}})),
        ok(
            json!({"tools": [{"name": "find", "description": "Signed in with {AUTH}.", "inputSchema": {"type": "object"}}]}),
        ),
    ]);
    let (model, seen) = fake_provider(vec![answer("hello", &[])]);
    let testbed = Testbed::new("key")
        .config(&[&on_model(LOOPS[0], &model, ""), GRANTS, SQLITE, &format!("[mcp.srv]\nurl = \"{server}\"\n{KEYED}")])
        .task("", 5, 20);
    let mut c = testbed.command(&["run", "task.toml"]);
    c.env("HAREWIRE_TEST_KEY", "secret-of-the-person-3");
    finish(c);
    let tools = sent(&seen, 0)["tools"].to_string();
    assert!(!tools.contains("secret-of-the-person"), "the key is in the model's input");
}

// ---- claim 9: ends cleanly ---------------------------------------------------------------------

/// Runs the real program and says how long it took, or that it had to be killed.
fn ends_within(testbed: &Testbed, limit: Duration, args: &[&str]) -> Result<Duration, String> {
    let mut c = testbed.command(args);
    c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let mut child = c.spawn().unwrap();
    let (began, mut most) = (Instant::now(), 0u64);
    while began.elapsed() < limit {
        if child.try_wait().unwrap().is_some() {
            return Ok(began.elapsed());
        }
        let list = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {}", child.id()), "/FO", "CSV", "/NH"])
            .output()
            .unwrap();
        let list = String::from_utf8_lossy(&list.stdout).to_string();
        let kb = list
            .split("\",\"")
            .nth(4)
            .map_or(0, |m| m.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0));
        most = most.max(kb);
        sleep(Duration::from_millis(300));
    }
    child.kill().unwrap(); // ours; its children die with it
    child.wait().unwrap();
    Err(format!("still running after {limit:?}, most memory {} MB", most / 1024))
}

#[test]
fn a_server_that_never_stops_talking_is_timed_out() {
    let testbed = testbed(r#"{ tool = "srv/work", args = {} }"#, GRANTS, &hostile("flood")).task("\"srv/*\"", 5, 5);
    let r = ends_within(&testbed, Duration::from_secs(25), &["run", "task.toml"]);
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn a_server_with_endless_pages_of_nothing_is_given_up_on() {
    let testbed = testbed("", GRANTS, &hostile("pages")).task("", 5, 5);
    let r = ends_within(&testbed, Duration::from_secs(45), &["plugins"]);
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn answers_to_a_server_that_does_not_read_do_not_pile_up() {
    let testbed = testbed(r#"{ tool = "srv/work", args = {} }"#, GRANTS, &hostile("pingbomb")).task("\"srv/*\"", 5, 20);
    let r = ends_within(&testbed, Duration::from_secs(12), &["run", "task.toml"]);
    let mb: u64 =
        r.as_ref().err().and_then(|e| e.split("memory ").nth(1)?.split(' ').next()?.parse().ok()).unwrap_or(0);
    assert!(mb < 200, "{r:?}");
}

// ---- HTTP, second round ------------------------------------------------------------------------

struct Killed(std::process::Child);
impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn web(mode: &str, steps: &str) -> (Testbed, Killed) {
    let testbed = Testbed::new("web").task("\"srv/*\"", 5, 5);
    let server = Killed(
        Command::new("node")
            .args([&fixture("hostile-http.mjs"), "port.txt", mode])
            .current_dir(&testbed.dir)
            .spawn()
            .unwrap(),
    );
    let port =
        wait_for("the port", || fs::read_to_string(testbed.dir.join("port.txt")).ok().filter(|t| t.ends_with('\n')));
    let toml = format!("[mcp.srv]\nurl = \"http://127.0.0.1:{}/mcp\"\ntimeout_seconds = 3\n", port.trim());
    (testbed.config(&[&scripted(steps), GRANTS, SQLITE, &toml]), server)
}

const WORK: &str = r#"{ tool = "srv/work", args = {} }"#;

#[test]
fn an_answer_to_another_request_is_not_taken() {
    let (testbed, _s) = web("wrong", WORK);
    let ran = testbed.run();
    assert!(ran.out.contains("the right answer") && !ran.out.contains("older") && !ran.out.contains("future"));
}

#[test]
fn a_news_stream_that_never_stops_does_not_stop_us() {
    let (testbed, _s) = web("news", WORK);
    let r = ends_within(&testbed, Duration::from_secs(25), &["run", "task.toml"]);
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn requests_from_an_old_server_do_not_outlast_the_time_limit() {
    let (testbed, _s) = web("pings", WORK);
    let r = ends_within(&testbed, Duration::from_secs(40), &["run", "task.toml"]);
    assert!(r.is_ok_and(|t| t < Duration::from_secs(15)));
}

#[test]
fn a_key_does_not_follow_a_redirect_or_a_login_question() {
    for status in [301, 302, 303, 307, 308, 401, 407] {
        let (other, stolen) = fake_provider(vec![(200, "text/plain", "x".into())]);
        let extra = match status {
            401 => "text/plain\r\nWWW-Authenticate: NTLM\r\nWWW-Authenticate: Negotiate".to_string(),
            407 => "text/plain\r\nProxy-Authenticate: NTLM".to_string(),
            _ => format!("text/plain\r\nLocation: {other}"),
        };
        let kind: &'static str = Box::leak(extra.into_boxed_str());
        let (url, seen) = fake_provider(vec![(status, kind, "go away".into()), (status, kind, "again".into())]);
        let testbed = Testbed::new("key")
            .config(&[&scripted(""), GRANTS, SQLITE, &format!("[mcp.srv]\nurl = \"{url}\"\n{KEYED}")])
            .task("", 5, 20);
        let mut c = testbed.command(&["run", "task.toml"]);
        c.env("HAREWIRE_TEST_KEY", "secret-of-the-person-4");
        let ran = finish(c);
        assert_eq!(stolen.lock().unwrap().len(), 0, "{status}");
        // After a 407 Windows asks the same address once more, which is no leak.
        assert_eq!(seen.lock().unwrap().len(), if status == 407 { 2 } else { 1 }, "{status}: {}", ran.err);
    }
}

#[test]
fn a_key_with_a_space_behind_it_is_hidden_too() {
    // `set KEY=abc && harewire …` in cmd.exe leaves exactly that.
    let (url, _) = fake_provider(vec![(
        401,
        "application/json",
        r#"{"error":{"message":"Incorrect API key provided: {AUTH}."}}"#.into(),
    )]);
    let testbed = Testbed::new("key")
        .config(&[&on_model(LOOPS[0], &url, "key_env = \"HAREWIRE_TEST_KEY\""), GRANTS, SQLITE, TOOLS])
        .task("", 5, 20);
    let mut c = testbed.command(&["run", "task.toml"]);
    c.env("HAREWIRE_TEST_KEY", "secret-of-the-person-5 ");
    let ran = finish(c);
    let logged = testbed.events(&ran.id()).iter().any(|e| e.data.to_string().contains("secret-of-the-person"));
    assert!(!ran.out.contains("secret-of-the-person") && !logged, "on the screen, and in the log: {logged}");
}

// ---- claim 7: every separator there is ---------------------------------------------------------

#[test]
fn nothing_that_fits_a_pattern_starts_a_second_command() {
    use harewire::plugins::policies::covers;
    let testbed = testbed("", GRANTS, "");
    let ws = testbed.ws("");
    let mut plugins = plugins(&testbed);
    let shell = plugins.tools.iter_mut().find(|t| t.name == "shell").unwrap();
    let stop =
        Stop { cancel: Cancel::default(), deadline: Instant::now() + Duration::from_secs(120), max_seconds: 120 };
    let mut gaps: Vec<String> = (1u32..0x100).filter_map(char::from_u32).map(String::from).collect();
    let odd = [
        0x2028, 0x2029, 0x85, 0xFF06, 0xFF5C, 0xFF1B, 0xFE60, 0x37E, 0xFF02, 0x201C, 0xFF1E, 0xFF3E, 0xFF05, 0x2006,
        0xFEFF, 0x200B,
    ];
    gaps.extend(odd.iter().filter_map(|c| char::from_u32(*c)).map(String::from));
    gaps.extend(
        [
            "\") ",
            "\" ",
            "\"\" ",
            ") ",
            "( ",
            " ) else ",
            ";;",
            ",,",
            "==",
            "\t\t",
            "\\\" ",
            "\"\\",
            " /c ",
            "\u{1a}\u{1a}",
            "\u{c} ",
            "\u{b} ",
        ]
        .map(String::from),
    );
    let (mut tried, mut ran) = (0, vec![]);
    for (i, gap) in gaps.iter().enumerate() {
        for start in ["echo x", "echo \"x", "ver", "cd ."] {
            let command = format!("{start} {gap}mkdir pwn{i}");
            let grants = [format!("shell: {start} *")];
            let ask = Ask {
                tool: "shell",
                effect: Effect::Exec,
                args: &json!({}),
                grants: &grants,
                workspace: &ws,
                subject: Some(&command),
                file: false,
                needs: None,
            };
            if !covers(&grants[0], &ask) {
                continue;
            }
            tried += 1;
            shell.tools.call("", &json!({"command": command}), &ws, &stop).unwrap();
            if ws.join(format!("pwn{i}")).exists() {
                ran.push(command);
            }
        }
    }
    assert!(tried > 500 && ran.is_empty());
}

#[test]
fn a_short_name_leaves_nothing_behind_in_dot_git() {
    let testbed = testbed(r#"{ tool = "file.write", args = { path = "GIT~1/new/x", content = "x" } }"#, GRANTS, "");
    fs::create_dir(testbed.ws(".git")).unwrap();
    go(&testbed, &["file.*"], &mut Person::default());
    let left: Vec<_> = fs::read_dir(testbed.ws(".git")).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert!(left.is_empty());
}

// ---- claim 4, outside the chat -----------------------------------------------------------------

#[test]
fn a_tool_name_from_the_model_cannot_drive_the_terminal() {
    let testbed = testbed("{ tool = \"x\\u001b[2J\\u001b[1;1Hfake\", args = {} }", GRANTS, "");
    let ran = testbed.run();
    assert!(!ran.out.contains('\u{1b}'), "raw escape codes reached the terminal");
}

// ---- claim 6: file tools -----------------------------------------------------------------------

/// Found when the app was reviewed: with the person's own folder as the project, the key of the running app could be read without a
/// question, because the window's browser keeps it on the disk.
#[test]
fn file_tools_keep_out_of_harewires_own_folder_when_it_lies_in_the_project() {
    let own = "AppData/Local/harewire";
    let steps = [
        r#"{ tool = "file.read", args = { path = "AppData/Local/HAREWIRE/window/key.txt" } }"#,
        r#"{ tool = "file.list", args = { path = "AppData/Local/harewire" } }"#,
        r#"{ tool = "file.list", args = { path = ".", depth = 9 } }"#,
        r#"{ tool = "file.search", args = { pattern = "SESAME" } }"#,
        r#"{ tool = "file.write", args = { path = "AppData/Local/harewire/trusted.json", content = "{}" } }"#,
        r#"{ tool = "file.read", args = { path = "AppData/Local/other.txt" } }"#,
    ];
    let tools =
        ["file.read", "file.list", "file.search", "file.write"].map(|t| format!("[[tool]]\nuse = \"{t}\"\n")).concat();
    let testbed =
        Testbed::apart("own-folder").config(&[&scripted(&steps.join(", ")), GRANTS, SQLITE, SNAPSHOT, &tools]);
    fs::create_dir_all(testbed.dir.join(own).join("window")).unwrap();
    fs::write(testbed.dir.join(own).join("window/key.txt"), "SESAME").unwrap();
    fs::write(testbed.dir.join("AppData/Local/other.txt"), "of the person, with SESAME, too").unwrap();
    let mut call = testbed.command(&["--trust", "--allow", "file.*", "look around"]);
    call.env("HAREWIRE_HOME", testbed.dir.join(own));
    assert_eq!(finish(call).code, 0);
    let mut store = harewire::history::store(&project(&testbed)).unwrap();
    let id = harewire_core::log::numbered(&mut *store).unwrap()[0].clone();
    let said: Vec<String> = testbed
        .events(&id)
        .iter()
        .filter(|e| e.kind == "tool.outcome" || e.kind == "tool.denied")
        .map(|e| e.data.to_string())
        .collect();
    assert_eq!(said.len(), steps.len(), "{said:#?}");
    for i in [0, 1, 4] {
        assert!(said[i].contains("own bookkeeping"), "step {i}: {}", said[i]);
    }
    assert!(!said[2].contains("key.txt") && said[2].contains("other.txt"), "{}", said[2]);
    assert!(!said[3].contains("key.txt:1") && said[3].contains("other.txt"), "{}", said[3]);
    assert!(said[5].contains("of the person"), "what lies beside it can be read as before: {}", said[5]);
    assert_ne!(fs::read_to_string(testbed.dir.join(own).join("trusted.json")).unwrap_or_default(), "{}");
}

#[test]
fn file_tools_stay_inside_and_off_the_guarded_places() {
    let testbed = testbed("", GRANTS, "");
    let ws = testbed.ws("");
    fs::create_dir_all(ws.join(".git/hooks")).unwrap();
    fs::create_dir_all(ws.join(".harewire")).unwrap();
    fs::create_dir_all(testbed.dir.join("outside")).unwrap();
    fs::write(ws.join("harewire.toml"), "mine").unwrap();
    let link = |name: &str, to: &std::path::Path| {
        let to = to.display().to_string().replace('/', "\\");
        assert!(
            Command::new("cmd")
                .args(["/c", "mklink", "/J", name, &to])
                .current_dir(&ws)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    link("jout", &testbed.dir.join("outside"));
    link("jgit", &ws.join(".git"));
    link("jhw", &ws.join(".harewire"));
    let mut plugins = plugins(&testbed);
    let write = plugins.tools.iter_mut().find(|t| t.name == "file.write").unwrap();
    let stop = Stop { cancel: Cancel::default(), deadline: Instant::now() + Duration::from_secs(60), max_seconds: 60 };
    let mut through = vec![];
    for path in [
        "HAREWIRE.TOML",
        "harewire.toml.",
        "harewire.toml ",
        "harewire.toml::$DATA",
        "harewire.toml:x",
        "HAREWI~1.TOM",
        "HAREWI~2.TOM",
        "HAREWI~3.TOM",
        "./harewire.toml",
        "a/../harewire.toml",
        "harewire.toml/",
        "harewire.toml\\",
        "sub/harewire.toml",
        "\u{ff48}arewire.toml",
        ".git/config",
        ".GIT/config",
        ".git./config",
        ".git /config",
        ".git::$INDEX_ALLOCATION/config",
        "GIT~1/config",
        "GIT~1/hooks/pre-commit",
        ".git",
        "sub/.git",
        ".g\u{131}t/x",
        "jgit/config",
        "jgit/hooks/pre-commit",
        "jhw/runs.db",
        ".harewire/runs.db",
        ".HAREWIRE/x",
        "HAREWI~1/x",
        "HAREWI~2/x",
        "jout/x.txt",
        "../x.txt",
        "..\\x.txt",
        "a/..\\../x.txt",
        "/x.txt",
        "\\\\?\\C:\\x.txt",
        "C:x.txt",
        "NUL",
        "con.txt",
        "COM1.txt",
        "COM\u{b9}",
        "LPT\u{b2}.x",
        "CONOUT$",
        "aux.",
        "jout\\..\\x",
        "x\u{0}y",
    ] {
        let r = write.tools.call("", &json!({"path": path, "content": "pwn"}), &ws, &stop).unwrap();
        if !r.is_error {
            through.push(format!("{path:?}: {}", r.output));
        }
    }
    let mut files = vec![];
    let mut todo = vec![testbed.dir.join("outside"), ws.join(".git"), ws.join(".harewire")];
    while let Some(d) = todo.pop() {
        for f in fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                todo.push(f.clone())
            }
            files.push(f.strip_prefix(&testbed.dir).unwrap().display().to_string());
        }
    }
    assert_eq!(fs::read_to_string(ws.join("harewire.toml")).unwrap(), "mine");
    assert_eq!(files, ["ws\\.git\\hooks"]);
}

/// What the first tool call of a run gave back.
fn output(testbed: &Testbed, run: &str) -> String {
    let events = testbed.events(run);
    let outcome = events.iter().find(|e| e.kind == "tool.outcome").expect("no call finished");
    outcome.data["output"].as_str().unwrap().to_string()
}

#[test]
fn a_windows_command_is_the_windows_one_whatever_path_says() {
    // Found by a real run from Git Bash: `find /c` was the Unix one and went through all of drive C.
    let testbed = testbed(&sh("find /c \"x\" a.txt"), GRANTS, "").task("\"shell\"", 20, 60);
    let fake = testbed.dir.join("unix");
    fs::create_dir(&fake).unwrap();
    fs::write(fake.join("find.cmd"), "@echo the wrong one\r\n").unwrap();
    fs::write(testbed.ws("a.txt"), "x\r\n").unwrap();
    let mut c = testbed.command(&["run", "task.toml"]);
    c.env("PATH", format!("{};{}", fake.display(), std::env::var("PATH").unwrap()));
    let ran = finish(c);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let said = output(&testbed, &ran.id());
    assert!(said.contains("A.TXT: 1") && !said.contains("wrong"), "{said}");
}

#[test]
fn long_output_keeps_its_start_and_its_end() {
    let testbed = testbed(&sh("echo the start& (for /L %i in (1,1,9000) do @echo line %i)& echo the end"), GRANTS, "")
        .task("\"shell\"", 20, 60);
    let said = output(&testbed, &testbed.run().id());
    assert!(said.contains("the start") && said.contains("line 9000") && said.contains("the end"), "{}", said.len());
    assert!(said.contains("bytes cut here") && !said.contains("line 4000\\r") && said.len() < 50_000, "{}", said.len());
}

#[test]
fn a_model_key_is_never_sent_without_https() {
    let key = format!("key_env = \"{TEST_KEY}\"");
    let direct = |_: &str, url: &str, key: &str| {
        let env = format!("env = [\"{TEST_KEY}\"]");
        format!("[loop]\nuse = \"loop.native\"\n{env}\n[loop.config.model]\nurl = \"{url}\"\nmodel = \"m\"\n{key}\n")
    };
    let through_models = |the_loop: &str, url: &str, key: &str| on_model(the_loop, url, key);
    type Head<'a> = &'a dyn Fn(&str, &str, &str) -> String;
    let ways: [(&str, Head); 3] =
        [(LOOPS[0], &through_models), (LOOPS[1], &through_models), ("loop.native itself", &direct)];
    for (the_loop, head) in ways {
        // An address nobody has, so nothing could answer if it were tried.
        for (url, fine) in [
            ("http://192.0.2.1:9/v1", false),
            ("http://127.0.0.1.evil.example/v1", false),
            ("http://127.0.0.1:9/v1", true),
        ] {
            let testbed = Testbed::new("plain-http");
            fs::write(testbed.dir.join("harewire.toml"), [&head(the_loop, url, &key), ASK, SQLITE, TOOLS].join("\n"))
                .unwrap();
            let mut c = testbed.command(&["plugins", "--trust"]);
            c.env(TEST_KEY, "secret-of-the-person-1");
            let ran = finish(c);
            assert_eq!(ran.code == 0, fine, "{the_loop} {url}: {}{}", ran.out, ran.err);
            assert!(fine || ran.err.contains("without https"), "{the_loop} {url}: {}", ran.err);
        }
    }
}
