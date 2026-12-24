//! Out-of-process plugins: JSON-RPC 2.0 shaped messages, one JSON object per line, over stdio.
//! One adapter per contract, so the rest of the core cannot tell these from in-process plugins.

use crate::assembly::Slot;
use crate::contract::*;
use crate::proc::{Contained, POLL, Stop, clean_env, spawn};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

const HELLO_TIMEOUT: Duration = Duration::from_secs(30);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a loop may take to wind down after `cancel` before its process tree is killed.
const GRACE: Duration = Duration::from_secs(2);
const MAX_LINE: u64 = 8 * 1024 * 1024;
const STDERR_TAIL: usize = 2000;
const MAX_UNREAD: usize = 32 * 1024 * 1024;
/// Stands between what became of a program and the end of what it wrote about it.
pub const LAST_WORDS: &str = "; its stderr ends: ";

// ---- a program that speaks JSON lines ------------------------------------------------------

/// A contained program we exchange JSON lines with. Everything it says is scrubbed of the keys it was given.
pub struct Lines {
    process: Contained,
    input: Option<Sender<String>>,
    /// Bytes we said that it has not read yet.
    unread: Arc<AtomicUsize>,
    output: Receiver<Result<Value, String>>,
    stderr: Arc<Mutex<String>>,
}

pub enum Heard {
    Message(Value),
    /// Nothing within the time given.
    Quiet,
    /// It broke the rules of the wire. Nothing more will be read.
    Bad(String),
    Gone,
}

impl Lines {
    /// `strict`: a line that is not JSON is an error rather than skipped.
    pub fn start(argv: &[String], dir: &Path, env: &[(String, String)], strict: bool) -> Result<Lines, String> {
        let (program, args) = argv.split_first().ok_or("`command` is empty")?;
        // A bare name is looked up on PATH; anything with a slash starts from the config's directory.
        let mut cmd = match program.contains(['/', '\\']) {
            true => Command::new(dir.join(program)),
            false => Command::new(program),
        };
        cmd.args(args).current_dir(dir);
        clean_env(&mut cmd);
        cmd.envs(env.iter().map(|(name, value)| (name, value)));
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut process = spawn(&mut cmd).map_err(|e| format!("cannot start `{program}`: {e}"))?;
        let secrets: Arc<Vec<String>> = Arc::new(env.iter().map(|(_, v)| v.clone()).filter(|v| v.len() >= 8).collect());

        // A program that stops reading must not block us, so writes happen on their own thread.
        let (input, lines) = channel::<String>();
        let mut stdin = process.child.stdin.take().expect("piped");
        let unread = Arc::new(AtomicUsize::new(0));
        let waiting = unread.clone();
        thread::spawn(move || {
            for line in lines {
                if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
                waiting.fetch_sub(line.len(), Ordering::SeqCst);
            }
        });

        let (tx, output) = sync_channel(256);
        let stdout = process.child.stdout.take().expect("piped");
        let hide = secrets.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut raw = vec![];
                let message = match reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut raw) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if raw.last() != Some(&b'\n') && raw.len() as u64 >= MAX_LINE => {
                        Err("sent a line over 8 MiB".to_string())
                    }
                    Ok(_) => {
                        let line = scrub(&String::from_utf8_lossy(&raw), &hide);
                        if line.trim().is_empty() {
                            continue;
                        }
                        match serde_json::from_str(&line) {
                            Ok(message) => Ok(message),
                            Err(_) if !strict => continue,
                            Err(_) => {
                                Err(format!("wrote something that is not JSON to stdout: {}", clip(line.trim(), 200)))
                            }
                        }
                    }
                };
                let bad = message.is_err();
                if tx.send(message).is_err() || bad {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let tail = stderr.clone();
        let mut err = process.child.stderr.take().expect("piped");
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = err.read(&mut buf) {
                let mut tail = tail.lock().unwrap();
                tail.push_str(&String::from_utf8_lossy(&buf[..n]));
                *tail = scrub(&tail, &secrets);
                // Keep more than we show, so a secret split over two reads is still whole here.
                let cut = tail.len().saturating_sub(4 * STDERR_TAIL);
                let cut = (cut..=tail.len()).find(|&i| tail.is_char_boundary(i)).unwrap_or(0);
                tail.drain(..cut);
            }
        });
        Ok(Lines { process, input: Some(input), unread, output, stderr })
    }

    pub fn send(&self, message: &Value) {
        // A dead process shows up on the reading side.
        if let Some(input) = &self.input
            && !self.is_stuck()
        {
            // JSON allows these two in a text as they are, and many programs take them for the end of the line. In JSON they
            // can only stand in a text, so to escape them is always right.
            let line = format!("{message}\n").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029");
            self.unread.fetch_add(line.len(), Ordering::SeqCst);
            let _ = input.send(line);
        }
    }

    /// It does not read what it is sent. Waiting for that must not fill our memory.
    fn is_stuck(&self) -> bool {
        self.unread.load(Ordering::SeqCst) > MAX_UNREAD
    }

    pub fn hear(&self, wait: Duration) -> Heard {
        if self.is_stuck() {
            return Heard::Bad("does not read what it is sent".into());
        }
        match self.output.recv_timeout(wait) {
            Ok(Ok(m)) => Heard::Message(m),
            Ok(Err(why)) => Heard::Bad(why),
            Err(RecvTimeoutError::Timeout) => Heard::Quiet,
            Err(RecvTimeoutError::Disconnected) => Heard::Gone,
        }
    }

    /// Kill the whole tree. Returns `why` with the end of its stderr, which often says more.
    pub fn end(&mut self, why: String) -> String {
        self.process.kill();
        thread::sleep(POLL); // let the stderr thread drain
        let stderr = self.stderr.lock().unwrap();
        if stderr.trim().is_empty() {
            return why;
        }
        let from = stderr.len().saturating_sub(STDERR_TAIL);
        let from = (from..=stderr.len()).find(|&i| stderr.is_char_boundary(i)).unwrap_or(0);
        format!("{why}{LAST_WORDS}{}", stderr[from..].trim())
    }

    /// Close its stdin and give it a moment to leave by itself. Dropping kills what is left.
    pub fn close(mut self, wait: Duration) {
        self.input = None;
        let give_up = Instant::now() + wait;
        while Instant::now() < give_up && matches!(self.process.child.try_wait(), Ok(None)) {
            thread::sleep(POLL);
        }
    }
}

pub fn scrub(text: &str, secrets: &[String]) -> String {
    secrets.iter().fold(text.to_string(), |t, s| t.replace(s.as_str(), "[redacted]"))
}

/// The same, for every string inside a JSON value, keys included.
pub fn scrub_value(value: &Value, secrets: &[String]) -> Value {
    match value {
        _ if secrets.is_empty() => value.clone(),
        Value::String(s) => Value::String(scrub(s, secrets)),
        Value::Array(a) => a.iter().map(|v| scrub_value(v, secrets)).collect(),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (scrub(k, secrets), scrub_value(v, secrets))).collect())
        }
        other => other.clone(),
    }
}

fn error_text(e: &Value) -> String {
    e["message"].as_str().map(str::to_string).unwrap_or_else(|| e.to_string())
}

/// At most `max` bytes of `text`, cut on a character, saying so when it cut.
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let end = (0..=max).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    format!("{}… [{} bytes cut]", &text[..end], text.len() - end)
}

// ---- a plugin on such a program ------------------------------------------------------------

/// A running plugin process.
pub struct Pipe {
    slot: Slot,
    contract: Contract,
    dir: PathBuf,
    env: Vec<(String, String)>,
    lines: Lines,
    next: u64,
    /// It said its list of tools is different now.
    changed: bool,
    /// Set once the process can no longer be trusted to answer in order.
    broken: Option<String>,
}

impl Pipe {
    /// Start the process and shake hands. Returns the manifest it declared.
    pub fn open(
        slot: &Slot,
        contract: Contract,
        dir: &Path,
        env: Vec<(String, String)>,
    ) -> Result<(Manifest, Pipe), String> {
        let lines = Lines::start(slot.command.as_deref().unwrap_or_default(), dir, &env, true)?;
        let (slot, dir) = (slot.clone(), dir.to_path_buf());
        let mut pipe = Pipe { slot, contract, dir, env, lines, next: 0, changed: false, broken: None };
        let config = pipe.slot.config.clone().unwrap_or_else(|| json!({}));
        let hello = json!({"contract": contract, "config": config, "version": contract.current()});
        let manifest = pipe.ask("hello", hello, HELLO_TIMEOUT, None)?;
        Ok((manifest, pipe))
    }

    /// Start the program again if it went down.
    fn revive(&mut self) -> Result<(), String> {
        if self.broken.is_some() {
            let (_, fresh) = Pipe::open(&self.slot, self.contract, &self.dir, self.env.clone())?;
            *self = fresh;
        }
        Ok(())
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        self.lines.send(&json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}));
        self.next
    }

    fn fail(&mut self, why: String) -> String {
        let why = self.lines.end(format!("plugin `{}` {why}", self.slot.name()));
        self.broken = Some(why.clone());
        why
    }

    /// One request, one answer. Any failure kills the plugin: a late answer could be mistaken for
    /// the next one.
    fn ask<T: DeserializeOwned>(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        stop: Option<&Stop>,
    ) -> Result<T, String> {
        if let Some(why) = &self.broken {
            return Err(why.clone());
        }
        let began = Instant::now();
        let id = self.request(method, params);
        let answer = loop {
            let heard = self.lines.hear(POLL);
            // Even a stream of notifications or a reply arriving late must respect both deadlines.
            if let Some(halt) = stop.and_then(Stop::why) {
                return Err(self.fail(format!("was stopped during `{method}`: {halt}")));
            }
            if began.elapsed() >= timeout {
                return Err(self.fail(format!("did not answer `{method}` in {} s", timeout.as_secs())));
            }
            match heard {
                Heard::Message(m) if m["id"] == id && m.get("method").is_none() => break m,
                Heard::Message(m) if m["method"] == "changed" && m.get("id").is_none() => self.changed = true,
                Heard::Message(m) => {
                    return Err(self.fail(format!("answered `{method}` out of turn: {}", clip(&m.to_string(), 200))));
                }
                Heard::Bad(why) => return Err(self.fail(why)),
                Heard::Gone => return Err(self.fail(format!("exited during `{method}`"))),
                Heard::Quiet => {}
            }
        };
        if let Some(e) = answer.get("error") {
            return Err(format!("plugin `{}` refused `{method}`: {}", self.slot.name(), error_text(e)));
        }
        serde_json::from_value(answer["result"].clone())
            .map_err(|e| self.fail(format!("gave a bad answer to `{method}`: {e}")))
    }

    /// Wrap this process as a plugin of its contract.
    pub fn into_plugin(self, manifest: &Manifest) -> Result<Plugin, String> {
        let minor = manifest.version.1;
        Ok(match manifest.contract {
            Contract::Loop => Plugin::Loop(Box::new(StdioLoop(self))),
            Contract::Policy => Plugin::Policy(Box::new(StdioPolicy(self))),
            Contract::Store => Plugin::Store(Box::new(StdioStore { pipe: self, minor })),
            Contract::Snapshot => Plugin::Snapshot(Box::new(StdioSnapshot { pipe: self, minor })),
            Contract::Tool => {
                let mut tool = StdioTool { pipe: self, many: minor >= 1, list: vec![] };
                tool.fetch()?;
                Plugin::Tools(Box::new(tool))
            }
        })
    }
}

// ---- adapters ------------------------------------------------------------------------------

struct StdioTool {
    pipe: Pipe,
    /// It speaks 1.1, so it has a list of tools rather than one spec.
    many: bool,
    list: Vec<NamedTool>,
}

impl StdioTool {
    fn fetch(&mut self) -> Result<(), String> {
        self.pipe.changed = false;
        self.list = match self.many {
            true => self.pipe.ask("tools", json!({}), ANSWER_TIMEOUT, None)?,
            false => {
                vec![NamedTool { name: String::new(), spec: self.pipe.ask("spec", json!({}), ANSWER_TIMEOUT, None)? }]
            }
        };
        Ok(())
    }
}

impl ToolSet for StdioTool {
    fn tools(&mut self, _: Option<&Stop>) -> Result<Vec<NamedTool>, String> {
        // While it is down its tools stay listed: a call then says so, which tells the model more than a gap.
        if self.pipe.broken.is_none() {
            loop {
                match self.pipe.lines.hear(Duration::ZERO) {
                    Heard::Message(m) if m["method"] == "changed" => self.pipe.changed = true,
                    Heard::Message(m) => {
                        self.pipe.fail(format!("spoke out of turn: {}", clip(&m.to_string(), 200)));
                        break;
                    }
                    Heard::Bad(why) => {
                        self.pipe.fail(why);
                        break;
                    }
                    Heard::Quiet | Heard::Gone => break,
                }
            }
            if self.pipe.changed {
                self.fetch()?;
            }
        }
        Ok(self.list.clone())
    }

    fn call(&mut self, tool: &str, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String> {
        if let Some(why) = &self.pipe.broken {
            // It was down before this call, so nothing happened: an error, not an unknown outcome.
            return Ok(ToolReply::error(format!("tool is not running: {why}")));
        }
        let timeout = self.pipe.slot.timeout_seconds.map_or(CALL_TIMEOUT, |s| Duration::from_secs(s.get()));
        let mut params = json!({"args": args, "workspace": workspace});
        if self.many {
            params["tool"] = tool.into();
        }
        let began = Instant::now();
        match self.pipe.ask("call", params, timeout, Some(stop)) {
            // Keep the reason we stopped it. Its effects are still unknown.
            Err(why) if stop.why().is_some() || began.elapsed() >= timeout => {
                Ok(ToolReply { killed: true, ..ToolReply::error(why) })
            }
            answer => answer,
        }
    }

    fn refresh(&mut self) {
        if self.pipe.broken.is_some() && self.pipe.revive().is_ok() {
            let _ = self.fetch(); // still down: the next call says why
        }
    }
}

struct StdioPolicy(Pipe);
impl PolicyPlugin for StdioPolicy {
    fn decide(&mut self, ask: &Ask) -> Result<Decision, String> {
        self.0.ask("decide", json!(ask), ANSWER_TIMEOUT, None)
    }
}

struct StdioStore {
    pipe: Pipe,
    minor: u16,
}
impl StorePlugin for StdioStore {
    fn append(&mut self, run: &str, ts: u64, kind: &str, data: &Value) -> Result<u64, String> {
        self.pipe.ask("append", json!({"run": run, "ts": ts, "kind": kind, "data": data}), ANSWER_TIMEOUT, None)
    }
    fn events(&mut self, run: &str) -> Result<Vec<Event>, String> {
        self.pipe.ask("events", json!({"run": run}), ANSWER_TIMEOUT, None)
    }
    fn runs(&mut self) -> Result<Vec<String>, String> {
        if self.minor < 1 {
            return Err(format!(
                "store plugin `{}` speaks store 1.0, listing sessions needs 1.1",
                self.pipe.slot.name()
            ));
        }
        self.pipe.ask("runs", json!({}), ANSWER_TIMEOUT, None)
    }
    fn heads(&mut self, kinds: &[&str]) -> Result<Vec<Head>, String> {
        if self.minor >= 2 {
            return self.pipe.ask("heads", json!({"kinds": kinds}), ANSWER_TIMEOUT, None);
        }
        read_heads(self, kinds)
    }
}

/// Looking at a big folder takes longer than answering a question.
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(120);

struct StdioSnapshot {
    pipe: Pipe,
    minor: u16,
}
impl SnapshotPlugin for StdioSnapshot {
    fn take(&mut self, workspace: &Path, file: Option<&str>) -> Result<Taken, String> {
        self.pipe.ask("take", json!({"workspace": workspace, "file": file}), SNAPSHOT_TIMEOUT, None)
    }
    fn knows_since(&self) -> bool {
        self.minor >= 1
    }
    fn take_since(&mut self, workspace: &Path, file: Option<&str>, since: u64) -> Result<Taken, String> {
        if self.minor < 1 {
            let mut taken = self.take(workspace, file)?;
            taken.skipped.push(format!(
                "snapshot plugin `{}` speaks 1.0 and cannot verify every change since the interruption",
                self.pipe.slot.name()
            ));
            return Ok(taken);
        }
        self.pipe.ask("take", json!({"workspace": workspace, "file": file, "since": since}), SNAPSHOT_TIMEOUT, None)
    }
    fn put_back(&mut self, workspace: &Path, changes: &[Change]) -> Result<(), String> {
        let params = json!({"workspace": workspace, "changes": changes});
        self.pipe.ask("put_back", params, SNAPSHOT_TIMEOUT, None).map(|_: Value| ())
    }
    fn restore(&mut self, workspace: &Path, at: u64, into: Option<&Path>) -> Result<Restored, String> {
        if self.minor < 2 {
            return Err(format!(
                "snapshot plugin `{}` speaks snapshot 1.{} and cannot write the folder as it was into a new one; that \
                 needs 1.2. Undo still works with it",
                self.pipe.slot.name(),
                self.minor
            ));
        }
        self.pipe.ask("restore", json!({"workspace": workspace, "at": at, "into": into}), SNAPSHOT_TIMEOUT, None)
    }
    fn text(&mut self, id: &str) -> Result<Option<String>, String> {
        #[derive(serde::Deserialize)]
        struct Text {
            text: Option<String>,
        }
        self.pipe.ask("text", json!({"id": id}), ANSWER_TIMEOUT, None).map(|t: Text| t.text)
    }
}

struct StdioLoop(Pipe);
impl LoopPlugin for StdioLoop {
    /// The loop is the one plugin that talks back while it works.
    fn run(&mut self, job: &Job, host: &mut dyn Host) -> Result<String, LoopError> {
        let pipe = &mut self.0;
        let broke = |why| LoopError::Because(Fault::Plugin, why);
        pipe.revive().map_err(broke)?;
        let run = pipe.request("run", json!(job));
        let mut halted: Option<(Halt, Instant)> = None;
        loop {
            if halted.is_none()
                && let Some(why) = host.stop().why()
            {
                halted = Some((why, Instant::now()));
                pipe.lines.send(&json!({"jsonrpc": "2.0", "method": "cancel"}));
            }
            if let Some((why, since)) = &halted
                && since.elapsed() > GRACE
            {
                let why = why.clone();
                pipe.fail("did not stop in time".into());
                return Err(why.into());
            }
            let message = match pipe.lines.hear(POLL) {
                Heard::Message(m) => m,
                Heard::Quiet => continue,
                Heard::Bad(why) => return Err(broke(pipe.fail(why))),
                Heard::Gone => {
                    let why = pipe.fail("exited before the run was over".into());
                    return Err(halted.map_or_else(|| broke(why), |(h, _)| h.into()));
                }
            };
            let Some(method) = message["method"].as_str() else {
                if message["id"] != run {
                    return Err(broke(pipe.fail("answered something nobody asked".into())));
                }
                if let Some((why, _)) = halted {
                    return Err(why.into());
                }
                return match (message.get("error"), message["result"]["text"].as_str()) {
                    // 1.3: whose fault it was. An older loop leaves it out.
                    (Some(e), _) => Err(match serde_json::from_value(e["data"]["fault"].clone()) {
                        Ok(fault) => LoopError::Because(fault, error_text(e)),
                        Err(_) => LoopError::Failed(error_text(e)),
                    }),
                    (None, Some(text)) => Ok(text.to_string()),
                    (None, None) => Err(broke(pipe.fail("ended without a `text` result".into()))),
                };
            };
            let p = &message["params"];
            let bad = |pipe: &mut Pipe, why: String| Err(broke(pipe.fail(why)));
            let answer: Result<Value, Halt> = match method {
                "step" => host.step().map(|left| json!(left)),
                "said" => match serde_json::from_value::<Said>(p.clone()) {
                    // It would pay for the next one.
                    Ok(said) if said.used.as_ref().is_some_and(|u| u.usd.is_some_and(|usd| usd < 0.0)) => {
                        return bad(pipe, "sent a bad `said`: a reply cannot cost less than nothing".into());
                    }
                    Ok(said) => host.said(&said).map(|()| json!({})),
                    Err(e) => return bad(pipe, format!("sent a bad `said`: {e}")),
                },
                "tool" => match (p["call"].as_str(), p["tool"].as_str()) {
                    (Some(call), Some(tool)) => host.tool(call, tool, &p["args"]).map(|r| json!(r)),
                    _ => return bad(pipe, "sent `tool` without `call` and `tool`".into()),
                },
                "save" => host.save(p).map(|()| json!({})),
                "note" => host.note(p).map(|()| json!({})),
                "live" => {
                    if let Ok(piece) = serde_json::from_value(p.clone()) {
                        host.live(piece);
                    }
                    Ok(json!({}))
                }
                other => {
                    return bad(
                        pipe,
                        format!("asked for `{other}`, which loop {} does not have", Contract::Loop.current()),
                    );
                }
            };
            let id = message.get("id");
            match (answer, id) {
                (Ok(result), Some(id)) => pipe.lines.send(&json!({"jsonrpc": "2.0", "id": id, "result": result})),
                (Ok(_), None) => {}
                (Err(halt), id) => {
                    if let Some(id) = id {
                        let error = json!({"code": -32000, "message": halt.to_string()});
                        pipe.lines.send(&json!({"jsonrpc": "2.0", "id": id, "error": error}));
                    }
                    if halted.is_none() {
                        halted = Some((halt, Instant::now()));
                        pipe.lines.send(&json!({"jsonrpc": "2.0", "method": "cancel"}));
                    }
                }
            }
        }
    }
}
