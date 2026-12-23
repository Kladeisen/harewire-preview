//! `loop.native`: our own agent loop for any OpenAI-compatible chat endpoint. No Node, no SDK.
//!
//! The conversation is the core's `story`, turned into messages before every call. A tool call and its
//! answer are one entry there, so shortening a long conversation cannot tear them apart, and a resumed
//! run sends the same bytes as the one that was interrupted.

use crate::http::{self, Events, Piece};
use crate::model::Model;
use harewire_core::assembly::Given;
use harewire_core::contract::*;
use harewire_core::proc::POLL;
use harewire_core::run::now_ms;
use harewire_core::stdio::clip;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const MAX_TRIES: u32 = 6;
/// Longer than this and it is not a hiccup but a limit that is used up.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    model: Model,
    /// Without a single byte for this long, the provider counts as gone.
    #[serde(default = "three_minutes")]
    patience_seconds: u64,
    /// The first wait before trying again; it doubles each time.
    #[serde(default = "one_second")]
    retry_ms: u64,
}
fn three_minutes() -> u64 {
    180
}
fn one_second() -> u64 {
    1000
}

pub struct Native {
    config: Config,
    key: Option<String>,
    trim: Trim,
    /// Tokens the provider counted for each one we guessed.
    scale: f64,
    /// The provider wants a (possibly empty) `reasoning_content` on every reply of the model.
    wants_reasoning: bool,
}

impl Native {
    pub fn new(config: &Value, given: &Given) -> Result<Self, String> {
        let config: Config = super::parse(config)?;
        let url = http::Url::parse(&config.model.url)?;
        let key =
            match &config.model.key_env {
                None => None,
                Some(name) => {
                    let found = given.env.iter().find(|(n, _)| n == name).map(|(_, v)| v.trim().to_string());
                    Some(found.ok_or_else(|| {
                        format!("`key_env` names {name}, so {name} must also be in this plugin's `env`")
                    })?)
                }
            };
        if key.is_some() && !url.https && !url.is_this_pc() {
            return Err(format!("will not send a key to {} without https", url.host));
        }
        Ok(Native { config, key, trim: Trim::default(), scale: 1.0, wants_reasoning: false })
    }
}

// ---- the conversation as messages ----------------------------------------------------------

/// What is left out to save room. Counts entries of the story, so it stays right as the story grows.
#[derive(Clone, Default, PartialEq, Debug)]
struct Trim {
    /// The conversation this belongs to.
    run: String,
    /// Long tool results and arguments before this entry are shortened.
    short: usize,
    /// Entries before this one are left out, except the goal, the current request and the latest check feedback.
    cut: usize,
}

const SHORT: usize = 300;

fn shorten(text: &str) -> String {
    match text.len() > 2 * SHORT {
        true => format!("{}\n[shortened to save room; run the tool again if you need the rest]", clip(text, SHORT)),
        false => text.to_string(),
    }
}

fn shorten_args(args: &Value) -> Value {
    match args {
        Value::String(s) => shorten(s).into(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), shorten_args(v))).collect()),
        Value::Array(a) => a.iter().map(shorten_args).collect(),
        other => other.clone(),
    }
}

/// Tool names go out in the form models accept; ids from other loops may hold other characters too.
fn wire_id(call: &str) -> String {
    call.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

fn messages(instructions: &str, story: &[Entry], trim: &Trim, tools: &[ToolInfo], wants_reasoning: bool) -> Vec<Value> {
    let last_message = story.iter().rposition(|e| matches!(e, Entry::Person { .. })).unwrap_or(0);
    let request = story.iter().rposition(|e| matches!(e, Entry::Person { from_checks: false, .. })).unwrap_or(0);
    let mut out = vec![json!({"role": "system", "content": instructions})];
    let mut gap = false;
    for (i, entry) in story.iter().enumerate() {
        if i > 0 && i < trim.cut && i != request && i != last_message {
            gap = true;
            continue;
        }
        if std::mem::take(&mut gap) {
            out.push(json!({"role": "user", "content": "[Earlier parts of this conversation were left out here to save room.]"}));
        }
        match entry {
            Entry::Person { text, .. } => out.push(json!({"role": "user", "content": text})),
            // Cut off after it asked for tools and before the first one ran: as if it had not spoken.
            Entry::Model { wants, calls, .. } if *wants > 0 && calls.is_empty() => {}
            Entry::Model { text, own, calls, .. } => {
                let mut message = json!({"role": "assistant", "content": text});
                let field = own.as_ref().and_then(|o| o["field"].as_str()).unwrap_or("reasoning_content");
                match own.as_ref().and_then(|o| o["reasoning"].as_str()) {
                    Some(reasoning) => message[field] = reasoning.into(),
                    None if wants_reasoning => message[field] = "".into(),
                    None => {}
                }
                let short = i < trim.short;
                if !calls.is_empty() {
                    let name =
                        |id: &str| tools.iter().find(|t| t.id == id).map_or_else(|| wire_id(id), |t| t.name.clone());
                    let call = |c: &PastCall| {
                        let args = match &c.args {
                            Value::Object(_) if short => shorten_args(&c.args),
                            Value::Object(_) => c.args.clone(),
                            broken => json!({"not_valid_json": shorten_args(broken)}),
                        };
                        json!({"id": wire_id(&c.call), "type": "function",
                            "function": {"name": name(&c.tool), "arguments": args.to_string()}})
                    };
                    message["tool_calls"] = calls.iter().map(call).collect();
                }
                out.push(message);
                for c in calls {
                    let output = if short { shorten(&c.output) } else { c.output.clone() };
                    out.push(json!({"role": "tool", "tool_call_id": wire_id(&c.call), "content": output}));
                }
            }
        }
    }
    out
}

/// A guess at the tokens in some JSON. Good to about a quarter either way; `scale` corrects it.
fn guess(value: &Value) -> u64 {
    match value {
        Value::String(s) => (s.len() as u64).div_ceil(4) + 1,
        Value::Array(a) => a.iter().map(guess).sum::<u64>() + 2,
        Value::Object(o) => o.iter().map(|(k, v)| (k.len() as u64).div_ceil(4) + guess(v) + 1).sum::<u64>() + 2,
        _ => 1,
    }
}

/// Leave out as little as gets the conversation under `limit`, oldest first. When something has to go, go down to
/// half: the provider's cache starts over each time the beginning changes, so it should change rarely.
fn fit(story: &[Entry], trim: &mut Trim, limit: u64, size: impl Fn(&Trim) -> u64) -> Result<(), String> {
    if size(trim) <= limit {
        return Ok(());
    }
    // The last two replies of the model, with their results, are what it is working on.
    let recent =
        story.iter().enumerate().rev().filter(|(_, e)| matches!(e, Entry::Model { .. })).nth(1).map_or(0, |(i, _)| i);
    while trim.short < recent {
        trim.short += 1;
        if size(trim) <= limit / 2 {
            return Ok(());
        }
    }
    while trim.cut < recent {
        trim.cut += 1;
        if size(trim) <= limit / 2 {
            return Ok(());
        }
    }
    match size(trim) <= limit {
        true => Ok(()),
        false => Err(format!(
            "this conversation does not fit the model any more (about {} tokens, room for {limit}). \
             Start a new one, or raise `context` for this model",
            size(trim)
        )),
    }
}

// ---- one model call ------------------------------------------------------------------------

#[derive(Default, Debug)]
struct Reply {
    text: String,
    reasoning: String,
    field: String,
    calls: Vec<ToolCall>,
    finish: Option<String>,
    usage: Option<Value>,
}

#[derive(Default, Debug)]
struct ToolCall {
    index: Option<u64>,
    id: String,
    name: String,
    args: String,
}

enum Trouble {
    Halted(Halt),
    /// Worth trying again, after this long if the provider said so.
    Passing(String, Option<Duration>),
    TooLong(String),
    /// It insists on `reasoning_content`, also where there was none.
    WantsReasoning,
    /// Trying again would not help. Something a person has to put right.
    Fatal(String),
    /// Trying again now would not help. It is the provider's doing.
    Closed(String),
}
impl From<Halt> for Trouble {
    fn from(h: Halt) -> Self {
        Trouble::Halted(h)
    }
}

impl Reply {
    /// Take in one streamed chunk, or a whole answer from a server that does not stream.
    fn take(&mut self, chunk: &Value, host: &mut dyn Host) -> Result<(), Trouble> {
        if chunk["usage"].is_object() {
            self.usage = Some(chunk["usage"].clone());
        }
        if let Some(e) = chunk.get("error").filter(|e| !e.is_null()) {
            return Err(Trouble::Passing(format!("the provider broke off: {}", error_text(e)), None));
        }
        let choice = &chunk["choices"][0];
        if let Some(finish) = choice["finish_reason"].as_str().filter(|f| !f.is_empty()) {
            // The same few ends, in the words of different servers.
            let finish = finish.to_lowercase();
            self.finish = Some(match finish.as_str() {
                "end" | "end_turn" | "eos" | "eos_token" | "stop_sequence" | "complete" | "completed" => "stop".into(),
                "max_tokens" | "max_output_tokens" | "model_length" => "length".into(),
                "tool_use" => "tool_calls".into(),
                _ => finish,
            });
        }
        let delta = if choice["delta"].is_object() { &choice["delta"] } else { &choice["message"] };
        for field in ["reasoning_content", "reasoning"] {
            if let Some(t) = delta[field].as_str().filter(|t| !t.is_empty()) {
                self.reasoning += t;
                self.field = field.to_string();
                host.live(Live::Thinking(t.to_string()));
                break;
            }
        }
        if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.text += t;
            host.live(Live::Text(t.to_string()));
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            host.live(Live::Thinking(String::new())); // still busy
            let (index, id) = (call["index"].as_u64(), call["id"].as_str().unwrap_or_default());
            // Pieces of one call share an index. Without one, a new id means a new call.
            let at = match index {
                Some(_) => self.calls.iter().position(|c| c.index == index),
                None if id.is_empty() => self.calls.len().checked_sub(1),
                None => self.calls.iter().position(|c| c.id == id),
            };
            let at = at.unwrap_or_else(|| {
                self.calls.push(ToolCall { index, ..Default::default() });
                self.calls.len() - 1
            });
            let known = &mut self.calls[at];
            if known.id.is_empty() {
                known.id = id.to_string();
            }
            if known.name.is_empty() {
                known.name = call["function"]["name"].as_str().unwrap_or_default().to_string();
            }
            match &call["function"]["arguments"] {
                Value::String(s) => known.args += s,
                Value::Null => {}
                whole => known.args = whole.to_string(), // some local servers send an object
            }
        }
        Ok(())
    }

    /// Did the model end this itself, or reach the output limit? If something else ended it, such as a filter, it is a piece of an answer,
    /// however sensible it looks.
    fn ended(&self) -> Result<(), Trouble> {
        let why = match self.finish.as_deref() {
            None | Some("stop" | "tool_calls" | "function_call" | "length") => return Ok(()),
            Some(why) => why,
        };
        let says = format!("the provider ended the answer early (`{}`), so it is not used", clip(why, 100));
        Err(match why {
            "error" | "network_error" | "insufficient_system_resource" => Trouble::Passing(says, None),
            _ => Trouble::Closed(says + ". Ask in other words, or with another model"),
        })
    }
}

/// What went in, what came out, and whether a part of that is a guess. 0 is what the provider did not say. It can leave out a count and
/// still give the total, and the total can be more than the two, because some count the thinking only there. `loop-pi.mjs` has the same.
fn counted(input: u64, output: u64, thought: u64, total: u64, guess: (u64, u64)) -> (u64, u64, bool) {
    match (input, output) {
        (0, 0) if total > 0 => (total - guess.1.min(total), guess.1.min(total), true),
        (0, 0) => (guess.0, guess.1, true),
        (0, _) if total > output => (total - output, output, false),
        (0, _) => (guess.0, output, true),
        (_, 0) if total > input => (input, total - input, false),
        (_, 0) => (input, guess.1, guess.1 > 0),
        _ => {
            let output_of_total = total.saturating_sub(input);
            (input, output.max(output_of_total), output_of_total > output.saturating_add(thought))
        }
    }
}

/// The readable part of a provider's error, whatever its shape.
fn error_text(e: &Value) -> String {
    let message =
        [&e["message"], &e["error"]["message"], &e["error"], &e["detail"], e].into_iter().find_map(Value::as_str);
    clip(message.unwrap_or(&e.to_string()).trim(), 500)
}

impl Native {
    fn call(&self, body: &Value, session: &str, host: &mut dyn Host, reply: &mut Reply) -> Result<(), Trouble> {
        let model = &self.config.model;
        let mut headers = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Accept".into(), "text/event-stream, application/json".into()),
        ];
        if let Some(key) = &self.key {
            headers.push(("Authorization".into(), format!("Bearer {key}")));
        }
        if let Some(name) = &model.session_header {
            headers.push((name.clone(), session.to_string()));
        }
        headers.extend(model.headers.clone());
        let url = format!("{}/chat/completions", model.url.trim_end_matches('/'));
        let patience = Duration::from_secs(self.config.patience_seconds);
        let body = body.to_string().into_bytes();
        let request = http::Request { method: "POST", url: &url, headers, body, patience, fresh: false };
        let call = http::send(request).map_err(Trouble::Fatal)?;

        let (mut head, mut raw, mut events) = (None, vec![], Events::default());
        let mut finished = false;
        loop {
            if let Some(halt) = host.stop().why() {
                return Err(halt.into()); // dropping `call` hangs up
            }
            match call.next(POLL) {
                None => {}
                Some(Piece::Head(h)) => head = Some(h),
                // A server on this PC that is not started will not start by waiting.
                Some(Piece::Fault(f)) if !f.sent && model.is_local() => return Err(Trouble::Fatal(f.why)),
                Some(Piece::Fault(f)) => return Err(Trouble::Passing(f.why, None)),
                Some(Piece::Data(bytes)) => {
                    let streaming = head.as_ref().is_some_and(|h: &http::Head| {
                        h.status == 200 && h.header("content-type").is_some_and(|t| t.starts_with("text/event-stream"))
                    });
                    if !streaming {
                        raw.extend(bytes);
                        if raw.len() > 16 << 20 {
                            return Err(Trouble::Closed("the provider sent an answer over 16 MiB".into()));
                        }
                        continue;
                    }
                    for (_, data) in events.feed(&bytes).map_err(Trouble::Closed)? {
                        if data.trim() == "[DONE]" {
                            finished = true;
                            continue;
                        }
                        let chunk = serde_json::from_str(&data).map_err(|_| {
                            Trouble::Passing(
                                format!("the provider sent something that is not JSON: {}", clip(&data, 100)),
                                None,
                            )
                        })?;
                        reply.take(&chunk, host)?;
                    }
                }
                Some(Piece::End) => break,
            }
        }
        let head = head.ok_or_else(|| Trouble::Passing("the provider hung up without an answer".into(), None))?;
        if head.status != 200 {
            return Err(self.refused(&head, &raw));
        }
        if !raw.is_empty() {
            let whole = serde_json::from_slice(&raw).map_err(|_| {
                Trouble::Fatal(format!("{url} did not answer like a chat endpoint. Check `url` for this model"))
            })?;
            reply.take(&whole, host)?;
            finished = true;
        }
        // A stream that just stops is a broken one, however sensible the text so far looks.
        if !finished && reply.finish.is_none() {
            return Err(Trouble::Passing("the answer broke off in the middle".into(), None));
        }
        reply.ended()
    }

    /// Say in plain words what an HTTP error means and what to do about it.
    fn refused(&self, head: &http::Head, raw: &[u8]) -> Trouble {
        let model = &self.config.model;
        let body = String::from_utf8_lossy(raw);
        let (said, context_exceeded) = match serde_json::from_str::<Value>(&body) {
            Ok(v) => {
                let error = v.get("error").unwrap_or(&v);
                // The readable message can omit the reason given by the code.
                let code = error["code"].as_str().or_else(|| v["code"].as_str());
                (error_text(error), code.is_some_and(|s| s.eq_ignore_ascii_case("context_length_exceeded")))
            }
            Err(_) => (clip(body.trim(), 200), false),
        };
        let said = if said.is_empty() { String::new() } else { format!(" It said: {said}") };
        let low = said.to_lowercase();
        let status = head.status;
        match status {
            400 | 413
                if context_exceeded
                    || [
                        "context length",
                        "context_length",
                        "exceeds the context window",
                        "exceeds the available context size",
                        "too long",
                        "too many tokens",
                        "maximum context",
                        "too large",
                    ]
                    .iter()
                    .any(|w| low.contains(w)) =>
            {
                Trouble::TooLong(said)
            }
            400 if low.contains("reasoning_content") && !self.wants_reasoning => Trouble::WantsReasoning,
            401 | 403 => {
                let key = match &model.key_env {
                    Some(name) => format!("the key {name} (store another with: harewire key {name})"),
                    None => "us, and no key is set for this model".into(),
                };
                Trouble::Fatal(format!("the provider refused {key}, HTTP {status}.{said}"))
            }
            402 => Trouble::Fatal(format!("the provider wants payment, HTTP 402.{said}")),
            404 => Trouble::Fatal(format!("the provider has no `{}` at {}, HTTP 404.{said}", model.model, model.url)),
            300..=399 => Trouble::Fatal(format!(
                "{} sends requests on to {}. If you trust that, put it in `url`",
                model.url,
                head.header("location").unwrap_or("somewhere else")
            )),
            408 | 409 | 425 | 429 | 500.. => {
                let wait = head.header("retry-after").and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| *s >= 0.0);
                let wait = wait.map(|s| Duration::from_secs_f64(s.min(1e7)));
                let used_up = status == 429
                    && ["quota", "insufficient", "usage limit", "limit reached", "out of credit"]
                        .iter()
                        .any(|w| low.contains(w));
                match wait {
                    Some(w) if w > LONGEST_WAIT => Trouble::Closed(format!(
                        "the provider says to wait {} minutes, HTTP {status}.{said}",
                        w.as_secs().div_ceil(60)
                    )),
                    _ if used_up => Trouble::Closed(format!("the plan's limit is used up, HTTP {status}.{said}")),
                    _ if status == 429 => Trouble::Passing(format!("too many requests, HTTP 429.{said}"), wait),
                    _ => Trouble::Passing(format!("the provider has trouble, HTTP {status}.{said}"), wait),
                }
            }
            _ => Trouble::Fatal(format!("the provider refused the request, HTTP {status}.{said}")),
        }
    }

    /// One reply of the model, through hiccups and too-long conversations.
    fn reply(
        &mut self,
        job: &Job,
        story: &[Entry],
        tools: &mut Vec<ToolInfo>,
        host: &mut dyn Host,
    ) -> Result<(Reply, u64), LoopError> {
        let model = self.config.model.clone();
        let instructions = job.instructions.as_deref().unwrap_or(crate::INSTRUCTIONS);
        if self.trim.run != job.run {
            self.trim = Trim { run: job.run.clone(), ..Default::default() };
        }
        // Never more than half of a small model's window: servers refuse a request that cannot fit.
        let cap = model.max_output.unwrap_or(32_000.min(model.context / 2));
        let mut limit = model.context.saturating_sub(cap.min(model.context / 2));
        let mut tries = 0;
        loop {
            tries += 1;
            let step = host.step()?;
            if let Some(new) = step.tools {
                *tools = new;
            }
            let offered: Vec<Value> = tools.iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.parameters}}))
                .collect();
            let offered_size = offered.iter().map(guess).sum::<u64>();
            let (scale, wants_reasoning) = (self.scale, self.wants_reasoning);
            let render = |trim: &Trim| messages(instructions, story, trim, tools, wants_reasoning);
            let size =
                |trim: &Trim| ((render(trim).iter().map(guess).sum::<u64>() + offered_size) as f64 * scale) as u64;
            fit(story, &mut self.trim, limit, size).map_err(|why| LoopError::Because(Fault::Setup, why))?;
            let guessed = size(&self.trim);
            let mut body = json!({"model": model.model, "messages": render(&self.trim), "stream": true,
                "stream_options": {"include_usage": true}});
            if !offered.is_empty() {
                body["tools"] = json!(offered);
            }
            for (k, v) in &model.extra {
                body[k] = v.clone();
            }
            body["max_tokens"] = step.tokens_left.unwrap_or(cap).min(cap).into();
            let mut reply = Reply::default();
            let result = self.call(&body, &job.run, host, &mut reply);
            // It came to an end, so it has a price, also if nobody says which.
            if result.is_err() && (reply.usage.is_some() || reply.finish.is_some()) {
                let used = self.used(&reply, guessed);
                host.said(&Said {
                    text: std::mem::take(&mut reply.text),
                    used: Some(used),
                    incomplete: Some("interrupted".into()),
                    ..Said::default()
                })?;
            }
            let (why, wait) = match result {
                Ok(()) => return Ok((reply, guessed)),
                Err(Trouble::Halted(h)) => return Err(h.into()),
                Err(Trouble::WantsReasoning) => {
                    self.wants_reasoning = true;
                    continue;
                }
                Err(Trouble::TooLong(said)) if tries < MAX_TRIES && limit > 2000 => {
                    // It knows its own limit better than the config does.
                    limit = limit.min(guessed) / 2;
                    host.note(
                        &json!({"text": format!("the conversation was too long for the model, shortening it.{said}")}),
                    )?;
                    continue;
                }
                Err(Trouble::TooLong(said)) => {
                    let why = format!("the conversation is too long for the model.{said}");
                    return Err(LoopError::Because(Fault::Setup, why));
                }
                Err(Trouble::Fatal(why)) => return Err(LoopError::Because(Fault::Setup, why)),
                Err(Trouble::Closed(why)) => return Err(LoopError::Because(Fault::Provider, why)),
                Err(Trouble::Passing(why, wait)) => (why, wait),
            };
            if tries >= MAX_TRIES {
                let why = format!("{why}. Gave up after {tries} tries");
                return Err(LoopError::Because(Fault::Provider, why));
            }
            let wait = wait.unwrap_or(Duration::from_millis(self.config.retry_ms << (tries - 1)));
            host.live(Live::Retry(why.clone()));
            host.note(&json!({"text": format!("{why}. Trying again in {:.1} s", wait.as_secs_f64()),
                "retry": {"n": tries + 1, "of": MAX_TRIES, "wait_ms": wait.as_millis() as u64, "why": why}}))?;
            let until = Instant::now() + wait;
            while Instant::now() < until {
                if let Some(halt) = host.stop().why() {
                    return Err(halt.into());
                }
                std::thread::sleep(POLL.min(wait));
            }
        }
    }

    /// Tokens and money of one reply. What the provider does not say is guessed and marked as a guess.
    fn used(&mut self, reply: &Reply, guessed: u64) -> Used {
        let model = &self.config.model;
        let number = |v: &Value| v.as_u64();
        let usage = reply.usage.clone().unwrap_or(Value::Null);
        let told = |v: &Value| number(v).unwrap_or(0);
        let sent = told(&usage["prompt_tokens"]);
        if sent > 0 && guessed > 0 {
            self.scale = (self.scale * sent as f64 / guessed as f64).clamp(0.25, 4.0);
        }
        let args: usize = reply.calls.iter().map(|c| c.args.len() + c.name.len()).sum();
        let written = ((reply.text.len() + reply.reasoning.len() + args) as u64).div_ceil(4);
        let thought = told(&usage["completion_tokens_details"]["reasoning_tokens"]);
        let (input, output, estimated) =
            counted(sent, told(&usage["completion_tokens"]), thought, told(&usage["total_tokens"]), (guessed, written));
        let cached = [
            &usage["prompt_tokens_details"]["cached_tokens"],
            &usage["prompt_cache_hit_tokens"],
            &usage["cached_tokens"],
        ];
        let cached = cached.into_iter().find_map(number).unwrap_or(0).min(input);
        let usd = match &model.price {
            Some(price) => Some(price.cost(input, cached, output, now_ms())),
            // Only if it is a real amount: a plan that charges nothing extra is not the same as free.
            None => usage["cost"].as_f64().filter(|c| *c > 0.0),
        };
        Used { model: model.model.clone(), input, cached, output, usd, estimated }
    }
}

impl LoopPlugin for Native {
    fn run(&mut self, job: &Job, host: &mut dyn Host) -> Result<String, LoopError> {
        let mut story = job.story.clone();
        let mut tools = job.tools.clone();
        // It had answered; only the ending was lost.
        if let Some(Entry::Model { text, wants: 0, calls, .. }) = story.last()
            && calls.is_empty()
        {
            return Ok(text.clone());
        }
        loop {
            let (reply, guessed) = self.reply(job, &story, &mut tools, host)?;
            let used = self.used(&reply, guessed);
            let wants = reply.calls.len() as u32;
            let cut_off = reply.finish.as_deref() == Some("length");
            let own =
                (!reply.reasoning.is_empty()).then(|| json!({"reasoning": reply.reasoning, "field": reply.field}));
            let incomplete = if cut_off {
                Some("length".into())
            } else if wants == 0 && reply.text.trim().is_empty() {
                Some("empty".into())
            } else {
                None
            };
            host.said(&Said { text: reply.text.clone(), wants, used: Some(used), own: own.clone(), incomplete })?;
            if cut_off || wants == 0 {
                return Ok(reply.text);
            }
            // Ours, not the provider's: those can repeat. The same after a resume, so the cache still fits.
            let turn = story.iter().filter(|e| matches!(e, Entry::Model { .. })).count() + 1;
            story.push(Entry::Model { text: reply.text, wants, own, calls: vec![] });
            for (i, call) in reply.calls.into_iter().enumerate() {
                let id = format!("m{turn}-{}", i + 1);
                let tool = tools
                    .iter()
                    .find(|t| t.name == call.name || t.id == call.name)
                    .map_or(call.name.clone(), |t| t.id.clone());
                let text = if call.args.trim().is_empty() { "{}" } else { &call.args };
                let done = match serde_json::from_str::<Value>(text) {
                    Ok(args @ Value::Object(_)) => {
                        let r = host.tool(&id, &tool, &args)?;
                        PastCall {
                            call: id,
                            tool,
                            args,
                            state: if r.killed { CallState::Unknown } else { CallState::Done },
                            output: r.output,
                            is_error: r.is_error,
                        }
                    }
                    _ => {
                        let output =
                            "not run: the arguments are not a valid JSON object. Send the call again.".to_string();
                        host.note(
                            &json!({"text": format!("the model called {tool} with arguments that are not JSON"),
                            "rejected": {"call": id, "tool": tool, "args": text, "output": output}}),
                        )?;
                        PastCall { call: id, tool, args: text.into(), state: CallState::Denied, output, is_error: true }
                    }
                };
                if let Some(Entry::Model { calls, .. }) = story.last_mut() {
                    calls.push(done);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long_story(turns: usize) -> Vec<Entry> {
        let mut story = vec![Entry::Person { text: "the goal".into(), from_checks: false }];
        for n in 0..turns {
            if n == turns / 2 {
                story.push(Entry::Person { text: "and another thing".into(), from_checks: false });
            }
            let call = |i: usize| PastCall {
                call: format!("m{n}-{i}"),
                tool: "file.read".into(),
                args: json!({"path": format!("f{n}.txt")}),
                state: CallState::Done,
                output: format!("content of {n} ").repeat(500),
                is_error: false,
            };
            story.push(Entry::Model { text: format!("step {n}"), wants: 2, own: None, calls: vec![call(1), call(2)] });
        }
        story
    }

    /// Every tool call is followed by exactly its own answers, whatever was left out.
    fn assert_paired(messages: &[Value]) {
        let mut waiting: Vec<String> = vec![];
        for m in messages {
            if m["role"] == "tool" {
                assert_eq!(
                    m["tool_call_id"].as_str(),
                    waiting.first().map(String::as_str),
                    "an answer without its call"
                );
                waiting.remove(0);
            } else {
                assert!(waiting.is_empty(), "calls without an answer: {waiting:?}");
                waiting = m["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| c["id"].as_str().unwrap().into())
                    .collect();
            }
        }
        assert!(waiting.is_empty());
    }

    #[test]
    fn shortening_never_splits_a_call_from_its_answer_and_keeps_what_matters() {
        let story = long_story(20);
        let render = |t: &Trim| messages("sys", &story, t, &[], false);
        let size = |t: &Trim| render(t).iter().map(guess).sum::<u64>();
        let full = size(&Trim::default());
        for limit in [full, full / 2, full / 4, full / 8] {
            let mut trim = Trim::default();
            fit(&story, &mut trim, limit, size).unwrap();
            let out = render(&trim);
            assert!(size(&trim) <= limit, "{limit}");
            assert_paired(&out);
            let text = json!(out).to_string();
            for kept in ["the goal", "and another thing", "step 19", "step 18"] {
                assert!(text.contains(kept), "{kept} is gone at {limit}");
            }
            assert!(text.contains(&"content of 19 ".repeat(500)), "the newest result is whole");
            // Nothing changes until it is full again, so the provider's cache keeps working.
            let before = trim.clone();
            fit(&story, &mut trim, limit, size).unwrap();
            assert_eq!(trim, before);
        }
        assert!(fit(&story, &mut Trim::default(), 100, size).unwrap_err().contains("does not fit"));
    }

    #[test]
    fn a_reply_cut_off_before_its_tools_is_as_if_it_was_never_said() {
        let story = vec![
            Entry::Person { text: "go".into(), from_checks: false },
            Entry::Model { text: "I will write it.".into(), wants: 1, own: None, calls: vec![] },
        ];
        let out = messages("sys", &story, &Trim::default(), &[], false);
        assert_eq!(out.len(), 2, "{out:?}");
    }
}
