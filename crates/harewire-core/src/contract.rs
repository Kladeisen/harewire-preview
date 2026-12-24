//! The five contracts. Everything a plugin author needs is in this file and in docs/plugin-api.md.

use crate::proc::Stop;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fmt, path::Path};

/// `MAJOR.MINOR`. A plugin fits when MAJOR is equal and its MINOR is at least the one required.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(pub u16, pub u16);

impl Version {
    pub fn satisfies(self, required: Version) -> bool {
        self.0 == required.0 && self.1 >= required.1
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&format!("{}.{}", self.0, self.1))
    }
}
impl From<Version> for String {
    fn from(v: Version) -> String {
        v.to_string()
    }
}
impl TryFrom<String> for Version {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.split_once('.')
            .and_then(|(a, b)| Some(Version(a.parse().ok()?, b.parse().ok()?)))
            .ok_or_else(|| format!("version must be MAJOR.MINOR, got `{s}`"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Contract {
    Loop,
    Tool,
    Policy,
    Store,
    Snapshot,
}

impl Contract {
    /// The least a plugin must speak. Anything newer is used when the plugin says it has it.
    pub const fn required(self) -> Version {
        Version(1, 0)
    }
    /// What this core speaks.
    pub const fn current(self) -> Version {
        match self {
            Contract::Loop => Version(1, 3),
            Contract::Tool => Version(1, 1),
            _ => Version(1, 2),
        }
    }
}
impl fmt::Display for Contract {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(match self {
            Contract::Loop => "loop",
            Contract::Tool => "tool",
            Contract::Policy => "policy",
            Contract::Store => "store",
            Contract::Snapshot => "snapshot",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Need {
    pub contract: Contract,
    pub version: Version,
}

/// What every plugin says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub contract: Contract,
    pub version: Version,
    #[serde(default)]
    pub needs: Vec<Need>,
}

/// One plugin, behind the contract it fills.
pub enum Plugin {
    Loop(Box<dyn LoopPlugin>),
    /// A plugin that is one tool.
    Tool(Box<dyn ToolPlugin>),
    /// A plugin that holds several.
    Tools(Box<dyn ToolSet>),
    Policy(Box<dyn PolicyPlugin>),
    Store(Box<dyn StorePlugin>),
    Snapshot(Box<dyn SnapshotPlugin>),
}

fn is_false(b: &bool) -> bool {
    !b
}

// ---- tool 1.1 ------------------------------------------------------------------------------

/// What a tool does to the world. The tool declares it; nothing proves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Read,
    Write,
    /// Anything at all. Also the answer when nobody knows.
    #[default]
    Exec,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub description: String,
    pub effect: Effect,
    /// JSON Schema of the arguments, for the model. The tool still checks its own arguments.
    pub parameters: Value,
    /// 1.1: the argument that says what a call is about. Grants can be narrowed to its value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// 1.1: the argument naming the one workspace file a call can change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// 1.1: this text comes from outside the plugin. If it changes, a person has to agree again.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pin: bool,
    /// Its calls run in the fence. The name of the argument with which one asks for more than the workspace, in one word. Not a
    /// part of the contract: a program from outside could say it and do as it likes, and people say yes to a fence more easily.
    #[serde(skip)]
    pub needs: Option<String>,
}

/// One tool of several in a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedTool {
    pub name: String,
    #[serde(flatten)]
    pub spec: ToolSpec,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolReply {
    pub output: String,
    #[serde(default)]
    pub is_error: bool,
    /// Stopped part-way by cancel or the time budget, so its effect may be partial.
    #[serde(default)]
    pub killed: bool,
    /// What it showed of a file, for `before`. Not a part of the contract, like `ToolSpec::needs`: the word of a program from
    /// outside is no proof that the model saw anything.
    #[serde(skip)]
    pub saw: Option<Saw>,
}

impl ToolReply {
    pub fn ok(output: impl Into<String>) -> Self {
        ToolReply { output: output.into(), ..Default::default() }
    }
    pub fn error(output: impl Into<String>) -> Self {
        ToolReply { output: output.into(), is_error: true, ..Default::default() }
    }
}

/// Some lines of a file that a reply showed to the model, or that the model wrote itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saw {
    /// A digest of all bytes that the file had then.
    pub id: String,
    /// The first and the last of these lines, counted from 1, and how many the file has. The last before the first: none was shown
    /// in full.
    pub from: usize,
    pub to: usize,
    pub of: usize,
    /// What the tool wants to know again when it meets these bytes, also in a later run of the project. The core does not read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Value>,
}

impl Saw {
    /// Do these together show all of the file with that digest?
    pub fn all_of(id: &str, saw: &[Saw]) -> bool {
        let mut parts: Vec<_> = saw.iter().filter(|s| s.id == id).collect();
        parts.sort_by_key(|s| s.from);
        let seen = parts.iter().fold(0, |seen, s| if s.from <= seen + 1 { seen.max(s.to) } else { seen });
        parts.first().is_some_and(|s| seen >= s.of)
    }
}

/// A proposed change to show the person. Kept out of the log and the model's arguments.
pub struct Preview {
    pub before: Option<String>,
    pub after: String,
}

/// A plugin that is one tool. The tool goes by the plugin's name.
pub trait ToolPlugin: Send {
    fn spec(&self) -> ToolSpec;
    /// Just before a call, and before a person is asked about it: would it be refused anyway, and why? `saw` is all that this
    /// run has seen of files until now, also before a resume, and in the run that it is a fork of. From other runs of the project
    /// there is only what has an `own`, and that shows no line.
    fn before(&mut self, _args: &Value, _workspace: &Path, _saw: &[Saw]) -> Result<(), String> {
        Ok(())
    }
    /// Only when asking the person, after `before`. The tool can keep what it saw to check in `call`.
    /// Clear it on the next `before`, even if this call never ran. An error explains why there is no preview.
    fn preview(&mut self, _args: &Value, _workspace: &Path) -> Option<Result<Preview, String>> {
        None
    }
    /// `Err` means the plugin itself broke mid-call: the core records the outcome as unknown.
    /// A tool that merely failed returns `Ok(ToolReply::error(..))`.
    fn call(&mut self, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String>;
}

/// A plugin that holds several tools, and may change its list while it runs (1.1).
pub trait ToolSet: Send {
    /// Asked before every step and every call, so it must be quick when nothing changed.
    /// An empty name means the plugin's own name. `Err` means none of its tools can be used now.
    /// Give up soon after `stop` says so, if there is one.
    fn tools(&mut self, stop: Option<&Stop>) -> Result<Vec<NamedTool>, String>;
    /// As `ToolPlugin::before`, for the tool with that name in the list.
    fn before(&mut self, _tool: &str, _args: &Value, _workspace: &Path, _saw: &[Saw]) -> Result<(), String> {
        Ok(())
    }
    /// As `ToolPlugin::preview`, for the tool with that name in the list.
    fn preview(&mut self, _tool: &str, _args: &Value, _workspace: &Path) -> Option<Result<Preview, String>> {
        None
    }
    /// As `ToolPlugin::call`, for the tool with that name in the list.
    fn call(&mut self, tool: &str, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String>;
    /// Run one of the task's own checks. `Err`: it could not be run at all, so there is nothing the model could repair.
    fn check(&mut self, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String> {
        self.call("", args, workspace, stop)
    }
    /// A new request begins. The moment to come back if it went down in the last one.
    fn refresh(&mut self) {}
}

/// A single tool, seen as a set of one.
pub struct Single(pub Box<dyn ToolPlugin>);
impl ToolSet for Single {
    fn tools(&mut self, _: Option<&Stop>) -> Result<Vec<NamedTool>, String> {
        Ok(vec![NamedTool { name: String::new(), spec: self.0.spec() }])
    }
    fn before(&mut self, _: &str, args: &Value, workspace: &Path, saw: &[Saw]) -> Result<(), String> {
        self.0.before(args, workspace, saw)
    }
    fn preview(&mut self, _: &str, args: &Value, workspace: &Path) -> Option<Result<Preview, String>> {
        self.0.preview(args, workspace)
    }
    fn call(&mut self, _: &str, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String> {
        self.0.call(args, workspace, stop)
    }
}

// ---- policy 1.2 ----------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Ask<'a> {
    pub tool: &'a str,
    pub effect: Effect,
    pub args: &'a Value,
    /// What the task granted, and what a person has agreed to since. Empty means nothing.
    pub grants: &'a [String],
    pub workspace: &'a Path,
    /// 1.1: the value of the tool's `subject` argument. Empty if the call leaves it out, none if the tool has no such argument.
    pub subject: Option<&'a str>,
    /// 1.1: the call can change one named workspace file and nothing else.
    pub file: bool,
    /// 1.2: what the call asks for besides the workspace, in one word. Empty: nothing, it stays in the fence. None: there is no fence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs: Option<&'a str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub allow: bool,
    #[serde(default)]
    pub reason: String,
    /// 1.1: leave it to the person. `allow` stays false, so a core that cannot ask denies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Offer>,
}

/// What a person's "this session" or "this project" would cover.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// Added to the grants from then on. Empty: this can only be answered for the one call.
    pub grants: Vec<String>,
    /// The same in words, such as "any change to files in this folder".
    pub covers: String,
    /// 1.2: another answer that covers more, for this project, if there is one that is safe to give in passing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wider: Option<Box<Offer>>,
}

pub trait PolicyPlugin: Send {
    /// `Err` denies: the core fails closed.
    fn decide(&mut self, ask: &Ask) -> Result<Decision, String>;
}

// ---- store 1.1 -----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// 1, 2, 3 … within a run. The store assigns it.
    pub seq: u64,
    /// Unix milliseconds. The core assigns it.
    pub ts: u64,
    pub kind: String,
    pub data: Value,
}

/// An append-only log per run. State, intents and outcomes are all read back from it by the core.
pub trait StorePlugin: Send {
    /// Must be as durable as the store ever gets when it returns: a tool runs right after.
    fn append(&mut self, run: &str, ts: u64, kind: &str, data: &Value) -> Result<u64, String>;
    /// In `seq` order; empty when the run is not known.
    fn events(&mut self, run: &str) -> Result<Vec<Event>, String>;
    /// 1.1: every run, the one written to last first.
    fn runs(&mut self) -> Result<Vec<String>, String> {
        Err("this store cannot list sessions (it speaks store 1.0, listing needs 1.1)".into())
    }
    /// 1.2: for every run its newest event of each of these kinds, runs in the order of `runs`. Enough for a list of
    /// runs without reading all of them. With a store that cannot do that, everything is read instead.
    fn heads(&mut self, kinds: &[&str]) -> Result<Vec<Head>, String> {
        read_heads(self, kinds)
    }
}

/// `heads` by reading everything.
pub fn read_heads<S: StorePlugin + ?Sized>(store: &mut S, kinds: &[&str]) -> Result<Vec<Head>, String> {
    let runs = store.runs()?;
    runs.into_iter().map(|run| store.events(&run).map(|events| Head::of(run, &events, kinds))).collect()
}

/// A run in a few events.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Head {
    pub run: String,
    /// When something last happened in it.
    pub ts: u64,
    /// The newest event of each kind asked for, in `seq` order. A kind the run does not have is missing.
    pub events: Vec<Event>,
}

impl Head {
    pub fn of(run: String, events: &[Event], kinds: &[&str]) -> Head {
        let mut newest: Vec<_> = kinds.iter().filter_map(|k| events.iter().rfind(|e| e.kind == *k)).cloned().collect();
        newest.sort_by_key(|e| e.seq);
        Head { run, ts: events.last().map_or(0, |e| e.ts), events: newest }
    }
}

// ---- snapshot 1.2 --------------------------------------------------------------------------

/// One file or folder that is different. A path ending in `/` is a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// Relative to the workspace, with `/`.
    pub path: String,
    /// Content ids. `None`: there was nothing there.
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    /// Names this state for later. Only grows.
    pub at: u64,
    pub changes: Vec<Change>,
    /// What could not be remembered, and why, in words.
    #[serde(default)]
    pub skipped: Vec<String>,
}

/// What a folder as it once was amounts to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restored {
    pub files: u64,
    pub bytes: u64,
    /// What was there and cannot be brought back, in words. Each begins with the path.
    #[serde(default)]
    pub missing: Vec<String>,
}

/// Remembers files, so changes can be taken back.
pub trait SnapshotPlugin: Send {
    /// Look at the workspace, or at one file in it, keep what is new, and say what changed since the last look.
    fn take(&mut self, workspace: &Path, file: Option<&str>) -> Result<Taken, String>;
    /// 1.1: include changes already committed by a scan whose result never made it into the run.
    fn take_since(&mut self, workspace: &Path, file: Option<&str>, _since: u64) -> Result<Taken, String> {
        let mut taken = self.take(workspace, file)?;
        taken.skipped.push("this snapshot cannot verify all changes since the interruption".into());
        Ok(taken)
    }
    /// Is `take_since` exact? With 1.0 it is only a guess.
    fn knows_since(&self) -> bool {
        false
    }
    /// Bring back every `before`, or change nothing and say which files are in the way.
    fn put_back(&mut self, workspace: &Path, changes: &[Change]) -> Result<(), String>;
    /// The content behind an id, if it is text.
    fn text(&mut self, id: &str) -> Result<Option<String>, String>;
    /// 1.2: write `workspace` as it was at `at`, an answer of `take` for the whole folder, into the empty folder
    /// `into`. `workspace` itself may be gone by now. Without `into`, only say what it would be.
    fn restore(&mut self, _workspace: &Path, _at: u64, _into: Option<&Path>) -> Result<Restored, String> {
        Err("this snapshot plugin cannot write the folder as it was into a new one; that needs snapshot 1.2".into())
    }
}

// ---- loop 1.3 ------------------------------------------------------------------------------

/// What the loop is told. No workspace path: a loop has no business with files.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Job {
    pub goal: String,
    pub tools: Vec<ToolInfo>,
    /// Present when an earlier attempt of this run exists.
    pub resume: Option<Resume>,
    /// 1.1: the id of this run. Stays the same for as long as the conversation goes on.
    pub run: String,
    /// 1.1: how to behave, for the model. The loop has its own if this is absent.
    pub instructions: Option<String>,
    /// 1.1: the conversation so far, rebuilt from the log. Starts with the goal.
    pub story: Vec<Entry>,
    /// 1.1: what the person said that this loop has not saved yet. Also the last entry of `story`.
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ToolInfo {
    pub id: String,
    /// 1.1: the same tool under a name a model can use.
    pub name: String,
    pub description: String,
    pub effect: Effect,
    pub parameters: Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Entry {
    Person {
        text: String,
        /// Retain the human request separately when shortening a repair turn locally.
        #[serde(skip)]
        /// A check that failed, or harewire itself. Not something the person asked for.
        from_checks: bool,
    },
    Model {
        text: String,
        /// Tool calls it asked for. More than there are `calls` means it was cut off in between.
        wants: u32,
        /// What this loop put in `said`, if this loop wrote it.
        own: Option<Value>,
        calls: Vec<PastCall>,
    },
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Resume {
    /// Everything the loop passed to `save`, in order. Empty if another loop did part of the work.
    pub saved: Vec<Value>,
    /// Every tool call of the run so far. None of these ids will run again.
    pub calls: Vec<PastCall>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CallState {
    Done,
    Denied,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct PastCall {
    pub call: String,
    pub tool: String,
    pub args: Value,
    pub state: CallState,
    pub output: String,
    pub is_error: bool,
}

/// Why the core ended a run early. After the first one every host call returns it again.
#[derive(Clone, Debug, PartialEq)]
pub enum Halt {
    Cancelled,
    OutOfSteps(u32),
    OutOfTime(u64),
    OutOfTokens(u64),
    OutOfMoney(f64),
    NoPrice(String),
    Store(String),
}
impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Halt::Cancelled => write!(f, "cancelled"),
            Halt::OutOfSteps(n) => write!(f, "step budget used up ({n} steps)"),
            Halt::OutOfTime(s) => write!(f, "time budget used up ({s} s)"),
            Halt::OutOfTokens(n) => write!(f, "token budget used up ({n} tokens)"),
            Halt::OutOfMoney(usd) => write!(f, "money budget used up (${usd})"),
            Halt::NoPrice(model) => {
                write!(f, "there is a money budget, but the price of `{model}` is not known, so it cannot be kept")
            }
            Halt::Store(e) => write!(f, "store failed: {e}"),
        }
    }
}

impl Halt {
    /// Which limit this is, in one word. `None`: it was not a limit.
    pub fn limit(&self) -> Option<&'static str> {
        match self {
            Halt::OutOfSteps(_) => Some("steps"),
            Halt::OutOfTime(_) => Some("time"),
            Halt::OutOfTokens(_) => Some("tokens"),
            Halt::OutOfMoney(_) => Some("money"),
            Halt::NoPrice(_) => Some("price"),
            Halt::Cancelled | Halt::Store(_) => None,
        }
    }
}

/// The core's answer to `step`: go ahead, and this is what is left.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Step {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_left: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd_left: Option<f64>,
    /// Present when the tools are not the ones given before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolInfo>>,
}

/// What came back from one model call.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Said {
    #[serde(default)]
    pub text: String,
    /// How many tool calls follow. 0: this is the answer.
    #[serde(default)]
    pub wants: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<Used>,
    /// 1.2: keep this response and its usage outside the portable conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<String>,
    /// Handed back to this loop in `story`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Used {
    #[serde(default)]
    pub model: String,
    /// All tokens sent, `cached` included.
    pub input: u64,
    #[serde(default)]
    pub cached: u64,
    pub output: u64,
    /// `None`: the price is not known. Never 0 for "unknown".
    #[serde(default)]
    pub usd: Option<f64>,
    /// The provider did not say all of it, so some of these are guesses.
    #[serde(default, skip_serializing_if = "is_false")]
    pub estimated: bool,
}

/// Something for a person watching. Shown, never stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Live {
    Text(String),
    Thinking(String),
    /// Everything streamed since the last `said` is void. Says why.
    Retry(String),
}

/// What a loop may ask of the core. This is the loop's whole world.
pub trait Host {
    /// Ask before every model call. Counts against the step budget.
    fn step(&mut self) -> Result<Step, Halt>;
    /// Report after every model call, before its tools.
    fn said(&mut self, said: &Said) -> Result<(), Halt>;
    /// Run a tool and wait. `call` must be unique in the run. Denials come back as error replies.
    fn tool(&mut self, call: &str, tool: &str, args: &Value) -> Result<ToolReply, Halt>;
    /// Keep an opaque entry for a later resume.
    fn save(&mut self, entry: &Value) -> Result<(), Halt>;
    /// Add something readable to the trace, normally `{"text": …}`.
    fn note(&mut self, data: &Value) -> Result<(), Halt>;
    fn live(&mut self, piece: Live);
    fn stop(&self) -> &Stop;
}

/// Whose doing it is that a run did not get there. A profile must not look bad because a provider was away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    /// The task's own checks still fail.
    Work,
    /// The model gave nothing that could be used.
    Model,
    /// The provider was away, busy, or broke off.
    Provider,
    /// Something a person has to put right: a key, an address, a check that cannot be started.
    Setup,
    /// A plugin broke, or broke the rules.
    Plugin,
    /// The log could not be written or read.
    Store,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LoopError {
    Halted(Halt),
    /// It did not work, and the loop does not say whose fault that is.
    Failed(String),
    /// 1.3: it does.
    Because(Fault, String),
}
impl From<Halt> for LoopError {
    fn from(h: Halt) -> Self {
        LoopError::Halted(h)
    }
}

pub trait LoopPlugin: Send {
    /// Returns the final answer. Can be called again for the next message of the same run.
    fn run(&mut self, job: &Job, host: &mut dyn Host) -> Result<String, LoopError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_rule_is_same_major_and_minor_at_least() {
        let v = |s: &str| Version::try_from(s.to_string());
        for (have, need, fits) in [
            ("1.0", "1.0", true),
            ("1.3", "1.2", true),
            ("1.1", "1.2", false),
            ("2.0", "1.0", false),
            ("1.9", "2.0", false),
        ] {
            assert_eq!(v(have).unwrap().satisfies(v(need).unwrap()), fits, "{have} for {need}");
        }
        for bad in ["1", "1.", ".1", "1.0.0", "v1.0", "-1.0", ""] {
            assert!(v(bad).is_err(), "{bad:?}");
        }
    }
}
