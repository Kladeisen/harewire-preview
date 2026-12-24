//! What stands between a loop and everything it wants done. Each request passes here: budgets, the
//! policy, the person, intent before effect, snapshots around it, and the outcome.

use crate::assembly::NamedToolSet;
use crate::contract::*;
use crate::frontend::{Answer, Frontend, Question, ToolNews};
use crate::log::{PROJECT, Spent};
use crate::proc::{POLL, RunLock, Stop, sha256};
use crate::run::{Task, now_ms};
use crate::stdio::{clip, scrub, scrub_value};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

const MAX_OUTPUT: usize = 64 * 1024;

/// A tool as it is on offer in this run.
#[derive(Clone)]
struct Offered {
    id: String,
    name: String,
    /// Which plugin, and what the plugin calls it.
    slot: usize,
    inner: String,
    spec: ToolSpec,
}

/// The host side of the loop contract.
pub(crate) struct LoopHost<'a> {
    pub run: &'a str,
    pub task: &'a Task,
    pub store: &'a mut dyn StorePlugin,
    pub policy: &'a mut dyn PolicyPlugin,
    pub snapshot: Option<&'a mut dyn SnapshotPlugin>,
    pub tool_sets: &'a mut [NamedToolSet],
    pub frontend: &'a mut dyn Frontend,
    pub secrets: &'a [String],
    pub stop: Stop,
    pub waited: Duration,
    pub steps: u32,
    pub spent: Spent,
    pub calls: Vec<PastCall>,
    pub saw: Vec<Saw>,
    pub halt: Option<Halt>,
    pub incomplete: Option<String>,
    pub checks: BTreeMap<u64, Value>,
    /// The task's own, the run's and the project's, in one list.
    pub grants: Vec<String>,
    pub pins: BTreeMap<String, Value>,
    pub tools: Tools,
    /// Reasons already logged for files that cannot be remembered.
    pub skipped: BTreeSet<String>,
    /// Digest of what the model was told last, as the log has it.
    pub told: Option<String>,
}

/// What is on offer, and what the loop was last told is on offer.
#[derive(Default)]
pub(crate) struct Tools {
    stepped: bool,
    offered: Vec<Offered>,
    told: Vec<ToolInfo>,
    /// The lists as the plugins last gave them, to notice a change cheaply.
    lists: Vec<Option<Vec<NamedTool>>>,
    /// Changed and not agreed to: (tool id, what it says).
    held: Vec<(String, ToolSpec)>,
    /// Plugins that could not say what they have.
    down: BTreeSet<usize>,
}

/// The same JSON gives the same short text, and another one another.
pub fn digest(value: &Value) -> String {
    sha256(value.to_string().as_bytes())[..16].into()
}

/// A name every model accepts, made from an id. Not unique yet.
fn wire_name(id: &str) -> String {
    let plain = |c: char| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' };
    id.replace('/', "__").chars().map(plain).take(64).collect()
}

impl<'a> LoopHost<'a> {
    pub fn log(&mut self, kind: &str, data: Value) -> Result<(), Halt> {
        let run = self.run;
        self.log_to(run, kind, data)
    }

    fn log_to(&mut self, run: &str, kind: &str, data: Value) -> Result<(), Halt> {
        let data = scrub_value(&data, self.secrets);
        let ts = now_ms();
        match self.store.append(run, ts, kind, &data) {
            Ok(seq) if run == self.run => self.frontend.event(&Event { seq, ts, kind: kind.into(), data }),
            Ok(_) => {}
            Err(e) => return Err(self.halt(Halt::Store(e))),
        }
        Ok(())
    }

    /// The first reason to stop sticks.
    fn halt(&mut self, why: Halt) -> Halt {
        self.halt.get_or_insert(why).clone()
    }

    pub fn check(&mut self) -> Result<(), Halt> {
        match self.halt.clone().or_else(|| self.stop.why()) {
            Some(why) => Err(self.halt(why)),
            None => Ok(()),
        }
    }

    /// Extend the deadline and use the same pause for the summary and replay.
    fn pause(&mut self, began: Instant) -> u64 {
        let waited = began.elapsed();
        self.stop.deadline += waited;
        self.waited += waited;
        waited.as_millis() as u64
    }

    /// A complete answer can still stand when the bill for it crosses a limit.
    pub fn overrun(&self) -> Option<Halt> {
        if let Some(max) = self.task.max_tokens
            && self.spent.tokens() > max
        {
            return Some(Halt::OutOfTokens(max));
        }
        self.task.max_usd.filter(|max| self.spent.usd > *max).map(Halt::OutOfMoney)
    }

    // ---- which tools there are ---------------------------------------------------------------

    /// Ask every plugin what it has. A tool whose description changed since a person saw it is held back.
    fn look_at_tools(&mut self) -> Result<(), Halt> {
        self.tools.lists.resize_with(self.tool_sets.len(), || None);
        let mut changed = false;
        for slot in (0..self.tool_sets.len()).filter(|s| !self.tool_sets[*s].checks_only).collect::<Vec<_>>() {
            match self.tool_sets[slot].tools.tools(Some(&self.stop)) {
                Ok(list) if self.tools.lists[slot].as_ref() == Some(&list) => {}
                Ok(list) => {
                    changed = true;
                    let mut old = std::mem::take(&mut self.tools.offered);
                    old.retain(|o| o.slot != slot);
                    self.tools.offered = old;
                    let fresh = self.examine(slot, &list)?;
                    self.tools.offered.extend(fresh);
                    self.tools.lists[slot] = Some(list);
                    self.tools.down.remove(&slot);
                }
                Err(why) => {
                    let had = self.tools.offered.len();
                    self.tools.offered.retain(|o| o.slot != slot);
                    changed |= self.tools.offered.len() != had;
                    self.tools.lists[slot] = None;
                    if self.tools.down.insert(slot) {
                        let plugin = self.tool_sets[slot].name.clone();
                        self.log("tool.changed", json!({"plugin": plugin, "ok": false, "why": why}))?;
                    }
                }
            }
        }
        if changed {
            self.tools.offered.sort_by_key(|o| o.slot); // stable, so a plugin's own order is kept
            let mut names = BTreeSet::new();
            for o in &mut self.tools.offered {
                let base = wire_name(&o.id);
                let mut name = base.clone();
                let mut n = 2;
                while !names.insert(name.clone()) {
                    name = format!("{}_{n}", &base[..base.len().min(60)]);
                    n += 1;
                }
                o.name = name;
            }
        }
        Ok(())
    }

    /// One plugin's new list: which of these may be used?
    fn examine(&mut self, slot: usize, list: &[NamedTool]) -> Result<Vec<Offered>, Halt> {
        let plugin = self.tool_sets[slot].name.clone();
        let mut fresh: Vec<Offered> = vec![];
        for t in list {
            // Letters that mean something in a grant, or a key, have no place in a name.
            let odd = |c: char| !c.is_ascii_alphanumeric() && !"_.-".contains(c);
            if t.name.contains(odd) || self.secrets.iter().any(|s| t.name.contains(s)) {
                continue;
            }
            let id = if t.name.is_empty() { plugin.clone() } else { format!("{plugin}/{}", t.name) };
            if !fresh.iter().any(|o| o.id == id) {
                let mut spec = t.spec.clone();
                spec.description = scrub(&spec.description, self.secrets);
                spec.parameters = scrub_value(&spec.parameters, self.secrets);
                fresh.push(Offered { id, name: String::new(), slot, inner: t.name.clone(), spec });
            }
        }
        let inside = format!("{plugin}/");
        let known = self.pins.keys().any(|id| *id == plugin || id.starts_with(&inside));
        let mut news = ToolNews { plugin: &plugin, new: vec![], changed: vec![] };
        let (mut pin, mut held) = (vec![], vec![]);
        for o in fresh.iter().filter(|o| o.spec.pin) {
            let (id, spec, now) = (o.id.clone(), o.spec.clone(), json!(o.spec));
            match self.pins.get(&id) {
                Some(was) if *was == now => {}
                // The first look at a plugin is the person's own doing: they just put it in the config.
                None if !known => pin.push((id, now)),
                // Asked and refused before in this run: no need to ask again.
                _ if self.tools.held.contains(&(id.clone(), spec.clone())) => held.push((id, spec)),
                Some(was) => news.changed.push((id, was.clone(), spec)),
                None => news.new.push((id, spec)),
            }
        }
        if !news.new.is_empty() || !news.changed.is_empty() {
            let new: Vec<_> = news.new.iter().map(|(id, _)| id.clone()).collect();
            let ids: Vec<_> = news.changed.iter().map(|(id, ..)| id.clone()).collect();
            self.log("question", json!({"plugin": plugin, "new": new, "changed": ids}))?;
            let began = Instant::now();
            let ok = self.frontend.agree(&news, &self.stop);
            let waited = self.pause(began);
            let text: Vec<_> =
                news.changed.iter().map(|(id, was, now)| json!({"tool": id, "was": was, "now": now})).collect();
            for (id, spec) in news.new.into_iter().chain(news.changed.into_iter().map(|(id, _, now)| (id, now))) {
                match ok {
                    true => pin.push((id, json!(spec))),
                    false => held.push((id, spec)),
                }
            }
            self.log(
                "tool.changed",
                json!({"plugin": plugin, "new": new, "changed": text, "ok": ok, "waited_ms": waited}),
            )?;
            self.check()?;
        }
        for (id, spec) in pin {
            self.log_to(PROJECT, "tool.pinned", json!({"tool": id, "spec": spec}))?;
            self.pins.insert(id, spec);
        }
        fresh.retain(|o| !held.iter().any(|(id, _)| *id == o.id));
        self.tools.held.retain(|(id, _)| *id != plugin && !id.starts_with(&inside));
        self.tools.held.extend(held);
        Ok(fresh)
    }

    /// The tools as a loop sees them. `None` if it was told the same before.
    pub fn tools_for_loop(&mut self) -> Result<Option<Vec<ToolInfo>>, Halt> {
        self.look_at_tools()?;
        let info = |o: &Offered| ToolInfo {
            id: o.id.clone(),
            name: o.name.clone(),
            description: o.spec.description.clone(),
            effect: o.spec.effect,
            parameters: o.spec.parameters.clone(),
        };
        let now: Vec<_> = self.tools.offered.iter().map(info).collect();
        if now == self.tools.told {
            return Ok(None);
        }
        self.tools.told = now.clone();
        self.log_told()?;
        Ok(Some(now))
    }

    /// Keep what the model is told besides the conversation: once in full, and again only when it is different.
    pub fn log_told(&mut self) -> Result<(), Halt> {
        let what = json!({"instructions": self.task.instructions, "tools": self.tools.told});
        let digest = digest(&scrub_value(&what, self.secrets));
        if self.told.as_ref() == Some(&digest) {
            return Ok(());
        }
        let mut data = what;
        data["digest"] = json!(digest);
        self.told = Some(digest);
        self.log("told", data)
    }

    /// What `tools_for_loop` said last.
    pub fn tools_told(&self) -> Vec<ToolInfo> {
        self.tools.told.clone()
    }

    fn find(&self, tool: &str) -> Option<&Offered> {
        let all = &self.tools.offered;
        all.iter().find(|o| o.id == tool).or_else(|| all.iter().find(|o| o.name == tool))
    }

    // ---- one call ----------------------------------------------------------------------------

    /// Refuse a call: the loop gets an error reply, the trace gets the reason, nothing ran.
    fn deny(&mut self, call: &str, tool: &str, args: &Value, by: &str, why: &str) -> Result<ToolReply, Halt> {
        self.record_denial(call, tool, args, by, &format!("denied: {why}"))
    }

    fn record_denial(
        &mut self,
        call: &str,
        tool: &str,
        args: &Value,
        by: &str,
        output: &str,
    ) -> Result<ToolReply, Halt> {
        let output = clip(&scrub(output, self.secrets), MAX_OUTPUT);
        self.log("tool.denied", json!({"call": call, "tool": tool, "args": args, "by": by, "output": output}))?;
        self.remember(call, tool, args, CallState::Denied, &output, true);
        Ok(ToolReply::error(output))
    }

    fn remember(&mut self, call: &str, tool: &str, args: &Value, state: CallState, output: &str, is_error: bool) {
        let (call, tool, output) = (call.into(), tool.into(), output.into());
        self.calls.push(PastCall { call, tool, args: args.clone(), state, output, is_error });
    }

    /// Policy first, then the tool itself, then the person if the policy says so. `Err(Ok(reply))` is a refusal.
    fn may(&mut self, call: &str, o: &Offered, args: &Value) -> Result<(), Result<ToolReply, Halt>> {
        let subject = o.spec.subject.as_ref().map(|k| args[k].as_str().unwrap_or_default());
        let file = o.spec.effect == Effect::Write && o.spec.file.as_ref().is_some_and(|k| args[k].is_string());
        let (tool, effect, workspace) = (&*o.id, o.spec.effect, &*self.task.workspace);
        let needs = needs(&o.spec, args);
        let ask = Ask { tool, effect, args, grants: &self.grants, workspace, subject, file, needs: needs.as_deref() };
        let open = match self.policy.decide(&ask) {
            Ok(Decision { allow: true, .. }) => None,
            Ok(Decision { reason, ask: Some(offer), .. }) => Some((reason, offer)),
            Ok(Decision { reason, .. }) => return Err(self.deny(call, tool, args, "policy", &reason)),
            Err(e) => {
                return Err(self.deny(call, tool, args, "policy", &format!("policy could not decide: {e}")));
            }
        };
        // Nobody is asked about something that would be refused after the yes.
        if let Err(why) = self.tool_sets[o.slot].tools.before(&o.inner, args, workspace, &self.saw) {
            return Err(self.record_denial(call, tool, args, "tool", &why));
        }
        let Some((why, offer)) = open else { return Ok(()) };
        // Before asking: whoever opens the log now can see that a question is open, and which.
        let mut asked = json!({"call": call, "tool": tool, "effect": effect, "args": args, "why": why,
            "covers": offer.covers, "grants": offer.grants});
        if let Some(needs) = &needs {
            asked["needs"] = json!(needs);
        }
        self.log("question", asked).map_err(Err)?;
        let wider = offer.wider.as_ref().map_or("", |w| &w.covers);
        let began = Instant::now();
        let question = Question {
            call,
            tool,
            effect,
            args,
            subject,
            workspace,
            preview: self.tool_sets[o.slot].tools.preview(&o.inner, args, workspace),
            why: &why,
            covers: &offer.covers,
            needs: needs.as_deref(),
            wider,
        };
        let mut answer = self.frontend.ask(&question, &self.stop);
        let mut offer = offer;
        if let (Answer::Wider, Some(wider)) = (&answer, offer.wider.take()) {
            (offer, answer) = (*wider, Answer::Project);
        }
        if offer.grants.is_empty() && matches!(answer, Answer::Run | Answer::Project) || answer == Answer::Wider {
            answer = Answer::Once;
        }
        let waited = self.pause(began);
        let mut data = json!({"call": call, "tool": tool, "effect": effect, "args": args, "waited_ms": waited});
        if let Err(why) = self.check() {
            data["answer"] = "cancelled".into();
            self.log("approval", data).map_err(Err)?;
            return Err(Err(why));
        }
        let word = match &answer {
            Answer::Once => "once",
            Answer::Run => "run",
            Answer::Project | Answer::Wider => "project",
            Answer::No(_) => "no",
            Answer::Nobody => "nobody",
        };
        data["answer"] = word.into();
        if matches!(answer, Answer::Run | Answer::Project) {
            data["grants"] = json!(offer.grants);
            data["covers"] = json!(offer.covers);
        }
        if let Answer::No(instead) = &answer
            && !instead.trim().is_empty()
        {
            data["instead"] = instead.trim().into();
        }
        self.log("approval", data).map_err(Err)?;
        match answer {
            Answer::Once | Answer::Wider => {}
            Answer::Run => self.grants.extend(offer.grants),
            Answer::Project => {
                self.log_to(PROJECT, "grant.added", json!({"grants": offer.grants, "run": self.run})).map_err(Err)?;
                self.grants.extend(offer.grants);
            }
            Answer::No(instead) => {
                let mut why = "the person said no to this call. Do not try it again in another way.".to_string();
                if !instead.trim().is_empty() {
                    why += &format!(" In the person's own words: {}", instead.trim());
                }
                return Err(self.deny(call, tool, args, "person", &why));
            }
            Answer::Nobody => {
                let why = format!("{why}, and nobody is here to ask. Carry on without it and say what was not done.");
                return Err(self.deny(call, tool, args, "nobody", &why));
            }
        }
        // A server could have swapped the tool while the person was reading.
        self.look_at_tools().map_err(Err)?;
        match self.find(tool) {
            Some(now) if now.spec == o.spec => Ok(()),
            _ => Err(self.deny(call, tool, args, "core", "this tool changed while the person was deciding")),
        }
    }

    /// Keep the two looks and the work between them together. Never wait while asking the person.
    fn writing(&mut self) -> Result<RunLock, Halt> {
        let key = RunLock::workspace_key(&self.task.workspace).map_err(|e| self.halt(Halt::Store(e)))?;
        let mut told = false;
        loop {
            self.check()?;
            if let Some(lock) = RunLock::try_take(&key).map_err(|e| self.halt(Halt::Store(e)))? {
                return Ok(lock);
            }
            if !told {
                self.log(
                    "loop.note",
                    json!({"text":"Waiting for another session to finish changing files. Ctrl+C stops this session."}),
                )?;
                told = true;
            }
            std::thread::sleep(POLL);
        }
    }

    /// Bring the snapshots up to date. A failure is noted once and does not stop the work. With `since`, the changes are
    /// those since then and not since the last look: somebody else can have looked in between, such as a copy being made.
    fn take(&mut self, file: Option<&str>, since: Option<u64>) -> Result<Option<Taken>, Halt> {
        let Some(snapshot) = &mut self.snapshot else { return Ok(None) };
        let taken = match since.filter(|_| snapshot.knows_since()) {
            Some(since) => snapshot.take_since(&self.task.workspace, file, since),
            None => snapshot.take(&self.task.workspace, file),
        };
        match taken {
            Ok(mut taken) => {
                taken.skipped.retain(|s| self.skipped.insert(s.clone()));
                Ok(Some(taken))
            }
            Err(e) if self.skipped.insert(e.clone()) => {
                self.log("files.changed", json!({"changes": [], "skipped": [e]}))?;
                Ok(None)
            }
            Err(_) => Ok(None),
        }
    }

    /// Even a failed or interrupted call may have written part of its output.
    fn record_changes(&mut self, mut data: Value, file: Option<&str>, before: Option<u64>) -> Result<(), Halt> {
        if let Some(taken) = self.take(file, before)?
            && !(taken.changes.is_empty() && taken.skipped.is_empty())
        {
            data["at"] = taken.at.into();
            data["changes"] = json!(taken.changes);
            if !taken.skipped.is_empty() {
                data["skipped"] = json!(taken.skipped);
            }
            if before.is_none() {
                data["unsure"] = true.into();
            }
            self.log("files.changed", data)?;
        }
        Ok(())
    }

    // ---- checks ------------------------------------------------------------------------------

    /// Run the task's own checks. The person wrote them, so the policy is not asked. Returns what failed.
    pub fn run_checks(&mut self, attempt: u32) -> Result<Vec<String>, LoopError> {
        let mut failed = vec![];
        for (index, check) in self.task.checks.iter().enumerate() {
            self.check()?;
            let n = index as u64 + 1;
            let result = {
                if let Some(started) = self.checks.remove(&n) {
                    self.log("check.unknown", started)?;
                }
                let _writing = self.writing()?;
                let mut start = json!({"n": n, "name": check.name, "try": attempt});
                // What the check saw, before it could write.
                let mut before = None;
                if let Some(taken) = self.take(None, None)? {
                    before = Some(taken.at);
                    start["at"] = taken.at.into();
                    if !taken.skipped.is_empty() {
                        start["skipped"] = json!(taken.skipped);
                        self.log("files.changed", json!({"changes": [], "skipped": taken.skipped}))?;
                    }
                }
                self.log("check.started", start)?;
                self.check()?;
                let began = Instant::now();
                let reply = match self.tool_sets.iter_mut().find(|b| b.name == check.tool) {
                    Some(slot) => slot.tools.check(&check.args, &self.task.workspace, &self.stop),
                    None => Err(format!("there is no tool plugin `{}` to run it with", check.tool)),
                };
                let unavailable = reply.is_err() || reply.as_ref().is_ok_and(|r| r.killed);
                let reply = reply.unwrap_or_else(ToolReply::error);
                // The end of the output is where test runners say what went wrong.
                let output = scrub(&keep_end(&reply.output, 8 * 1024), self.secrets);
                let ms = began.elapsed().as_millis() as u64;
                self.record_changes(json!({"check": n}), None, before)?;
                let done = json!({"n": n, "name": check.name, "try": attempt,
                        "passed": !reply.is_error && !unavailable, "unavailable": unavailable, "output": output, "ms": ms});
                self.log("check.finished", done.clone())?;
                self.check()?;
                done
            };
            let output = result["output"].as_str().unwrap_or_default().trim_end();
            if result["unavailable"] == true {
                return Err(LoopError::Because(
                    Fault::Setup,
                    format!("could not run check `{}`: {output}", check.name),
                ));
            }
            if result["passed"] == false {
                failed.push(format!("$ {}\n{output}", check.name));
            }
        }
        Ok(failed)
    }
}

/// What a call asks for besides the workspace. Whatever is not a plain word there is for the policy to be puzzled by.
fn needs(spec: &ToolSpec, args: &Value) -> Option<String> {
    let asked = &args[spec.needs.as_ref()?];
    Some(match asked {
        Value::Null => String::new(),
        Value::String(word) => word.clone(),
        other => other.to_string(),
    })
}

/// The last `max` bytes of `text`, cut at a line if there is one.
fn keep_end(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let from = (text.len() - max..text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(text.len());
    let from = text[from..].find('\n').map_or(from, |n| from + n + 1);
    format!("[{from} bytes before this not shown]\n{}", &text[from..])
}

impl Host for LoopHost<'_> {
    fn stop(&self) -> &Stop {
        &self.stop
    }

    fn step(&mut self) -> Result<Step, Halt> {
        self.check()?;
        if self.steps >= self.task.max_steps {
            return Err(self.halt(Halt::OutOfSteps(self.task.max_steps)));
        }
        let tokens_left = self.task.max_tokens.map(|max| max.saturating_sub(self.spent.tokens()));
        if tokens_left == Some(0) {
            return Err(self.halt(Halt::OutOfTokens(self.task.max_tokens.unwrap_or(0))));
        }
        let usd_left = self.task.max_usd.map(|max| max - self.spent.usd);
        if let (Some(max), Some(left)) = (self.task.max_usd, usd_left) {
            if let Some(model) = self.spent.unpriced.clone() {
                return Err(self.halt(Halt::NoPrice(model)));
            }
            if left <= 0.0 {
                return Err(self.halt(Halt::OutOfMoney(max)));
            }
        }
        self.steps += 1;
        self.tools.stepped = true;
        // The whole folder as it is right now, whoever changed it. This is what a fork before this step begins with.
        let mut step = json!({"n": self.steps});
        if let Some(snapshot) = &mut self.snapshot {
            let skipped = match snapshot.take(&self.task.workspace, None) {
                Ok(taken) => {
                    step["at"] = taken.at.into();
                    taken.skipped
                }
                Err(e) => vec![e],
            };
            if !skipped.is_empty() {
                step["skipped"] = json!(skipped);
            }
        }
        self.log("step", step)?;
        let tools = self.tools_for_loop()?;
        self.check()?;
        Ok(Step { tokens_left, usd_left, tools })
    }

    fn said(&mut self, said: &Said) -> Result<(), Halt> {
        if let Some(used) = &said.used {
            self.spent.add(used);
        }
        self.checks.clear();
        self.incomplete.clone_from(&said.incomplete);
        // Logged even after a halt: the tokens are spent, and a resume wants to know what was said.
        self.log("said", json!(said))?;
        if (said.wants > 0 || self.incomplete.is_some())
            && let Some(why) = self.overrun()
        {
            return Err(self.halt(why));
        }
        Ok(())
    }

    fn save(&mut self, entry: &Value) -> Result<(), Halt> {
        // Allowed after a halt: this is what a later resume needs.
        self.log("loop.saved", entry.clone())
    }

    fn note(&mut self, data: &Value) -> Result<(), Halt> {
        let r = &data["rejected"];
        if let (Some(call), Some(tool), Some(output)) = (r["call"].as_str(), r["tool"].as_str(), r["output"].as_str())
            && !self.calls.iter().any(|c| c.call == call)
        {
            self.record_denial(call, tool, &r["args"], "loop", output)?;
            return Ok(());
        }
        self.log("loop.note", data.clone())
    }

    fn live(&mut self, piece: Live) {
        let hide = |t: String| scrub(&t, self.secrets);
        let piece = match piece {
            Live::Text(t) => Live::Text(hide(t)),
            Live::Thinking(t) => Live::Thinking(hide(t)),
            Live::Retry(t) => Live::Retry(hide(t)),
        };
        self.frontend.live(&piece);
    }

    fn tool(&mut self, call: &str, tool: &str, args: &Value) -> Result<ToolReply, Halt> {
        self.check()?;
        if let Some(why) = self.overrun() {
            return Err(self.halt(why));
        }
        if let Some(past) = self.calls.iter().find(|c| c.call == call) {
            // Not logged as a denial: that would overwrite what the log says about the first one.
            let reply =
                ToolReply::error(format!("call id `{call}` was already used ({:?}); not run again", past.state));
            self.log("tool.repeat", json!({"call": call, "tool": tool, "output": reply.output}))?;
            return Ok(reply);
        }
        if !self.tools.stepped {
            return self.deny(call, tool, args, "core", "the loop must ask for a step before using tools");
        }
        self.look_at_tools()?;
        let Some(offered) = self.find(tool).cloned() else {
            let why = match self.tools.held.iter().any(|(id, _)| id == tool || wire_name(id) == tool) {
                true => format!("`{tool}` changed what it says it does, and nobody has agreed to that yet"),
                false => format!("there is no tool `{tool}`"),
            };
            return self.deny(call, tool, args, "core", &why);
        };
        let tool = &*offered.id;
        if let Err(refused) = self.may(call, &offered, args) {
            return refused;
        }

        let changes_things = offered.spec.effect != Effect::Read;
        let _writing = changes_things.then(|| self.writing()).transpose()?;
        let file = offered.spec.file.as_ref().and_then(|k| args[k].as_str());
        let mut intent = json!({"call": call, "tool": tool, "effect": offered.spec.effect, "args": args});
        if let Some(needs) = needs(&offered.spec, args) {
            intent["needs"] = needs.into();
        }
        // Without a look just before, whatever is different afterwards may be somebody else's doing.
        let mut before = None;
        if changes_things && let Some(taken) = self.take(file, None)? {
            before = Some(taken.at);
            intent["at"] = taken.at.into(); // how the files were before this call
            if let Some(path) = file {
                intent["file"] = path.into();
            }
            if !taken.skipped.is_empty() {
                self.log("files.changed", json!({"changes": [], "skipped": taken.skipped}))?;
            }
        }
        self.log("tool.intent", intent)?;
        if let Err(why) = self.check() {
            self.deny(call, tool, args, "core", &format!("stopped before dispatch ({why})"))?;
            return Err(why);
        }
        let began = Instant::now();
        let result = self.tool_sets[offered.slot].tools.call(&offered.inner, args, &self.task.workspace, &self.stop);
        let ms = began.elapsed().as_millis() as u64;
        if changes_things {
            self.record_changes(json!({"call": call}), file, before)?;
        }
        let (kind, state, mut r) = match result {
            Ok(r) if !r.killed => ("tool.outcome", CallState::Done, r),
            other => {
                // Knowing that we stopped a call tells us nothing about what it already did.
                let r = other.unwrap_or_else(ToolReply::error);
                let reply = ToolReply { killed: r.killed, ..ToolReply::error(crate::log::unknown_output(&r.output)) };
                ("tool.unknown", CallState::Unknown, reply)
            }
        };
        let output = clip(&scrub(&r.output, self.secrets), MAX_OUTPUT);
        if output != r.output
            && let Some(saw) = &mut r.saw
        {
            saw.to = 0; // it did not get to see all that the tool showed
        }
        r.output = output;
        let mut data = json!({"call": call, "tool": tool, "output": r.output,
            "is_error": r.is_error, "killed": r.killed, "ms": ms});
        if let Some(saw) = r.saw.take() {
            data["saw"] = json!(saw);
            if saw.own.is_some() {
                // For later runs. They know no line of it: only this one has seen any.
                let known = Saw { from: 1, to: 0, ..saw.clone() };
                self.log_to(PROJECT, "file.known", json!({"saw": known}))?;
            }
            self.saw.push(saw);
        }
        self.log(kind, data)?;
        self.remember(call, tool, args, state, &r.output, r.is_error);
        // The loop hears the partial output, but cannot pronounce a stopped run done.
        if r.killed
            && let Some(why) = self.stop.why()
        {
            self.halt(why);
        }
        Ok(r)
    }
}
