//! What forty pretend people ran into on an ordinary day: files from old programs, a file written over by a model that had not
//! read it, numbers counted by heart, and a conversation that goes on from one command.

mod common;
use common::*;
use harewire::encoding::{Encoding, old_page};
use serde_json::{Value, json};
use std::{fs, sync::Mutex};

const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const ALL: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.list\"\n[[tool]]\nuse = \"file.search\"\n[[tool]]\nuse = \"file.edit\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"shell\"\n";
const FILES: &str = "allow = [\"file.*\"]";

/// A project in which the model makes these calls, one after the other, and then says that it is done.
fn does(the_loop: &str, head: &str, calls: Vec<(&'static str, Value)>) -> Testbed {
    let calls = Mutex::new(calls.into_iter());
    let (url, _) = brain(move |_| match calls.lock().unwrap().next() {
        Some(call) => answer("", &[call]),
        None => answer("done", &[]),
    });
    Testbed::apart("everyday").config(&[head, &on_model(the_loop, &url, PRICE), ASK, STORE, SNAPSHOT, ALL])
}

/// What the model heard back from each call of a run, in order.
fn heard(testbed: &Testbed, run: usize) -> Vec<String> {
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut store = harewire::history::store(&project).unwrap();
    let id = harewire_core::log::numbered(&mut *store).unwrap()[run - 1].clone();
    let events = store.events(&id).unwrap().into_iter();
    let ends = events.filter(|e| ["tool.outcome", "tool.denied"].contains(&&*e.kind));
    ends.map(|e| e.data["output"].as_str().unwrap().to_string()).collect()
}

/// A teacher's `plan.txt` from an old program, and an export in UTF-16.
#[test]
fn a_file_in_an_old_encoding_is_read_searched_and_changed_and_stays_in_it() {
    const PLAN: &str = "Uke 1: brøk\r\nUke 2: måling på skolen\r\n";
    let page = Encoding::Page(old_page());
    let utf16 = Encoding::Utf16 { big: false, marked: true };
    for (l, how) in LOOPS.into_iter().zip([page, utf16]) {
        let edit = |old: &str, new: &str| ("file_edit", json!({"path": "plan.txt", "old": old, "new": new}));
        let testbed = does(
            l,
            FILES,
            vec![
                ("file_read", json!({"path": "plan.txt"})),
                ("file_search", json!({"pattern": "måling"})),
                edit("brøk", "brøk og æøå\nUke 1b: øving"),
                edit("skolen", "skolen 😀"),
                ("file_write", json!({"path": "copy.txt", "content": "ny fil: æøå 😀\n"})),
            ],
        );
        let before = how.write(PLAN).unwrap();
        fs::write(testbed.dir.join("plan.txt"), &before).unwrap();
        let ran = testbed.call(&["look at the plan please"]);
        assert_eq!(ran.code, 0, "{l}: {}", ran.err);
        let said = heard(&testbed, 1);
        assert!(said[0].contains("Uke 2: måling på skolen"), "{l}: {said:?}");
        assert!(said[0].contains(&how.name()) && said[0].contains("not UTF-8"), "{l}: {said:?}");
        assert!(said[1].contains("plan.txt:2: Uke 2: måling"), "{l}: {said:?}");
        let mut want = "Uke 1: brøk og æøå\r\nUke 1b: øving\r\nUke 2: måling på skolen\r\n".to_string();
        if how == page {
            // It does not have that sign. Nothing similar is put in its place, and the file does not turn into another kind.
            assert!(said[3].contains("nothing was changed") && said[3].contains("`😀`"), "{said:?}");
        } else {
            want = want.replace("skolen", "skolen 😀");
        }
        assert_eq!(fs::read(testbed.dir.join("plan.txt")).unwrap(), how.write(&want).unwrap(), "{l}");
        assert_eq!(
            fs::read_to_string(testbed.dir.join("copy.txt")).unwrap(),
            "ny fil: æøå 😀\n",
            "new files are UTF-8"
        );
        // The person sees the words too, and gets every byte back.
        let shown = testbed.call(&["diff"]).out;
        assert!(shown.contains("- Uke 1: brøk") && shown.contains("+ Uke 1b: øving"), "{l}: {shown}");
        assert_eq!(testbed.call(&["undo"]).code, 0);
        assert_eq!(fs::read(testbed.dir.join("plan.txt")).unwrap(), before, "{l}");
    }
}

/// Four of five teachers got their plan written anew by a model that had never seen it. The words of a refusal decide what a
/// model does next.
#[test]
fn what_cannot_be_read_is_said_in_words_that_do_not_invite_guessing() {
    let photo = ("photo.jpg", b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01 needle".to_vec());
    let big = ("big.log", vec![b'x'; 5 << 20]);
    let calls = vec![
        ("file_read", json!({"path": "photo.jpg"})),
        ("file_read", json!({"path": "big.log"})),
        ("file_edit", json!({"path": "photo.jpg", "old": "needle", "new": "x"})),
        ("file_search", json!({"pattern": "needle", "files": "*.jpg"})),
    ];
    let testbed = does(LOOPS[0], FILES, calls);
    for (name, bytes) in [&photo, &big] {
        fs::write(testbed.dir.join(name), bytes).unwrap();
    }
    assert_eq!(testbed.call(&["what is in these files?"]).code, 0);
    let said = heard(&testbed, 1);
    for (n, why) in [(0, "photo.jpg is not text"), (1, "the limit is"), (2, "photo.jpg is not text")] {
        assert!(said[n].contains(why), "{}", said[n]);
        assert!(said[n].contains("is not known. Do not guess it, and say"), "{}", said[n]);
    }
    assert!(
        said[3].contains("no match in 0 text files") && said[3].contains("NOT searched, not text: 1 file"),
        "{}",
        said[3]
    );
    assert_eq!(fs::read(testbed.dir.join("photo.jpg")).unwrap(), photo.1);
}

/// Windows PowerShell reads a script with æøå rightly only if it has a mark in front. It stays there, and nobody sees it.
#[test]
fn a_mark_in_front_stays_and_is_not_shown() {
    let calls = vec![
        ("file_read", json!({"path": "a.ps1"})),
        ("file_search", json!({"pattern": "^Write"})),
        ("file_edit", json!({"path": "a.ps1", "old": "på", "new": "på en"})),
        ("file_write", json!({"path": "new.ps1", "content": "\u{feff}Write-Host æ"})),
    ];
    let testbed = does(LOOPS[0], FILES, calls);
    fs::write(testbed.dir.join("a.ps1"), "\u{feff}Write-Host 'på norsk'\r\n").unwrap();
    assert_eq!(testbed.call(&["mend the script please"]).code, 0);
    let said = heard(&testbed, 1);
    assert!(said[0].starts_with("Write-Host") && !said[0].contains("UTF"), "{said:?}");
    assert!(said[1].contains("a.ps1:1:"), "{said:?}");
    assert_eq!(fs::read_to_string(testbed.dir.join("a.ps1")).unwrap(), "\u{feff}Write-Host 'på en norsk'\r\n");
    assert_eq!(fs::read_to_string(testbed.dir.join("new.ps1")).unwrap(), "\u{feff}Write-Host æ");
}

// ---- writing over what nobody has read ---------------------------------------------------------

const READ_FIRST: &str = "you have not read all of it as it is now. Read it first";

fn write(path: &str, content: &str) -> (&'static str, Value) {
    ("file_write", json!({"path": path, "content": content}))
}

#[test]
fn a_file_that_the_run_has_not_read_is_not_written_over() {
    for l in LOOPS {
        let lines = |from: u32, lines: u32| ("file_read", json!({"path": "long.txt", "start": from, "lines": lines}));
        let edit = ("file_edit", json!({"path": "a.txt", "old": "two", "new": "three"}));
        let calls = vec![
            write("a.txt", "blind"),
            read("a.txt"),
            write("A.TXT", "one\ntwo\n"),
            // What it wrote itself it knows, and what it changed in something it knew.
            edit,
            write("a.txt", "four\n"),
            // Part of a file is not all of it.
            lines(1, 40),
            write("long.txt", "short"),
            lines(80, 30),
            write("long.txt", "short"),
            lines(30, 50),
            write("long.txt", "short"),
            // It is there, and there is nothing in it.
            write("empty.txt", "x"),
            // A photo can never be read, and neither can something big.
            read("photo.jpg"),
            write("photo.jpg", "x"),
            write("big.log", "x"),
            write("new/deep.txt", "x"),
        ];
        let testbed = does(l, FILES, calls);
        let long: String = (1..=100).map(|n| format!("line {n}\n")).collect();
        let photo = b"\xff\xd8\xff\xe0\0\x10JFIF";
        let big = vec![b'x'; 5 << 20];
        for (name, bytes) in [
            ("a.txt", &b"mine"[..]),
            ("long.txt", long.as_bytes()),
            ("empty.txt", b""),
            ("photo.jpg", photo),
            ("big.log", &big),
        ] {
            fs::write(testbed.dir.join(name), bytes).unwrap();
        }
        assert_eq!(testbed.call(&["tidy up please"]).code, 0, "{l}");
        let said = heard(&testbed, 1);
        for (n, refused) in said.iter().enumerate() {
            assert_eq!(refused.contains("refused"), [0, 6, 8, 13, 14].contains(&n), "{l} {n}: {refused}");
        }
        assert!([0, 6, 8].iter().all(|n| said[*n].contains(READ_FIRST)), "{l}: {said:?}");
        for (n, why) in [(13, "is not text"), (14, "the limit is")] {
            assert!(said[n].contains(why) && said[n].contains("nobody would know what is lost"), "{l}: {}", said[n]);
        }
        let now = |name: &str| fs::read(testbed.dir.join(name)).unwrap();
        assert_eq!((now("a.txt"), now("long.txt"), now("empty.txt")), (b"four\n".into(), b"short".into(), b"x".into()));
        assert!(now("photo.jpg") == photo && now("big.log") == big && now("new/deep.txt") == b"x", "{l}");
        // It is a refusal and not a call that failed: nothing began.
        let shown = testbed.call(&["show", "1"]).out;
        assert!(shown.contains("(by tool)") && !shown.contains("\"saw\""), "{l}: {shown}");
    }
}

/// Between reading and writing somebody else can have been at it: the person, or a command of the model's own.
#[test]
fn what_changed_since_it_was_read_has_to_be_read_again() {
    let shell = |command: &str| ("shell", json!({"command": command}));
    let calls = vec![
        read("a.txt"),
        shell("echo from a command> a.txt"),
        write("a.txt", "mine"),
        read("a.txt"),
        write("a.txt", "mine"),
        // The same bytes again are known, wherever they come from.
        shell("copy a.txt b.txt"),
        write("b.txt", "x"),
    ];
    let testbed = does(LOOPS[0], "allow = [\"file.*\", \"shell\"]", calls);
    fs::write(testbed.dir.join("a.txt"), "first").unwrap();
    assert_eq!(testbed.call(&["change it please"]).code, 0);
    let said = heard(&testbed, 1);
    assert!(said[2].contains(READ_FIRST) && said[4].contains("wrote") && said[6].contains("wrote"), "{said:?}");
}

/// Reading counts for the run, and not for the program that did it: after a stop, in a fork, and not in the next run.
#[test]
fn what_was_read_is_known_after_a_stop_and_in_a_fork_and_not_in_another_run() {
    let replies = Mutex::new(
        vec![
            Ok(read("a.txt")),
            Err(400), // the provider breaks off
            Ok(write("a.txt", "second")),
            Err(200),
            // Another run of the same project.
            Ok(write("a.txt", "blind")),
            Err(200),
            // A fork of the first, from just after the reading.
            Ok(write("a.txt", "forked")),
            Err(200),
        ]
        .into_iter(),
    );
    let (url, _) = brain(move |_| match replies.lock().unwrap().next().unwrap() {
        Ok(call) => answer("", &[call]),
        Err(200) => answer("done", &[]),
        Err(code) => (code, "application/json", r#"{"error":{"message":"no"}}"#.into()),
    });
    let testbed =
        Testbed::apart("everyday").config(&[FILES, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, ALL]);
    let text = || fs::read_to_string(testbed.dir.join("a.txt")).unwrap();
    fs::write(testbed.dir.join("a.txt"), "first").unwrap();
    assert_eq!(testbed.call(&["change it please"]).code, 1);
    assert_eq!((testbed.call(&["resume", "1"]).code, text()), (0, "second".into()));
    assert_eq!((testbed.call(&["change it once more"]).code, text()), (0, "second".into()));
    assert!(heard(&testbed, 2)[0].contains(READ_FIRST), "{:?}", heard(&testbed, 2));
    let forked = testbed.call(&["fork", "1", "--at", "2"]);
    assert_eq!((forked.code, text()), (0, "second".into()), "{}", forked.err);
    assert!(testbed.call(&["diff"]).out.contains("+ forked"), "{:?}", heard(&testbed, 3));
}

/// A person who says yes to a change has not to be asked again because it was refused after the yes.
#[test]
fn nobody_is_asked_about_a_write_that_would_be_refused() {
    use harewire_core::{frontend::Answer, proc::Cancel, run::start};
    own_home();
    let step = |tool: &str, args: &str| format!("{{ tool = \"{tool}\", args = {{ path = \"a.txt\"{args} }} }}");
    let steps =
        [step("file.write", ", content = \"x\""), step("file.read", ""), step("file.write", ", content = \"x\"")];
    let testbed =
        Testbed::apart("everyday").config(&["allow = [\"file.read\"]", &scripted(&steps.join(", ")), ASK, STORE, ALL]);
    fs::write(testbed.dir.join("a.txt"), "first").unwrap();
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut plugins = harewire::setup::build(&project).unwrap();
    // It changes while the person thinks, so the yes was for something else than what is there now.
    let file = testbed.dir.join("a.txt");
    struct Slow(Person, std::path::PathBuf);
    impl harewire_core::frontend::Frontend for Slow {
        fn event(&mut self, _: &harewire_core::contract::Event) {}
        fn ask(&mut self, q: &harewire_core::frontend::Question, stop: &harewire_core::proc::Stop) -> Answer {
            fs::write(&self.1, "somebody else").unwrap();
            self.0.ask(q, stop)
        }
    }
    let mut person = Slow(Person::says([Answer::Once]), file.clone());
    start(&mut plugins, project.task("test").unwrap(), Cancel::default(), &mut person).unwrap();
    assert_eq!(person.0.asked.len(), 1, "{:?}", person.0.asked);
    assert_eq!(fs::read_to_string(file).unwrap(), "somebody else");
}

/// What a model cannot read there it cannot change there either. A new skill it can write: that one is off until a person says yes.
#[test]
fn a_skill_that_is_there_is_not_changed_by_the_file_tools() {
    let calls = vec![
        write("skills/claims/SKILL.md", "x"),
        ("file_edit", json!({"path": "skills/claims/SKILL.md", "old": "NOTES", "new": "x"})),
        write("skills/another/SKILL.md", "x"),
    ];
    let testbed = does(LOOPS[0], FILES, calls);
    let there = testbed.dir.join("skills/claims/SKILL.md");
    fs::create_dir_all(there.parent().unwrap()).unwrap();
    fs::write(&there, "NOTES").unwrap();
    assert_eq!(testbed.call(&["work on the skills please"]).code, 0);
    let said = heard(&testbed, 1);
    assert!(said[..2].iter().all(|s| s.contains("`skills/` holds notes that a person switches on")), "{said:?}");
    assert!(said[2].contains("wrote") && fs::read(there).unwrap() == b"NOTES", "{said:?}");
}

// ---- counting ----------------------------------------------------------------------------------

/// A chapter of 648 words "had 567", and three notes "all had the title Reise" when one had not.
#[test]
fn lines_words_and_matches_come_as_numbers_without_being_asked_for() {
    let chapter: String = (1..=54).map(|n| format!("Dette er linje {n} – og her står tolv ord til deg\n")).collect();
    let words = chapter.split_whitespace().count();
    assert_eq!(words, 648);
    let search = |args: Value| ("file_search", args);
    let calls = vec![
        read("chapter.txt"),
        ("file_read", json!({"path": "chapter.txt", "start": 11, "lines": 4})),
        search(json!({"pattern": "^# Reise", "files": "*.md"})),
        search(json!({"pattern": "ord", "files": "*.md", "count": true})),
        search(json!({"pattern": "needle", "files": "*.log"})),
        search(json!({"pattern": "needle", "files": "*.log", "count": true})),
        search(json!({"pattern": "nowhere", "count": true})),
        read("empty.txt"),
        read("one.md"),
    ];
    let testbed = does(LOOPS[0], FILES, calls);
    // More than are ever shown, two on every line, and in more than one file.
    let many = "needle and needle\n".repeat(230);
    for (name, text) in [
        ("chapter.txt", chapter.as_str()),
        ("one.md", "# Reise\nord ord\nord"),
        ("two.md", "# Reise\nord"),
        ("three.md", "# Rejse\n"),
        ("a.log", &many),
        ("b.log", "needle\n"),
        ("empty.txt", ""),
    ] {
        fs::write(testbed.dir.join(name), text).unwrap();
    }
    assert_eq!(testbed.call(&["count for me please"]).code, 0);
    let said = heard(&testbed, 1);
    assert!(said[0].ends_with("til deg\n[54 lines, 648 words]"), "{}", said[0]);
    assert!(said[1].ends_with("[lines 11 to 14 of 54, 48 of 648 words. Go on with start=15.]"), "{}", said[1]);
    assert!(said[2].ends_with("[in all: 2 matches on 2 lines in 2 files, 3 text files searched]"), "{}", said[2]);
    assert_eq!(
        said[3],
        "one.md: 3 matches on 2 lines\ntwo.md: 1 match on 1 line\n[in all: 4 matches on 3 lines in 2 files, 3 text files searched]"
    );
    // The number is right also where the list is cut off.
    assert_eq!(said[4].matches("a.log:").count(), 200);
    assert!(said[4].contains("[in all: 461 matches on 231 lines in 2 files, 2 text files searched]"), "{}", said[4]);
    assert!(said[4].contains("[31 lines of them not shown; narrow it down"), "{}", said[4]);
    assert!(said[5].starts_with("a.log: 460 matches on 230 lines\nb.log: 1 match on 1 line\n"), "{}", said[5]);
    assert!(!said[5].contains("not shown") && said[6].starts_with("no match in 8 text files"), "{said:?}");
    assert_eq!((said[7].as_str(), said[8].ends_with("\nord\n[3 lines, 5 words]")), ("[0 lines, 0 words]", true));
}

// ---- a conversation from single commands -------------------------------------------------------

/// Until now that took an open terminal, and an app has none.
#[test]
fn a_conversation_goes_on_from_one_command() {
    for l in LOOPS {
        let (url, seen) = brain(|body| {
            let all = body["messages"].as_array().unwrap();
            let asked = |m: &&Value| m["role"] == "user";
            match all.iter().rfind(asked).unwrap()["content"].to_string() {
                last if last.contains("what is my name") => answer("You are Kari.", &[]),
                last if last.contains("write it down") && all.last().unwrap()["role"] != "tool" => {
                    answer("", &[write("name.txt", "Kari")])
                }
                _ => answer("Good.", &[]),
            }
        });
        let head = "allow = [\"file.*\"]\nchecks = [\"echo x>>visits.txt\"]";
        let testbed = Testbed::apart("everyday").config(&[head, &on_model(l, &url, PRICE), ASK, STORE, SNAPSHOT, ALL]);
        let visits = || fs::read_to_string(testbed.dir.join("visits.txt")).unwrap().lines().count();
        let first = testbed.call(&["my name is Kari"]);
        assert!(first.code == 0 && first.err.contains("harewire chat 1 \"…\""), "{l}: {}", first.err);
        // Something else in between does not matter: the number stays.
        assert_eq!(testbed.call(&["another matter altogether"]).code, 0, "{l}");
        assert_eq!(visits(), 2);
        let ran = testbed.call(&["chat", "1", "what is my name?"]);
        // The answer and nothing else, so that a program can use it.
        assert_eq!((ran.code, ran.out.trim()), (0, "You are Kari."), "{l}: {}", ran.err);
        let body = seen.lock().unwrap().last().unwrap()["messages"].to_string();
        assert!(body.contains("my name is Kari") && !body.contains("another matter"), "{l}: {body}");
        // As in the open chat: most messages are questions, so checks run only when they are named.
        assert_eq!(visits(), 2, "{l}");
        assert_eq!(testbed.call(&["chat", "last", "write it down", "--check", "echo y>>visits.txt"]).code, 0, "{l}");
        assert_eq!((visits(), fs::read(testbed.dir.join("name.txt")).unwrap()), (3, b"Kari".to_vec()), "{l}");
        // Each message is a request of its own, also for undo.
        assert_eq!(testbed.call(&["undo", "1"]).code, 0, "{l}");
        assert!(
            !testbed.dir.join("name.txt").exists() && testbed.call(&["runs"]).out.contains("another matter"),
            "{l}"
        );

        let asked = seen.lock().unwrap().len();
        for (words, why) in [
            (&["chat", "what is my name?"][..], "harewire chat last"),
            (&["chat", "99", "what is my name?"], "no session `99`"),
            (&["chat", "1"], "harewire chat <session> \"and this\""),
        ] {
            let ran = testbed.call(words);
            assert!(ran.code == 2 && ran.err.contains(why), "{l} {words:?}: {}", ran.err);
        }
        assert_eq!(seen.lock().unwrap().len(), asked, "{l}: nothing was spent on what was not understood");
    }
}

/// Work in a copy goes on in the copy.
#[test]
fn a_message_from_one_command_goes_to_the_copy_that_the_run_works_in() {
    let step = Mutex::new(["one.txt", "", "two.txt", ""].into_iter());
    let (url, seen) = brain(move |_| match step.lock().unwrap().next().unwrap() {
        "" => answer("done", &[]),
        name => answer("", &[write(name, "x")]),
    });
    let testbed =
        Testbed::apart("everyday").config(&[FILES, &on_model(LOOPS[0], &url, PRICE), ASK, STORE, SNAPSHOT, ALL]);
    assert_eq!(testbed.call(&["--copy", "make one"]).code, 0);
    let ran = testbed.call(&["chat", "1", "and two"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(!testbed.dir.join("one.txt").exists() && !testbed.dir.join("two.txt").exists());
    let told = seen.lock().unwrap()[2]["messages"][0].to_string();
    assert!(told.contains("copies"), "the model is told another folder than the one it works in: {told}");
    assert_eq!(testbed.call(&["apply", "1"]).code, 0);
    assert!(testbed.dir.join("one.txt").exists() && testbed.dir.join("two.txt").exists());
}

#[test]
fn help_about_one_command_and_show_without_a_run_are_no_mistakes() {
    let testbed = does("loop.native", FILES, vec![]);
    for which in ["compare", "undo"] {
        let ran = testbed.call(&["help", which]);
        assert!(ran.code == 0 && ran.out.contains("--unsure"), "{}{}", ran.out, ran.err);
    }
    assert_eq!(testbed.call(&["say something nice"]).code, 0);
    let (last, none) = (testbed.call(&["show", "last"]), testbed.call(&["show"]));
    assert!(none.code == 0 && none.out.contains("say something nice"), "{}{}", none.out, none.err);
    assert_eq!(none.out, last.out);
}

/// `runs` is the old name of `sessions`. It works as before, and only the new one is shown.
#[test]
fn sessions_and_runs_are_the_same_command() {
    let testbed = does("loop.native", FILES, vec![]);
    let same = |more: &[&str]| {
        let call = |name: &str| testbed.call(&[&[name], more].concat());
        let (new, old) = (call("sessions"), call("runs"));
        assert_eq!((new.code, &new.out, &new.err), (old.code, &old.out, &old.err), "{more:?}");
        new
    };
    assert!(same(&[]).out.contains("No sessions in this project yet"));
    for n in 1..=21 {
        assert_eq!(testbed.call(&[&format!("say something nice, number {n}")]).code, 0);
    }
    let (some, all) = (same(&[]), same(&["--all"]));
    assert!(some.code == 0 && some.out.contains("1 older ones. `harewire sessions --all` shows them"), "{}", some.out);
    assert!(all.code == 0 && all.out.contains("number 1\n") && !all.out.contains("older ones"), "{}", all.out);

    let help = testbed.call(&["--help"]).out;
    assert!(help.contains("harewire sessions [--all]") && !help.contains("harewire runs"), "{help}");
    for (typed, meant) in [("sesions", "sessions"), ("rnus", "sessions")] {
        let ran = testbed.call(&[typed]);
        assert!(ran.code == 2 && ran.err.contains(&format!("Did you mean `harewire {meant}`")), "{typed}: {}", ran.err);
        assert_eq!(testbed.call(&["help", meant]).out, help);
    }
    assert_eq!(testbed.call(&["help", "runs"]).out, help);
    let alone = testbed.call(&["run"]);
    assert!(alone.code == 2 && !alone.err.contains("there is no command `run`"), "{}", alone.err);
}
