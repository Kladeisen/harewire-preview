//! Models from the list, and how hard they think: what is fetched, what can be picked, what is really sent, and what a session
//! remembers. No test here uses the internet.

mod common;
#[path = "common/console.rs"]
mod console;
use common::*;
use console::Console;
use harewire::catalogue::refresh_from;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

const ALLOW: &str = "allow = [\"file.*\"]";
const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const HOME: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";
const DAY: u64 = 86_400_000;

fn now() -> u64 {
    harewire_core::run::now_ms()
}

fn model(name: &str, levels: &[&str], price: f64) -> Value {
    json!({"name": name, "tool_call": true, "reasoning_options": [{"type": "effort", "values": levels}],
        "limit": {"context": 1_000_000, "output": 700}, "cost": {"input": price, "output": 2.0 * price, "cache_read": price / 10.0}})
}

/// What models.dev would say about the provider at `api`.
fn list(api: &str) -> Value {
    json!({"fake": {"name": "Fake AI", "api": api, "env": ["PATH"], "models": {
        "test-model": model("Test One", &["low", "high"], 5.0),
        "glm-9": model("GLM 9", &["low", "high", "max"], 1.0),
        "deep/glm-9-air": model("GLM 9 Air", &["none", "medium"], 0.5),
        "silent": {"name": "Silent", "tool_call": true, "reasoning_options": [{"type": "toggle"}], "cost": {"input": 1, "output": 1}},
        "secret-price": {"name": "Secret", "tool_call": true},
    }}})
}

fn keep(home: &Path, providers: &Value, at: u64) {
    fs::create_dir_all(home).unwrap();
    let kept = json!({"at": at, "etag": "\"v1\"", "providers": providers});
    fs::write(home.join("models.json"), kept.to_string()).unwrap();
}

/// A project at the provider `url`, whose list of models is there.
fn testbed(the_loop: &str, url: &str, head: &str, more: &str) -> Testbed {
    let head = [ALLOW, head].join("\n");
    let testbed = Testbed::apart("models").config(&[
        &head,
        &on_model(the_loop, url, &format!("{PRICE}\n{more}")),
        ASK,
        HOME,
        TOOLS,
    ]);
    keep(&testbed.home(), &list(url), now());
    testbed
}

fn started(testbed: &Testbed, run: &str) -> Value {
    testbed.events(run).into_iter().rfind(|e| e.kind == "run.started").unwrap().data
}

/// The ids of all sessions, the first one first.
fn all(testbed: &Testbed) -> Vec<String> {
    let project = harewire::project::Project::load(&testbed.dir.join("harewire.toml")).unwrap();
    harewire_core::log::numbered(&mut *harewire::history::store(&project).unwrap()).unwrap()
}

// ---- fetching the list ---------------------------------------------------------------------

#[test]
fn a_short_download_cannot_replace_the_list_even_if_the_json_parses() {
    let bed = Testbed::apart("short-list");
    let home = bed.home();
    keep(&home, &list("https://old.example/v1"), now() - 2 * DAY);
    let file = home.join("models.json");
    let before = fs::read(&file).unwrap();
    let body = format!("{}{{CUT}}", list("https://new.example/v1"));
    let (url, _) = fake_provider(vec![(200, "application/json", body)]);
    let result = refresh_from(&home, &url);
    assert!(result.is_err(), "{result:?}");
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn the_list_is_fetched_once_a_day_and_whatever_goes_wrong_the_old_one_stays() {
    let testbed = Testbed::apart("fetch");
    let home = testbed.home();
    let file = home.join("models.json");
    let kept = || serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).unwrap();
    let mut sent = list("https://fake.example/v1");
    sent["near"] = json!({"name": "Near", "api": "http://127.0.0.1:1234/v1", "models": {"x": {"tool_call": true}}});
    sent["open"] = json!({"name": "Open", "api": "http://open.example/v1", "models": {"x": {"tool_call": true}}});
    let far = "text/html\r\nLocation: https://elsewhere.example/api.json";
    let huge = format!("{{\"x\": \"{}\"}}", "x".repeat(33 << 20));
    let (url, seen) = fake_provider(vec![
        (200, "application/json\r\nETag: \"one\"", sent.to_string()),
        (304, "application/json", String::new()),
        (200, "application/json\r\nETag: \"two\"", "{\"error\": 1}".into()),
        (302, far, String::new()),
        (500, "text/plain", "no".into()),
        (200, "application/json", "{\"fake\": {CUT}".into()),
        (200, "application/json", huge),
        (200, "application/json", list("https://fake.example/v1").to_string()),
    ]);
    let source = url.replace("/v1", "/api.json");
    let requests = || seen.lock().unwrap().len();
    let age = || {
        let mut old = kept();
        old["at"] = json!(now() - DAY - 1000);
        fs::write(&file, old.to_string()).unwrap();
    };

    assert_eq!(refresh_from(&home, &source), Ok(true));
    // Only what is used, and only providers that a request can go to safely.
    let first = kept();
    assert_eq!(first["providers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["fake"]);
    assert!(first["etag"] == "\"one\"" && !first.to_string().contains("PATH"), "{first}");
    assert_eq!(refresh_from(&home, &source), Ok(false));
    assert_eq!(requests(), 1, "it was from just now");

    age();
    assert_eq!(refresh_from(&home, &source), Ok(false));
    assert!(now() - kept()["at"].as_u64().unwrap() < 60_000 && kept()["providers"] == first["providers"]);
    for why in ["not its list of models", "HTTP 302", "HTTP 500", "", "more than 32 MB"] {
        age();
        let before = fs::read(&file).unwrap();
        let said = refresh_from(&home, &source).unwrap_err();
        assert!(said.contains(why), "{why}: {said}");
        assert_eq!(fs::read(&file).unwrap(), before, "{why}");
    }
    age();
    // The same models again: nothing new, but it is fresh.
    assert_eq!(refresh_from(&home, &source), Ok(false));
    assert!(kept()["etag"].is_null() && fs::read_dir(&home).unwrap().count() == 1);

    // Nothing in the requests but what every program would say.
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 8);
    for (n, request) in seen.iter().enumerate() {
        let mut lines: Vec<String> = request.lines().filter(|l| !l.trim().is_empty()).map(str::to_lowercase).collect();
        assert_eq!(lines.remove(0), "get /api.json http/1.1");
        for line in &lines {
            let known = [
                "accept: application/json",
                "user-agent: harewire/",
                "host: 127.0.0.1",
                "connection: ",
                "if-none-match: \"one\"",
            ];
            let known = known.iter().any(|k| line.starts_with(k))
                || line == "cache-control: no-cache"
                || line == "content-length: 0";
            assert!(known, "request {n}: {line}");
        }
        assert_eq!(lines.iter().any(|l| l.starts_with("if-none-match")), n > 0, "request {n}");
    }
    drop(seen);
    fs::remove_file(&file).unwrap();
    assert!(refresh_from(&home, "http://models.example/api.json").unwrap_err().contains("without https"));
}

/// It says nothing about how long it is going to be.
#[test]
fn an_answer_without_an_end_is_not_waited_for() {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/api.json", server.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        let _ = socket.read(&mut [0; 4096]).unwrap();
        socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        let chunk = format!("10000\r\n{}\r\n", " ".repeat(0x10000));
        let mut sent = 0;
        while socket.write_all(chunk.as_bytes()).is_ok() {
            sent += 0x10000;
        }
        sent
    });
    let home = Testbed::apart("endless").home();
    let why = refresh_from(&home, &url).unwrap_err();
    assert!(why.contains("more than 32 MB"), "{why}");
    assert!(!home.exists());
    // It hung up soon after that.
    assert!(server.join().unwrap() < 64 << 20);
}

#[test]
fn harewire_models_shows_what_can_be_picked_and_refresh_can_be_turned_off() {
    let (url, _) = brain(|_| answer("hi", &[]));
    let testbed = testbed("loop.native", &url, "", "key_env = \"HAREWIRE_NO_SUCH_KEY\"");
    let ran = testbed.call(&["models", "--model", "m/glm-9", "--effort", "max"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    let line =
        |name: &str| ran.out.lines().find(|l| l.contains(name)).unwrap_or_else(|| panic!("no {name}: {}", ran.out));
    assert!(line("Fake AI").contains("harewire key HAREWIRE_NO_SUCH_KEY"), "{}", ran.out);
    assert!(
        line("m = test-model").contains("low high") && line("m = test-model").contains("1.00 / 2.00"),
        "{}",
        ran.out
    );
    let used = line("m/glm-9 ");
    assert!(
        used.starts_with("> ") && used.contains("low high max") && used.contains("100k") && used.contains("effort max"),
        "{used}"
    );
    assert!(
        line("m/secret-price").contains("not known") && line("m/deep/glm-9-air").contains("none medium"),
        "{}",
        ran.out
    );
    assert!(!ran.out.contains("m/test-model"), "{}", ran.out);

    // Neither of these asks anybody: one has a fresh list, the other may not.
    let fresh = testbed.call(&["models", "--refresh"]);
    assert!(fresh.code == 0 && fresh.err.contains("is up to date"), "{}", fresh.err);
    keep(&testbed.home(), &list(&url), now() - 30 * DAY);
    let old = testbed.call(&["models"]);
    assert!(old.out.contains("`harewire models --refresh` brings it up to date"), "{}", old.out);
    let mut offline = testbed.command(&["models", "--refresh"]);
    offline.env("HAREWIRE_OFFLINE", "1");
    let offline = finish(offline);
    assert!(offline.code == 0 && offline.err.contains("HAREWIRE_OFFLINE is set"), "{}", offline.err);
    assert!(offline.out.contains("HAREWIRE_OFFLINE is set, so the list"), "{}", offline.out);

    // A broken copy is as if there were none: then the one that came with the program counts, and it does not know this address.
    fs::write(testbed.home().join("models.json"), "{\"at\": 5, ").unwrap();
    let broken = testbed.call(&["models"]);
    assert!(
        broken.code == 0 && broken.out.contains("m = test-model") && broken.out.contains("this PC"),
        "{}",
        broken.out
    );
    for (args, why) in [
        (&["runs", "--effort", "high"][..], "--effort means nothing"),
        (&["runs", "--refresh"], "--refresh means nothing"),
        (&["say something", "--effort", "ultra"], "`ultra` is no effort level"),
        (&["practice", "1", "--effort", "high"], "practice works with the model and the effort"),
    ] {
        let ran = testbed.call(args);
        assert!(ran.code == 2 && ran.err.contains(why), "{args:?}: {}", ran.err);
    }
}

// ---- what is sent --------------------------------------------------------------------------

#[test]
fn a_model_from_the_list_goes_to_the_address_of_its_section_with_its_key_and_no_more() {
    for l in LOOPS {
        let (url, seen) = fake_provider(vec![answer("one", &[]), answer("two", &[]), answer("three", &[])]);
        let more = format!(
            "key_env = \"{TEST_KEY}\"\nheaders = {{ X-Team = \"7\" }}\nextra = {{ seed = 3, thinking = {{ type = \"disabled\" }} }}"
        );
        let testbed = testbed(l, &url, "", &more);
        let ask = |args: &[&str]| {
            let mut c = testbed.command(args);
            c.env(TEST_KEY, "not-a-real-key");
            let ran = finish(c);
            assert_eq!(ran.code, 0, "{l} {args:?}: {}", ran.err);
            ran.err
        };
        ask(&["say one"]);
        ask(&["say two", "--model", "m/deep/glm-9-air"]);
        let said = ask(&["say three", "--model", "m/glm-9", "--effort", "xhigh"]);
        assert!(
            said.contains("`m/glm-9` does not have the effort level `xhigh`. It works with `high`."),
            "{l}: {said}"
        );

        let head = |n: usize| seen.lock().unwrap()[n].to_lowercase();
        for n in 0..3 {
            assert!(head(n).starts_with("post /v1/chat/completions "), "{l} {n}: {}", head(n));
            for line in ["authorization: bearer not-a-real-key", "x-team: 7", "x-session: "] {
                assert!(head(n).contains(line), "{l} {n}: no {line}");
            }
        }
        let body = |n: usize| {
            let body = sent(&seen, n);
            json!([body["model"], body["reasoning_effort"], body["thinking"], body["seed"], body["max_tokens"]])
        };
        assert_eq!(body(0), json!(["test-model", null, {"type": "disabled"}, 3, 1000]), "{l}");
        assert_eq!(body(1), json!(["deep/glm-9-air", null, null, 3, 700]), "{l}");
        assert_eq!(body(2), json!(["glm-9", "high", null, 3, 700]), "{l}");

        // It is in the log by the name that can be picked, and it is paid by the list.
        let ids = all(&testbed);
        let two = started(&testbed, &ids[1]);
        assert_eq!(
            (&two["model"], &two["model_name"], two.get("effort")),
            (&json!("deep/glm-9-air"), &json!("m/deep/glm-9-air"), None)
        );
        let three = started(&testbed, &ids[2]);
        assert_eq!((&three["model_name"], &three["effort"]), (&json!("m/glm-9"), &json!("high")));
        let used = testbed.events(&ids[1]).into_iter().find(|e| e.kind == "said").unwrap().data["used"]["usd"]
            .as_f64()
            .unwrap();
        assert!((used - (600.0 * 0.5 + 400.0 * 0.05 + 100.0) / 1e6).abs() < 1e-12, "{l}: {used}");
    }
}

#[test]
fn a_session_keeps_its_effort_until_somebody_says_otherwise() {
    for l in LOOPS {
        let count = Arc::new(Mutex::new(0));
        // The second one is refused, so that there is something to resume.
        let (url, seen) = brain(move |_| {
            *count.lock().unwrap() += 1;
            match *count.lock().unwrap() == 2 {
                true => (400, "application/json", json!({"error": {"message": "broken"}}).to_string()),
                false => answer("fine", &[]),
            }
        });
        let testbed = testbed(l, &url, "[models.other]\nurl = \"http://127.0.0.1:9/v1\"\nmodel = \"o\"\n", "");
        // A table cannot come before `model = "m"`.
        let file = testbed.dir.join("harewire.toml");
        let text = fs::read_to_string(&file).unwrap();
        let (other, rest) = text.split_once("model = \"m\"\n").unwrap();
        let other = other.replace("127.0.0.1:9/v1", url.trim_start_matches("http://"));
        let (allow, other) = other.split_once('\n').unwrap();
        fs::write(&file, format!("{allow}\nmodel = \"m\"\n{rest}\n{other}{PRICE}\n")).unwrap();
        let is = |args: &[&str], code: i32, model: &str, effort: Value| {
            let before = seen.lock().unwrap().len();
            let ran = testbed.call(&[args, &["--trust"]].concat());
            assert_eq!(ran.code, code, "{l} {args:?}: {}{}", ran.out, ran.err);
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), before + 1, "{l} {args:?}");
            assert_eq!(
                (&seen[before]["model"], &seen[before]["reasoning_effort"]),
                (&json!(model), &effort),
                "{l} {args:?}"
            );
            ran.err
        };
        is(&["say one thing"], 0, "test-model", Value::Null);
        is(&["say two", "--model", "m/glm-9", "--effort", "max"], 1, "glm-9", json!("max"));
        for args in [&["resume", "2"][..], &["chat", "2", "and again"], &["fork", "2"]] {
            let said = is(args, 0, "glm-9", json!("max"));
            assert!(said.contains("With the effort max, as before."), "{l} {args:?}: {said}");
        }
        // Another level or model now. Without a word about the level, the nearest one, and none for a model nobody knows.
        is(&["chat", "3", "more", "--effort", "low"], 0, "glm-9", json!("low"));
        is(&["chat", "3", "more"], 0, "glm-9", json!("low"));
        is(&["chat", "3", "more", "--effort", "default"], 0, "glm-9", Value::Null);
        assert!(!is(&["chat", "3", "more"], 0, "glm-9", Value::Null).contains("effort"));
        let said = is(&["fork", "2", "--model", "m"], 0, "test-model", json!("high"));
        assert!(said.contains("`m` does not have the effort level `max`. It works with `high`."), "{l}: {said}");
        let said = is(&["chat", "2", "more", "--model", "other"], 0, "o", Value::Null);
        assert!(said.contains("I know of no effort levels of `other`"), "{l}: {said}");
        // Said about that very model, the person knows better.
        is(&["chat", "2", "more", "--model", "other", "--effort", "medium"], 0, "o", json!("medium"));
        is(&["chat", "2", "more"], 0, "o", json!("medium"));
        // A session from before there were levels.
        assert!(!is(&["chat", "1", "more"], 0, "test-model", Value::Null).contains("effort"));
        let ran = testbed.call(&["chat", "1", "more", "--model", "m/silent", "--effort", "high"]);
        assert!(ran.code == 2 && ran.err.contains("`m/silent` has no effort levels"), "{l}: {}", ran.err);
    }
}

#[test]
fn a_model_that_is_gone_is_said_and_keeps_nobody_from_earlier_work() {
    let (url, seen) = brain(|body| match turns(body) {
        0 => answer("", &[("file_write", json!({"path": "a.txt", "content": "new"}))]),
        _ => answer("done", &[]),
    });
    let testbed = testbed("loop.native", &url, "", "");
    let ran = testbed.call(&["write a file", "--model", "m/glm-9", "--effort", "low"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    let asked = seen.lock().unwrap().len();
    let mut later = list(&url);
    later["fake"]["models"]["glm-9"]["status"] = "deprecated".into();
    later["fake"]["models"]["glm-10"] = model("GLM 10", &["high"], 1.0);
    keep(&testbed.home(), &later, now());

    let file = testbed.dir.join("harewire.toml");
    let text = fs::read_to_string(&file).unwrap();
    // Once named only by the session, once by the config, too.
    for config in [text.clone(), text.replace("model = \"m\"", "model = \"m/glm-9\"")] {
        fs::write(&file, config).unwrap();
        for args in [&["chat", "1", "more"][..], &["resume", "1"], &["fork", "1"], &["say more", "--model", "m/glm-9"]]
        {
            let ran = testbed.call(args);
            let why = "Fake AI does not offer `glm-9` any more. Like it: m/deep/glm-9-air, m/glm-10. `harewire models`";
            assert!(ran.code == 2 && ran.err.contains(why), "{args:?}: {}", ran.err);
        }
        for args in [&["runs"][..], &["show", "1"], &["diff", "1"], &["allowed"], &["profiles"]] {
            let ran = testbed.call(args);
            assert_eq!(ran.code, 0, "{args:?}: {}", ran.err);
        }
    }
    let ran = testbed.call(&["say more"]);
    assert!(ran.code == 2 && ran.err.contains("does not offer `glm-9`"), "{}", ran.err);
    let list = testbed.call(&["models"]);
    assert!(
        list.code == 0 && list.out.contains("m/glm-10") && list.out.contains("does not offer `glm-9`"),
        "{}",
        list.out
    );
    assert!(!list.out.lines().any(|l| l.starts_with("> ")), "{}", list.out);
    let doctor = testbed.call(&["doctor"]);
    assert!(doctor.code == 1 && doctor.out.contains("does not offer `glm-9`"), "{}", doctor.out);
    assert_eq!(seen.lock().unwrap().len(), asked, "nobody was asked in its place");
    let undo = testbed.call(&["undo", "1"]);
    assert!(undo.code == 0 && !testbed.dir.join("a.txt").exists(), "{}", undo.err);
    // Another one can still be picked.
    let ran = testbed.call(&["chat", "1", "more", "--model", "m/glm-10"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(seen.lock().unwrap().last().unwrap()["reasoning_effort"], "high");
}

#[test]
fn catalogue_limits_leave_room_for_the_prompt() {
    let (url, seen) = brain(|_| answer("ok", &[]));
    let bed = testbed("loop.native", &url, "", "");
    let mut models = list(&url);
    let limit = &mut models["fake"]["models"]["glm-9"]["limit"];
    *limit = json!({"context": 8000, "output": 32000});
    keep(&bed.home(), &models, now());
    let file = bed.dir.join("harewire.toml");
    let config = fs::read_to_string(&file).unwrap().replace("max_output = 1000", "max_output = 32000");
    fs::write(file, config).unwrap();
    let result = bed.call(&["say hello", "--model", "m/glm-9"]);
    assert_eq!(result.code, 0, "{}", result.err);
    let asked = seen.lock().unwrap()[0]["max_tokens"].as_u64().unwrap();
    assert!(asked > 0 && asked < 8000, "asked for {asked} tokens in a window of 8000");
}

#[test]
fn a_saved_money_budget_still_needs_a_price_on_resume() {
    let (url, seen) = brain(|_| (400, "application/json", r#"{"error":{"message":"broken"}}"#.into()));
    let bed = testbed("loop.native", &url, "", "");
    let file = bed.dir.join("harewire.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}\n[budget]\nusd = 0.5\n")).unwrap();
    assert_eq!(bed.call(&["say something"]).code, 1);
    fs::write(&file, text).unwrap();
    let ran = bed.call(&["resume", "1", "--model", "m/secret-price"]);
    assert_eq!(seen.lock().unwrap().len(), 1, "asked an unpriced model on resume");
    assert!(ran.code == 2 && ran.err.contains("price of `m/secret-price` is not known"), "{}", ran.err);
}

#[test]
fn a_budget_in_money_needs_a_price_from_the_list_too() {
    let (url, seen) = brain(|_| answer("hi", &[]));
    let testbed = testbed("loop.native", &url, "", "");
    let file = testbed.dir.join("harewire.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}\n[budget]\nusd = 0.5\n")).unwrap();
    let ran = testbed.call(&["say something", "--model", "m/secret-price"]);
    assert!(ran.code == 2 && ran.err.contains("the price of `m/secret-price` is not known"), "{}", ran.err);
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(testbed.call(&["say something", "--model", "m/glm-9"]).code, 0);
}

// ---- profiles, comparisons, practice, chat -------------------------------------------------

#[test]
fn a_profile_can_name_one_and_a_comparison_gives_each_the_level_it_has() {
    let (url, seen) = brain(|_| answer("hi", &[]));
    let testbed = testbed("loop.native", &url, "", "");
    fs::create_dir(testbed.dir.join("profiles")).unwrap();
    let profile = |name: &str, text: &str| {
        fs::write(testbed.dir.join(format!("profiles/{name}.toml")), format!("why = \"a test\"\n{text}\n")).unwrap();
    };
    profile("glm", "model = \"m/glm-9\"");
    // The long name of the section's own model, with something on top.
    profile("own-way", "model = \"m/test-model\"\nextra = { reasoning_effort = \"low\" }");
    let shown = testbed.call(&["profiles"]);
    assert!(shown.code == 0 && shown.out.contains("another model: m/glm-9"), "{}{}", shown.out, shown.err);
    let ran = testbed.call(&["say something", "--profile", "own-way", "--effort", "high"]);
    assert_eq!(
        (ran.code, &seen.lock().unwrap()[0]["reasoning_effort"]),
        (0, &json!("high")),
        "the person goes first: {}",
        ran.err
    );
    assert_eq!(started(&testbed, &all(&testbed)[0])["model_name"], "m");
    seen.lock().unwrap().clear();

    let args = [
        "compare",
        "say something",
        "--profiles",
        "glm,own-way",
        "--tries",
        "1",
        "--usd",
        "1",
        "--effort",
        "max",
        "--json",
    ];
    let ran = testbed.call(&args);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    assert!(ran.err.contains("plain: `m` does not have the effort level `max`. It works with `high`."), "{}", ran.err);
    let mut asked: Vec<_> =
        seen.lock().unwrap().iter().map(|b| format!("{} {}", b["model"], b["reasoning_effort"])).collect();
    asked.sort();
    assert_eq!(asked, ["\"glm-9\" \"max\"", "\"test-model\" \"high\"", "\"test-model\" \"low\""]);
    let wrong = testbed.call(&["compare", "1", "--effort", "low"]);
    assert!(wrong.code == 2 && wrong.err.contains("a comparison keeps"), "{}", wrong.err);
}

/// The job was done by a model from the list, at a level that the person had picked. It helps to think more.
#[test]
fn practice_is_done_with_the_effort_of_the_session_and_with_levels_there_are() {
    let (url, seen) = brain(|body| {
        let word = if body["reasoning_effort"] == "high" { "right" } else { "wrong" };
        match turns(body) {
            0 => answer("", &[read("answer.txt"), ("file_write", json!({"path": "answer.txt", "content": word}))]),
            _ => answer("done", &[]),
        }
    });
    let testbed = testbed("loop.native", &url, "", "");
    let check = "findstr right answer.txt";
    let ran = testbed.call(&["decide the claims please", "--check", check, "--model", "m/glm-9", "--effort", "low"]);
    assert_eq!(ran.code, 1, "{}", ran.err);
    seen.lock().unwrap().clear();
    let ran = testbed.call(&["practice", "1", "--usd", "2"]);
    assert!(ran.out.contains("harewire --profile think-more"), "{}{}", ran.err, ran.out);
    let asked: std::collections::BTreeSet<_> =
        seen.lock().unwrap().iter().map(|b| format!("{} {}", b["model"], b["reasoning_effort"])).collect();
    // The usual model of the project is worth a try, as itself, with the level the person wants.
    assert_eq!(
        asked.into_iter().collect::<Vec<_>>(),
        ["\"glm-9\" \"high\"", "\"glm-9\" \"low\"", "\"test-model\" \"low\""]
    );
    let profile = fs::read_to_string(testbed.dir.join("profiles/think-more.toml")).unwrap();
    assert!(profile.contains("model = \"m/glm-9\"") && profile.contains("reasoning_effort = \"high\""), "{profile}");
    let again = testbed.call(&["decide the claims please", "--check", check, "--profile", "think-more"]);
    assert_eq!(again.code, 0, "{}", again.err);
}

#[test]
fn interactive_chat_checks_effort_against_the_sessions_model() {
    let (url, seen) = brain(|_| answer("Fine.", &[]));
    let bed = testbed("loop.native", &url, "", "levels = []");
    assert_eq!(bed.call(&["first request", "--model", "m/glm-9"]).code, 0);
    let mut chat = Console::open(&bed, &["chat", "1", "--effort", "high"]);
    let (which, line) = chat.sees_one_of(&["m/glm-9, effort high", "has no effort levels"]);
    assert_eq!(which, 0, "{line}");
    chat.prompt();
    chat.keys("try again\r");
    chat.sees("finished, not checked");
    chat.prompt();
    chat.keys("/exit\r");
    assert_eq!(chat.ends(), 0);
    assert_eq!(seen.lock().unwrap()[1]["reasoning_effort"], "high");
}

#[test]
fn in_a_chat_the_model_and_the_effort_can_be_changed() {
    let (url, seen) = brain(|_| answer("Fine.", &[]));
    let testbed = testbed("loop.native", &url, "", "");
    let mut c = Console::open(&testbed, &[]);
    c.patience = Duration::from_secs(30);
    let mut say = |text: &str, until: &str| {
        c.prompt();
        c.keys(&format!("{text}\r"));
        c.sees(until)
    };
    say("/effort", "It has: low, high");
    say("hello there", "finished, not checked");
    say("/effort max", "It works with `high`.");
    say("and now", "finished, not checked");
    let list = say("/model", "/model go/glm-5.4 high");
    assert!(list.contains("> m") && !list.contains("glm-9"), "{list}");
    say("/model m/glm-9 low", "Now talking to m/glm-9, effort low. It knows this conversation.");
    assert!(say("/model", "/model go/glm-5.4 high").contains("> m/glm-9"));
    say("again please", "finished, not checked");
    say("/model m/glm-7", "still on m/glm-9, effort low: there is no `glm-7` at Fake AI");
    say("/effort ultra", "still on m/glm-9, effort low: `ultra` is no effort level");
    say("/model m/silent", "I know of no effort levels of `m/silent`");
    say("/effort low", "`m/silent` has no effort levels");
    say("/model m/glm-9", "Now talking to m/glm-9, effort low");
    say("/effort default", "No effort level is set now.");
    say("the last one", "finished, not checked");
    say("/exit", "");
    assert_eq!(c.ends(), 0);
    let asked: Vec<_> =
        seen.lock().unwrap().iter().map(|b| format!("{} {}", b["model"], b["reasoning_effort"])).collect();
    assert_eq!(asked, ["\"test-model\" null", "\"test-model\" \"high\"", "\"glm-9\" \"low\"", "\"glm-9\" null"]);
}
