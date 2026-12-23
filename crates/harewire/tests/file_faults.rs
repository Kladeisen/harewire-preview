//! What an independent review made happen with files, with half a reply and on the screen. Each of these failed before its repair.

mod common;
use common::*;
use harewire::encoding::{Encoding, old_page};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Mutex};

const STORE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n";
const SNAPSHOT: &str = "[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const ALL: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.edit\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"shell\"\n";
const HEAD: &str = "allow = [\"file.*\", \"shell\"]";
const READ_FIRST: &str = "you have not read all of it as it is now. Read it first";

type Call = (&'static str, Value);

/// A project in which the model makes these calls, one after the other, and then says that it is done. One list for each request.
fn does(requests: Vec<Vec<Call>>) -> Testbed {
    does_with(PRICE, requests)
}

/// The same, with `more` in the model's table.
fn does_with(more: &str, requests: Vec<Vec<Call>>) -> Testbed {
    let replies = requests.into_iter().flat_map(|calls| calls.into_iter().map(Some).chain([None]));
    let replies = Mutex::new(replies.collect::<Vec<_>>().into_iter());
    let (url, _) = brain(move |_| match replies.lock().unwrap().next().flatten() {
        Some(call) => answer("", &[call]),
        None => answer("done", &[]),
    });
    Testbed::apart("faults").config(&[HEAD, &on_model(LOOPS[0], &url, more), ASK, STORE, SNAPSHOT, ALL])
}

/// What the log of a run says under these kinds, in order.
fn logged(testbed: &Testbed, run: usize, kinds: &[&str]) -> Vec<Value> {
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    let mut store = harewire::history::store(&project).unwrap();
    let id = harewire_core::log::numbered(&mut *store).unwrap()[run - 1].clone();
    let events = store.events(&id).unwrap().into_iter();
    events.filter(|e| kinds.contains(&&*e.kind)).map(|e| e.data).collect()
}

/// What the model heard back from each call of a run, in order.
fn heard(testbed: &Testbed, run: usize) -> Vec<String> {
    let ends = logged(testbed, run, &["tool.outcome", "tool.denied"]);
    ends.iter().map(|e| e["output"].as_str().unwrap().to_string()).collect()
}

fn edit(path: &str, old: &str, new: &str) -> Call {
    ("file_edit", json!({"path": path, "old": old, "new": new}))
}

fn write(path: &str, content: &str) -> Call {
    ("file_write", json!({"path": path, "content": content}))
}

fn bytes(at: &Path) -> Vec<u8> {
    fs::read(at).unwrap()
}

// ---- files from old programs -------------------------------------------------------------------

/// `Café costs 10` without its é is plain ASCII, and by its bytes that is UTF-8 as well. Its program still reads it as it always did.
#[test]
fn an_old_file_stays_in_its_encoding_when_its_last_old_letter_goes() {
    let old = |text: &str| Encoding::Page(old_page()).write(text).unwrap();
    let testbed = does(vec![
        vec![read("old.txt"), edit("old.txt", "Café", "Cafe"), edit("old.txt", "10", "10 €"), read("old.txt")],
        // Changed without reading it, and then written anew.
        vec![
            edit("list.txt", "é", "e"),
            write("list.txt", "blind"),
            read("list.txt"),
            write("list.txt", "Cafe\r\n5 €\r\n"),
        ],
        // The same bytes in a file that was never old.
        vec![write("new.txt", "Cafe\r\n"), edit("new.txt", "Cafe", "Cafe 5 €")],
    ]);
    let at = |name: &str| testbed.dir.join(name);
    fs::write(at("old.txt"), old("Café costs 10\r\n")).unwrap();
    fs::write(at("list.txt"), old("Café\r\n")).unwrap();
    for ask in ["update the price", "the list too", "and a new one"] {
        assert_eq!(testbed.call(&[ask]).code, 0);
    }
    assert_eq!(bytes(&at("old.txt")), old("Cafe costs 10 €\r\n"), "{:?}", heard(&testbed, 1));
    assert!(old_page() != 1252 || bytes(&at("old.txt")) == b"Cafe costs 10 \x80\r\n");
    assert_eq!(bytes(&at("list.txt")), old("Cafe\r\n5 €\r\n"), "{:?}", heard(&testbed, 2));
    // The model hears it too, also while there is nothing old in it. To know that is not to have read the file.
    let name = Encoding::Page(old_page()).name();
    let said = heard(&testbed, 2);
    assert!(said[1].contains(READ_FIRST), "{said:?}");
    assert!(said[2].contains(&format!("in {name}, not UTF-8")) && said[3].contains(&name), "{said:?}");
    assert_eq!(bytes(&at("new.txt")), "Cafe 5 €\r\n".as_bytes(), "new files are UTF-8");
}

/// It is known in the next message and in the next run, and only for as long as nobody else was at the file.
#[test]
fn the_encoding_of_an_old_file_is_known_later_and_only_for_the_same_bytes() {
    let old = |text: &str| Encoding::Page(old_page()).write(text).unwrap();
    let testbed = does(vec![
        vec![edit("a.txt", "é", "e"), edit("b.txt", "é", "e"), edit("c.txt", "é", "e"), edit("d.txt", "é", "e")],
        vec![edit("a.txt", "10", "10 €")],
        vec![
            edit("b.txt", "10", "10 €"),
            edit("c.txt", "10", "10 €"),
            edit("d.txt", "10", "10 😀"),
            write("d.txt", "blind"),
        ],
    ]);
    let at = |name: &str| testbed.dir.join(name);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(at(name), old(&format!("Café {name} 10"))).unwrap();
    }
    assert_eq!(testbed.call(&["no accents please"]).code, 0);
    assert_eq!(bytes(&at("a.txt")), b"Cafe a.txt 10");
    assert_eq!(testbed.call(&["chat", "1", "now the price"]).code, 0);
    assert_eq!(bytes(&at("a.txt")), old("Cafe a.txt 10 €"), "{:?}", heard(&testbed, 1));
    // A person saved it with another program since.
    fs::write(at("c.txt"), "Cafe c.txt 10, one more").unwrap();
    assert_eq!(testbed.call(&["the other prices"]).code, 0);
    let said = heard(&testbed, 2);
    assert_eq!(bytes(&at("b.txt")), old("Cafe b.txt 10 €"), "{said:?}");
    assert_eq!(bytes(&at("c.txt")), "Cafe c.txt 10 €, one more".as_bytes(), "{said:?}");
    // What its encoding does not have is refused by name, as ever.
    assert!(said[2].contains("nothing was changed") && said[2].contains("`😀`"), "{said:?}");
    assert!(said[3].contains(READ_FIRST), "{said:?}");
    assert_eq!(bytes(&at("d.txt")), b"Cafe d.txt 10");
}

/// UTF-16 has a zero in most letters, always on the same side. `Ā` has it on the other one, and for that the whole file was held for
/// UTF-8 with zeros in it. Then `N` to `NN` put in one byte, and every letter after it was another one.
#[test]
fn a_file_in_utf16_without_a_mark_is_known_also_with_a_letter_that_has_its_zero_on_the_other_side() {
    for big in [false, true] {
        let utf16 = |text: &str| Encoding::Utf16 { big, marked: false }.write(text).unwrap();
        let testbed = does(vec![vec![
            read("names.txt"),
            edit("names.txt", "N", "NN"),
            edit("names.txt", "Āda", "Āda Ābele"),
            // Hardly a zero is left on the usual side. It is known all the same.
            write("names.txt", "ĀĀĀĀ\r\n"),
            edit("names.txt", "Ā\r\n", "Ē\r\n"),
        ]]);
        let at = testbed.dir.join("names.txt");
        fs::write(&at, utf16("Name: Āda\r\n")).unwrap();
        assert_eq!(testbed.call(&["change the label"]).code, 0);
        let said = heard(&testbed, 1);
        assert!(said[0].starts_with("Name: Āda\r\n") && said[0].contains("in UTF-16, not UTF-8"), "{said:?}");
        assert!(
            said[1..].iter().all(|s| s.starts_with("changed 1 place") || s.contains("in UTF-16, as it was")),
            "{said:?}"
        );
        assert_eq!(bytes(&at), utf16("ĀĀĀĒ\r\n"), "{said:?}");
        assert!(testbed.call(&["undo"]).code == 0 && bytes(&at) == utf16("Name: Āda\r\n"));
    }
}

/// Where nobody can say what the zeros mean, a change could damage the file. So it can be looked at, and is left as it is.
#[test]
fn a_file_with_zeros_that_nobody_can_explain_is_not_changed() {
    let utf16 = |text: &str| Encoding::Utf16 { big: false, marked: false }.write(text).unwrap();
    let mut cut_off = utf16("Name: Ada\r\n");
    cut_off.pop();
    let files = [
        ("cut-off.txt", cut_off),
        // As many zeros on one side as on the other. Read the wrong way round, the lines would be `%%%%`.
        ("table.txt", utf16("────────────\r\nNavn\r\n────────────\r\n")),
        ("russian.txt", utf16("Имя: Анна\r\n")),
        ("padded.log", b"one line\n\0\0\0\0".to_vec()),
    ];
    for (name, before) in files {
        let old = if name == "padded.log" { "line" } else { "N" };
        let testbed =
            does(vec![vec![read(name), edit(name, old, "NN"), edit(name, "\r", "\r\r"), write(name, "short")]]);
        fs::write(testbed.dir.join(name), &before).unwrap();
        assert_eq!(testbed.call(&["change the label"]).code, 0, "{name}");
        let said = heard(&testbed, 1);
        assert!(said[0].contains("[There are zero bytes in this file"), "{name}: {said:?}");
        for refused in &said[1..] {
            assert!(refused.contains("has zero bytes in it, so its encoding cannot be told"), "{name}: {said:?}");
        }
        assert!(said[1].contains("nothing was changed") && said[3].contains("Take another name"), "{name}: {said:?}");
        assert_eq!(bytes(&testbed.dir.join(name)), before, "{name}");
    }
}

// ---- what counts as read -----------------------------------------------------------------------

/// One reply holds 48 KiB. A row of 49,160 bytes came cut, counted as read, and `KEEP-ME` at its end was replaced unseen.
#[test]
fn a_line_that_came_cut_does_not_count_as_read() {
    let part = |start: u32| ("file_read", json!({"path": "rows.csv", "start": start}));
    let long = format!("{},KEEP-ME", "z".repeat(48 * 1024));
    let testbed = does(vec![vec![
        read("data.csv"),
        write("data.csv", "short"),
        edit("data.csv", "zz,KEEP-ME", "zz,KEPT"),
        write("data.csv", "short"),
        // Between others, which are all read.
        read("rows.csv"),
        part(2),
        part(3),
        write("rows.csv", "short"),
        // The longest one that fits.
        read("fits.csv"),
        write("fits.csv", "short"),
    ]]);
    let at = |name: &str| testbed.dir.join(name);
    fs::write(at("data.csv"), &long).unwrap();
    fs::write(at("rows.csv"), format!("one\n{long}\nthree\n")).unwrap();
    fs::write(at("fits.csv"), "z".repeat(48 * 1024)).unwrap();
    assert_eq!(testbed.call(&["update the record"]).code, 0);
    let mut said = heard(&testbed, 1);
    said.iter_mut().for_each(|s| _ = s.drain(..s.len().saturating_sub(300))); // only the end says something
    for n in [1, 3, 7] {
        assert!(said[n].contains(READ_FIRST), "{n}: {said:?}");
    }
    // It hears why, and what it can do instead.
    assert!(said[0].contains("[line 1 of 1, cut: it is too long to be shown in full."), "{said:?}");
    assert!(said[0].contains("not enough to replace this file with file.write") && said[0].contains("file.edit"));
    assert!(!said[0].contains("Go on with") && said[4].contains("[lines 1 to 1 of 3, "), "{said:?}");
    assert!(said[4].contains("Go on with start=2.") && said[5].contains("[line 2 of 3, cut"), "{said:?}");
    assert!(said[5].contains("Go on with start=3.") && said[6].starts_with("three\n[lines 3 to 3 of 3"), "{said:?}");
    assert_eq!(bytes(&at("data.csv")), long.replace("KEEP-ME", "KEPT").as_bytes());
    assert!(fs::read_to_string(at("rows.csv")).unwrap().contains("KEEP-ME"));
    assert_eq!(bytes(&at("fits.csv")), b"short");
}

/// Keys are removed from every reply. What stood there the model has not seen either, and it would write `[redacted]` in its place.
#[test]
fn a_line_with_a_key_removed_does_not_count_as_read() {
    const KEY: &str = "sk-of-the-person-7";
    let testbed = does_with(
        &format!("key_env = \"{TEST_KEY}\""),
        vec![vec![read(".env"), write(".env", "KEY=[redacted]\nDEBUG=1\n"), edit(".env", "DEBUG=0", "DEBUG=1")]],
    );
    fs::write(testbed.dir.join(".env"), format!("KEY={KEY}\nDEBUG=0\n")).unwrap();
    let mut command = testbed.command(&["switch debug on"]);
    let ran = finish({
        command.env(TEST_KEY, KEY);
        command
    });
    assert_eq!(ran.code, 0, "{}", ran.err);
    let said = heard(&testbed, 1);
    assert!(said[0].starts_with("KEY=[redacted]\n") && said[1].contains(READ_FIRST), "{said:?}");
    assert!(said[1].contains("cut or with [redacted] in it does not count as read"), "{said:?}");
    assert!(ran.err.contains("✓ file.read .env  2 lines, read only in part\n"), "{}", ran.err);
    assert_eq!(fs::read_to_string(testbed.dir.join(".env")).unwrap(), format!("KEY={KEY}\nDEBUG=1\n"));
}

// ---- what an edit is about ---------------------------------------------------------------------

/// In `a,,,b` two empty values lie side by side, and `,,` fits at both. The first was changed, and the reply said that all was well.
#[test]
fn an_edit_that_fits_at_two_places_that_overlap_asks_for_more() {
    let all = ("file_edit", json!({"path": "apart.csv", "old": ",,", "new": ",zero,", "all": true}));
    let testbed = does(vec![vec![
        edit("list.csv", ",,", ",zero,"),
        edit("list.csv", ",,b", ",zero,b"),
        edit("apart.csv", ",,", ",zero,"),
        all,
        edit("empty.txt", "\n\n", "\n"),
        // Letters of more than one byte, and one that only begins again.
        edit("words.txt", "åå", "å"),
        edit("words.txt", "øl ø", "øl"),
    ]]);
    let at = |name: &str| testbed.dir.join(name);
    fs::write(at("list.csv"), "a,,,b\r\n").unwrap();
    fs::write(at("apart.csv"), "a,,b,,c\r\n").unwrap();
    fs::write(at("empty.txt"), "one\r\n\r\n\r\ntwo\r\n").unwrap();
    fs::write(at("words.txt"), "blååå øl øk").unwrap();
    assert_eq!(testbed.call(&["fill in the empty values"]).code, 0);
    let said = heard(&testbed, 1);
    for n in [0, 4, 5] {
        assert!(said[n].contains("at two places that overlap") && said[n].contains("Add more of the text"), "{said:?}");
        assert!(!said[n].contains("`all`"), "that would not say which one is meant either: {said:?}");
    }
    assert!(said[2].contains("`old` is in the file 2 times"), "{said:?}");
    assert_eq!(bytes(&at("list.csv")), b"a,,zero,b\r\n", "{said:?}");
    assert_eq!(bytes(&at("apart.csv")), b"a,zero,b,zero,c\r\n", "{said:?}");
    assert_eq!(bytes(&at("empty.txt")), b"one\r\n\r\n\r\ntwo\r\n", "{said:?}");
    assert_eq!(fs::read_to_string(at("words.txt")).unwrap(), "blååå ølk", "{said:?}");
}

// ---- half a reply, and what a reply costs ------------------------------------------------------

/// The same reply, with another word for why it ended.
fn ended_by(reply: Reply, why: &str) -> Reply {
    let new = format!("\"finish_reason\":\"{why}\"");
    let body =
        ["stop", "tool_calls"].iter().fold(reply.2, |b, old| b.replace(&format!("\"finish_reason\":\"{old}\""), &new));
    assert!(body.contains(&new));
    (reply.0, reply.1, body)
}

/// The same reply, with `usage` as its bill. `null`: none came.
fn billed(reply: Reply, usage: Value) -> Reply {
    let chunk = |block: &str| match block.strip_prefix("data: ").map(serde_json::from_str::<Value>) {
        Some(Ok(mut chunk)) => {
            let old = std::mem::take(&mut chunk["usage"]);
            chunk["usage"] = if old.is_null() { old } else { usage.clone() };
            format!("data: {chunk}\n\n")
        }
        _ => format!("{block}\n\n"),
    };
    (reply.0, reply.1, reply.2.split_terminator("\n\n").map(chunk).collect())
}

/// A model that gives these replies, one for each request, with a loop that talks to it. `more` stands at the end of the config.
fn replies(the_loop: &str, more: &str, replies: Vec<Reply>) -> (Testbed, std::sync::Arc<Mutex<Vec<Value>>>) {
    let replies = Mutex::new(replies.into_iter());
    let (url, seen) = brain(move |_| replies.lock().unwrap().next().unwrap_or_else(|| answer("one more", &[])));
    (Testbed::apart("faults").config(&[HEAD, &on_model(the_loop, &url, PRICE), ASK, STORE, SNAPSHOT, ALL, more]), seen)
}

/// A filter stopped the answer after a few words, and that was "done, checks passed".
#[test]
fn an_answer_that_the_provider_ended_is_a_failure_and_nothing_of_it_is_used() {
    for l in LOOPS {
        for (calls, usage) in [(vec![], true), (vec![write("half.txt", "x")], true), (vec![], false)] {
            let mut reply = ended_by(answer("Only the first part of", &calls), "content_filter");
            if !usage {
                reply = billed(reply, Value::Null);
            }
            let (testbed, seen) = replies(l, "", vec![reply]);
            let ran = testbed.call(&["give a full answer", "--check", "echo x>checked.txt"]);
            assert_eq!(ran.code, 1, "{l}: {}", ran.err);
            assert!(ran.err.contains("failed: ") && ran.err.contains("content_filter"), "{l}: {}", ran.err);
            assert_eq!(seen.lock().unwrap().len(), 1, "{l}: the same question would get the same answer");
            for made in ["checked.txt", "half.txt"] {
                assert!(!testbed.dir.join(made).exists(), "{l}: {made}");
            }
            // What came, and what it cost, is on record.
            let said = logged(&testbed, 1, &["said"]);
            assert_eq!(said.len(), 1, "{l}: {said:?}");
            assert_eq!(
                (&said[0]["incomplete"], &said[0]["text"]),
                (&json!("interrupted"), &json!("Only the first part of"))
            );
            let used = &said[0]["used"];
            assert_eq!(used["estimated"] == true, !usage, "{l}: {used}");
            assert!(if usage {
                used["input"] == 1000 && used["output"] == 100
            } else {
                used["output"].as_u64() > Some(0)
            });
            let end = &logged(&testbed, 1, &["run.finished"])[0];
            assert_eq!((&end["status"], &end["fault"]), (&json!("failed"), &json!("provider")), "{l}");
        }
    }
}

/// Only what is known to be the model's own end is one. After a hiccup of the provider it is worth asking again.
#[test]
fn only_a_known_end_is_an_end_for_the_native_loop() {
    for (why, requests, code) in [
        ("eos", 1, 0),
        ("function_call", 1, 0),
        ("network_error", 2, 0),
        ("insufficient_system_resource", 2, 0),
        ("something_new", 1, 1),
    ] {
        let (testbed, seen) =
            replies(LOOPS[0], "", vec![ended_by(answer("the first", &[]), why), answer("the second", &[])]);
        let ran = testbed.call(&["say something"]);
        assert_eq!((ran.code, seen.lock().unwrap().len()), (code, requests), "{why}: {}", ran.err);
        assert_eq!(ran.out.trim(), ["the first", "the second", ""][if code == 1 { 2 } else { requests - 1 }], "{why}");
        assert!(code == 0 || ran.err.contains("`something_new`") && ran.err.contains("another model"), "{}", ran.err);
    }
}

/// A reply of 4900 tokens did not say how many of them came out, so a few were guessed, and the next request went out over the limit of
/// 4500. The total counts, and what is missing follows from it.
#[test]
fn the_total_that_a_provider_reports_is_what_the_budget_goes_by() {
    let thought = json!({"reasoning_tokens": 800});
    // Usage; tokens in and out, where they follow from it; is some of it a guess; how many requests go out.
    let bills = [
        (json!({"prompt_tokens": 4000, "total_tokens": 4900}), Some((4000, 900)), false, 1),
        (json!({"completion_tokens": 900, "total_tokens": 4900}), Some((4000, 900)), false, 1),
        (json!({"total_tokens": 4900}), None, true, 1),
        // Some count the thinking only in the total, and not all of them say so.
        (
            json!({"prompt_tokens": 4000, "completion_tokens": 100, "total_tokens": 4900, "completion_tokens_details": thought}),
            Some((4000, 900)),
            false,
            1,
        ),
        (json!({"prompt_tokens": 4000, "completion_tokens": 100, "total_tokens": 4900}), Some((4000, 900)), true, 1),
        (json!({"prompt_tokens": 4000, "completion_tokens": 900, "total_tokens": 4900}), Some((4000, 900)), false, 1),
        (json!({"prompt_tokens": 4000, "completion_tokens": 900}), Some((4000, 900)), false, 1),
        // A total that cannot be right is none.
        (json!({"prompt_tokens": 4000, "completion_tokens": 900, "total_tokens": 7}), Some((4000, 900)), false, 1),
        (json!({"prompt_tokens": 4000, "total_tokens": 4000}), None, true, 2),
        (json!({"prompt_tokens": 4000}), None, true, 2),
        (json!({"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0}), None, true, 2),
    ];
    for l in LOOPS {
        for (usage, counts, guessed, requests) in &bills {
            let first = billed(answer("", &[write("file.txt", "written")]), usage.clone());
            let limits = "[budget]\ntokens = 4500\nusd = 0.005\n";
            let (testbed, seen) = replies(l, limits, vec![first, answer("done", &[])]);
            testbed.call(&["make a file"]);
            let said = logged(&testbed, 1, &["said"]);
            let used = &said[0]["used"];
            let n = |k: &str| used[k].as_u64().unwrap();
            if let Some((input, output)) = counts {
                assert_eq!((n("input"), n("output")), (*input, *output), "{l} {usage}: {used}");
                assert!((used["usd"].as_f64().unwrap() - 0.0058).abs() < 1e-9, "{l} {usage}: {used}");
            }
            let total = usage["total_tokens"].as_u64().filter(|n| *n == 4900);
            assert!(total.is_none_or(|t| n("input") + n("output") == t) && n("output") > 0, "{l} {usage}: {used}");
            assert_eq!(used["estimated"] == true, *guessed, "{l} {usage}: {used}");
            assert_eq!(seen.lock().unwrap().len(), *requests, "{l} {usage}: {used}");
            assert_eq!(testbed.dir.join("file.txt").exists(), *requests == 2, "{l} {usage}");
            assert!(*requests == 2 || logged(&testbed, 1, &["run.finished"])[0]["status"] == "budget", "{l} {usage}");
        }
    }
}

// ---- what a person sees ------------------------------------------------------------------------

/// `just one` was "2 lines", because the note under it was counted too, and lines with nothing in them were not counted at all.
#[test]
fn a_read_is_shown_with_the_lines_of_the_file() {
    // The tool can have another name in the config.
    for name in ["file.read", "look"] {
        let read = |path: &str, start: u32, lines: u32| {
            (if name == "look" { "look" } else { "file_read" }, json!({"path": path, "start": start, "lines": lines}))
        };
        let all = |path: &str| read(path, 1, 1000);
        let testbed = does(vec![vec![
            all("one.txt"),
            all("blank.txt"),
            all("old.txt"),
            all("empty.txt"),
            all("bare.txt"),
            read("long.txt", 11, 4),
            read("long.txt", 1, 4),
            read("long.txt", 54, 4),
            all("wide.txt"),
            // These know the lines of a file too, and have something else to say.
            edit("old.txt", "é", "e"),
            edit("one.txt", "just", "only"),
            write("new.txt", "a\nb\n"),
        ]]);
        let config = fs::read_to_string(testbed.dir.join("harewire.toml")).unwrap();
        let named = format!("use = \"file.read\"\nname = \"{name}\"");
        let testbed = testbed.config(&[&config.replace("use = \"file.read\"", &named)]);
        let put = |name: &str, bytes: &[u8]| fs::write(testbed.dir.join(name), bytes).unwrap();
        put("one.txt", b"just one\n");
        put("blank.txt", b"a\n\n\n\nb\n");
        put("old.txt", &Encoding::Page(old_page()).write("Café\r\n").unwrap());
        put("empty.txt", b"");
        put("bare.txt", b"\n");
        put("long.txt", "a line\n".repeat(54).as_bytes());
        put("wide.txt", "z".repeat(48 * 1024 + 8).as_bytes());
        let ran = testbed.call(&["count my lines", "--allow", "look"]);
        assert_eq!(ran.code, 0, "{}", ran.err);
        let seen: Vec<_> = ran.err.lines().filter_map(|l| l.strip_prefix("  ✓ ")).collect();
        let expected = [
            format!("{name} one.txt  1 line"),
            format!("{name} blank.txt  5 lines"),
            format!("{name} old.txt  1 line"),
            format!("{name} empty.txt  0 lines"),
            format!("{name} bare.txt  1 line"),
            format!("{name} long.txt  lines 11 to 14 of 54"),
            format!("{name} long.txt  lines 1 to 4 of 54"),
            format!("{name} long.txt  line 54 of 54"),
            format!("{name} wide.txt  1 line, read only in part"),
            "file.edit old.txt  changed 1 place in old.txt".into(),
            "file.edit one.txt  changed 1 place in one.txt".into(),
            "file.write new.txt  wrote 4 bytes to new.txt".into(),
        ];
        assert_eq!(seen, expected, "{}", ran.err);
    }
}

/// Any plugin, that falls over at one method. In Node the error stands above ten lines that say where it was. In Python
/// it is the last line.
const FALLS: &str = r#"
import { writeSync } from "node:fs";
import { createInterface } from "node:readline";
const [contract, id, when, like] = process.argv.slice(2);
const calendar = {};
const look = (n) => (n ? look(n - 1) : calendar.monday.date);
const python = () => {
  const frame = `  File "C:\\plugins\\of a person\\calendar.py", line 8, in look\n    return look(n - 1)\n           ^^^^^^^^^^^\n`;
  writeSync(2, `Traceback (most recent call last):\n${frame.repeat(12)}KeyError: 'date'\n`);
  process.exit(1);
};
const methods = {
  hello: ({ version }) => ({ id, contract, version }),
  tools: () => [{ name: "", description: "what day it is", effect: "read", parameters: { type: "object" } }],
  call: () => ({ output: "monday" }),
  decide: () => ({ allow: true }),
};
const say = (m) => console.log(JSON.stringify({ jsonrpc: "2.0", ...m }));
let lists = 0;
createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (method === when && (method !== "tools" || lists++)) like === "node" ? look(20) : python();
  if (method === "call" && when === "tools") say({ method: "changed" }); // so that it is asked for its tools again
  if (methods[method]) say({ id, result: methods[method](params) });
});
"#;

/// Only the first 300 letters were shown. They end long before the error, so nobody could see what was wrong with the
/// plugin.
#[test]
fn a_plugin_that_falls_over_is_shown_with_the_error_itself() {
    let node = "TypeError: Cannot read properties of undefined (reading 'date')";
    for (like, error) in [("node", node), ("python", "KeyError: 'date'")] {
        for (contract, when) in [("tool", "call"), ("tool", "tools"), ("policy", "decide"), ("loop", "run")] {
            let plugin = |slot: &str| {
                let when = if slot == contract { when } else { "never" };
                format!(
                    "use = \"x.{slot}\"\ncommand = [\"node\", \"falls.mjs\", \"{slot}\", \"x.{slot}\", \"{when}\", \"{like}\"]\n"
                )
            };
            let calls = r#"{ tool = "x.tool", args = {} }, "#.repeat(if when == "call" { 2 } else { 1 });
            let the_loop = match contract {
                "loop" => format!("[loop]\n{}", plugin("loop")),
                _ => scripted(&format!(r#"{calls}{{ say = "done" }}"#)),
            };
            let testbed = Testbed::apart("falls");
            fs::write(testbed.dir.join("falls.mjs"), FALLS).unwrap();
            let testbed = testbed.config(&[
                &the_loop,
                &format!("[policy]\n{}", plugin("policy")),
                STORE,
                &format!("[[tool]]\n{}", plugin("tool")),
            ]);
            let ran = testbed.call(&["what day is it"]);
            let shown = testbed.call(&["show", "1"]);
            for seen in [&ran.err, &shown.out] {
                let how = if when == "run" { "before the run was over".into() } else { format!("during `{when}`") };
                let begins = format!("plugin `x.{contract}` exited {how}; its stderr ends: ");
                assert!(seen.contains(&begins) && seen.contains(error), "{like} {when}: {seen}");
            }
            if when == "call" {
                // It is down now, and that is what the next call has to say. Its last line would be `Node.js v26`.
                let down = "✗ x.tool   tool is not running: plugin `x.tool` exited during `call`\n";
                assert!(ran.err.contains(down), "{like}: {}", ran.err);
                assert_eq!(shown.out.matches(error).count(), 2, "{like}: {}", shown.out);
            }
            // The screen is not for all of it. That is in `show`.
            let lines = ran.err.lines().count();
            assert!(contract == "loop" || lines < 22 && ran.err.contains("\n  …\n"), "{like} {when}: {}", ran.err);
        }
    }
}
