//! What a practice is going to do and what that can cost at most: said first, asked about, and written down. And taking it up again.

use super::improve::{cost, words};
use super::{IMPROVER, MOST_SETTINGS, Practice};
use crate::catalogue;
use crate::chat::Chat;
use crate::compare::{self, Own, Setup, chance, dearest_call};
use crate::copies::Source;
use crate::fence;
use crate::fork::{thought_with, worked_with};
use crate::history::{first_words, store};
use crate::keys;
use crate::plugins::shell::reaches_out;
use crate::profiles::PLAIN;
use crate::project::{FILE, Project};
use crate::screen::{Screen, money};
use crate::skills::{self};
use crate::term::{self, one_line, safe};
use crate::trust;
use harewire_core::contract::*;
use harewire_core::digest;
use harewire_core::log::{PROJECT, cut, latest_request, numbered, touched};
use harewire_core::proc::RunLock;
use harewire_core::run::now_ms;
use harewire_core::stdio::clip;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// One of the runs that are practised.
pub struct Job {
    pub run: String,
    pub(super) events: Vec<Event>,
    pub(super) position: Position,
    pub goal: String,
    pub source: Source,
    pub checks: Vec<String>,
    /// What it was allowed besides what the project allows.
    pub grants: Vec<String>,
}

/// The request, its first step in the whole conversation, and the end of the log we saw.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Position {
    request: u64,
    pub(super) step: u64,
    through: u64,
}

/// What a practice is, as it is written down when it starts.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Plan {
    pub(super) runs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<Position>,
    /// For people.
    pub(super) goal: String,
    /// What the runs worked with.
    pub(super) profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) model: Option<String>,
    /// The effort level that the person had picked for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) effort: Option<String>,
    /// Of each job, the same from the first comparison to the last.
    pub(super) checks: Vec<Vec<String>>,
    /// Ids of the skills that were on.
    pub(super) skills: Vec<String>,
    /// The first one is plain.
    pub(super) settings: Vec<Setup>,
    /// How much dearer than plain their models are.
    pub(super) weights: Vec<f64>,
    /// What the dearest of the runs cost, and its dearest call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) per_try: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) call: Option<f64>,
    /// Of each setup on each job.
    pub(super) tries: u32,
    pub(super) at_once: usize,
    /// For all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) improver: Option<String>,
    /// Write notes also if a setting is enough.
    pub(super) teach: bool,
    /// Proposals may bring scripts, and those run in the copies.
    pub(super) scripts: bool,
    /// Try proposals from the step where it went wrong instead of from the start.
    #[serde(default)]
    pub(super) from_step: bool,
    pub(super) off: Vec<String>,
    pub(super) allow: Vec<String>,
}

pub struct Ask<'a> {
    /// Ids.
    pub runs: Vec<String>,
    pub checks: &'a [String],
    pub allow: &'a [String],
    pub usd: Option<f64>,
    pub tries: u32,
    pub at_once: usize,
    pub improver: Option<&'a str>,
    pub teach: bool,
    pub scripts: bool,
    pub from_step: bool,
    pub trust: bool,
    pub json: bool,
}

/// Does this setup say that the model is not to think first?
pub(super) fn told_not_to_think(extra: &serde_json::Map<String, Value>) -> bool {
    let effort = extra.get("reasoning_effort").and_then(Value::as_str);
    let thinking = extra.get("thinking").and_then(|t| t["type"].as_str());
    matches!(effort, Some("off" | "none"))
        || thinking == Some("disabled")
        || extra.get("enable_thinking") == Some(&json!(false))
}

/// Changes that need no new text, the most promising first: thinking, if the model was told not to; more or less of it; the
/// other models of the config.
pub(super) fn settings(project: &Project, profile: &str) -> Vec<Setup> {
    let setup = |name: &str, why: &str, own: Own| Setup { name: name.into(), why: why.into(), own };
    let own = || Own { on: profile.into(), ..Own::default() };
    let mut all = vec![setup(PLAIN, "as it was", own())];
    let Some(name) = &project.model else { return all };
    let Some(model) = project.in_use() else { return all };
    let extra = &model.extra;
    let with = |extra: Value| Own { extra: extra.as_object().cloned().unwrap_or_default(), ..own() };
    let (mut first, mut last) = (vec![], vec![]);
    let on = "the same model, allowed to think first";
    let off = "the same model, without thinking first";
    // Only knobs this provider is known to have, because the config uses them already.
    let off_now = told_not_to_think(extra);
    let levels = catalogue::levels_of(&model);
    // The first of these that it has, if that is known. With a single level there is nothing to change.
    let one_of = |levels_wanted: &[&str]| {
        let has = |level: &&&str| levels.as_ref().is_none_or(|all| all.len() > 1 && all.iter().any(|l| l == **level));
        levels_wanted.iter().find(has).map(|level| level.to_string())
    };
    if let Some(now) = extra.get("thinking").and_then(|t| t["type"].as_str()) {
        match now == "disabled" {
            true => first.push(setup("thinking", on, with(json!({"thinking": {"type": "enabled"}})))),
            false => last.push(setup("no-thinking", off, with(json!({"thinking": {"type": "disabled"}})))),
        }
    } else if let Some(now) = extra.get("enable_thinking").and_then(Value::as_bool) {
        let to = if now { &mut last } else { &mut first };
        to.push(setup(
            if now { "no-thinking" } else { "thinking" },
            if now { off } else { on },
            with(json!({"enable_thinking": !now})),
        ));
    } else if off_now {
        let level = match &levels {
            Some(levels) => catalogue::nearest("medium", levels),
            None => Some("medium".into()),
        };
        first.extend(level.map(|level| setup("thinking", on, with(json!({"reasoning_effort": level})))));
    }
    if !off_now {
        // The one that is part of the usual interface.
        let now = extra.get("reasoning_effort").and_then(Value::as_str);
        if let Some(level) = one_of(&["high", "xhigh", "max"])
            && !matches!(now, Some("high" | "xhigh" | "max"))
        {
            let why = "the same model, told to think more";
            first.push(setup("think-more", why, with(json!({"reasoning_effort": level}))));
        }
        if let Some(level) = one_of(&["low", "minimal"])
            && !matches!(now, Some("low" | "minimal" | "none"))
        {
            let why = "the same model, told to think less";
            last.push(setup("think-less", why, with(json!({"reasoning_effort": level}))));
        }
    }
    let ready = |m: &crate::model::Model| m.price.is_some() && m.key_env.as_ref().is_none_or(|k| keys::has(k));
    let names =
        |n: &String| n != name && !["thinking", "no-thinking", "think-more", "think-less", PLAIN].contains(&n.as_str());
    let models = project.models.iter().filter(|(n, m)| names(n) && ready(m));
    let models =
        models.map(|(n, m)| setup(n, &format!("another model: {}", m.model), Own { model: Some(n.clone()), ..own() }));
    all.extend(first.into_iter().chain(models).chain(last).take(MOST_SETTINGS));
    all
}

pub(super) fn lock_name(project: &Project, n: u64) -> String {
    format!("practice-{}-{n}", digest(&json!(trust::place(&project.file))))
}

/// Each practice in the project's log: what it is, and what was written down about it.
pub(super) fn all(events: &[Event]) -> Vec<(Event, Vec<Event>)> {
    let mut all: Vec<(Event, Vec<Event>)> = vec![];
    for e in events.iter().filter(|e| e.kind.starts_with("practice.")) {
        if e.kind == "practice.started" {
            all.push((e.clone(), vec![]));
        } else if let Some((_, later)) =
            e.data["practice"].as_u64().and_then(|n| all.get_mut((n as usize).wrapping_sub(1)))
        {
            later.push(e.clone());
        }
    }
    all
}

pub(super) fn known(events: &[Event], n: u64) -> Result<(Plan, Vec<Event>), String> {
    let mut all = all(events);
    let at = (n as usize).wrapping_sub(1);
    if at >= all.len() {
        return Err(format!("there is no practice {n} in this project. `harewire practice` lists them"));
    }
    let (started, later) = all.swap_remove(at);
    let mut plan: Plan =
        serde_json::from_value(started.data).map_err(|e| format!("practice {n} cannot be read: {e}"))?;
    if let Some(again) = later.iter().rfind(|e| e.kind == "practice.went_on") {
        plan.usd = again.data["usd"].as_f64().or(plan.usd);
        plan.teach |= again.data["teach"] == true;
        plan.from_step |= again.data["from_step"] == true;
        plan.improver = again.data["improver"].as_str().map(str::to_string).or(plan.improver);
    }
    Ok((plan, later))
}

/// The one that is at its end, unless somebody went on with it since.
pub(super) fn finished(later: &[Event]) -> Option<&Event> {
    later
        .iter()
        .rfind(|e| ["practice.went_on", "practice.finished"].contains(&&*e.kind))
        .filter(|e| e.kind == "practice.finished")
}

impl Plan {
    pub(super) fn with(&self) -> (Option<&str>, Option<&str>) {
        (self.model.as_deref(), self.effort.as_deref())
    }

    fn source(&self, run: &str, i: usize, mut events: Vec<Event>) -> Result<Vec<Event>, String> {
        let wrong =
            "the original request cannot be identified. Start a new practice with `harewire practice <session>`";
        if self.runs.get(i).is_none_or(|r| r != run) || events.is_empty() {
            return Err(wrong.into());
        }
        // Old plans identify only the run. A single request is unambiguous.
        if self.sources.is_empty() && latest_request(&events).len() == events.len() {
            return Ok(events);
        }
        let pos = self.sources.get(i).ok_or(wrong)?;
        events.truncate(events.partition_point(|e| e.seq <= pos.through));
        if events.last().is_none_or(|e| e.seq != pos.through)
            || latest_request(&events)[0].seq != pos.request
            || cut(run, &events, None)?.step != pos.step
        {
            return Err(wrong.into());
        }
        Ok(events)
    }
}

/// The plan of a comparison and each try must cut the same history, even if a chat has since continued.
pub(crate) fn comparison_source(
    store: &mut dyn StorePlugin,
    run: &str,
    part: Option<&compare::Part>,
) -> Result<Vec<Event>, String> {
    let events = store.events(run)?;
    let Some(part) = part else { return Ok(events) };
    let (plan, _) = known(&store.events(PROJECT)?, part.practice)?;
    plan.source(run, part.job, events)
}

fn job(
    plain: &Project,
    store: &mut dyn StorePlugin,
    run: &str,
    more: &[String],
    events: Vec<Event>,
) -> Result<Job, String> {
    if events.first().is_some_and(|e| e.data["practice"].is_object() || e.data["applied"].is_object()) {
        return Err("that session was no job: it wrote notes for practice, or brought files in from a copy".into());
    }
    if let Some(comparison) = events.first().and_then(|e| e.data["comparison"]["comparison"].as_u64()) {
        let started =
            store.events(PROJECT)?.into_iter().filter(|e| e.kind == "comparison.started").nth(comparison as usize - 1);
        if let Some(n) = started.and_then(|e| e.data["part"]["practice"].as_u64()) {
            return Err(format!(
                "that was a try in practice {n}, on a job that is practised already. Practise the job itself: `harewire sessions` lists it"
            ));
        }
    }
    let cut = cut(run, &events, None)?;
    let mut seen = BTreeSet::new();
    let own = cut.task.checks.iter().map(|c| &c.name);
    let checks = own.chain(&plain.checks).chain(more).filter(|c| seen.insert(c.to_string())).cloned().collect();
    let of = |v: &Value| serde_json::from_value::<Vec<String>>(v.clone()).unwrap_or_default();
    let said = latest_request(&events).iter().filter(|e| e.kind == "approval").flat_map(|e| of(&e.data["grants"]));
    // A yes to the script of a skill is for that skill, and goes with it.
    let more = |g: &String| !plain.allow.contains(g) && !g.starts_with(skills::RUN);
    let grants: BTreeSet<_> = cut.task.grants.iter().cloned().chain(said).filter(more).collect();
    let source = Source::at(&cut)?;
    let position =
        Position { request: latest_request(&events)[0].seq, step: cut.step, through: events.last().unwrap().seq };
    Ok(Job {
        run: run.into(),
        events,
        position,
        goal: cut.task.goal,
        source,
        checks,
        grants: grants.into_iter().collect(),
    })
}

/// What the last request of a run cost. If it was cut off in the middle of a call: no more than this.
pub(super) fn cost_of(events: &[Event], project: &Project) -> Option<f64> {
    cost(latest_request(events), project).usd
}

/// How much more a model costs than the one of plain, going by its prices.
pub(super) fn weight(project: &Project, model: Option<&String>) -> f64 {
    let price = |name: Option<&String>| project.models.get(name?)?.price.as_ref();
    let (Some(now), Some(other)) = (price(project.model.as_ref()), price(model.or(project.model.as_ref()))) else {
        return 1.0;
    };
    let times = |a: f64, b: f64| if b > 0.0 { a / b } else { 1.0 };
    times(other.input, now.input).max(times(other.output, now.output))
}

/// Can it go on, or was something changed that all its tries have to share?
pub(super) fn still_fits(plain: &Project, store: &mut dyn StorePlugin, n: u64) -> Result<(), String> {
    compare::of_practice(store, n)?.iter().try_for_each(|h| compare::still_fits(plain, h.n))
}

/// One that cannot go on is not in the way of a new one.
pub(super) fn close(store: &mut dyn StorePlugin, n: u64, why: &str) -> Result<(), String> {
    let text = format!("It was closed before its end, because {why}. Its tries would not compare with new ones.");
    let data = json!({"practice": n, "end": "changed", "text": [text], "lessons": []});
    store.append(PROJECT, now_ms(), "practice.finished", &data).map(|_| ())
}

/// What a practice may do that a person has to agree to on this PC.
pub(super) fn powers(plan: &Plan) -> Vec<String> {
    let scripts = plan.scripts.then(|| "Python scripts that are written while it practises, in the copies".to_string());
    plan.allow.iter().cloned().chain(scripts).collect()
}

/// Commands of a run that would reach out, with why, once each.
pub(super) fn outward(events: &[Event], project: &Project) -> Vec<(String, String)> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == "tool.intent" && e.data["tool"] == "shell") {
        let command = e.data["args"]["command"].as_str().unwrap_or_default();
        if let Some(why) = reaches_out(command, &project.config.dir) {
            found.insert(command.into(), why);
        }
    }
    found.into_iter().collect()
}

/// May a run of this project start any Python program it likes without asking? Then one that a proposal brings is nothing
/// new.
pub(super) fn runs_python(project: &Project, allow: &[String]) -> bool {
    let args = Value::Null;
    let subject = Some("python any.py");
    let grants = [];
    let ask = harewire_core::contract::Ask {
        tool: "shell",
        effect: Effect::Exec,
        args: &args,
        grants: &grants,
        workspace: &project.config.dir,
        subject,
        file: false,
        needs: None,
    };
    project.allow.iter().chain(allow).any(|g| crate::plugins::policies::covers(g, &ask))
}

pub fn start(plain: &Project, ask: &Ask, screen: &Screen) -> Result<bool, String> {
    if plain.config.snapshot.is_none() {
        return Err(format!(
            "practice begins with the files as they were before the job, and nobody kept those: {FILE} has no [snapshot]. Add these lines, do the job again, \
             and practise that session:\n\n[snapshot]\nuse = \"snapshot.local\"\nconfig = {{ path = \".harewire/files.db\" }}"
        ));
    }
    fence::needed_for_tries(plain)?;
    let mut store = store(plain)?;
    let events = store.events(PROJECT)?;
    let names = numbered(&mut *store).unwrap_or_default();
    let name = |run: &str| names.iter().position(|r| r == run).map_or(run.to_string(), |n| (n + 1).to_string());

    let mut checks = ask.checks.to_vec();
    let mut jobs = vec![];
    for run in &ask.runs {
        let log = store.events(run)?;
        jobs.push(job(plain, &mut *store, run, &checks, log).map_err(|e| format!("session {}: {e}", name(run)))?);
    }
    if let Some(bare) = jobs.iter().find(|j| j.checks.is_empty()) {
        let Some(check) = ask_for_a_check(plain, &name(&bare.run), &bare.goal, screen)? else { return Ok(false) };
        jobs.iter_mut().filter(|j| j.checks.is_empty()).for_each(|j| j.checks.push(check.clone()));
        checks.push(check);
    }
    let mut with = vec![];
    for job in &jobs {
        let (profile, model) = worked_with(&job.events);
        with.push((profile.unwrap_or(PLAIN.into()), model, thought_with(&job.events)));
    }
    with.dedup();
    let [(profile, model, effort)] = &with[..] else {
        return Err("these sessions worked with different profiles, models or effort levels, so their tries would not compare. Practise them one by one".into());
    };
    // What the runs were allowed. Our file tools stay in the copy, so that is as it was. For anything else the log of the
    // project is not enough, because whoever hands over a project hands over its log: a person says it again.
    let asks = ask.usd.is_none() && term::someone_is_here();
    let mut allow = ask.allow.to_vec();
    let mut again = BTreeSet::new();
    // Unless somebody gave a program of his own one of their names.
    let ours = !plain.config.tool.iter().any(|t| t.command.is_some() && t.name().starts_with("file."));
    for g in jobs.iter().flat_map(|j| &j.grants) {
        if allow.contains(g) {
            continue;
        }
        if g.starts_with("file.") && ours {
            allow.push(g.clone());
        } else {
            again.insert(g.clone());
        }
    }
    if asks || ask.trust {
        allow.extend(again.iter().cloned());
    }
    // As the runs were set up, with what the person allows for this practice.
    let base = Own { on: profile.clone(), ..Own::default() };
    let project =
        compare::enter(plain, (PLAIN, Some(&base)), (model.as_deref(), effort.as_deref()), &allow, ask.trust)?;
    let same = all(&events).iter().rposition(|(e, later)| {
        e.data["runs"] == json!(ask.runs)
            && finished(later).is_none()
            && jobs.iter().enumerate().all(|(i, j)| match e.data["sources"][i]["request"].as_u64() {
                Some(seq) => seq == j.position.request,
                None => latest_request(&j.events).len() == j.events.len(),
            })
    });
    let mut in_the_way = None;
    if let Some(n) = same.map(|i| i as u64 + 1) {
        let _lock = RunLock::take(&lock_name(plain, n))
            .map_err(|_| format!("practice {n} is about the same and is running right now"))?;
        let (plan, _) = known(&events, n)?;
        match still_fits(&with_only(plain, &plan.skills), &mut *store, n) {
            Ok(()) => {
                return Err(format!(
                    "practice {n} is about the same and was not finished. Go on with it: harewire practice --go-on {n}"
                ));
            }
            Err(why) => in_the_way = Some((n, why)),
        }
    }

    let settings = settings(&project, profile);
    let writer = ask.improver.filter(|name| !settings.iter().any(|s| s.name == *name));
    if ask.usd.is_none()
        && !asks
        && (settings.iter().any(|s| project.may_cost(s.own.model.as_deref()))
            || writer.is_some_and(|name| project.may_cost(Some(name))))
    {
        return Err("this practice may cost money. Set a limit for the whole practice with --usd <amount>".into());
    }
    // A server or a program of its own does what it does out there, whatever folder the work is in.
    let tools = project.config.tool.iter().filter(|t| t.command.is_some()).map(|t| t.name().to_string());
    let off: Vec<_> = tools.filter(|t| !allow.iter().any(|g| g.split([' ', ':', '/']).next() == Some(t))).collect();
    let mut reach = vec![];
    let mut both: BTreeSet<(String, String)> = BTreeSet::new();
    let mut per_try: f64 = 0.0;
    let mut call: Option<f64> = None;
    let mut priced = true;
    for job in &jobs {
        let events = &job.events;
        let cost = cost_of(events, &project);
        priced &= cost.is_some();
        per_try = per_try.max(cost.unwrap_or(0.0));
        call = [call, dearest_call(events)].into_iter().flatten().reduce(f64::max);
        reach.extend(outward(events, plain).into_iter().map(|(command, why)| (name(&job.run), command, why)));
        // It was there before, the run changed it, and the check names it: the work, or the answer to it. Only a person can tell.
        let named: BTreeSet<_> = job.checks.iter().flat_map(|c| words(c)).collect();
        let changed = touched(events).into_iter().flat_map(|t| t.changes).filter(|c| c.before.is_some());
        both.extend(changed.filter(|c| named.contains(&c.path.to_lowercase())).map(|c| (name(&job.run), c.path)));
    }
    let scripts = ask.scripts || runs_python(&project, &allow);
    let one = plain.task("")?;
    let count = jobs.len() as f64 * ask.tries as f64;
    let later = if ask.from_step { 4.0 } else { 3.0 };
    let weights: Vec<f64> = settings.iter().map(|s| weight(&project, s.own.model.as_ref())).collect();
    let writer = match ask.improver {
        Some(who) => match settings.iter().position(|s| s.name == who) {
            Some(i) => weights[i],
            None => weight(&project, Some(&who.to_string())),
        },
        None => 1.0,
    };
    // Whoever does best writes the notes, so that can be the dearest of them.
    let dearest = if ask.improver.is_some() { writer } else { weights.iter().copied().fold(1.0, f64::max) };
    let tries = count * (weights.iter().sum::<f64>() + later);
    let expected = per_try * (tries + 3.0 * IMPROVER * writer);
    let ceiling = one.max_usd.map(|each| each * (count * (settings.len() as f64 + later) + 3.0));
    let most = (per_try * 2.0 * (tries + 3.0 * IMPROVER * dearest)).max(0.05).min(ceiling.unwrap_or(f64::MAX));
    let usd = ask.usd.or((priced && !project.scripted()).then_some((most * 100.0).ceil() / 100.0));
    if let Some(who) = ask.improver {
        may_improve(who, &settings, &project, usd.is_some())?;
    }
    let mut plan = Plan {
        runs: ask.runs.clone(),
        sources: jobs.iter().map(|job| job.position).collect(),
        goal: jobs[0].goal.clone(),
        profile: profile.clone(),
        model: model.clone(),
        effort: effort.clone(),
        checks: jobs.iter().map(|j| j.checks.clone()).collect(),
        skills: plain.skills.iter().map(|u| u.skill.id()).collect(),
        settings,
        weights,
        per_try: Some(per_try).filter(|p| *p > 0.0),
        call,
        tries: ask.tries,
        at_once: ask.at_once,
        usd,
        improver: ask.improver.map(str::to_string),
        teach: ask.teach,
        scripts,
        from_step: ask.from_step,
        off,
        allow,
    };
    // Words of the plan are written down, and a key does not belong there.
    if project.secrets().iter().any(|s| json!(plan).to_string().contains(s)) {
        return Err(
            "the words of this practice hold the value of a key, and they would be written down. Leave it out".into()
        );
    }

    // ---- say it, and ask
    let runs: Vec<_> = ask.runs.iter().map(|r| name(r)).collect();
    let which = if runs.len() == 1 { format!("session {}", runs[0]) } else { format!("sessions {}", runs.join(", ")) };
    eprintln!("{}  {}\n", screen.bold(&format!("Practice on {which}")), safe(&first_words(&one_line(&plan.goal), 90)));
    let names: Vec<_> = plan.settings.iter().map(|s| s.name.as_str()).collect();
    let each = match jobs.len() {
        1 => format!("{} tries each", plan.tries),
        n => format!("{} tries each on each of the {n} jobs", plan.tries),
    };
    eprintln!(
        "  1. Settings: {}. {each}.{}",
        names.join(", "),
        // With too few tries nothing is clear.
        match (plan.teach, chance((count as u32, count as u32), (0, count as u32)) <= 0.05) {
            (false, true) => " If one of them is clearly enough, that is the end of it.",
            _ => "",
        }
    );
    eprintln!(
        "  2. Notes: one proposal about how the agent works, one about what somebody in the field knows, one made of both. {each}."
    );
    eprintln!("  3. Checks say what helped, and nothing else. The best is kept as a draft that you can switch on.");
    match (plan.usd, priced) {
        (Some(most), true) => {
            eprintln!(
                "  All of it: at most {}. I expect about {}, or less if a setting is enough.",
                money(Some(most)),
                money(Some(expected.min(most)))
            );
            if per_try > 0.0 {
                eprintln!(
                    "  That is what {:.0} jobs like this cost now. Once a setting is found to work, I say after how many jobs notes would pay off against it.",
                    (expected.min(most) / per_try).max(1.0)
                );
            }
        }
        (Some(most), false) => eprintln!("  All of it: at most {}.", money(Some(most))),
        _ if project.scripted() => eprintln!("  This loop asks no model."),
        _ => eprintln!(
            "  What this model costs is not known, so there is no limit in money. One try: at most {} steps.",
            one.max_steps
        ),
    }
    if !plan.off.is_empty() || plain.config.tool.iter().any(|t| t.id == "mcp") {
        let servers = plain.config.tool.iter().filter(|t| t.id == "mcp").map(|t| t.name().to_string());
        eprintln!(
            "  Off in practice, because they work outside the copies: {}.",
            servers.chain(plan.off.clone()).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")
        );
    }
    for (run, file) in &both {
        eprintln!(
            "  Session {run} changed {0}, which its check names. I take {0} for the work, so tries may change it too. If the right answer is in there, say no: \
             put it where no session can change it, and do the job again.",
            safe(&one_line(file))
        );
    }
    for (run, command, why) in reach.iter().take(5) {
        eprintln!(
            "  Session {run} did `{}`. Not in practice: {why}. If it is harmless: --allow \"shell = …\"",
            clip(&one_line(command), 80)
        );
    }
    for u in &plain.skills {
        if let Some((file, sign)) = u.skill.sends() {
            eprintln!(
                "  The skill `{}` has {}, which uses `{sign}`, so it can send something. It is refused in practice.",
                u.skill.name,
                safe(&one_line(file))
            );
        }
    }
    if !again.is_empty() {
        let list = again.iter().map(|g| safe(&one_line(g))).collect::<Vec<_>>().join("`, `");
        match asks || ask.trust {
            true => eprintln!("  Allowed in the copies, because it was for these sessions: `{list}`."),
            false => {
                eprintln!(
                    "  These sessions were also allowed `{list}`. Practice is not, unless you say so with --allow."
                )
            }
        }
    }
    eprintln!("  Nobody is asked while it runs: what is not allowed beforehand is refused.");
    eprintln!(
        "  Each try has a copy of the files, and its commands run in a fence around that: nothing else on this PC, no network."
    );
    let news = plan.scripts && !runs_python(&project, &plan.allow);
    if news {
        eprintln!("  Proposals may bring Python scripts, and those run in the copies before you have read them.");
    } else if !plan.scripts && !term::someone_is_here() {
        eprintln!("  Notes only: scripts would be programs that nobody has read. Allow them with --scripts.");
    }
    if asks {
        let (y, a, n) = (screen.bold("y"), screen.bold("a"), screen.bold("n"));
        let answer = match plan.scripts {
            true => {
                eprint!("\n  {y} start   {n} leave it > ");
                term::key("yn", &term::cancel())
            }
            false => {
                eprint!(
                    "\n  {y} start, notes only   {a} start, notes may bring scripts that run in the copies   {n} leave it > "
                );
                term::key("yan", &term::cancel())
            }
        };
        eprintln!("{}", if matches!(answer, Some('y' | 'a')) { "start" } else { "leave it" });
        match answer {
            Some('a') => plan.scripts = true,
            Some('y') => {}
            _ => return Err("practice was not started".into()),
        }
    }
    if let Some((n, why)) = in_the_way {
        eprintln!("  Practice {n} was about the same and cannot go on, because {}. It is closed.", safe(&why));
        close(&mut *store, n, &why)?;
    }
    let seq = store.append(PROJECT, now_ms(), "practice.started", &json!(plan))?;
    let all = all(&store.events(PROJECT)?);
    let n = all.iter().position(|(e, _)| e.seq == seq).ok_or("the practice was not written down")? as u64 + 1;
    if !powers(&plan).is_empty() {
        trust::started_here(&all[n as usize - 1].0)?;
    }
    let _lock = RunLock::take(&lock_name(plain, n))?;
    let tried = BTreeSet::new();
    Practice { n, plan, jobs, plain, store, screen, trust: ask.trust, json: ask.json, tried, work: None }.work()
}

/// The project with the skills that were on when the practice began, and no others.
pub(super) fn with_only(plain: &Project, ids: &[String]) -> Project {
    let mut project = plain.clone();
    skills::only(&mut project, ids);
    project
}

pub(super) fn may_improve(who: &str, settings: &[Setup], project: &Project, limited: bool) -> Result<(), String> {
    if let Some(model) = project.models.get(who).filter(|_| !settings.iter().any(|s| s.name == who)) {
        return match model.price.is_some() || !limited {
            true => Ok(()),
            false => Err(format!(
                "`{who}` cannot be the improver here: practice has a limit in money, and what `{who}` costs is not known. Give [models.{who}] a `price`"
            )),
        };
    }
    if settings.iter().any(|s| s.name == who) {
        return Ok(());
    }
    let all: BTreeSet<_> = settings.iter().map(|s| s.name.as_str()).chain(project.names()).collect();
    Err(format!("`{who}` cannot be the improver. It can be one of: {}", all.into_iter().collect::<Vec<_>>().join(", ")))
}

/// Nobody can say what helps if nobody can say what is right.
pub(super) fn ask_for_a_check(
    plain: &Project,
    run: &str,
    goal: &str,
    screen: &Screen,
) -> Result<Option<String>, String> {
    let why = format!(
        "session {run} has no check, so I cannot tell what helps: only a check can say whether a result is right"
    );
    if !term::someone_is_here() {
        return Err(format!(
            "{why}. Name a command that succeeds only then: --check \"…\". To get help with writing one: harewire chat"
        ));
    }
    println!("{why}.");
    println!("Which command succeeds only if the result is right? For example: python check.py, or: cargo test");
    let answer =
        term::line(&format!("{} ", screen.bold("Command, or Enter to write one together:"))).unwrap_or_default();
    if !answer.trim().is_empty() {
        return Ok(Some(answer.trim().into()));
    }
    let ask = format!(
        "I want a check for this kind of job: a small program that exits with 0 only if the result is right.\n\nThe job was:\n{goal}\n\n\
         Look at the files. Then ask me, one question at a time, what makes a result right. When you know, write the program, and show me that it fails \
         on a wrong result."
    );
    let mut chat = Chat::open(plain.clone(), None)?;
    chat.begin_with(&ask)?;
    println!("When the check is there: harewire practice {run} --check \"…\"");
    Ok(None)
}

/// Go on with one that was cut off, that ran out of money, or that ended with a setting.
pub fn go_on(project: &Project, n: Option<u64>, ask: &Ask, screen: &Screen) -> Result<bool, String> {
    let plain = project;
    let mut store = store(plain)?;
    let events = store.events(PROJECT)?;
    let open = || all(&events).iter().rposition(|(_, later)| finished(later).is_none()).map(|i| i as u64 + 1);
    let n = match n.or_else(open) {
        Some(n) => n,
        None => return Err("every practice here is finished. `harewire practice` lists them".into()),
    };
    let _lock = RunLock::take(&lock_name(plain, n)).map_err(|_| format!("practice {n} is running right now"))?;
    let (mut plan, later) = known(&events, n)?;
    if let Some(end) = finished(&later) {
        let more = match end.data["end"].as_str().unwrap_or_default() {
            "setting" => ask.teach,
            "money" => ask.usd.is_some_and(|usd| plan.usd.is_some_and(|had| usd > had)),
            _ => false,
        };
        if !more {
            let how = match end.data["end"].as_str() {
                Some("money") => "it ran out of money. Give it more with --usd",
                Some("setting") => "a setting was enough. To write notes all the same: --teach",
                Some("changed") => "the setup was changed since it began. Practise the sessions again",
                _ => "`harewire practice` shows what came of it",
            };
            return Err(format!("practice {n} is finished: {how}"));
        }
    }
    let started = all(&events).swap_remove(n as usize - 1).0;
    trust::check_started(&format!("Practice {n}"), &started, &powers(&plan), ask.trust, screen)?;
    for held in compare::of_practice(&mut *store, n)? {
        compare::agreed(plain, held.n)?;
    }
    let plain = &with_only(project, &plan.skills);
    if let Err(why) = still_fits(plain, &mut *store, n) {
        return Err(format!(
            "practice {n} cannot go on, because {why}, and its tries would not compare with new ones. Put that back as it was, or begin a new one:              harewire practice {}",
            plan.runs.join(" ")
        ));
    }
    plan.usd = ask.usd.or(plan.usd);
    plan.teach |= ask.teach;
    plan.from_step |= ask.from_step;
    if let Some(who) = ask.improver {
        may_improve(who, &plan.settings, plain, plan.usd.is_some())?;
        plan.improver = Some(who.into());
    }
    let mut jobs = vec![];
    for (i, (run, checks)) in plan.runs.iter().zip(&plan.checks).enumerate() {
        let log = plan.source(run, i, store.events(run)?)?;
        jobs.push(Job { checks: checks.clone(), ..job(plain, &mut *store, run, &[], log)? });
    }
    store.append(
        PROJECT,
        now_ms(),
        "practice.went_on",
        &json!({"practice": n, "usd": plan.usd, "teach": plan.teach, "improver": plan.improver, "from_step": plan.from_step}),
    )?;
    eprintln!("  Practice {n} goes on. What was done already is not done again.");
    let tried = BTreeSet::new();
    Practice { n, plan, jobs, plain, store, screen, trust: ask.trust, json: ask.json, tried, work: None }.work()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_use_only_what_the_config_shows_the_provider_to_know() {
        let of = |extra: &str| {
            let text = format!(
                "model = \"a\"\n[models.a]\nurl = \"http://127.0.0.1:9/v1\"\nmodel = \"m\"\n{extra}\n[models.b]\nurl = \"http://127.0.0.1:9/v1\"\n\
                 model = \"n\"\nprice = {{ input = 1, output = 1 }}\n[models.dear]\nurl = \"http://127.0.0.1:9/v1\"\nmodel = \"no price\"\n\
                 [loop]\nuse = \"loop.native\"\n[policy]\nuse = \"policy.ask\"\n[store]\nuse = \"store.memory\"\n"
            );
            let dir = std::env::temp_dir().join(format!(
                "harewire-settings-{}-{}",
                std::process::id(),
                harewire_core::run::new_id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("harewire.toml"), text).unwrap();
            let project = Project::load(&dir.join("harewire.toml")).unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
            settings(&project, PLAIN).into_iter().map(|s| s.name).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(of("extra = { thinking = { type = \"disabled\" } }"), "plain thinking b");
        assert_eq!(of("extra = { enable_thinking = false }"), "plain thinking b");
        assert_eq!(of("extra = { reasoning_effort = \"off\" }"), "plain thinking b");
        assert_eq!(of(""), "plain think-more b think-less");
        assert_eq!(of("extra = { reasoning_effort = \"high\" }"), "plain b think-less");
        assert_eq!(of("extra = { thinking = { type = \"enabled\" } }"), "plain think-more b no-thinking");
        // Only levels that it has, if the config or the list of models says which.
        assert_eq!(of("levels = [\"low\", \"medium\"]"), "plain b think-less");
        assert_eq!(of("levels = [\"max\"]"), "plain b");
        assert_eq!(of("levels = [\"none\"]\nextra = { reasoning_effort = \"none\" }"), "plain b");
    }
}
