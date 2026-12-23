//! `mcp`: any MCP server as a plugin, started as a program (stdio) or reached by address (streamable HTTP).
//!
//! Speaks both forms of the protocol: 2026-07-28, which has no handshake, and the older ones that start with
//! `initialize`. Tools only. A server gets no say here: its descriptions are pinned by the core, its hints
//! about being harmless are ignored, its instructions are not passed on, and what it asks of us is refused.

use crate::http::{self, Events, Piece, Url, base64};
use crate::project::named_files;
use harewire_core::assembly::Given;
use harewire_core::contract::*;
use harewire_core::proc::{POLL, Stop, sha256};
use harewire_core::stdio::{Heard, Lines, clip};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MODERN: &str = "2026-07-28";
/// Newest first: the one we ask for, then what we accept.
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_TOOLS: usize = 500;
const MAX_PAGES: usize = 100;
const LIST_LIMIT: Duration = Duration::from_secs(30);
/// Longer than this for reading what is waiting, and the server never stops talking.
const CATCH_UP: Duration = Duration::from_millis(500);
const MAX_DESCRIPTION: usize = 4000;
const MAX_SCHEMA: usize = 64 * 1024;
const MAX_MESSAGE: usize = 16 << 20;
/// How often a server that went down is started again within one request.
const RESTARTS: u32 = 3;
/// Without a signal that the list changed, look again after this long at the earliest.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    command: Option<Vec<String>>,
    url: Option<String>,
    /// `${NAME}` is filled in from `env`.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// Offer only these tools.
    only: Option<Vec<String>>,
    /// Longest wait for one call.
    #[serde(default = "two_minutes")]
    timeout_seconds: u64,
    /// The protocol version, if you know it. Saves asking.
    protocol: Option<String>,
}
fn two_minutes() -> u64 {
    120
}

enum Transport {
    Stdio(Lines),
    Http { url: String, session: Option<String> },
}

pub struct Mcp {
    name: String,
    config: Config,
    headers: Vec<(String, String)>,
    env: Vec<(String, String)>,
    dir: PathBuf,
    /// The bytes of the files that `command` names, from before the first start.
    files: Option<Vec<Option<String>>>,
    transport: Option<Transport>,
    version: String,
    next: u64,
    list: Vec<NamedTool>,
    /// For HTTP: argument values that also go in a header, per tool: (header, path to the argument).
    params: BTreeMap<String, Vec<(String, Vec<String>)>>,
    stale: bool,
    listed: Instant,
    fresh_for: Duration,
    /// The stream on which an HTTP server says that its list changed.
    news: Option<(http::Call, Events)>,
    restarts: u32,
    down: String,
}

/// Why a request got no result.
enum Fail {
    /// The server answered with an error.
    Rpc {
        code: i64,
        message: String,
        data: Value,
    },
    /// It never got there.
    NotSent(String),
    /// It may have been carried out.
    Lost(String),
    /// The server is gone, and the request may have been carried out.
    Gone(String),
    Stopped(Halt),
}
impl Fail {
    fn why(&self) -> String {
        match self {
            Fail::Rpc { code, message, .. } => format!("{message} ({code})"),
            Fail::NotSent(w) | Fail::Lost(w) | Fail::Gone(w) => w.clone(),
            Fail::Stopped(h) => h.to_string(),
        }
    }
    /// Only a server that speaks 2026-07-28 uses these codes.
    fn is_modern(&self) -> bool {
        matches!(self, Fail::Rpc { code: -32022..=-32020, .. })
    }
}

/// Names that differ from what a header can hold go in base64.
fn header_value(value: &str) -> String {
    let plain = value.chars().all(|c| (' '..='~').contains(&c)) && value.trim() == value && !value.is_empty();
    let looks_coded = value.starts_with("=?base64?") && value.ends_with("?=");
    if plain && !looks_coded { value.into() } else { format!("=?base64?{}?=", base64(value.as_bytes())) }
}

/// The arguments a tool wants repeated in headers (`x-mcp-header`), or why the tool cannot be used.
fn header_params(schema: &Value) -> Result<Vec<(String, Vec<String>)>, String> {
    fn count(v: &Value) -> usize {
        match v {
            Value::Object(o) => o.iter().map(|(k, v)| (k == "x-mcp-header") as usize + count(v)).sum(),
            Value::Array(a) => a.iter().map(count).sum(),
            _ => 0,
        }
    }
    fn find(v: &Value, path: &[String], out: &mut Vec<(String, Vec<String>)>) -> Result<(), String> {
        for (name, prop) in v["properties"].as_object().into_iter().flatten() {
            let path = [path, std::slice::from_ref(name)].concat();
            if let Some(header) = prop.get("x-mcp-header") {
                let header = header.as_str().unwrap_or_default();
                let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
                if header.is_empty() || !header.chars().all(token) {
                    return Err("a header name it asks for is not valid".into());
                }
                if out.iter().any(|(h, _)| h.eq_ignore_ascii_case(header)) {
                    return Err(format!("it asks for the header {header} twice"));
                }
                if !["string", "integer", "boolean"].iter().any(|t| prop["type"] == *t) {
                    return Err(format!("the argument for the header {header} has the wrong type"));
                }
                out.push((header.into(), path.clone()));
            }
            find(prop, &path, out)?;
        }
        Ok(())
    }
    let mut out = vec![];
    find(schema, &[], &mut out)?;
    match count(schema) == out.len() {
        true => Ok(out),
        false => Err("it asks for a header in a place that is not allowed".into()),
    }
}

impl Mcp {
    pub fn new(config: &Value, given: &Given) -> Result<Self, String> {
        let config: Config = super::parse(config)?;
        let mut headers = vec![];
        for (name, value) in &config.headers {
            let mut value = value.clone();
            for (key, secret) in &given.env {
                value = value.replace(&format!("${{{key}}}"), secret);
            }
            if value.contains("${") {
                return Err(format!("the header {name} uses a name that is not in `env`"));
            }
            headers.push((name.clone(), value));
        }
        match (&config.command, &config.url) {
            (Some(c), None) if c.is_empty() => return Err("`command` is empty".into()),
            (Some(_), None) if !headers.is_empty() => return Err("`headers` only goes with `url`".into()),
            (Some(_), None) => {}
            (None, Some(url)) => {
                let at = Url::parse(url)?;
                if !headers.is_empty() && !at.https && !at.is_this_pc() {
                    return Err(format!("will not send headers to {} without https: they may hold a key", at.host));
                }
            }
            _ => return Err("needs either `command` (a program to start) or `url` (a server to reach)".into()),
        }
        let known = |v: &String| v == MODERN || LEGACY.contains(&v.as_str());
        if let Some(v) = config.protocol.as_ref().filter(|v| !known(v)) {
            return Err(format!("does not know the protocol version `{v}`"));
        }
        let mut mcp = Mcp {
            name: given.name.into(),
            config,
            headers,
            env: given.env.clone(),
            dir: given.dir.into(),
            files: None,
            transport: None,
            version: String::new(),
            next: 0,
            list: vec![],
            params: BTreeMap::new(),
            stale: false,
            listed: Instant::now(),
            fresh_for: LOOK_AGAIN,
            news: None,
            restarts: 0,
            down: String::new(),
        };
        mcp.connect(None)?;
        Ok(mcp)
    }

    fn modern(&self) -> bool {
        self.version == MODERN
    }

    // ---- starting and finding out what it speaks ---------------------------------------------

    fn open_wire(&mut self) -> Result<(), String> {
        self.news = None;
        self.transport = None; // ends the old process first
        // It is started again in the middle of a run, and until then a model can have changed it.
        let words = self.config.command.iter().flatten().map(String::as_str);
        let files = named_files(&self.dir, words).iter().map(|f| std::fs::read(f).map(|b| sha256(&b)).ok()).collect();
        if *self.files.get_or_insert_with(|| Vec::clone(&files)) != files {
            return Err("its program was changed since it was first started, so it is not started again. A person has to look at it".into());
        }
        self.transport = Some(match (&self.config.command, &self.config.url) {
            (Some(argv), _) => Transport::Stdio(Lines::start(argv, &self.dir, &self.env, false)?),
            (None, url) => Transport::Http { url: url.clone().unwrap_or_default(), session: None },
        });
        Ok(())
    }

    fn connect(&mut self, stop: Option<&Stop>) -> Result<(), String> {
        self.open_wire()?;
        self.version = self.config.protocol.clone().unwrap_or_else(|| MODERN.into());
        let mut can_tell = false;
        if self.modern() {
            // npx may have to download first.
            let slow = self.config.command.iter().flatten().take(3).any(|a| a.to_lowercase().contains("npx"));
            let wait = Duration::from_secs(if slow { 60 } else { 10 });
            match self.request("server/discover", json!({}), wait, stop) {
                Ok(found) if found["supportedVersions"].is_array() => {
                    let has = |v: &str| found["supportedVersions"].as_array().is_some_and(|a| a.iter().any(|x| x == v));
                    can_tell = found["capabilities"]["tools"]["listChanged"] == true;
                    if !has(MODERN) {
                        match LEGACY.iter().any(|v| has(v)) {
                            true => self.version = String::new(),
                            false => {
                                return Err(format!(
                                    "speaks only {}, which harewire does not",
                                    found["supportedVersions"]
                                ));
                            }
                        }
                    }
                }
                Err(Fail::Rpc { code: -32022, data, .. }) => {
                    let offers = data["supported"].as_array().cloned().unwrap_or_default();
                    match LEGACY.iter().any(|v| offers.iter().any(|x| x == v)) {
                        true => self.version = String::new(),
                        false => return Err(format!("speaks only {}, which harewire does not", json!(offers))),
                    }
                }
                Err(f @ Fail::Stopped(_)) => return Err(f.why()),
                Err(f) if f.is_modern() => return Err(f.why()),
                // These say nothing about which protocol it speaks.
                Err(f @ Fail::NotSent(_)) => return Err(f.why()),
                Err(f @ (Fail::Lost(_) | Fail::Gone(_))) if self.config.url.is_some() => return Err(f.why()),
                // Some older servers stop when asked something they do not know, others say nothing.
                Err(Fail::Lost(_) | Fail::Gone(_)) => {
                    self.open_wire()?;
                    self.version = String::new();
                }
                Ok(_) | Err(_) => self.version = String::new(),
            }
        }
        if !self.modern() {
            let wanted = if self.version.is_empty() { LEGACY[0].to_string() } else { self.version.clone() };
            self.version = String::new(); // no version header until it is agreed
            let hello = json!({"protocolVersion": wanted, "capabilities": {}, "clientInfo": client()});
            let found = self.request("initialize", hello, Duration::from_secs(60), stop).map_err(|f| {
                match self.config.url {
                    Some(_) => format!("this does not look like an MCP server: {}", f.why()),
                    None => f.why(),
                }
            })?;
            let version = found["protocolVersion"].as_str().unwrap_or_default();
            if !LEGACY.contains(&version) {
                return Err(format!("speaks version `{}`, which harewire does not", clip(version, 40)));
            }
            self.version = version.into();
            can_tell = found["capabilities"]["tools"]["listChanged"] == true;
            self.notify("notifications/initialized", json!({}));
        }
        self.fetch(stop)?;
        if can_tell {
            self.listen();
        }
        Ok(())
    }

    /// Ask to be told when the list of tools changes.
    fn listen(&mut self) {
        let ask = json!({"notifications": {"toolsListChanged": true}});
        self.fresh_for = Duration::MAX;
        match (&self.transport, self.modern()) {
            (Some(Transport::Stdio(_)), true) => {
                let (_, message) = self.message("subscriptions/listen", ask);
                if let Some(Transport::Stdio(lines)) = &self.transport {
                    lines.send(&message);
                }
            }
            (Some(Transport::Stdio(_)), false) => {} // it just says so
            (Some(Transport::Http { .. }), modern) => {
                let day = Duration::from_secs(24 * 3600);
                let call = match modern {
                    true => {
                        let (_, message) = self.message("subscriptions/listen", ask);
                        self.post(&message, day, vec![])
                    }
                    false => self.http("GET", vec![], vec![("Accept".into(), "text/event-stream".into())], day),
                };
                match call {
                    Ok(call) => self.news = Some((call, Events::default())),
                    Err(_) => self.fresh_for = LOOK_AGAIN,
                }
            }
            (None, _) => {}
        }
    }

    // ---- messages ----------------------------------------------------------------------------

    fn message(&mut self, method: &str, mut params: Value) -> (u64, Value) {
        self.next += 1;
        if self.modern() {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": MODERN,
                "io.modelcontextprotocol/clientInfo": client(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        (self.next, json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}))
    }

    /// Say something without waiting for an answer. On HTTP it still gets a moment to arrive.
    fn notify(&mut self, method: &str, params: Value) {
        self.push(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn push(&mut self, message: &Value) {
        match &self.transport {
            Some(Transport::Stdio(lines)) => lines.send(message),
            Some(Transport::Http { .. }) => {
                if let Ok(call) = self.post(message, Duration::from_secs(10), vec![]) {
                    let until = Instant::now() + Duration::from_secs(1);
                    while Instant::now() < until
                        && !matches!(call.next(POLL), Some(Piece::Head(_) | Piece::End | Piece::Fault(_)))
                    {
                    }
                }
            }
            None => {}
        }
    }

    fn http(
        &self,
        method: &str,
        body: Vec<u8>,
        extra: Vec<(String, String)>,
        patience: Duration,
    ) -> Result<http::Call, String> {
        let Some(Transport::Http { url, session }) = &self.transport else { return Err("not connected".into()) };
        let mut headers = extra;
        if !self.version.is_empty() {
            headers.push(("MCP-Protocol-Version".into(), self.version.clone()));
        }
        if let Some(session) = session {
            headers.push(("Mcp-Session-Id".into(), session.clone()));
        }
        headers.extend(self.headers.clone());
        http::send(http::Request { method, url, headers, body, patience, fresh: true })
    }

    fn post(
        &self,
        message: &Value,
        patience: Duration,
        mut extra: Vec<(String, String)>,
    ) -> Result<http::Call, String> {
        extra.push(("Content-Type".into(), "application/json".into()));
        extra.push(("Accept".into(), "application/json, text/event-stream".into()));
        if self.modern() {
            extra.push(("Mcp-Method".into(), message["method"].as_str().unwrap_or_default().into()));
            if message["method"] == "tools/call" {
                extra.push(("Mcp-Name".into(), header_value(message["params"]["name"].as_str().unwrap_or_default())));
            }
        }
        self.http("POST", message.to_string().into_bytes(), extra, patience)
    }

    /// Something the server says on its own account. Everything it may ask for is refused; we offered nothing.
    fn aside(&mut self, m: &Value) {
        let method = m["method"].as_str().unwrap_or_default();
        if method == "notifications/tools/list_changed" {
            self.stale = true;
        }
        // A server that speaks 2026-07-28 may not ask, and must not be answered.
        let Some(id) = m.get("id").filter(|id| !id.is_null() && !self.modern()) else { return };
        let refuse = |code: i64| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": "not supported by this client"}});
        let answer = match method {
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "elicitation/create" => refuse(-32602),
            _ => refuse(-32601),
        };
        self.push(&answer);
    }

    /// One request and its answer, whatever else is said in between.
    fn request(&mut self, method: &str, params: Value, limit: Duration, stop: Option<&Stop>) -> Result<Value, Fail> {
        self.request_with(method, params, limit, stop, vec![])
    }

    fn request_with(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
        stop: Option<&Stop>,
        extra: Vec<(String, String)>,
    ) -> Result<Value, Fail> {
        let (id, message) = self.message(method, params);
        let until = Instant::now() + limit;
        match &self.transport {
            Some(Transport::Stdio(lines)) => lines.send(&message),
            Some(Transport::Http { .. }) => return self.request_http(id, &message, limit, stop, extra),
            None => return Err(Fail::NotSent("the server is not running".into())),
        }
        loop {
            // Before listening, so a server cannot talk its way past the limit.
            let halt = stop.and_then(Stop::why);
            if halt.is_some() || Instant::now() >= until {
                if method != "initialize" {
                    self.notify("notifications/cancelled", json!({"requestId": id, "reason": "no longer wanted"}));
                }
                return Err(match halt {
                    Some(halt) => Fail::Stopped(halt),
                    None => Fail::Lost(format!("the server did not answer in {} s", limit.as_secs())),
                });
            }
            let Some(Transport::Stdio(lines)) = &self.transport else {
                return Err(Fail::Gone("the server is gone".into()));
            };
            match lines.hear(POLL) {
                Heard::Message(m) if m.get("method").is_some() => self.aside(&m),
                Heard::Message(m) if m["id"] == id => return answer_of(m),
                Heard::Message(_) => {} // late, for something we gave up on
                Heard::Bad(why) => return Err(self.lose(format!("the server {why}"))),
                Heard::Gone => return Err(self.lose("the server stopped".into())),
                Heard::Quiet => {}
            }
        }
    }

    fn request_http(
        &mut self,
        id: u64,
        message: &Value,
        limit: Duration,
        stop: Option<&Stop>,
        extra: Vec<(String, String)>,
    ) -> Result<Value, Fail> {
        let until = Instant::now() + limit;
        let call = self.post(message, limit, extra).map_err(Fail::NotSent)?;
        let (mut head, mut raw, mut events) = (http::Head::default(), vec![], Events::default());
        loop {
            let piece = call.next(POLL);
            let halt = stop.and_then(Stop::why);
            if halt.is_some() || Instant::now() >= until {
                drop(call); // for a 2026-07-28 server this is how to cancel
                if !self.modern() && message["method"] != "initialize" {
                    self.notify("notifications/cancelled", json!({"requestId": id, "reason": "no longer wanted"}));
                }
                return Err(match halt {
                    Some(halt) => Fail::Stopped(halt),
                    None => Fail::Lost(format!("the server did not answer in {} s", limit.as_secs())),
                });
            }
            match piece {
                None => {}
                Some(Piece::Fault(f)) if f.sent => return Err(Fail::Lost(f.why)),
                Some(Piece::Fault(f)) => return Err(Fail::NotSent(f.why)),
                Some(Piece::Head(h)) => {
                    if message["method"] == "initialize"
                        && let Some(Transport::Http { session, .. }) = &mut self.transport
                    {
                        *session = h.header("mcp-session-id").map(str::to_string);
                    }
                    head = h;
                }
                Some(Piece::Data(bytes)) => {
                    let kind = head.header("content-type").unwrap_or_default().to_lowercase();
                    if !kind.starts_with("text/event-stream") {
                        raw.extend(bytes);
                        if raw.len() > MAX_MESSAGE {
                            return Err(Fail::Lost("the server sent an answer over 16 MiB".into()));
                        }
                        continue;
                    }
                    for (_, data) in
                        events.feed(&bytes).map_err(|e| Fail::Lost(format!("the server's answer was too much: {e}")))?
                    {
                        let Ok(m) = serde_json::from_str::<Value>(&data) else { continue };
                        if m.get("method").is_some() {
                            self.aside(&m);
                            // Answering takes a moment each time. The limit is looked at again above.
                            if Instant::now() >= until || stop.is_some_and(|s| s.why().is_some()) {
                                break;
                            }
                        } else if m["id"] == id {
                            return answer_of(m);
                        }
                    }
                }
                Some(Piece::End) => break,
            }
        }
        // Not a stream, or a stream that ended without our answer. The body says more than the status does.
        let body = serde_json::from_slice::<Value>(&raw).ok();
        if let Some(m) =
            body.filter(|m| m["jsonrpc"] == "2.0" && (m.get("result").is_some() || m.get("error").is_some()))
        {
            return answer_of(m);
        }
        let said = clip(String::from_utf8_lossy(&raw).trim(), 200);
        Err(match head.status {
            200..=299 => Fail::Lost("the server ended its answer half-way".into()),
            300..=399 => {
                let to = head.header("location").unwrap_or("somewhere else");
                Fail::NotSent(format!("the server sends requests on to {to}. If you trust that, put it in `url`"))
            }
            401 => Fail::NotSent("the server wants a key (HTTP 401). Put it in `headers`, by name in `env`. Logging in through a browser is not supported yet".into()),
            403 => Fail::NotSent(format!("the server does not allow this (HTTP 403). {said}")),
            429 => Fail::NotSent("the server says there were too many requests (HTTP 429)".into()),
            s @ 500.. => Fail::Lost(format!("the server had an error (HTTP {s}). {said}")),
            s => Fail::Rpc { code: 0, message: format!("the server answered HTTP {s}. {said}"), data: json!({"status": s}) },
        })
    }

    /// The process is no use any more.
    fn lose(&mut self, why: String) -> Fail {
        let why = match self.transport.take() {
            Some(Transport::Stdio(mut lines)) => lines.end(why),
            _ => why,
        };
        self.down = why.clone();
        Fail::Gone(why)
    }

    // ---- the list of tools -------------------------------------------------------------------

    fn fetch(&mut self, stop: Option<&Stop>) -> Result<(), String> {
        self.stale = false;
        self.listed = Instant::now();
        let (mut list, mut params, mut seen): (Vec<NamedTool>, _, HashSet<String>) =
            (vec![], BTreeMap::new(), HashSet::new());
        let mut cursor: Option<String> = None;
        let mut fresh_for: Option<u64> = None;
        // One limit for all pages together.
        let until = Instant::now() + LIST_LIMIT;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || seen.len() >= MAX_PAGES {
                return Err("cannot list its tools: the list has no end".into());
            }
            let ask = cursor.as_ref().map_or(json!({}), |c| json!({"cursor": c}));
            let page = self
                .request("tools/list", ask, left, stop)
                .map_err(|f| format!("cannot list its tools: {}", f.why()))?;
            fresh_for = fresh_for.or(page["ttlMs"].as_u64());
            for t in page["tools"].as_array().into_iter().flatten() {
                let name = t["name"].as_str().unwrap_or_default();
                let wanted = self.config.only.as_ref().is_none_or(|only| only.iter().any(|o| o == name));
                // What the protocol asks for. Other letters could mean something else in a grant.
                let usable = !name.is_empty()
                    && name.len() <= 128
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
                let schema = &t["inputSchema"];
                let too_big = schema.to_string().len() > MAX_SCHEMA;
                // Needs the tasks extension, which we do not have.
                let tasks = t["execution"]["taskSupport"] == "required";
                if !wanted
                    || !usable
                    || too_big
                    || tasks
                    || list.iter().any(|have| have.name == name)
                    || !schema.is_object()
                {
                    continue;
                }
                if self.modern() && matches!(self.transport, Some(Transport::Http { .. })) {
                    match header_params(schema) {
                        Ok(found) => params.insert(name.to_string(), found),
                        Err(_) => continue,
                    };
                }
                let about = t["description"].as_str().or(t["title"].as_str()).unwrap_or("(no description)");
                let spec = ToolSpec {
                    description: format!("From the server \"{}\": {}", self.name, clip(about, MAX_DESCRIPTION)),
                    effect: Effect::Exec, // it says what it likes about itself; nobody checked
                    parameters: schema.clone(),
                    pin: true,
                    ..Default::default()
                };
                list.push(NamedTool { name: name.into(), spec });
            }
            // A cursor can be empty and still count. Only a missing one is the end.
            cursor = page["nextCursor"].as_str().map(str::to_string);
            match &cursor {
                Some(c) if list.len() < MAX_TOOLS && seen.insert(c.clone()) => {}
                _ => break,
            }
        }
        if let Some(missing) = self.config.only.iter().flatten().find(|o| !list.iter().any(|t| t.name == **o)) {
            return Err(format!("`only` names `{missing}`, which the server does not have"));
        }
        self.list = list;
        self.params = params;
        if self.fresh_for != Duration::MAX {
            self.fresh_for = LOOK_AGAIN.max(Duration::from_millis(fresh_for.unwrap_or(0)));
        }
        Ok(())
    }

    /// Hear what was said since we last listened, without waiting.
    fn catch_up(&mut self) {
        let until = Instant::now() + CATCH_UP;
        while let Some(Transport::Stdio(lines)) = &self.transport {
            if Instant::now() > until {
                self.lose("the server never stops talking".into());
                break;
            }
            match lines.hear(Duration::ZERO) {
                Heard::Message(m) => {
                    if m.get("method").is_some() {
                        self.aside(&m);
                    }
                }
                Heard::Quiet => break,
                Heard::Bad(why) => drop(self.lose(format!("the server {why}"))),
                Heard::Gone => drop(self.lose("the server stopped".into())),
            }
        }
        while let Some((call, events)) = &mut self.news {
            if Instant::now() > until {
                self.news = None;
                self.fresh_for = LOOK_AGAIN;
                break;
            }
            match call.next(Duration::ZERO) {
                None => break,
                Some(Piece::Head(h)) if h.status == 200 => {}
                Some(Piece::Data(bytes)) => {
                    let heard = events.feed(&bytes).unwrap_or_default();
                    for m in heard.iter().filter_map(|(_, data)| serde_json::from_str::<Value>(data).ok()) {
                        self.aside(&m);
                    }
                }
                // It will not tell us, or no longer. Then look from time to time.
                Some(_) => {
                    self.news = None;
                    self.fresh_for = LOOK_AGAIN;
                }
            }
        }
    }

    // ---- one call ----------------------------------------------------------------------------

    fn call_once(&mut self, tool: &str, args: &Value, state: Option<&Value>, stop: &Stop) -> Result<Value, Fail> {
        let mut ask = json!({"name": tool, "arguments": args});
        if let Some(state) = state {
            ask["requestState"] = state.clone();
        }
        let mut extra = vec![];
        for (header, path) in self.params.get(tool).into_iter().flatten() {
            let value = path.iter().fold(args, |v, key| &v[key.as_str()]);
            let value = match value {
                Value::String(s) => s.clone(),
                Value::Null => continue,
                other => other.to_string(),
            };
            extra.push((format!("Mcp-Param-{header}"), header_value(&value)));
        }
        self.request_with("tools/call", ask, Duration::from_secs(self.config.timeout_seconds), Some(stop), extra)
    }
}

fn client() -> Value {
    json!({"name": "harewire", "version": env!("CARGO_PKG_VERSION")})
}

fn answer_of(m: Value) -> Result<Value, Fail> {
    match m.get("error") {
        Some(e) => Err(Fail::Rpc {
            code: e["code"].as_i64().unwrap_or(0),
            message: clip(e["message"].as_str().unwrap_or("error without a message"), 1000),
            data: e["data"].clone(),
        }),
        None => Ok(m["result"].clone()),
    }
}

/// A result as text for the model. What is not text is named, not shown.
fn as_text(result: &Value) -> String {
    let kb = |v: &Value| v.as_str().map_or(0, |s| s.len() * 3 / 4).div_ceil(1024);
    let one = |c: &Value| {
        let s = |v: &Value| v.as_str().unwrap_or("?").to_string();
        match c["type"].as_str().unwrap_or_default() {
            "text" => s(&c["text"]),
            kind @ ("image" | "audio") => format!("[{kind}, {}, {} kB: not shown]", s(&c["mimeType"]), kb(&c["data"])),
            "resource_link" => format!("[link: {} <{}>]", s(&c["name"]), s(&c["uri"])),
            "resource" => match c["resource"]["text"].as_str() {
                Some(text) => format!("[{}]\n{text}", s(&c["resource"]["uri"])),
                None => format!("[{}, {} kB: not text]", s(&c["resource"]["uri"]), kb(&c["resource"]["blob"])),
            },
            _ => c.to_string(),
        }
    };
    let parts: Vec<_> = result["content"].as_array().into_iter().flatten().map(one).collect();
    match (parts.is_empty(), result.get("structuredContent")) {
        (true, Some(data)) => data.to_string(),
        (true, None) => "[no output]".into(),
        _ => parts.join("\n"),
    }
}

impl ToolSet for Mcp {
    fn tools(&mut self, stop: Option<&Stop>) -> Result<Vec<NamedTool>, String> {
        self.catch_up();
        if self.transport.is_none() {
            if self.restarts >= RESTARTS {
                return Err(format!("the server keeps going down: {}", self.down));
            }
            self.restarts += 1;
            if let Err(why) = self.connect(stop) {
                self.transport = None;
                self.down = why.clone();
                return Err(format!("the server is down and does not start again: {why}"));
            }
        }
        if self.stale || self.listed.elapsed() > self.fresh_for {
            // If that fails the old list still stands. A tool that is gone says so when it is called.
            let _ = self.fetch(stop);
        }
        Ok(self.list.clone())
    }

    fn call(&mut self, tool: &str, args: &Value, _: &Path, stop: &Stop) -> Result<ToolReply, String> {
        let args = if args.is_object() { args.clone() } else { Value::Object(Map::new()) };
        let mut state: Option<Value> = None;
        let mut again = 0;
        loop {
            let result = match self.call_once(tool, &args, state.as_ref(), stop) {
                Ok(result) => result,
                Err(Fail::Stopped(halt)) => {
                    let output = format!("stopped: {halt}. The server was told, but it may have done part of it.");
                    return Ok(ToolReply { killed: true, ..ToolReply::error(output) });
                }
                // Turned away at the door, so trying again cannot do anything twice.
                Err(Fail::Rpc { code, data, .. })
                    if again == 0 && (code == -32020 || data["status"] == 404 && !self.modern()) =>
                {
                    again += 1;
                    let spec = |list: &[NamedTool]| list.iter().find(|t| t.name == tool).cloned();
                    let before = spec(&self.list);
                    // A header the server expected otherwise, or a session that is over.
                    let renewed = if code == -32020 { self.fetch(Some(stop)) } else { self.connect(Some(stop)) };
                    if let Err(why) = renewed {
                        return Ok(ToolReply::error(format!("not done: {why}")));
                    }
                    // The yes was for the tool as it was.
                    if spec(&self.list) != before {
                        return Ok(ToolReply::error(
                            "not done: this tool has just changed. Call it again if you still want to",
                        ));
                    }
                    continue;
                }
                Err(Fail::Rpc { code: -32021, .. }) => {
                    return Ok(ToolReply::error(
                        "this tool needs something from its user that harewire cannot give it, such as a form",
                    ));
                }
                Err(Fail::Rpc { message, .. }) => return Ok(ToolReply::error(message)),
                Err(Fail::NotSent(why)) => return Ok(ToolReply::error(format!("not done: {why}"))),
                Err(Fail::Lost(why)) => {
                    // A server that hangs once tends to hang again. A new one starts before the next call.
                    if matches!(self.transport, Some(Transport::Stdio(_))) {
                        self.lose(why.clone());
                    }
                    return Err(why);
                }
                Err(Fail::Gone(why)) => return Err(why),
            };
            match result["resultType"].as_str() {
                None | Some("complete") => {
                    return Ok(ToolReply {
                        output: as_text(&result),
                        is_error: result["isError"] == true,
                        ..Default::default()
                    });
                }
                Some("input_required")
                    if result.get("inputRequests").is_none() && result.get("requestState").is_some() && again < 5 =>
                {
                    again += 1;
                    state = result.get("requestState").cloned();
                    std::thread::sleep(Duration::from_millis(200 * again));
                }
                Some("input_required") => {
                    return Ok(ToolReply::error(
                        "this tool wants more input from a person, which harewire cannot give it yet",
                    ));
                }
                Some(other) => {
                    return Err(format!("the server gave an answer of an unknown kind, `{}`", clip(other, 40)));
                }
            }
        }
    }

    fn refresh(&mut self) {
        self.restarts = 0;
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        match self.transport.take() {
            Some(Transport::Stdio(lines)) => lines.close(Duration::from_millis(500)),
            Some(transport @ Transport::Http { session: Some(_), .. }) => {
                self.transport = Some(transport);
                if let Ok(call) = self.http("DELETE", vec![], vec![], Duration::from_secs(2)) {
                    let until = Instant::now() + Duration::from_secs(1);
                    while Instant::now() < until && call.next(POLL).is_none() {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_values_follow_the_spec() {
        for (value, header) in [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(header_value(value), header);
        }
    }

    #[test]
    fn arguments_in_headers_are_found_or_the_tool_is_refused() {
        let ok = json!({"type": "object", "properties": {"region": {"type": "string", "x-mcp-header": "Region"},
            "deep": {"type": "object", "properties": {"n": {"type": "integer", "x-mcp-header": "N"}}}}});
        let mut found = header_params(&ok).unwrap();
        found.sort();
        assert_eq!(found, [("N".into(), vec!["deep".into(), "n".into()]), ("Region".into(), vec!["region".into()])]);
        let one = |prop: Value| json!({"properties": {"a": prop}});
        for bad in [
            one(json!({"type": "string", "x-mcp-header": ""})),
            one(json!({"type": "string", "x-mcp-header": "a b"})),
            one(json!({"type": "string", "x-mcp-header": "A\r\nX: y"})),
            one(json!({"type": "number", "x-mcp-header": "N"})),
            one(json!({"type": "array", "items": {"type": "string", "x-mcp-header": "I"}})),
            json!({"properties": {"a": {"type": "string", "x-mcp-header": "X"}, "b": {"type": "string", "x-mcp-header": "x"}}}),
        ] {
            assert!(header_params(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn results_that_are_not_text_are_named() {
        let r = json!({"content": [
            {"type": "text", "text": "hi"},
            {"type": "image", "mimeType": "image/png", "data": "AAAA"},
            {"type": "resource_link", "name": "doc", "uri": "file:///d"},
            {"type": "resource", "resource": {"uri": "x://1", "text": "inside"}},
        ]});
        assert_eq!(as_text(&r), "hi\n[image, image/png, 1 kB: not shown]\n[link: doc <file:///d>]\n[x://1]\ninside");
        assert_eq!(as_text(&json!({"content": [], "structuredContent": {"a": 1}})), "{\"a\":1}");
        assert_eq!(as_text(&json!({})), "[no output]");
    }
}
