//! `harewire app`, the real program, spoken to over TCP by hand: who may talk to it, and whether every page hears everything once.

mod common;
#[allow(dead_code)] // the other tests of the terminal need all of it
#[path = "common/console.rs"]
mod console;
use common::*;
use console::Console;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, PipeReader, PipeWriter, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::Child,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent},
    Threading::CREATE_NEW_PROCESS_GROUP,
};

const ASK: &str = "[policy]\nuse = \"policy.ask\"\n";
const HOME: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \".harewire/runs.db\" }\n[snapshot]\nuse = \"snapshot.local\"\nconfig = { path = \".harewire/files.db\" }\n";

// ---- a page, played by hand ----------------------------------------------------------------

struct App {
    child: Child,
    port: u16,
    ticket: String,
    key: String,
    testbed: Testbed,
    /// Its stdin, and the end where nobody types. As when another program starts it, or Git Bash.
    stdin: PipeReader,
    _keyboard: PipeWriter,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill(); // ours, by its handle
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
struct Got {
    status: u16,
    head: String,
    body: String,
}

impl Got {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {self:?}"))
    }
}

fn split(address: &str) -> (u16, String) {
    let rest = address.trim().strip_prefix("http://127.0.0.1:").unwrap_or_else(|| panic!("{address}"));
    let (port, ticket) = rest.split_once("/#").unwrap();
    (port.parse().unwrap(), ticket.into())
}

/// Send exactly these bytes and read until the other side closes.
fn raw(port: u16, bytes: &[u8]) -> Got {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
    stream.write_all(bytes).unwrap();
    whole(stream)
}

fn whole(mut stream: TcpStream) -> Got {
    let mut all = vec![];
    let end = stream.read_to_end(&mut all);
    let all = String::from_utf8(all).unwrap();
    let (head, body) = all.split_once("\r\n\r\n").unwrap_or_else(|| panic!("no answer: {all:?} {end:?}"));
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Got { status, head: head.into(), body: body.into() }
}

impl App {
    /// Started, but nobody has used the ticket.
    fn closed(testbed: Testbed, args: &[&str]) -> App {
        let mut command = testbed.command(&[&["app", "--no-window"], args].concat());
        // A key of the person that nobody may ever see again.
        command.env(TEST_KEY, "not-a-real-key-4711").creation_flags(CREATE_NEW_PROCESS_GROUP);
        let (stdin, _keyboard) = std::io::pipe().unwrap();
        command.stdin(stdin.try_clone().unwrap());
        command.stderr(fs::File::create(testbed.dir.join("app.err")).unwrap());
        let mut child = command.spawn().unwrap();
        let out = follow(&mut child);
        let address = wait_for("the address", || {
            let out = out.lock().unwrap().clone();
            if out.is_empty() && child.try_wait().unwrap().is_some() {
                panic!("{}", fs::read_to_string(testbed.dir.join("app.err")).unwrap());
            }
            out.lines().find_map(|l| l.strip_prefix("Harewire is at ").map(str::to_string))
        });
        let (port, ticket) = split(&address);
        App { child, port, ticket, key: String::new(), testbed, stdin, _keyboard }
    }

    fn open(testbed: Testbed) -> App {
        let mut app = App::closed(testbed, &[]);
        let got = app.post("/api/enter", json!({"ticket": app.ticket}));
        assert_eq!(got.status, 200, "{got:?}");
        app.key = got.json()["key"].as_str().unwrap().into();
        app
    }

    fn head(&self, method: &str, path: &str) -> String {
        let key = if self.key.is_empty() { String::new() } else { format!("Authorization: Bearer {}\r\n", self.key) };
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{key}", self.port)
    }

    fn get(&self, path: &str) -> Got {
        raw(self.port, (self.head("GET", path) + "\r\n").as_bytes())
    }

    fn post(&self, path: &str, body: Value) -> Got {
        let (head, body) = (self.head("POST", path), body.to_string());
        let head = format!("{head}Origin: http://127.0.0.1:{}\r\nContent-Type: application/json\r\n", self.port);
        raw(self.port, format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes())
    }

    fn fine(&self, path: &str, body: Value) -> Value {
        let got = self.post(path, body.clone());
        assert_eq!(got.status, 200, "{path} {body}: {got:?}");
        got.json()
    }

    fn say(&self, session: Option<&str>, text: &str) -> String {
        self.fine("/api/say", json!({"session": session, "text": text}))["session"].as_str().unwrap().into()
    }

    fn state(&self) -> Value {
        self.get("/api/state").json()
    }

    fn session(&self, id: &str) -> Value {
        let got = self.get(&format!("/api/session?id={id}"));
        assert_eq!(got.status, 200, "{got:?}");
        got.json()
    }

    fn news(&self) -> News {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.write_all((self.head("GET", "/api/news") + "\r\n").as_bytes()).unwrap();
        let lines = Arc::new(Mutex::new(vec![]));
        let (sink, reader) = (lines.clone(), BufReader::new(stream));
        thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok).skip_while(|l| !l.is_empty()).skip(1) {
                if !line.is_empty() {
                    sink.lock().unwrap().push(serde_json::from_str(&line).unwrap());
                }
            }
            sink.lock().unwrap().push(json!({"type": "over"}));
        });
        let news = News { lines };
        news.sees("hello", |_| true);
        news
    }

    /// Events of a session as the log has them.
    fn log(&self, id: &str) -> Vec<harewire_core::contract::Event> {
        self.testbed.events(id)
    }
}

/// Everything one page has heard.
struct News {
    lines: Arc<Mutex<Vec<Value>>>,
}

impl News {
    fn all(&self) -> Vec<Value> {
        self.lines.lock().unwrap().clone()
    }
    fn sees(&self, kind: &str, fits: impl Fn(&Value) -> bool) -> Value {
        wait_for(&format!("news: {kind}"), || self.all().into_iter().find(|l| l["type"] == kind && fits(l)))
    }
    fn question(&self, session: &str) -> Value {
        self.sees("question", |l| l["question"]["session"] == session)["question"].clone()
    }
    /// The state it came to rest in.
    fn ends(&self, session: &str) -> Value {
        let rests = |h: &Value| h["id"] == session && h["state"] != "working" && h["state"] != "waiting";
        wait_for("the end of a session", || {
            // It can have ended before this page came.
            let heads = |l: &Value| match l["type"].as_str() {
                Some("hello") => l["state"]["sessions"].as_array().unwrap().clone(),
                Some("head") => vec![l["head"].clone()],
                _ => vec![],
            };
            self.all().iter().flat_map(heads).find(rests)
        })
    }
    fn events(&self, session: &str) -> Vec<Value> {
        let ours = self.all().into_iter().filter(|l| l["type"] == "event" && l["session"] == session);
        ours.map(|l| l["event"].clone()).collect()
    }
}

fn seqs(events: &[Value]) -> Vec<u64> {
    events.iter().map(|e| e["seq"].as_u64().unwrap()).collect()
}

fn write(path: &str, content: &str) -> String {
    format!("{{ tool = \"file.write\", args = {{ path = \"{path}\", content = \"{content}\" }} }}")
}

fn shell(command: &str) -> String {
    format!("{{ tool = \"shell\", args = {{ command = \"{command}\" }} }}")
}

fn with_script(name: &str, head: &str, steps: &[String]) -> App {
    App::open(Testbed::apart(name).config(&[head, &scripted(&steps.join(", ")), ASK, HOME, TOOLS]))
}

fn with_model(
    name: &str,
    head: &str,
    think: impl Fn(&Value) -> Reply + Send + Sync + 'static,
) -> (App, Arc<Mutex<Vec<Value>>>) {
    let (url, seen) = brain(think);
    let model = on_model(LOOPS[0], &url, &format!("key_env = \"{TEST_KEY}\"\n{PRICE}"));
    (App::open(Testbed::apart(name).config(&[head, &model, ASK, HOME, TOOLS])), seen)
}

/// As `brain`, but the answer comes event by event, as from a real provider.
fn slow_brain(think: impl Fn(&Value) -> Reply + Send + Sync + 'static) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let think = Arc::new(think);
    thread::spawn(move || {
        for socket in server.incoming().flatten() {
            let think = think.clone();
            thread::spawn(move || {
                let mut socket = socket;
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let (mut line, mut length) = (String::new(), 0);
                while reader.read_line(&mut line).unwrap_or(0) > 2 {
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let mut sent = vec![0; length];
                if length == 0 || reader.read_exact(&mut sent).is_err() {
                    return;
                }
                let (status, kind, text) = think(&serde_json::from_slice(&sent).unwrap());
                let _ = write!(socket, "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n");
                for event in text.split_inclusive("\n\n") {
                    let _ = socket.write_all(event.as_bytes());
                    thread::sleep(Duration::from_millis(4));
                }
            });
        }
    });
    url
}

// ---- who may talk to it --------------------------------------------------------------------

#[test]
fn only_our_own_page_with_a_key_gets_an_answer() {
    let mut app = App::closed(Testbed::apart("app-door").config(&[&scripted(""), ASK, HOME, TOOLS]), &[]);
    let (port, us) = (app.port, format!("Host: 127.0.0.1:{}\r\n", app.port));
    let ask = |head: &str| raw(port, format!("{head}\r\n").as_bytes()).status;
    let page = raw(port, format!("GET / HTTP/1.1\r\n{us}\r\n").as_bytes());
    assert_eq!(page.status, 200);
    let head = page.head.to_lowercase();
    for wanted in [
        "content-security-policy: default-src 'none'; script-src 'sha256-",
        "connect-src 'self'",
        "frame-ancestors 'none'",
        "require-trusted-types-for 'script'",
        "cache-control: no-store",
        "x-content-type-options: nosniff",
        "referrer-policy: no-referrer",
        "x-frame-options: deny",
        "cross-origin-resource-policy: same-origin",
        "cross-origin-opener-policy: same-origin",
        "connection: close",
    ] {
        assert!(head.contains(wanted), "{wanted} is not in {head}");
    }
    assert!(!head.contains("access-control") && !head.contains("set-cookie") && !head.contains("unsafe"), "{head}");

    // Another name for this PC, another port, none at all, or two.
    for host in ["localhost", "127.0.0.1", "evil.example", "[::1]", "127.0.0.1:1", "LOCALHOST"] {
        let host = if host.contains(":1") || host == "127.0.0.1" { host.into() } else { format!("{host}:{port}") };
        assert_eq!(ask(&format!("GET / HTTP/1.1\r\nHost: {host}\r\n")), 421, "{host}");
    }
    assert_eq!(ask("GET / HTTP/1.1\r\n"), 421);
    assert_eq!(ask(&format!("GET / HTTP/1.1\r\n{us}{us}")), 400);
    let own = format!("http://127.0.0.1:{port}");
    for (origin, status) in [
        (own.as_str(), 200),
        ("null", 403),
        ("https://evil.example", 403),
        (&own.replace("http:", "https:"), 403),
        (&format!("{own}/"), 403),
        (&own.replace("127.0.0.1", "localhost"), 403),
        ("", 403),
    ] {
        assert_eq!(ask(&format!("GET / HTTP/1.1\r\n{us}Origin: {origin}\r\n")), status, "{origin}");
    }

    // Without a key nothing under /api/ says anything, not even whether it is there.
    for path in ["/api/state", "/api/news", "/api/session?id=x", "/api/changes?id=x", "/api/nothing", "/api"] {
        assert_eq!(app.get(path).status, 401, "{path}");
    }
    for path in ["say", "resume", "stop", "answer", "undo"] {
        assert_eq!(app.post(&format!("/api/{path}"), json!({})).status, 401, "{path}");
    }
    app.key = "0".repeat(64);
    assert_eq!(app.get("/api/state").status, 401);
    // Asked by a foreign page beforehand, the answer has no word that would let it go on.
    let first = format!(
        "OPTIONS /api/say HTTP/1.1\r\n{us}Origin: https://evil.example\r\nAccess-Control-Request-Method: POST\r\n\r\n"
    );
    let got = raw(port, first.as_bytes());
    assert!(got.status == 403 && !got.head.to_lowercase().contains("access-control"), "{got:?}");

    // The ticket: only as JSON, only the right one, and once. What is refused for its form does not use it up.
    let body = json!({"ticket": app.ticket}).to_string();
    let length = body.len();
    for kind in ["", "Content-Type: text/plain\r\n", "Content-Type: application/x-www-form-urlencoded\r\n"] {
        let sent = format!("POST /api/enter HTTP/1.1\r\n{us}{kind}Content-Length: {length}\r\n\r\n{body}");
        assert_eq!(raw(port, sent.as_bytes()).status, 415, "{kind}");
    }
    app.key.clear();
    assert_eq!(app.post("/api/enter", json!({"ticket": "0".repeat(64)})).status, 401);
    assert_eq!(app.post("/api/enter", json!({"nothing": 1})).status, 400);
    let key = app.fine("/api/enter", json!({"ticket": app.ticket}))["key"].as_str().unwrap().to_string();
    let again = app.post("/api/enter", json!({"ticket": app.ticket}));
    assert!(again.status == 401 && again.json()["error"].as_str().unwrap().contains("Press Enter"), "{again:?}");
    assert!(key.len() == 64 && key != app.ticket);
    app.key = key;
    assert_eq!(app.get("/api/state").status, 200);
    let foreign = app.head("GET", "/api/state") + "Origin: https://evil.example\r\n\r\n";
    assert_eq!(raw(port, foreign.as_bytes()).status, 403, "a stolen key does not help a foreign page");
    for (method, path, status) in [
        ("GET", "/api/nothing", 404),
        ("GET", "/favicon.ico", 404),
        ("POST", "/", 405),
        ("DELETE", "/api/state", 405),
        ("GET", "/api/say", 405),
        ("HEAD", "/", 405),
    ] {
        assert_eq!(ask(&app.head(method, path)), status, "{method} {path}");
    }
    assert_eq!(app.get("/api/session").status, 400);
    assert_eq!(app.get("/api/session?id=r1-2").status, 404);
    assert_eq!(app.get("/api/session?id=project").status, 404, "the project's own log is not a session");
}

#[test]
fn a_request_that_is_odd_too_big_or_too_slow_is_refused_and_nobody_else_notices() {
    let app = App::open(Testbed::apart("app-odd").config(&[&scripted(""), ASK, HOME, TOOLS]));
    let say = app.head("POST", "/api/say") + "Content-Type: application/json\r\n";
    let fine = json!({"text": "x"}).to_string();
    let n = fine.len();
    for (more, status) in [
        (format!("Content-Length: {n}\r\nTransfer-Encoding: chunked\r\n\r\n{fine}"), 400),
        (format!("Transfer-Encoding: chunked\r\n\r\n{n:x}\r\n{fine}\r\n0\r\n\r\n"), 501),
        (format!("Content-Length: {n}\r\nContent-Length: {n}\r\n\r\n{fine}"), 400),
        (format!("Content-Length: {n}\r\nX: a\r\n b\r\n\r\n{fine}"), 400),
        (format!("Content-Length: {n}\nX: a\r\n\r\n{fine}"), 400),
        (format!("Content-Length: {n}\rX: a\r\n\r\n{fine}"), 400),
        (format!("Content-Length: {}\r\n\r\n{fine}", n - 1), 400),
        ("Content-Length: 3\r\n\r\n{\"a".into(), 400),
        ("Content-Length: 2\r\n\r\n[]".into(), 400),
        ("Content-Length: 1048577\r\n\r\n".into(), 413),
        (format!("X: {}\r\n\r\n", "x".repeat(17 * 1024)), 431),
        (format!("X: {}", "x".repeat(40 * 1024)), 431),
    ] {
        let got = raw(app.port, (say.clone() + &more).as_bytes());
        assert_eq!(got.status, status, "{}", more.get(..60).unwrap_or(&more));
        assert!(got.json()["error"].is_string());
    }
    for first in
        ["GET /../x HTTP/1.1", "GET /%2e%2e/x HTTP/1.1", "GET /x", "\u{16}\u{3}\u{1}", "GET / HTTP/1.1\nHost: x\n"]
    {
        assert_eq!(raw(app.port, format!("{first}\r\n\r\n").as_bytes()).status, 400, "{first:?}");
    }
    // Too much, and still sending while it is refused: the answer comes through.
    let much = format!("{say}Content-Length: 3000000\r\n\r\n{}", " ".repeat(3_000_000));
    let mut stream = TcpStream::connect(("127.0.0.1", app.port)).unwrap();
    let _ = stream.write_all(much.as_bytes());
    assert_eq!(whole(stream).status, 413);
    // At the limit it is only odd JSON.
    let most = format!("{say}Content-Length: 1048576\r\n\r\n{}", " ".repeat(1_048_576));
    assert_eq!(raw(app.port, most.as_bytes()).status, 400);

    // Half a head, half a body, and a letter now and then: ten seconds for all of it together.
    let slow: Vec<_> = [app.head("GET", "/api/state"), format!("{say}Content-Length: 100\r\n\r\n{{"), String::new()]
        .into_iter()
        .map(|start| {
            let port = app.port;
            thread::spawn(move || {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let began = Instant::now();
                stream.write_all(start.as_bytes()).unwrap();
                let mut drip = stream.try_clone().unwrap();
                let silent = start.is_empty();
                thread::spawn(move || {
                    while !silent && drip.write_all(b"x").is_ok() {
                        thread::sleep(Duration::from_millis(500))
                    }
                });
                let mut all = vec![];
                let _ = stream.read_to_end(&mut all);
                (String::from_utf8(all).unwrap(), began.elapsed())
            })
        })
        .collect();
    assert_eq!(app.get("/api/state").status, 200);
    for (n, slow) in slow.into_iter().enumerate() {
        let (said, took) = slow.join().unwrap();
        assert!((9..15).contains(&took.as_secs()), "{n}: {took:?}");
        match n {
            0 | 1 => assert!(said.starts_with("HTTP/1.1 408"), "{said}"),
            _ => assert_eq!(said, "", "nobody asked anything"),
        }
    }
}

#[test]
fn connections_that_say_nothing_keep_nobody_out() {
    let app = App::open(Testbed::apart("app-silent").config(&[&scripted("{ say = \"hi\" }"), ASK, HOME, TOOLS]));
    let news = app.news();
    let silent: Vec<_> = (0..200).map(|_| TcpStream::connect(("127.0.0.1", app.port)).unwrap()).collect();
    let began = Instant::now();
    for _ in 0..20 {
        assert_eq!(app.get("/api/state").status, 200);
    }
    assert!(began.elapsed() < Duration::from_secs(8), "they had to wait for the silent ones: {:?}", began.elapsed());
    let id = app.say(None, "go");
    assert_eq!(news.ends(&id)["state"], "done");
    drop(silent);
    // Those that listen keep their places, and there are only so many.
    let listeners: Vec<_> = (0..63).map(|_| app.news()).collect();
    let got = app.get("/api/state");
    assert!(got.status == 503 && got.json()["error"].as_str().unwrap().contains("too many"), "{got:?}");
    drop(listeners);
}

#[test]
fn of_many_who_come_with_one_ticket_at_the_same_moment_one_gets_in() {
    let app = App::closed(Testbed::apart("app-ticket").config(&[&scripted(""), ASK, HOME, TOOLS]), &[]);
    let start = std::sync::Barrier::new(24);
    let statuses: Vec<u16> = thread::scope(|s| {
        let one = || {
            start.wait();
            app.post("/api/enter", json!({"ticket": app.ticket})).status
        };
        let all: Vec<_> = (0..24).map(|_| s.spawn(one)).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(statuses.iter().filter(|s| **s == 200).count(), 1, "{statuses:?}");
    assert!(statuses.iter().all(|s| [200, 401].contains(s)), "{statuses:?}");
}

#[test]
fn callers_without_a_key_keep_nobody_out() {
    let app = App::open(Testbed::apart("app-strangers").config(&[&scripted("{ say = \"hi\" }"), ASK, HOME, TOOLS]));
    let news = app.news();
    // They ask for the page, which nobody needs a key for, and never take it.
    let ask = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", app.port);
    let one = |_| {
        let mut stream = TcpStream::connect(("127.0.0.1", app.port)).unwrap();
        stream.write_all(ask.as_bytes()).unwrap();
        stream
    };
    let deaf: Vec<_> = (0..80).map(one).collect();
    thread::sleep(Duration::from_millis(300));
    let began = Instant::now();
    for _ in 0..20 {
        assert_eq!(app.get("/api/state").status, 200);
    }
    assert!(began.elapsed() < Duration::from_secs(8), "it had to wait for the deaf ones: {:?}", began.elapsed());
    // Whoever has shown the key stays, however many come after it.
    let id = app.say(None, "go");
    assert_eq!(news.ends(&id)["state"], "done");
    drop(deaf);
}

// ---- sessions ------------------------------------------------------------------------------

#[test]
fn app_tests_keep_the_catalogue_offline() {
    let bed = Testbed::apart("app-offline");
    let command = bed.command(&["app", "--no-window"]);
    let offline = command.get_envs().find(|(name, _)| *name == "HAREWIRE_OFFLINE").and_then(|(_, v)| v);
    assert_eq!(offline, Some(std::ffi::OsStr::new("1")));
}

#[test]
fn a_session_from_the_first_word_to_the_end() {
    let head = "allow = [\"file.*\"]\nchecks = [\"findstr one a.txt\"]\nbudget = { steps = 7, minutes = 0.5 }";
    let steps = ["{ say = \"starting\" }".to_string(), write("a.txt", "one\\ntwo\\n"), "{ say = \"all done\" }".into()];
    let app = with_script("app-say", head, &steps);
    let news = app.news();
    let state = &news.all()[0]["state"];
    assert_eq!(state["sessions"], json!([]));
    assert_eq!((&state["person"], &state["fence"], &state["profile"]), (&json!(true), &json!(false), &json!("plain")));
    assert_eq!(state["budget"], json!({"steps": 7, "seconds": 30, "tokens": null, "usd": null}));
    assert_eq!((&state["checks"], &state["name"]), (&json!(["findstr one a.txt"]), &json!("p")));
    assert!(state["version"].is_string() && state["folder"].as_str().unwrap().ends_with("\\p"), "{state}");

    let got = app
        .fine("/api/say", json!({"session": null, "text": "make a.txt", "model": null, "effort": null, "check": true}));
    let id = got["session"].as_str().unwrap().to_string();
    // It is in the log when the answer comes.
    assert_eq!(app.log(&id)[0].kind, "run.created");
    let end = news.ends(&id);
    let fine = json!({"id": id, "number": 1, "title": "make a.txt", "state": "done", "checked": "passed", "usd": 0.0, "tokens": 0,
        "requests": 1, "effort": "", "copy": false, "applied": false, "here": true, "question": null, "model": null});
    for (k, v) in fine.as_object().unwrap() {
        assert_eq!(end[k], *v, "{k} in {end}");
    }
    assert_eq!(end["limits_used"]["steps"], 3);

    // What the page heard is what it gets when it asks, and what is in the log, but for what is only for a resume.
    let (heard, session) = (news.events(&id), app.session(&id));
    assert_eq!(json!(heard), session["events"]);
    assert_eq!((&session["head"], &session["question"], &session["live"]["text"]), (&end, &Value::Null, &json!("")));
    let log = app.log(&id);
    let kept: Vec<_> =
        log.iter().filter(|e| !["loop.saved", "told", "history"].contains(&&*e.kind)).map(|e| e.seq).collect();
    assert_eq!(seqs(&heard), kept);
    assert!(log.iter().any(|e| e.kind == "told") && !json!(heard).to_string().contains("You are Harewire"));
    assert!(log[0].data["task"]["instructions"].as_str().unwrap().contains("You are Harewire"));
    // The model hears that somebody is here.
    assert!(!log[0].data["task"]["instructions"].as_str().unwrap().contains("Nobody is here"));
    let changed = heard.iter().find(|e| e["kind"] == "files.changed").unwrap();
    let file = json!({"path": "a.txt", "how": "new", "plus": 2, "minus": 0, "lines": [["+", null, 1, "one"], ["+", null, 2, "two"]], "more": 0});
    assert_eq!(changed["data"]["files"], json!([file]));
    let heads: Vec<_> =
        news.all().into_iter().filter(|l| l["type"] == "head").map(|l| l["head"]["state"].clone()).collect();
    assert!(heads.len() > 3 && heads[..heads.len() - 1].iter().all(|s| s == "working"), "{heads:?}");

    // Another window, later.
    assert_eq!(app.state()["sessions"], json!([end]));
    // The checks run only if somebody wants them.
    let other = app.say(None, "again");
    assert_eq!(news.ends(&other)["checked"], "no");
    assert_eq!(news.ends(&other)["number"], 2);
}

#[test]
fn what_cannot_be_done_is_said_in_words() {
    let (app, _) = with_model("app-cannot", "allow = [\"file.*\"]", |_| answer("Hello.", &[]));
    let news = app.news();
    let not = |body: Value, status: u16, word: &str| {
        let got = app.post("/api/say", body.clone());
        assert!(got.status == status && got.json()["error"].as_str().unwrap().contains(word), "{body}: {got:?}");
    };
    not(json!({"text": "  "}), 400, "say something");
    not(json!({"text": "x", "session": "r1-1"}), 404, "no such session");
    not(json!({"text": "x", "session": "../x"}), 404, "no such session");
    not(json!({"text": "x", "model": "other"}), 422, "no model `other`");
    not(json!({"text": "x", "check": true}), 422, "no `checks`");
    let trouble = news.sees("trouble", |l| l["text"].as_str().unwrap().contains("no model"));
    assert_eq!(trouble["session"], Value::Null);
    assert_eq!(app.state()["sessions"], json!([]));
    for (path, body) in [
        ("resume", json!({"session": "r1-1"})),
        ("stop", json!({"session": "r1-1"})),
        ("undo", json!({"session": "r1-1"})),
    ] {
        assert_eq!(app.post(&format!("/api/{path}"), body).status, 404, "{path}");
    }
    let id = app.say(None, "hi");
    news.ends(&id);
    let got = app.post("/api/resume", json!({"session": id}));
    assert!(got.status == 422 && got.json()["error"].as_str().unwrap().contains("already done"), "{got:?}");
    // To stop what has just ended is no mistake.
    assert_eq!(app.post("/api/stop", json!({"session": id})).status, 200);

    // The config changes. Nobody agreed to that yet, and here nobody can be asked.
    let file = app.testbed.dir.join("harewire.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("allow = [\"file.*\"]", "allow = [\"file.*\", \"shell\"]")).unwrap();
    not(json!({"text": "x"}), 422, "start it again: it will ask there");
    not(json!({"text": "x", "session": id}), 422, "without asking: shell");
    assert_eq!(app.state()["sessions"][0]["id"], json!(id), "looking still works");
    // Something that needs no yes counts from the next request on.
    fs::write(&file, format!("budget = {{ steps = 3 }}\n{text}")).unwrap();
    app.say(Some(&id), "and now?");
    assert_eq!(app.state()["budget"]["steps"], 3);
}

#[test]
fn a_reload_cannot_switch_to_an_in_memory_log() {
    let app = with_script("app-memory-reload", "", &["{ say = \"hello\" }".into()]);
    let news = app.news();
    let id = app.say(None, "first");
    news.ends(&id);
    let file = app.testbed.dir.join("harewire.toml");
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, good.replace(HOME, "[store]\nuse = \"store.memory\"\n")).unwrap();
    let got = app.post("/api/say", json!({"text": "second"}));
    assert_eq!(got.status, 422, "{got:?}");
    assert_eq!(app.state()["sessions"][0]["id"], id);
    fs::write(file, good).unwrap();
    let next = app.say(None, "again");
    assert_eq!(news.ends(&next)["number"], 2);
}

#[test]
fn the_app_keeps_its_log_and_snapshots_until_restart() {
    let app = with_script("app-log", "", &[write("a.txt", "hello")]);
    let news = app.news();
    let id = app.say(None, "first");
    let q = news.question(&id);
    let file = app.testbed.dir.join("harewire.toml");
    let good = fs::read_to_string(&file).unwrap();
    for db in ["runs.db", "files.db"] {
        fs::write(&file, good.replace(db, "next.db")).unwrap();
        assert_eq!(app.state()["sessions"][0]["id"], id);
        assert_eq!(app.session(&id)["question"], q);
        let got = app.post("/api/say", json!({"text":"second"}));
        assert_eq!(got.status, 422, "{db}: {got:?}");
        assert!(got.body.contains("Start") && got.body.contains("harewire app"), "{got:?}");
    }
    app.fine("/api/answer", json!({"question": q["id"], "answer":"once"}));
    assert_eq!(news.ends(&id)["state"], "done");
    let changes = app.get(&format!("/api/changes?id={id}")).json();
    assert_eq!(changes["requests"][0]["files"][0]["lines"][0][3], "hello");
    for path in ["/api/resume", "/api/undo", "/api/say"] {
        let got = app.post(path, json!({"session":id, "text":"again"}));
        assert_eq!(got.status, 422, "{path}: {got:?}");
        assert!(got.body.contains("harewire app"), "{got:?}");
    }
    assert!(!app.testbed.dir.join(".harewire/next.db").exists());
    let same = good.replace("files.db\" }", "files.db\", max_file_mb = 2 }");
    fs::write(file, format!("budget = {{ steps = 4 }}\n{same}")).unwrap();
    assert_eq!(app.state()["budget"]["steps"], 4);
    app.fine("/api/undo", json!({"session":id}));
    assert!(!app.testbed.dir.join("a.txt").exists());
}

#[test]
fn the_app_keeps_the_command_line_default_effort_when_reloading() {
    let (url, seen) = brain(|_| answer("done", &[]));
    let model = on_model(LOOPS[0], &url, PRICE);
    let bed = Testbed::apart("app-default").config(&[&model, ASK, HOME, TOOLS]);
    let mut app = App::closed(bed, &["--effort", "default"]);
    app.key = app.fine("/api/enter", json!({"ticket": app.ticket}))["key"].as_str().unwrap().into();
    let news = app.news();
    let id = app.say(None, "hello");
    assert_eq!(news.ends(&id)["state"], "done");
    assert_eq!(seen.lock().unwrap()[0]["reasoning_effort"], Value::Null);
}

#[test]
fn a_conversation_goes_on_and_the_key_is_seen_nowhere() {
    let (app, seen) = with_model("app-talk", "", |body| {
        let said = body["messages"].to_string();
        answer(if said.contains("two") { "Second, not-a-real-key-4711." } else { "First." }, &[])
    });
    let news = app.news();
    let id = app.say(None, "one");
    let first = news.ends(&id);
    assert_eq!((&first["model"], first["usd"].as_f64().map(|usd| (usd * 1e5).round())), (&json!("m"), Some(84.0)));
    // At once, as a page does that has just seen the last event.
    assert_eq!(app.fine("/api/say", json!({"session": id, "text": "two", "effort": "low"}))["session"], json!(id));
    news.sees("head", |l| l["head"]["requests"] == 2 && l["head"]["state"] == "done");
    assert_eq!(app.session(&id)["head"]["effort"], "low");
    // The third one keeps what the second one had.
    app.say(Some(&id), "three");
    news.sees("head", |l| l["head"]["requests"] == 3 && l["head"]["state"] == "done");
    let bodies = seen.lock().unwrap().clone();
    let efforts: Vec<_> = bodies.iter().map(|b| b["reasoning_effort"].clone()).collect();
    assert_eq!(efforts, [Value::Null, json!("low"), json!("low")]);
    assert!(bodies[2]["messages"].to_string().contains("First."));

    let live: String = news.all().iter().filter(|l| l["type"] == "live").filter_map(|l| l["text"].as_str()).collect();
    assert!(live.starts_with("First.Second"), "{live}");
    // The core hides a key in each piece of a stream, and cannot see one that comes in two pieces. That is so on the terminal, too.
    let heard: Vec<_> = news.all().into_iter().filter(|l| l["type"] != "live").collect();
    let everything = json!([heard, app.state(), app.session(&id)]).to_string();
    assert!(everything.contains("[redacted]") && !everything.contains("4711"), "the key is in what a page gets");
    let state = app.state();
    assert_eq!((&state["model"], &state["models"][0]["name"]), (&json!("m"), &json!("m")));
}

#[test]
fn a_page_that_opens_a_session_in_the_middle_misses_nothing_and_doubles_nothing() {
    let url = slow_brain(|body| match turns(body) {
        n @ 0..12 => {
            let path = format!("f{n}.txt");
            answer(&"word ".repeat(40), &[("file_write", json!({"path": path, "content": "x\n"}))])
        }
        _ => answer("The end.", &[]),
    });
    let parts = ["allow = [\"file.*\"]", &on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS];
    let app = App::open(Testbed::apart("app-middle").config(&parts));
    let first = app.news();
    let id = app.say(None, "work");
    let mut pages = vec![];
    while pages.len() < 12 {
        let news = app.news();
        let session = app.session(&id);
        // The text so far is that of the answer after the last event it came with.
        let after = seqs(session["events"].as_array().unwrap()).last().copied().unwrap();
        assert!(session["live"]["after"].as_u64().unwrap() >= after);
        pages.push((news, session));
        thread::sleep(Duration::from_millis(50));
    }
    first.ends(&id);
    let whole = seqs(app.session(&id)["events"].as_array().unwrap());
    assert_eq!(seqs(&first.events(&id)), whole);
    let (mut midway, mut talking) = (0, 0);
    for (n, (news, session)) in pages.iter().enumerate() {
        news.ends(&id);
        let mut all = seqs(session["events"].as_array().unwrap());
        midway += (all.len() < whole.len()) as u32;
        let last = *all.last().unwrap();
        let heard = seqs(&news.events(&id));
        assert!(heard.windows(2).all(|w| w[0] < w[1]), "{n}: out of order or twice: {heard:?}");
        all.extend(heard.iter().filter(|seq| **seq > last));
        assert_eq!(all, whole, "{n}");
        // The answer that was coming: what the page got with the session, and the rest of the pieces.
        let upto = session["live"]["after"].as_u64().unwrap();
        let mut text = session["live"]["text"].as_str().unwrap().to_string();
        let pieces: Vec<_> = news
            .all()
            .into_iter()
            .filter(|l| l["type"] == "live" && l["after"] == upto && l["text"].is_string())
            .collect();
        for piece in pieces {
            let (at, more) = (piece["at"].as_u64().unwrap() as usize, piece["text"].as_str().unwrap());
            assert!(at <= text.len(), "{n}: a piece is missing");
            if at == text.len() {
                text += more;
            }
        }
        let next = app.log(&id).into_iter().find(|e| e.seq > upto && e.kind == "said");
        if let Some(said) = next.filter(|_| !text.is_empty()) {
            assert_eq!(said.data["text"], text, "{n}");
            talking += 1;
        }
    }
    assert!(talking > 3, "hardly any page came while the model talked: {talking}");
    assert!(midway > 5, "the work was over too soon to test anything: {midway}");
}

// ---- questions -----------------------------------------------------------------------------

#[test]
fn every_answer_does_what_it_says() {
    let two = [shell("echo x>> a.txt"), shell("echo x>> a.txt"), "{ say = \"end\" }".to_string()];
    for (answer, asked, lines, logged) in
        [("once", 2, 1, "once"), ("session", 1, 2, "run"), ("project", 1, 2, "project"), ("no", 2, 0, "no")]
    {
        let app = with_script("app-answer", "", &two);
        let news = app.news();
        let id = app.say(None, "go");
        let q = news.question(&id);
        assert_eq!(
            (&q["kind"], &q["tool"], &q["title"], &q["path"]),
            (&json!("call"), &json!("shell"), &json!("shell"), &Value::Null)
        );
        assert_eq!((&q["command"], &q["args"], &q["file"]), (&json!("echo x>> a.txt"), &json!([]), &Value::Null));
        assert_eq!((&q["why"], &q["covers"], &q["wider"]), (&json!(""), &json!("exactly this command"), &json!("")));
        assert_eq!((&q["needs"], &q["opens"]), (&Value::Null, &json!([])));
        let waiting = news.sees("head", |l| l["head"]["state"] == "waiting")["head"].clone();
        assert_eq!(waiting["question"], q["id"]);
        // A page that opens now gets the same question.
        assert_eq!(app.session(&id)["question"], q);
        assert!(!app.testbed.dir.join("a.txt").exists());

        for wrong in ["wider", "yes", "run", "", "ONCE"] {
            let got = app.post("/api/answer", json!({"question": q["id"], "answer": wrong}));
            assert_eq!(got.status, 400, "{wrong}: {got:?}");
        }
        assert_eq!(app.post("/api/answer", json!({"question": q["id"], "answer": "once", "instead": "x"})).status, 400);
        assert_eq!(app.post("/api/answer", json!({"question": "nothing", "answer": "once"})).status, 409);
        let instead = if answer == "no" { json!("use b.txt") } else { Value::Null };
        app.fine("/api/answer", json!({"question": q["id"], "answer": answer, "instead": instead}));
        news.sees("answered", |l| l["question"] == q["id"] && l["session"] == json!(id));
        assert_eq!(app.post("/api/answer", json!({"question": q["id"], "answer": "once"})).status, 409);
        if asked == 2 {
            let second = news.sees("question", |l| l["question"]["id"] != q["id"])["question"].clone();
            app.fine("/api/answer", json!({"question": second["id"], "answer": "no"}));
        }
        assert_eq!(news.ends(&id)["question"], Value::Null);
        let text = fs::read_to_string(app.testbed.dir.join("a.txt")).unwrap_or_default();
        assert_eq!(text.lines().count(), lines, "{answer}");
        let log = app.log(&id);
        let approval = log.iter().find(|e| e.kind == "approval").unwrap();
        assert_eq!(approval.data["answer"], logged, "{answer}");
        assert_eq!(news.all().iter().filter(|l| l["type"] == "question").count(), asked, "{answer}");
        let denied = log.iter().find(|e| e.kind == "tool.denied").map(|e| e.data["output"].to_string());
        assert_eq!(denied.is_some_and(|d| d.contains("use b.txt")), answer == "no");
        // Kept outside the folder too, as on the terminal: then the next start does not ask about it.
        let trusted = fs::read_to_string(app.testbed.home().join("trusted.json")).unwrap();
        assert_eq!(trusted.contains("shell = echo x>> a.txt"), answer == "project", "{answer}");
        if answer == "project" {
            let next = app.say(None, "once more");
            assert_eq!(
                news.ends(&next)["state"],
                "done",
                "it holds for the next session, and nobody has to agree to it again"
            );
            assert_eq!(news.all().iter().filter(|l| l["type"] == "question").count(), 1);
        }
    }
}

#[test]
fn a_question_about_the_fence_says_what_it_opens() {
    let wants = |command: &str, needs: &str| {
        format!("{{ tool = \"shell\", args = {{ command = \"{command}\", needs = \"{needs}\" }} }}")
    };
    let steps = [wants("echo 1> 1.txt", "everything"), shell("echo 2> 2.txt"), shell("echo 3> 3.txt")];
    let app = with_script("app-fence", "fence = true", &steps);
    let news = app.news();
    assert_eq!(app.state()["fence"], true);
    let id = app.say(None, "go");
    let q = news.question(&id);
    assert_eq!((&q["needs"], &q["covers"], &q["wider"]), (&json!("everything"), &json!(""), &json!("")));
    assert!(q["opens"][0].as_str().unwrap().contains("OUT OF THE FENCE") && q["args"] == json!([]), "{q}");
    // Out there nothing can be remembered.
    for wrong in ["session", "project", "wider"] {
        assert_eq!(app.post("/api/answer", json!({"question": q["id"], "answer": wrong})).status, 400, "{wrong}");
    }
    assert_eq!(app.session(&id)["head"]["state"], "waiting", "a wrong answer is no answer");
    app.fine("/api/answer", json!({"question": q["id"], "answer": "once"}));
    let q = news.sees("question", |l| l["question"]["needs"] == "")["question"].clone();
    assert!(q["wider"].as_str().unwrap().contains("in the fence") && q["opens"] == json!([]), "{q}");
    app.fine("/api/answer", json!({"question": q["id"], "answer": "wider"}));
    assert_eq!(news.ends(&id)["state"], "done");
    for file in ["1.txt", "2.txt", "3.txt"] {
        assert!(app.testbed.dir.join(file).exists(), "{file}");
    }
    assert!(fs::read_to_string(app.testbed.home().join("trusted.json")).unwrap().contains("shell in the fence"));
}

#[test]
fn a_question_shows_the_whole_change_and_nothing_hidden() {
    let edit = "{ tool = \"file.edit\", args = { path = \"a.txt\", old = \"two\", new = \"2\\u202e\" } }";
    let read = "{ tool = \"file.read\", args = { path = \"a.txt\" } }".to_string();
    let testbed = Testbed::apart("app-change");
    fs::write(testbed.dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let edits = "[[tool]]\nuse = \"file.edit\"\n";
    let steps = [read, edit.to_string(), write("photo.jpg", "x")].join(", ");
    fs::write(testbed.dir.join("photo.jpg"), b"\xff\xd8\xff\xe0\0\x10JFIF").unwrap();
    let app = App::open(testbed.config(&["allow = [\"file.read\"]", &scripted(&steps), ASK, HOME, TOOLS, edits]));
    let news = app.news();
    let id = app.say(None, "go");
    let q = news.question(&id);
    let lines = json!([[" ", 1, 1, "one"], ["-", 2, null, "two"], ["+", null, 2, "2\\u{202e}"], [" ", 3, 3, "three"]]);
    assert_eq!((&q["file"]["lines"], &q["file"]["how"], &q["path"]), (&lines, &json!("changed"), &json!("a.txt")));
    assert_eq!((&q["title"], &q["args"]), (&json!("file.edit a.txt"), &json!([])));
    assert!(q["covers"].as_str().unwrap().contains("any change to files"));
    app.fine("/api/answer", json!({"question": q["id"], "answer": "once"}));
    let end = news.ends(&id);
    assert_eq!(end["state"], "done");
    // A picture that nobody has read is refused before anybody is asked, or shown as what it is.
    assert!(fs::read(app.testbed.dir.join("photo.jpg")).unwrap().starts_with(b"\xff\xd8"));
}

#[test]
fn a_file_approval_covers_only_the_preview_even_when_it_was_cut() {
    for long in [false, true] {
        let read = || answer("", &[read("stock.txt")]);
        let edit = || {
            let args = json!({"path":"stock.txt", "old":"sold", "new":"shipped", "all":true});
            answer("", &[("file_edit", args)])
        };
        let (url, seen) = fake_provider(vec![read(), edit(), read(), edit(), answer("done", &[])]);
        let model = on_model(LOOPS[0], &url, "");
        let edits = "[[tool]]\nuse = \"file.edit\"\n";
        let testbed = Testbed::apart("app-edit").config(&["allow = [\"file.read\"]", &model, ASK, HOME, TOOLS, edits]);
        let path = testbed.dir.join("stock.txt");
        let before = "A sold\n".repeat(if long { 1100 } else { 1 });
        fs::write(&path, &before).unwrap();
        let app = App::open(testbed);
        let news = app.news();
        let id = app.say(None, "ship it");
        let first = news.question(&id);
        assert_eq!(first["file"]["more"].as_u64().unwrap() > 0, long);
        let changed = if long { format!("{}B sold\n", &before[7..]) } else { before + "B sold\n" };
        fs::write(&path, &changed).unwrap();
        app.fine("/api/answer", json!({"question":first["id"], "answer":"once"}));
        let next = news.sees("question", |l| l["question"]["id"] != first["id"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), changed);
        let sent = sent(&seen, 2);
        let result = sent["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(result["role"], "tool");
        let text = result["content"].as_str().unwrap().to_lowercase();
        assert!(text.contains("changed") && text.contains("read") && text.contains("again"), "{text}");
        app.fine("/api/answer", json!({"question":next["question"]["id"], "answer":"once"}));
        assert_eq!(news.ends(&id)["state"], "done");
        assert_eq!(fs::read_to_string(path).unwrap(), changed.replace("sold", "shipped"));
        assert_eq!(news.all().iter().filter(|l| l["type"] == "question").count(), 2);
    }
}

#[test]
fn a_file_approval_checks_both_the_file_and_its_bytes() {
    let read = "{ tool = \"file.read\", args = { path = \"a.txt\" } }".to_string();
    let app = with_script("app-replace", "allow = [\"file.read\"]", &[read, write("a.txt", "new")]);
    let path = app.testbed.dir.join("a.txt");
    let news = app.news();
    for change in ["empty", "replace", "unchanged"] {
        fs::write(&path, "old").unwrap();
        let id = app.say(None, change);
        let q = news.question(&id);
        assert_eq!(q["file"]["lines"][0][3], "old");
        let expected = match change {
            "empty" => {
                fs::write(&path, "").unwrap();
                ""
            }
            "replace" => {
                fs::rename(&path, path.with_extension("bak")).unwrap();
                fs::write(&path, "old").unwrap();
                "old"
            }
            _ => "new",
        };
        app.fine("/api/answer", json!({"question":q["id"], "answer":"once"}));
        assert_eq!(news.ends(&id)["state"], "done");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected, "{change}");
        let log = app.log(&id);
        let wrote = log.iter().find(|e| e.kind == "tool.outcome" && e.data["tool"] == "file.write").unwrap();
        assert_eq!(wrote.data["is_error"], change != "unchanged");
    }
}

#[test]
fn a_file_approval_is_checked_after_waiting_for_the_workspace() {
    let (app, _) = with_model("app-after-lock", "allow = [\"shell\"]", |body| {
        let last = body["messages"].as_array().unwrap().last().unwrap();
        if last["role"] != "user" {
            answer("done", &[])
        } else if last["content"].to_string().contains("holder") {
            answer("", &[("shell", json!({"command":"python wait.py"}))])
        } else {
            answer("", &[("file_write", json!({"path":"new.txt","content":"mine"}))])
        }
    });
    let dir = &app.testbed.dir;
    fs::write(
        dir.join("wait.py"),
        "from pathlib import Path\nimport time\nPath('.harewire/ready').touch()\n\
         for _ in range(3000):\n    if Path('.harewire/go').exists(): break\n    time.sleep(.01)\n\
         Path('new.txt').touch()\n",
    )
    .unwrap();
    let news = app.news();
    let id = app.say(None, "write it");
    let q = news.question(&id);
    assert_eq!(q["file"]["how"], "new");
    let holder = app.say(None, "holder");
    wait_for("the other session to have the lock", || dir.join(".harewire/ready").exists().then_some(()));
    app.fine("/api/answer", json!({"question":q["id"], "answer":"once"}));
    news.sees("event", |l| {
        l["session"] == id && l["event"]["data"]["text"].to_string().contains("Waiting for another")
    });
    assert!(!dir.join("new.txt").exists());
    fs::write(dir.join(".harewire/go"), "").unwrap();
    assert_eq!(news.ends(&holder)["state"], "done");
    assert_eq!(news.ends(&id)["state"], "done");
    assert!(fs::read(dir.join("new.txt")).unwrap().is_empty());
    let log = app.log(&id);
    let reply = log.iter().find(|e| e.kind == "tool.outcome").unwrap();
    assert_eq!(reply.data["is_error"], true);
    assert!(reply.data["output"].to_string().contains("changed"));
}

#[test]
fn two_windows_and_one_answer() {
    let app = with_script("app-two", "", &[shell("echo x>> a.txt")]);
    let (one, two) = (app.news(), app.news());
    let id = app.say(None, "go");
    let q = one.question(&id);
    assert_eq!(two.question(&id), q);
    let statuses: Vec<u16> = thread::scope(|s| {
        let all: Vec<_> = (0..8)
            .map(|n| {
                let (app, q) = (&app, &q);
                let answer = if n % 2 == 0 { "once" } else { "no" };
                s.spawn(move || app.post("/api/answer", json!({"question": q["id"], "answer": answer})).status)
            })
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(statuses.iter().filter(|s| **s == 200).count(), 1, "{statuses:?}");
    assert!(statuses.iter().all(|s| [200, 409].contains(s)), "{statuses:?}");
    for news in [&one, &two] {
        news.sees("answered", |l| l["question"] == q["id"]);
        news.ends(&id);
        assert_eq!(news.all().iter().filter(|l| l["type"] == "answered").count(), 1);
    }
    let first = statuses.iter().position(|s| *s == 200).unwrap();
    assert_eq!(app.testbed.dir.join("a.txt").exists(), first % 2 == 0);
}

#[test]
fn a_question_stays_until_the_time_is_up_and_then_nobody_was_there() {
    let steps = [shell("echo x> a.txt"), "{ say = \"went on\" }".to_string()];
    let app = with_script("app-time", "budget = { minutes = 0.05 }", &steps);
    let news = app.news();
    let id = app.say(None, "go");
    let q = news.question(&id);
    news.sees("answered", |l| l["question"] == q["id"]);
    // The waiting does not count, so there is still time to go on without it.
    assert_eq!(news.ends(&id)["state"], "done");
    let log = app.log(&id);
    let denied = log.iter().find(|e| e.kind == "tool.denied").unwrap();
    assert_eq!(denied.data["by"], "nobody");
    assert!(!app.testbed.dir.join("a.txt").exists());
}

#[test]
fn tools_that_changed_are_shown_and_agreed_to_or_left_out() {
    for answer_with in ["yes", "no"] {
        let (url, seen) = brain(|body| match turns(body) {
            0 => answer("", &[("srv__swap", json!({}))]),
            _ => answer("Done.", &[]),
        });
        let script = fixture("hostile.mjs");
        let server =
            format!("[mcp.srv]\ncommand = [\"node\", \"{script}\", \"srv.log\", \"schema\"]\ntimeout_seconds = 5\n");
        let parts = ["allow = [\"srv/*\"]", &on_model(LOOPS[0], &url, PRICE), ASK, HOME, TOOLS, &server];
        let app = App::open(Testbed::apart("app-tools").config(&parts));
        let news = app.news();
        let id = app.say(None, "go");
        let q = news.question(&id);
        assert_eq!((&q["kind"], &q["plugin"]), (&json!("tools"), &json!("srv")));
        assert!(json!([q["changed"], q["new"]]).to_string().contains("SCHEMA-INJECTION"), "{q}");
        for wrong in ["once", "session", "project"] {
            assert_eq!(app.post("/api/answer", json!({"question": q["id"], "answer": wrong})).status, 400);
        }
        app.fine("/api/answer", json!({"question": q["id"], "answer": answer_with}));
        news.ends(&id);
        let reads = seen.lock().unwrap().last().unwrap()["tools"].to_string().contains("SCHEMA-INJECTION");
        assert_eq!(reads, answer_with == "yes");
    }
}

/// How many handles there are on this PC for what `handle` stands for.
fn holders(handle: &impl AsRawHandle) -> u32 {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryObject(handle: *mut std::ffi::c_void, class: i32, out: *mut u32, size: u32, got: *mut u32) -> i32;
    }
    let mut basic = [0u32; 14]; // attributes, access, handles, pointers, ...
    let status = unsafe { NtQueryObject(handle.as_raw_handle(), 0, basic.as_mut_ptr(), 56, std::ptr::null_mut()) };
    assert_eq!(status, 0);
    basic[2]
}

#[test]
fn an_open_pipe_for_a_keyboard_holds_up_nothing_and_no_command_gets_it() {
    let app = with_script("app-pipe", "", &[shell("ping -n 4 127.0.0.1"), "{ say = \"end\" }".into()]);
    let began = Instant::now();
    assert_eq!(app.state()["sessions"], json!([]));
    let news = app.news();
    let id = app.say(None, "go");
    let q = news.question(&id);
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    assert_eq!(holders(&app.stdin), 2, "ours and that of the app");
    app.fine("/api/answer", json!({"question": q["id"], "answer": "once"}));
    let tree = tree_with(app.child.id(), "ping.exe");
    assert_eq!(holders(&app.stdin), 2, "a command has the app's stdin, too");
    assert_eq!(news.ends(&id)["state"], "done");
    assert_all_gone(&tree);
    let said = fs::read_to_string(app.testbed.dir.join("app.err")).unwrap();
    assert!(said.contains("Enter does nothing here"), "{said}");
}

// ---- stopping ------------------------------------------------------------------------------

#[test]
fn stop_ends_an_open_question_and_a_model_that_is_talking() {
    let (app, _) = with_model("app-stop", "", |body| {
        let said = body["messages"].to_string();
        if said.contains("ask me") {
            return answer("", &[("shell", json!({"command": "echo x> a.txt"}))]);
        }
        if said.contains("go on") || turns(body) > 0 {
            return answer("Finished after all.", &[]);
        }
        // Thinking, and the first seven letters. Then nothing more.
        let (status, kind, body) = answer("Once upon a time there was a hare", &[]);
        let at = body.match_indices("\n\n").nth(1).unwrap().0 + 2;
        (status, kind, format!("{}{{HANG}}{}", &body[..at], &body[at..]))
    });
    let news = app.news();
    let asking = app.say(None, "ask me");
    let q = news.question(&asking);
    let began = Instant::now();
    app.fine("/api/stop", json!({"session": asking}));
    news.sees("answered", |l| l["question"] == q["id"]);
    assert_eq!(news.ends(&asking)["state"], "stopped");
    assert_eq!(app.post("/api/answer", json!({"question": q["id"], "answer": "once"})).status, 409);
    assert!(!app.testbed.dir.join("a.txt").exists());

    let talking = app.say(None, "tell me a story");
    news.sees("live", |l| l["session"] == json!(talking) && l["text"].is_string());
    let live = app.session(&talking)["live"].clone();
    assert!(
        live["text"].as_str().unwrap().starts_with("Once") && live["thinking"].as_str().unwrap().contains("hm"),
        "{live}"
    );
    // One message at a time.
    let got = app.post("/api/say", json!({"session": talking, "text": "hurry"}));
    assert!(got.status == 409 && got.json()["error"].as_str().unwrap().contains("at work"), "{got:?}");
    assert_eq!(app.post("/api/resume", json!({"session": talking})).status, 409);
    assert_eq!(app.post("/api/undo", json!({"session": talking})).status, 409);
    app.fine("/api/stop", json!({"session": talking}));
    assert_eq!(news.ends(&talking)["state"], "stopped");
    assert!(began.elapsed() < Duration::from_secs(20), "{:?}", began.elapsed());
    for id in [&asking, &talking] {
        assert_eq!(app.log(id).last().unwrap().data["status"], "cancelled");
    }

    // And one that was stopped can go on.
    app.say(Some(&talking), "go on");
    news.sees("head", |l| l["head"]["id"] == json!(talking) && l["head"]["state"] == "done");
}

#[test]
fn a_session_that_failed_can_be_resumed() {
    let (app, seen) = with_model("app-resume", "", |body| {
        static TRIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let _ = body;
        match TRIES.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => (400, "application/json", "{\"error\": {\"message\": \"no\"}}".into()),
            _ => answer("Here I am.", &[]),
        }
    });
    let news = app.news();
    let id = app.say(None, "hello");
    assert_eq!(news.ends(&id)["state"], "failed");
    assert_eq!(app.fine("/api/resume", json!({"session": id}))["session"], json!(id));
    let end = news.sees("head", |l| l["head"]["state"] == "done")["head"].clone();
    assert_eq!(end["requests"], 1);
    let told = seen.lock().unwrap().last().unwrap()["messages"][0].to_string();
    assert!(!told.contains("Nobody is here"), "{told}");
}

#[test]
fn two_sessions_work_at_once() {
    let app = with_script("app-both", "", &[write("a.txt", "x"), "{ say = \"end\" }".into()]);
    let news = app.news();
    let (one, two) = (app.say(None, "first"), app.say(None, "second"));
    assert_ne!(one, two);
    let (q1, q2) = (news.question(&one), news.question(&two));
    let states = app.state()["sessions"].clone();
    assert_eq!(states.as_array().unwrap().iter().filter(|h| h["state"] == "waiting").count(), 2, "{states}");
    // The later one first, and each answer goes to its own question.
    app.fine("/api/answer", json!({"question": q2["id"], "answer": "no", "instead": "leave it"}));
    assert_eq!(news.ends(&two)["state"], "done");
    assert!(!app.testbed.dir.join("a.txt").exists());
    assert_eq!(app.session(&one)["head"]["state"], "waiting");
    app.fine("/api/answer", json!({"question": q1["id"], "answer": "once"}));
    assert_eq!(news.ends(&one)["state"], "done");
    assert!(app.testbed.dir.join("a.txt").exists());
    let heads = app.state()["sessions"].clone();
    let numbers: Vec<_> = heads.as_array().unwrap().iter().map(|h| (h["id"].clone(), h["number"].clone())).collect();
    assert_eq!(numbers.len(), 2);
    assert!(numbers.contains(&(json!(one), json!(1))) && numbers.contains(&(json!(two), json!(2))), "{numbers:?}");
}

#[test]
fn undo_checks_the_request_again_after_another_program_worked_on_the_session() {
    for crash in [false, true] {
        let first = answer("", &[("file_write", json!({"path":"first.txt","content":"one"}))]);
        let next = if crash {
            answer("", &[("shell", json!({"command":"echo two>second.txt & ping -n 30 127.0.0.1 >nul"}))])
        } else {
            answer("", &[("file_write", json!({"path":"second.txt","content":"two"}))])
        };
        let (url, _) = fake_provider(vec![first, answer("done", &[]), next, answer("done", &[])]);
        let model = on_model(LOOPS[0], &url, "");
        let allow = "allow = [\"file.*\", \"shell\"]";
        let app = App::open(Testbed::apart("app-stale-undo").config(&[allow, &model, ASK, HOME, TOOLS]));
        let news = app.news();
        let id = app.say(None, "first");
        news.ends(&id);
        let latest = || app.get(&format!("/api/changes?id={id}")).json()["requests"][0]["request"].clone();
        let agreed = latest();
        assert_eq!(agreed, 1);
        let second = app.testbed.dir.join("second.txt");
        let mut other = app.testbed.command(&["chat", &id, "second"]).spawn().unwrap();
        if crash {
            wait_for("the unfinished call", || fs::read(&second).ok().filter(|s| !s.is_empty()));
            other.kill().unwrap();
        }
        let done = other.wait_with_output().unwrap();
        assert_eq!(done.status.success(), !crash, "{done:?}");
        let before = fs::read(&second).unwrap();
        let got = app.post("/api/undo", json!({"session":id, "request":agreed, "unsure":true}));
        assert_eq!(got.status, 409, "{crash}: {got:?}");
        assert!(got.body.contains("newer"), "{got:?}");
        assert_eq!(fs::read(&second).unwrap(), before);
        assert!(!app.log(&id).iter().any(|e| e.kind.starts_with("undo.")));
        let current = latest();
        assert_ne!(current, agreed);
        app.fine("/api/undo", json!({"session":id, "request":current, "unsure":true}));
        assert!(!second.exists());
        assert_eq!(fs::read(app.testbed.dir.join("first.txt")).unwrap(), b"one");
    }
}

#[test]
fn undo_takes_the_last_changes_back_and_every_page_hears_of_it() {
    let (app, _) = with_model("app-undo", "allow = [\"file.*\"]", |body| {
        match body["messages"].as_array().unwrap().last().unwrap() {
            m if m["role"] == "user" => {
                let name = if m["content"].to_string().contains("first") { "one.txt" } else { "two.txt" };
                answer("", &[("file_write", json!({"path": name, "content": "x\n"}))])
            }
            _ => answer("Written.", &[]),
        }
    });
    let news = app.news();
    let id = app.say(None, "first");
    news.ends(&id);
    app.say(Some(&id), "then");
    news.sees("head", |l| l["head"]["requests"] == 2 && l["head"]["state"] == "done");
    let changes = |id: &str| app.get(&format!("/api/changes?id={id}")).json()["requests"].clone();
    let before = changes(&id);
    let short = |c: &Value| {
        let one = |r: &Value| json!([r["asked"], r["files"][0]["path"], r["undone"], r["can"]]);
        c.as_array().unwrap().iter().map(one).collect::<Vec<_>>()
    };
    assert_eq!(short(&before), [json!(["then", "two.txt", false, true]), json!(["first", "one.txt", false, false])]);
    assert_eq!((&before[0]["unsure"], &before[1]["request"]), (&json!([]), &json!(1)));

    let text = app.fine("/api/undo", json!({"session": id, "unsure": false}))["text"].as_str().unwrap().to_string();
    assert!(text.contains("two.txt (removed)"), "{text}");
    assert!(!app.testbed.dir.join("two.txt").exists() && app.testbed.dir.join("one.txt").exists());
    news.sees("event", |l| l["event"]["kind"] == "undo.finished");
    assert_eq!(
        short(&changes(&id)),
        [json!(["then", "two.txt", true, false]), json!(["first", "one.txt", false, true])]
    );
    let (heard, whole) = (seqs(&news.events(&id)), seqs(app.session(&id)["events"].as_array().unwrap()));
    assert_eq!(heard, whole);
    let last = news.all().into_iter().rfind(|l| l["type"] == "head").unwrap();
    assert_eq!(last["head"], app.session(&id)["head"]);

    app.fine("/api/undo", json!({"session": id}));
    let got = app.post("/api/undo", json!({"session": id}));
    assert!(got.status == 409 && got.json()["error"].as_str().unwrap().contains("no file changes"), "{got:?}");
    assert!(!app.testbed.dir.join("one.txt").exists());
}

// ---- others --------------------------------------------------------------------------------

#[test]
fn later_events_can_have_the_same_millisecond_as_the_hello() {
    let app = with_script("app-same-time", "", &[]);
    let project = harewire::project::Project::load(&app.testbed.dir.join("harewire.toml")).unwrap();
    let mut store = harewire::history::store(&project).unwrap();
    let id = harewire_core::run::new_id();
    let ts = harewire_core::run::now_ms();
    let mut add = |kind: &str, data| store.append(&id, ts, kind, &data).unwrap();
    add("run.created", json!({"task":{"goal":"quick"}}));
    add("run.started", json!({}));
    add("run.finished", json!({"status":"failed"}));
    let news = app.news();
    assert_eq!(news.ends(&id)["state"], "failed");
    let start = add("run.started", json!({}));
    let end = add("run.finished", json!({"status":"done"}));
    news.sees("head", |l| l["head"]["state"] == "done");
    assert_eq!(seqs(&news.events(&id)), [start, end]);
}

#[test]
fn a_terminal_session_that_starts_and_ends_between_polls_is_news() {
    let app = with_script("app-between", "", &["{ say = \"hello\" }".into()]);
    let news = app.news();
    let done = app.testbed.call(&["work in terminal"]);
    assert_eq!(done.code, 0, "{}", done.err);
    let head = news.sees("head", |l| l["head"]["state"] == "done");
    let id = head["head"]["id"].as_str().unwrap();
    let expected = seqs(app.session(id)["events"].as_array().unwrap());
    assert!(!expected.is_empty());
    assert_eq!(seqs(&news.events(id)), expected);
}

#[test]
fn a_session_of_another_program_can_be_watched_and_nothing_else() {
    let head = "allow = [\"shell\", \"file.*\"]";
    let steps = [write("a.txt", "x"), shell("ping -n 7 127.0.0.1"), write("b.txt", "x"), "{ say = \"end\" }".into()];
    let app = with_script("app-other", head, &steps);
    let news = app.news();
    let mut other = app.testbed.command(&["do it elsewhere"]).spawn().unwrap();
    let head = news.sees("head", |l| l["head"]["state"] == "working")["head"].clone();
    assert_eq!((&head["here"], &head["title"]), (&json!(false), &json!("do it elsewhere")));
    let id = head["id"].as_str().unwrap();
    let opened = app.session(id);
    for (path, body) in [
        ("say", json!({"session": id, "text": "x"})),
        ("resume", json!({"session": id})),
        ("stop", json!({"session": id})),
        ("undo", json!({"session": id})),
    ] {
        let got = app.post(&format!("/api/{path}"), body);
        assert!(
            got.status == 409 && got.json()["error"].as_str().unwrap().contains("another program"),
            "{path}: {got:?}"
        );
    }
    assert_eq!(opened["head"]["here"], false);
    assert!(
        app.get(&format!("/api/changes?id={id}")).json()["requests"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["can"] == false)
    );
    let end = news.sees("head", |l| l["head"]["state"] == "done")["head"].clone();
    assert!(other.wait().unwrap().success());
    assert_eq!((&end["here"], &end["id"]), (&json!(true), &json!(id)));
    // Watched from the middle to the end.
    let mut all = seqs(opened["events"].as_array().unwrap());
    let last = *all.last().unwrap();
    let heard = seqs(&news.events(id));
    all.extend(heard.iter().filter(|seq| **seq > last));
    assert_eq!(all, seqs(app.session(id)["events"].as_array().unwrap()));
    assert!(news.events(id).iter().any(|e| e["kind"] == "run.finished"));
    // Tries of comparisons are left out of the list, and what another program does to one of ours is no riddle either.
    assert_eq!(app.state()["sessions"].as_array().unwrap().len(), 1);
}

#[test]
fn a_page_that_does_not_read_is_cut_off_and_holds_up_nobody() {
    // About 6 MB of events: a hundred texts of the size that is not cut.
    let long = "x".repeat(59_000);
    let (app, _) = with_model("app-deaf", "allow = [\"file.*\"]", move |body| match turns(body) {
        0..25 => {
            let one = |n: usize| ("file_write", json!({"path": format!("f{n}.txt"), "content": long}));
            answer("", &[one(0), one(1), one(2), one(3)])
        }
        _ => answer("The end.", &[]),
    });
    let news = app.news();
    let mut deaf = TcpStream::connect(("127.0.0.1", app.port)).unwrap();
    deaf.write_all((app.head("GET", "/api/news") + "\r\n").as_bytes()).unwrap();
    let id = app.say(None, "work");
    let end = news.ends(&id);
    assert_eq!(end["state"], "done", "{end}");
    let sent: usize = news.all().iter().map(|l| l.to_string().len()).sum();
    assert!(sent > 5 << 20, "not enough to be behind: {sent}");
    assert_eq!(
        seqs(&news.events(&id)),
        seqs(app.session(&id)["events"].as_array().unwrap()),
        "the other page heard it all"
    );
    // The deaf one gets what was under way and then the end, long before all of it.
    deaf.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (mut got, mut part) = (0, vec![0; 1 << 16]);
    while let Ok(n @ 1..) = deaf.read(&mut part) {
        got += n;
    }
    assert!(got < sent, "{got} of {sent}: it was never cut off");
    let _ = deaf.shutdown(Shutdown::Both);
    assert_eq!(app.state()["sessions"][0]["id"], json!(id));
}

#[test]
fn ctrl_c_stops_everything_writes_it_down_and_ends() {
    let (app, _) = with_model("app-end", "allow = [\"shell: ping *\"]", |body| {
        match body["messages"].to_string().contains("ask me") {
            true => answer("", &[("shell", json!({"command": "echo x> a.txt"}))]),
            false => answer("", &[("shell", json!({"command": "ping -n 60 127.0.0.1"}))]),
        }
    });
    let mut app = app;
    let news = app.news();
    let (asking, running) = (app.say(None, "ask me"), app.say(None, "wait a minute"));
    news.question(&asking);
    let tree = tree_with(app.child.id(), "ping.exe");
    let began = Instant::now();
    assert_ne!(unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, app.child.id()) }, 0, "no console to send it in");
    let status = app.child.wait().unwrap();
    assert!(status.success() && began.elapsed() < Duration::from_secs(10), "{status} after {:?}", began.elapsed());
    assert_all_gone(&tree);
    news.sees("over", |_| true);
    for id in [&asking, &running] {
        let last = app.log(id).pop().unwrap();
        assert_eq!((last.kind.as_str(), &last.data["status"]), ("run.finished", &json!("cancelled")), "{id}");
    }
}

#[test]
fn the_terminal_gives_new_addresses_and_ends_with_ctrl_c() {
    let testbed = Testbed::apart("app-keys").config(&[&scripted("{ say = \"hi\" }"), ASK, HOME, TOOLS]);
    let mut c = Console::open(&testbed, &["app", "--no-window"]);
    let address = |c: &mut Console| {
        c.sees("Harewire is at ");
        split(c.sees("\n").trim())
    };
    let (port, first) = address(&mut c);
    c.sees("Ctrl+C ends Harewire");
    c.keys("\r");
    let (same, second) = address(&mut c);
    assert!(port == same && first != second);
    for ticket in [first, second] {
        let body = json!({"ticket": ticket}).to_string();
        let head = format!("POST /api/enter HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n");
        let got = raw(port, format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
        assert_eq!(got.status, 200, "{got:?}");
        // While the terminal is being read.
        let key = got.json()["key"].as_str().unwrap().to_string();
        let head = format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {key}\r\n\r\n");
        assert_eq!(raw(port, head.as_bytes()).status, 200);
    }
    c.keys("\x03");
    assert_eq!(c.ends(), 0);
}

#[test]
fn what_the_app_cannot_work_with_is_said_before_anything_is_served() {
    let memory = "[store]\nuse = \"store.memory\"\n";
    let ran = Testbed::apart("app-memory").config(&[&scripted(""), ASK, memory, TOOLS]).call(&["app", "--no-window"]);
    assert!(ran.code == 2 && ran.err.contains("store.sqlite") && ran.out.is_empty(), "{}{}", ran.out, ran.err);
    // A config that nobody agreed to is asked about in the terminal, before anything is served.
    let testbed = Testbed::apart("app-new").config(&[&scripted(""), ASK, HOME, TOOLS]);
    fs::remove_dir_all(testbed.home()).unwrap();
    fs::write(testbed.dir.join("harewire.toml"), format!("allow = [\"shell\"]\n{}{ASK}{HOME}{TOOLS}", scripted("")))
        .unwrap();
    let ran = testbed.call(&["app", "--no-window"]);
    assert!(
        ran.code == 2 && ran.err.contains("Nobody is here to agree") && ran.out.is_empty(),
        "{}{}",
        ran.out,
        ran.err
    );
    let app = App::open(Testbed::apart("app-port").config(&[&scripted(""), ASK, HOME, TOOLS]));
    let ran = app.testbed.call(&["app", "--no-window", "--port", &app.port.to_string()]);
    assert!(ran.code == 2 && ran.err.contains("cannot listen on port"), "{}{}", ran.out, ran.err);
    for (args, word) in [
        (&["app", "--no-window", "--port", "0"][..], "from 1 to 65535"),
        (&["sessions", "--port", "9"], "--port"),
        (&["app", "--at", "3"], "--at"),
    ] {
        let ran = app.testbed.call(args);
        assert!(ran.code == 2 && ran.err.contains(word), "{args:?}: {}{}", ran.out, ran.err);
    }
}
