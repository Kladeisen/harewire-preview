//! Shared by the test files: a scratch directory with a config and task in it, the real binary, and
//! a way to see whether a process tree is really gone.
#![allow(dead_code)]

use harewire_core::contract::{Event, ToolSpec};
use harewire_core::frontend::{Answer, Frontend, Question, ToolNews};
use harewire_core::proc::{Cancel, Stop};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    },
};

pub const EXE: &str = env!("CARGO_BIN_EXE_harewire");
pub const TOOLS: &str = "[[tool]]\nuse = \"file.read\"\n[[tool]]\nuse = \"file.write\"\n[[tool]]\nuse = \"shell\"\n";
pub const SQLITE: &str = "[store]\nuse = \"store.sqlite\"\nconfig = { path = \"t.db\" }\n";
pub const GRANTS: &str = "[policy]\nuse = \"policy.grants\"\n";

/// Forward slashes, so a path can go in TOML as it is.
pub fn slash(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}
fn repo(p: &str) -> String {
    slash(&Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().join(p))
}

pub fn scripted(steps: &str) -> String {
    format!("[loop]\nuse = \"loop.scripted\"\n[loop.config]\nsteps = [{steps}]\n")
}

/// loop.pi on pi's own scripted provider: pi's real loop, no network.
pub fn pi(script: &str) -> String {
    assert!(
        Path::new(&repo("adapters/pi/node_modules")).exists(),
        "first run `npm ci --ignore-scripts` in adapters/pi"
    );
    let adapter = repo("adapters/pi");
    format!(
        "[loop]\nuse = \"loop.pi\"\n\
         command = [\"node\", \"--permission\", \"--allow-fs-read={adapter}\", \"{adapter}/loop-pi.mjs\"]\n\
         [loop.config]\nprovider = \"faux\"\nscript = [{script}]\n"
    )
}

/// A slot filled by fixtures/any-plugin.mjs.
pub fn any_plugin(slot: &str, id: &str, says: &str) -> String {
    let script = repo("crates/harewire/tests/fixtures/any-plugin.mjs");
    let args: String = says.split(' ').map(|a| format!(", \"{a}\"")).collect();
    format!("{slot}\nuse = \"{id}\"\ncommand = [\"node\", \"{script}\"{args}]\n")
}

pub fn word_count() -> String {
    let script = repo("examples/third-party/word-count.mjs");
    format!("[[tool]]\nuse = \"acme.word-count\"\ncommand = [\"node\", \"{script}\"]\nconfig = {{ max = 50 }}\n")
}

pub struct Testbed {
    pub dir: PathBuf,
    /// Where harewire keeps what must not be in the project, instead of the real place.
    home: PathBuf,
}

pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
}
impl Ran {
    pub fn id(&self) -> String {
        run_id(&self.out).unwrap_or_else(|| panic!("no run id in {}{}", self.out, self.err))
    }
}

pub fn run_id(out: &str) -> Option<String> {
    let after = out.split("run.created").nth(1)?;
    after.split_whitespace().next().map(str::to_string)
}

/// For tests that use harewire's code in their own process: a place for its files that is not the person's. To be called before
/// anything else.
pub fn own_home() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("home-{}", std::process::id()));
        // SAFETY: the other tests here wait for this one call, and nobody reads the environment before it.
        unsafe {
            OF_THE_PERSON.iter().for_each(|name| std::env::remove_var(name));
            std::env::set_var("HAREWIRE_HOME", home);
        }
    });
}

/// What somebody who runs the tests can have set for their own harewire. No test may go by it.
pub const OF_THE_PERSON: [&str; 3] = ["HAREWIRE_HOME", "HAREWIRE_COPIES_GB", "HAREWIRE_OFFLINE"];

impl Testbed {
    pub fn new(name: &str) -> Testbed {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        // Process numbers come back, so the time is part of the name: an old folder must never pass for a new one.
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
        // `mklink` takes `/Users` for a switch, and CARGO_TARGET_DIR may have been given with such slashes.
        let dir = Path::new(&env!("CARGO_TARGET_TMPDIR").replace('/', "\\"))
            .join(format!("{name}-{now:x}-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.parent().unwrap()).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("ws")).unwrap();
        Testbed { home: dir.join(".harewire/home"), dir }
    }
    /// A project in a folder of its own, with harewire's own folder outside it, as on a real PC. Copies need that.
    pub fn apart(name: &str) -> Testbed {
        let testbed = Testbed::new(name);
        fs::remove_dir(testbed.dir.join("ws")).unwrap();
        fs::create_dir(testbed.dir.join("p")).unwrap();
        Testbed { home: testbed.dir.join("h"), dir: testbed.dir.join("p") }
    }
    pub fn config(self, parts: &[&str]) -> Testbed {
        let file = self.dir.join("harewire.toml");
        fs::write(&file, parts.join("\n")).unwrap();
        // One that cannot be read is what some tests are about.
        if let Ok(project) = harewire::project::Project::load(&file) {
            harewire::trust::remember(Some(&self.home()), &project).unwrap();
        }
        self
    }
    pub fn home(&self) -> PathBuf {
        self.home.clone()
    }
    pub fn copies(&self) -> usize {
        fs::read_dir(self.home.join("copies")).map_or(0, |d| d.count())
    }
    /// Every file of the project with its bytes, without harewire's own folder.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        files(&self.dir)
    }
    /// `grants` as TOML, e.g. `"shell"`.
    pub fn task(self, grants: &str, steps: u32, seconds: u32) -> Testbed {
        let task = format!(
            "goal = \"test\"\nworkspace = \"ws\"\ngrants = [{grants}]\nmax_steps = {steps}\nmax_seconds = {seconds}\n"
        );
        fs::write(self.dir.join("task.toml"), task).unwrap();
        self
    }
    pub fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(EXE);
        OF_THE_PERSON.iter().for_each(|name| _ = c.env_remove(name));
        c.env("HAREWIRE_HOME", self.home());
        if args.first() == Some(&"app") {
            c.env("HAREWIRE_OFFLINE", "1");
        }
        c.args(args).current_dir(&self.dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }
    pub fn call(&self, args: &[&str]) -> Ran {
        finish(self.command(args))
    }
    pub fn run(&self) -> Ran {
        self.call(&["run", "task.toml", "--config", "harewire.toml"])
    }
    pub fn resume(&self, id: &str) -> Ran {
        self.call(&["resume", id])
    }
    pub fn ws(&self, name: &str) -> PathBuf {
        self.dir.join("ws").join(name)
    }
    pub fn events(&self, id: &str) -> Vec<Event> {
        let cfg = harewire::load_config(&self.dir.join("harewire.toml")).unwrap();
        harewire_core::assembly::open_store(&cfg, &harewire::plugins::registry()).unwrap().events(id).unwrap()
    }
    pub fn kinds(&self, id: &str) -> Vec<String> {
        self.events(id).into_iter().map(|e| e.kind).collect()
    }
}

/// What is in a folder, byte for byte; folders end in `/`. Read here and not with harewire's own code, so that a
/// mistake there cannot hide itself.
pub fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let (mut all, mut todo) = (BTreeMap::new(), vec![dir.to_path_buf()]);
    while let Some(at) = todo.pop() {
        for entry in fs::read_dir(&at).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if name == ".harewire" {
                continue;
            }
            if path.is_dir() {
                all.insert(name + "/", vec![]);
                todo.push(path);
            } else {
                all.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    all
}

pub fn finish(mut c: Command) -> Ran {
    let o = c.output().unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    Ran { code: o.status.code().unwrap_or(-1), out: text(o.stdout), err: text(o.stderr) }
}

pub fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(v) = f() {
            return v;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("gave up waiting for {what}");
}

// ---- process trees -------------------------------------------------------------------------

/// A process seen alive. The open handle keeps its pid from being reused, so "gone" means gone.
pub struct Seen {
    pub pid: u32,
    pub exe: String,
    handle: HANDLE,
}
impl Seen {
    pub fn gone_within(&self, limit: Duration) -> bool {
        unsafe { WaitForSingleObject(self.handle, limit.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}
impl Drop for Seen {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

/// When a process began, or `None` if it is not ours to look at.
fn began(handle: HANDLE) -> Option<u64> {
    unsafe {
        let (mut from, mut a, mut b, mut c) = std::mem::zeroed();
        let ok = GetProcessTimes(handle, &mut from, &mut a, &mut b, &mut c) != 0;
        ok.then_some((from.dwHighDateTime as u64) << 32 | from.dwLowDateTime as u64)
    }
}

fn open(pid: u32) -> Option<HANDLE> {
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!handle.is_null()).then_some(handle)
}

/// Everything started by `root`, directly or not. Windows reuses process numbers, so an old process can name
/// ours as its parent; a real child began after its parent did.
pub fn descendants(root: u32) -> Vec<Seen> {
    let mut all = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    let Some(handle) = open(root) else { return vec![] };
    let mut family = vec![(root, began(handle).unwrap_or(0))];
    unsafe { CloseHandle(handle) };
    let mut found: Vec<Seen> = vec![];
    let mut i = 0;
    while i < family.len() {
        for (pid, parent, exe) in &all {
            if *parent == family[i].0 && !family.iter().any(|(p, _)| p == pid) {
                let Some(handle) = open(*pid) else { continue };
                let seen = Seen { pid: *pid, exe: exe.to_lowercase(), handle };
                if let Some(at) = began(handle).filter(|at| *at >= family[i].1) {
                    family.push((*pid, at));
                    found.push(seen);
                }
            }
        }
        i += 1;
    }
    found
}

/// Wait until `root` has a descendant called `exe`, then return the whole tree.
pub fn tree_with(root: u32, exe: &str) -> Vec<Seen> {
    wait_for(exe, || Some(descendants(root)).filter(|t| t.iter().any(|p| p.exe == exe)))
}

pub fn assert_all_gone(tree: &[Seen]) {
    for p in tree {
        assert!(p.gone_within(Duration::from_secs(10)), "{} (pid {}) survived", p.exe, p.pid);
    }
}

/// Collect a child's stdout as it comes.
pub fn follow(child: &mut Child) -> Arc<Mutex<String>> {
    let text = Arc::new(Mutex::new(String::new()));
    let (sink, out) = (text.clone(), child.stdout.take().unwrap());
    thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            *sink.lock().unwrap() += &(line + "\n");
        }
    });
    text
}

// ---- a stand-in for the provider -----------------------------------------------------------

/// Serves `replies` in order on 127.0.0.1, `{AUTH}` replaced by the Authorization header it got.
/// `kind` may carry more header lines. A body with `{CUT}` breaks off there, one with `{HANG}` stops there
/// and leaves the line open. One that starts with `{WAIT}` takes a moment to come,
/// one with `{SLOW}` comes piece by piece.
/// Returns the base URL and every request it saw (headers and body).
pub fn fake_provider(replies: Vec<(u16, &'static str, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    thread::spawn(move || {
        for (status, kind, body) in replies {
            let (mut socket, _) = server.accept().unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let (mut head, mut line, mut length) = (String::new(), String::new(), 0);
            while reader.read_line(&mut line).unwrap() > 2 {
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                head += &line;
                line.clear();
            }
            let mut sent = vec![0; length];
            reader.read_exact(&mut sent).unwrap();
            let auth =
                head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case("authorization")));
            let body = body.replace("{AUTH}", auth.map_or("", |(_, v)| v));
            log.lock().unwrap().push(format!("{head}\n{}", String::from_utf8_lossy(&sent)));
            let body = match body.strip_prefix("{WAIT}") {
                Some(rest) => {
                    thread::sleep(Duration::from_millis(800));
                    rest.to_string()
                }
                None => body,
            };
            if let Some(slow) = body.strip_prefix("{SLOW}") {
                let length = slow.len();
                let head = format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\r\n");
                let _ = socket.write_all(head.as_bytes());
                for piece in slow.split_inclusive("\n\n") {
                    let _ = socket.write_all(piece.as_bytes());
                    thread::sleep(Duration::from_millis(500));
                }
                continue;
            }
            let length = body.len();
            let (body, hang) = match (body.split_once("{CUT}"), body.split_once("{HANG}")) {
                (Some((start, _)), _) => (start, false),
                (_, Some((start, _))) => (start, true),
                _ => (&body[..], false),
            };
            // The client may be gone already; that is its right.
            let _ = write!(
                socket,
                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            if hang {
                thread::spawn(move || {
                    thread::sleep(Duration::from_secs(60));
                    drop(socket);
                });
            }
        }
    });
    (url, seen)
}

/// A provider that makes up its answer from the request, for any number of callers at once. `{HANG}` as above.
/// Returns the base URL and the body of every request.
pub fn brain(think: impl Fn(&Value) -> Reply + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<Value>>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let (seen, think) = (Arc::new(Mutex::new(vec![])), Arc::new(think));
    let log = seen.clone();
    thread::spawn(move || {
        for socket in server.incoming().flatten() {
            let (log, think) = (log.clone(), think.clone());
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
                let body: Value = serde_json::from_slice(&sent).unwrap();
                log.lock().unwrap().push(body.clone());
                let (status, kind, text) = think(&body);
                let length = text.len();
                let (text, hang) = text.split_once("{HANG}").map_or((&text[..], false), |(start, _)| (start, true));
                let _ = write!(
                    socket,
                    "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{text}"
                );
                if hang {
                    thread::sleep(Duration::from_secs(90));
                }
            });
        }
    });
    (url, seen)
}

/// How many replies of the model are in the conversation it is sent.
pub fn turns(body: &Value) -> usize {
    body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "assistant").count()
}

pub type Reply = (u16, &'static str, String);

/// A streamed answer: some text, then calls as (tool name, arguments). 1000 tokens in, 400 of them cached, 100 out.
pub fn answer(text: &str, calls: &[(&str, Value)]) -> Reply {
    let chunk = |delta: Value, finish: Value, usage: Value| {
        let choice = json!([{"index": 0, "delta": delta, "finish_reason": finish}]);
        let chunk = json!({"id": "c", "object": "chat.completion.chunk", "created": 1, "model": "test-model",
            "choices": choice, "usage": usage});
        format!("data: {chunk}\n\n")
    };
    let mut body = chunk(json!({"role": "assistant", "reasoning_content": "hm "}), Value::Null, Value::Null);
    // In small pieces, as a real one comes.
    let letters: Vec<char> = text.chars().collect();
    for part in letters.chunks(7) {
        body += &chunk(json!({"content": part.iter().collect::<String>()}), Value::Null, Value::Null);
    }
    for (i, (tool, args)) in calls.iter().enumerate() {
        let args = args.to_string();
        let cut = (0..=args.len() / 2).rev().find(|&n| args.is_char_boundary(n)).unwrap();
        // The same ids in every answer, which some providers really do.
        let first = json!([{"index": i, "id": format!("call_{i}"), "type": "function",
            "function": {"name": tool, "arguments": &args[..cut]}}]);
        body += &chunk(json!({"tool_calls": first}), Value::Null, Value::Null);
        let rest = json!([{"index": i, "function": {"arguments": &args[cut..]}}]);
        body += &chunk(json!({"tool_calls": rest}), Value::Null, Value::Null);
    }
    let usage = json!({"prompt_tokens": 1000, "completion_tokens": 100, "total_tokens": 1100,
        "prompt_tokens_details": {"cached_tokens": 400}});
    let finish = if calls.is_empty() { "stop" } else { "tool_calls" };
    body += &chunk(json!({}), finish.into(), usage);
    (200, "text/event-stream", body + "data: [DONE]\n\n")
}

/// The loops that talk to a model over HTTP, both reading the same `[models.…]` table.
pub const LOOPS: [&str; 2] = ["loop.native", "loop.pi"];

pub const TEST_KEY: &str = "HAREWIRE_TEST_KEY";

/// The call that has to come before `file_write` on a file that is there.
pub fn read(path: &str) -> (&'static str, Value) {
    ("file_read", json!({"path": path}))
}

/// The head of a config: a model at `url` and the loop that uses it. `more` goes in the model's table.
pub fn on_model(the_loop: &str, url: &str, more: &str) -> String {
    let model = format!(
        "model = \"m\"\n[models.m]\nurl = \"{url}\"\nmodel = \"test-model\"\nsession_header = \"x-session\"\nmax_output = 1000\n{more}\n"
    );
    let adapter = repo("adapters/pi");
    match the_loop {
        "loop.native" => {
            format!("{model}[loop]\nuse = \"loop.native\"\nconfig = {{ retry_ms = 20, patience_seconds = 5 }}\n")
        }
        _ => format!(
            "{model}[loop]\nuse = \"loop.pi\"\ncommand = [\"node\", \"--permission\", \"--allow-net\", \
             \"--allow-fs-read={adapter}\", \"{adapter}/loop-pi.mjs\"]\nconfig = {{ retry_ms = 20 }}\n"
        ),
    }
}

/// $1 a million in, $0.10 cached, $2 out: one `answer` costs $0.00084.
pub const PRICE: &str = "price = { input = 1.0, cached = 0.1, output = 2.0 }";

/// What a provider was sent: the JSON body of request `n`.
pub fn sent(seen: &Arc<Mutex<Vec<String>>>, n: usize) -> Value {
    let seen = seen.lock().unwrap();
    let body = seen.get(n).unwrap_or_else(|| panic!("only {} requests came", seen.len()));
    serde_json::from_str(body.split_once("\n\n").or(body.split_once("\r\n\n")).unwrap().1.trim_start()).unwrap()
}

pub fn fixture(name: &str) -> String {
    repo(&format!("crates/harewire/tests/fixtures/{name}"))
}

/// Somebody to ask: gives `answers` in order and then says no, and remembers every question.
#[derive(Default)]
pub struct Person {
    pub answers: Vec<Answer>,
    pub asked: Vec<String>,
    pub covers: Vec<String>,
    /// To changed tools.
    pub agrees: bool,
    pub news: Vec<String>,
    /// Lets a moment pass after this tool, as a model would before its next call.
    pub rests_after: &'static str,
    /// Thinks this long about each question.
    pub slow: Duration,
    /// Presses Ctrl+C while the question stands.
    pub stops: Option<Cancel>,
}

impl Person {
    pub fn says(answers: impl Into<Vec<Answer>>) -> Person {
        Person { answers: answers.into(), ..Default::default() }
    }
}

impl Frontend for Person {
    fn event(&mut self, e: &Event) {
        if e.kind == "tool.outcome" && e.data["tool"] == self.rests_after {
            thread::sleep(Duration::from_millis(500));
        }
    }
    fn ask(&mut self, q: &Question, _: &Stop) -> Answer {
        self.asked.push(format!("{} {}", q.tool, q.args));
        self.covers.push(q.covers.into());
        thread::sleep(self.slow);
        if let Some(cancel) = &self.stops {
            cancel.cancel();
        }
        if self.answers.is_empty() { Answer::No(String::new()) } else { self.answers.remove(0) }
    }
    fn agree(&mut self, news: &ToolNews, _: &Stop) -> bool {
        let new = news.new.iter().map(|(id, _): &(String, ToolSpec)| format!("new {id}"));
        let changed = news.changed.iter().map(|(id, ..)| format!("changed {id}"));
        self.news.push(changed.chain(new).collect::<Vec<_>>().join(", "));
        self.agrees
    }
}
