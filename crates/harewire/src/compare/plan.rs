//! What a comparison is going to be: who takes part, what each try is asked, what all of it may cost.

use super::judge::dearest_call;
use super::run::Comparison;
use super::{comparisons, lock_name};
use crate::catalogue::about_thinking;
use crate::copies::{Source, room_for, size};
use crate::fence;
use crate::fork::{cannot_be_rewound, moved, say_left_out};
use crate::history::store;
use crate::plugins::registry;
use crate::practice;
use crate::profiles::{self, PLAIN};
use crate::project::{Project, check};
use crate::screen::{Screen, seconds, tokens};
use crate::setup::build;
use crate::skills;
use crate::term;
use crate::trust;
use harewire_core::assembly::open_snapshot;
use harewire_core::contract::*;
use harewire_core::log::{PROJECT, cut, read_project};
use harewire_core::proc::{Cancel, RunLock};
use harewire_core::run::{Task, fits, knows_the_past, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, path::Path};

/// What a comparison is, as it is written down when it starts.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Plan {
    pub(super) goal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) from: Option<From>,
    pub(super) source: Source,
    pub(super) checks: Vec<String>,
    pub(super) profiles: Vec<Candidate>,
    pub(super) tries: u32,
    pub(super) at_once: usize,
    /// For every profile that does not name its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) model: Option<String>,
    /// The effort level that the person wants, for every profile that says nothing about thinking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) effort: Option<String>,
    /// Allowed for this comparison, besides what the project allows.
    pub(super) allow: Vec<String>,
    /// MCP servers of the project that no profile gets in this comparison.
    pub(super) off: Vec<String>,
    /// What one try may use.
    pub(super) each: Limits,
    /// What all of them together may use.
    pub(super) total: Limits,
    /// The dearest call of the run it starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) call: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) part: Option<Part>,
}

/// This comparison is a part of a practice. Then only the first answer counts: what a check says would tell the model,
/// and later the one that reads the records, what the right answer is. And nothing is sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub practice: u64,
    pub round: String,
    /// Which of the jobs that are practised, from 0.
    pub job: usize,
    /// Commands that reach out and are allowed all the same, as grants.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub but: Vec<String>,
    /// Places outside the project that the checks are in. Seen with a real model: it followed the path of the check, read
    /// the right answers there and wrote them down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep_out: Vec<String>,
    /// The skills that were on when the practice began. Whatever the person switches on or off meanwhile, all tries have
    /// these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<Vec<String>>,
}

/// A setup that no file in `profiles/` describes. Practice makes them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Own {
    /// The profile it is a change of.
    pub on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
    /// The digest of a skill that practice wrote down in the project's log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    /// The skill whose place it takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub name: String,
    pub why: String,
    pub own: Own,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct From {
    pub(super) run: String,
    pub(super) step: Option<u64>,
    /// Nothing new is said: every try goes on in the middle of the same request.
    pub(super) quietly: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Candidate {
    pub(super) name: String,
    pub(super) why: String,
    pub(super) digest: String,
    pub(super) model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) own: Option<Own>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct Limits {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tokens: Option<u64>,
    pub(super) steps: u32,
    pub(super) seconds: u64,
}

impl Plan {
    pub(super) fn with(&self) -> (Option<&str>, Option<&str>) {
        (self.model.as_deref(), self.effort.as_deref())
    }
}

impl Limits {
    /// Money stays at the agreed total. Practice shares money across comparisons, not tokens.
    pub(super) fn total(self, tries: u32, usd: Option<f64>, practice: bool) -> Result<Self, String> {
        let too_many = "the total budget is too large. Use fewer tries or lower the per-try limits";
        let tokens =
            self.tokens.filter(|_| !practice).map(|n| n.checked_mul(tries.into()).ok_or(too_many)).transpose()?;
        Ok(Self {
            usd,
            tokens,
            steps: self.steps.checked_mul(tries).ok_or(too_many)?,
            seconds: self.seconds.checked_mul(tries.into()).ok_or(too_many)?,
        })
    }
}

pub struct Ask<'a> {
    pub goal: Option<&'a str>,
    pub profiles: &'a [String],
    pub tries: u32,
    pub at_once: usize,
    pub checks: &'a [String],
    pub allow: &'a [String],
    pub usd: Option<f64>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    /// A run and a step to start from.
    pub from: Option<(String, Option<u64>)>,
    pub trust: bool,
    pub json: bool,
    /// For practice: instead of `profiles` and of plain, and what they are for.
    pub own: &'a [Setup],
    pub part: Option<Part>,
    /// Tools that nobody gets, besides servers.
    pub off: &'a [String],
}

/// The project as a profile has it in a comparison, with the model and the effort that the person named. Checked and refused
/// here, before anything is spent.
pub(crate) fn enter(
    plain: &Project,
    (name, own): (&str, Option<&Own>),
    (model, effort): (Option<&str>, Option<&str>),
    allow: &[String],
    yes: bool,
) -> Result<Project, String> {
    let mut project = plain.clone();
    if let Some(model) = model {
        project.choose(model)?;
    }
    if let (Some(level), Some(of)) = (effort, project.model.clone()) {
        project.wish_effort(level, &of);
    }
    let profile = own.map_or(name, |own| own.on.as_str());
    if profile != PLAIN {
        // In a comparison a profile's own model is a part of the profile. A run that is practised had the model that it
        // had.
        profiles::load(&project.file, profile)?.apply(profile, own.and(model), &mut project)?;
    }
    if let Some(own) = own {
        apply(own, name, &mut project)?;
    }
    trust::check(&project, yes, &Screen::new())?;
    let remembered = read_project(&mut *store(&project)?)?.grants;
    profiles::no_borrowed_yes(&project, &remembered)?;
    // A server works out there, where no copy helps. The project's own are left out for everybody; a profile that is
    // about one would not be itself without it.
    for server in servers(&project).into_iter().filter(|s| !allowed_here(s, allow)) {
        if project.brought.contains(&server) {
            return Err(format!(
                "the profile `{name}` brings the server `{server}`, which works outside the copies. If every try may use it: --allow \"{server}/*\""
            ));
        }
    }
    Ok(project)
}

fn apply(own: &Own, name: &str, project: &mut Project) -> Result<(), String> {
    if let Some(model) = &own.model {
        project.choose(model)?;
    }
    if !own.extra.is_empty() {
        let model = project.model.clone().ok_or("there is no [models] to change a setting of")?;
        if about_thinking(&own.extra) {
            project.wish = None;
        }
        project.models.get_mut(&model).expect("chosen above").extra.extend(own.extra.clone());
        project.choose(&model)?;
    }
    if let Some(digest) = &own.skill {
        let skill = practice::proposed(&store(project)?.events(PROJECT)?, digest)?;
        project.skills.retain(|u| Some(&u.skill.name) != own.instead_of.as_ref());
        // Its scripts are allowed by the comparison, for this comparison, if at all.
        skills::put(project, skills::Used { skill, allowed: vec![], by_profile: false });
    }
    project.profile = name.into();
    Ok(())
}

pub(super) fn servers(project: &Project) -> Vec<String> {
    project.config.tool.iter().filter(|t| t.id == "mcp").map(|t| t.name().to_string()).collect()
}

pub(super) fn allowed_here(server: &str, allow: &[String]) -> bool {
    allow.iter().any(|g| g.split([' ', ':', '/']).next() == Some(server))
}

/// Nobody gets the tools in `off`. In practice the shell also refuses what reaches out.
pub(super) fn narrow(project: &mut Project, off: &[String], part: Option<&Part>) {
    project.config.tool.retain(|t| !off.contains(&t.name().to_string()));
    project.inside_only = part.map(|part| part.but.clone());
    // Always, whatever the config says: the other tries, the person's files and whoever marks the work are out of reach.
    let rules = project.fence.get_or_insert_default();
    rules.copy = true;
    rules.keep.clone_from(&project.keep);
    for shell in project.config.tool.iter_mut().filter(|t| t.id == "shell") {
        if let Some(part) = part {
            shell.config = Some(json!({"inside_only": true, "but": part.but, "keep_out": part.keep_out}));
        }
    }
}

pub(super) fn digest_of(project: &Project) -> String {
    profiles::about(project)["digest"].as_str().unwrap_or_default().into()
}

pub fn start(plain: &Project, ask: &Ask, screen: &Screen) -> Result<bool, String> {
    let own: Vec<_> = ask.own.iter().map(|s| (s.name.clone(), Some(&s.own))).collect();
    let mut names = if own.is_empty() { vec![PLAIN.to_string()] } else { vec![] };
    for name in ask.profiles.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.into());
        }
    }
    if names.len() < 2 && own.is_empty() {
        return Err("a comparison needs a profile to compare with the project's own setup: --profiles <name>,<name>. `harewire profiles` lists them".into());
    }
    fence::needed_for_tries(plain)?;
    let mut snapshot = open_snapshot(&plain.config, &registry()).map_err(|p| p.join("; "))?;
    let mut store = store(plain)?;
    let (from_cut, call) = match &ask.from {
        Some((run, step)) => {
            let events = practice::comparison_source(&mut *store, run, ask.part.as_ref())?;
            (Some(cut(run, &events, *step)?), dearest_call(&events))
        }
        None => (None, None),
    };
    let source = match &from_cut {
        Some(cut) => Source::at(cut)?,
        None => Source::now(&mut *snapshot, &plain.config.dir)?,
    };
    let goal =
        ask.goal.or(from_cut.as_ref().map(|c| c.task.goal.as_str())).ok_or("say what to do: harewire compare \"…\"")?;

    let mut checks: Vec<String> = from_cut.iter().flat_map(|c| c.task.checks.iter().map(|c| c.name.clone())).collect();
    // Practice says itself which they are, and they stay the same from its first comparison to its last.
    let of_project = plain.checks.iter().filter(|_| ask.part.is_none());
    checks.extend(of_project.chain(ask.checks).cloned());
    let mut seen = BTreeSet::new();
    checks.retain(|c| seen.insert(c.clone()));

    let mut projects = vec![];
    let candidates: Vec<_> = names.iter().map(|n| (n.clone(), None)).chain(own).collect();
    for (name, own) in &candidates {
        projects.push(enter(plain, (name, *own), (ask.model, ask.effort), ask.allow, ask.trust)?);
    }
    let off = servers(plain).into_iter().filter(|s| !allowed_here(s, ask.allow)).chain(ask.off.iter().cloned());
    let off: Vec<_> = off.collect::<BTreeSet<_>>().into_iter().collect();
    projects.iter_mut().for_each(|p| narrow(p, &off, ask.part.as_ref()));
    // A comparison writes its words down, for every try and for later. A key does not belong there.
    if projects.iter().flat_map(Project::secrets).any(|s| goal.contains(&s) || checks.iter().any(|c| c.contains(&s))) {
        return Err(
            "the words of this comparison hold the value of a key, and they would be written down. Leave it out".into(),
        );
    }
    if ask.part.is_none() && ask.usd.is_none() && !term::someone_is_here() && projects.iter().any(|p| p.may_cost(None))
    {
        return Err("this comparison may cost money. Set a limit for all tries with --usd <amount>".into());
    }
    let one = plain.task(goal)?;
    let all = candidates.len() as u32 * ask.tries;
    // A try gets what any request gets, as far as the comparison's own budget reaches.
    let each = Limits { usd: one.max_usd, tokens: one.max_tokens, steps: one.max_steps, seconds: one.max_seconds };
    let total = each.total(all, ask.usd.or(each.usd.map(|u| u * all as f64)), ask.part.is_some())?;
    let profiles = projects.iter().zip(&candidates).map(|(p, (_, own))| Candidate {
        name: p.profile.clone(),
        why: ask.own.iter().find(|s| s.name == p.profile).map_or(&p.why, |s| &s.why).clone(),
        digest: digest_of(p),
        model: p.model.clone(),
        own: own.cloned(),
    });
    let quietly = ask.goal.is_none() && from_cut.as_ref().is_some_and(|c| c.midway);
    let plan = Plan {
        goal: goal.into(),
        from: ask.from.clone().map(|(run, step)| From { run, step, quietly }),
        source,
        checks,
        profiles: profiles.collect(),
        tries: ask.tries,
        at_once: ask.at_once,
        model: ask.model.map(str::to_string),
        effort: ask.effort.map(str::to_string),
        allow: ask.allow.to_vec(),
        off,
        each,
        total,
        call,
        part: ask.part.clone(),
    };
    // Every profile has to stand before the first one runs. A profile that cannot start would look like one that lost.
    let past = from_cut.as_ref().is_some_and(|c| !c.history.is_empty());
    for project in &projects {
        let wrong = |e: String| format!("the profile `{}`: {e}", project.profile);
        if plan.total.usd.is_some()
            && let Some(name) = project.model.as_ref().filter(|n| project.models[*n].price.is_none())
        {
            return Err(wrong(format!(
                "the comparison has a money budget, but the price of `{name}` is not known. Give [models.{name}] a `price`"
            )));
        }
        let plugins = build(project).map_err(wrong)?;
        let usd = plan.each.usd.or(plan.total.usd); // as a try will have it
        fits(&plugins, &Task { max_usd: usd, ..task(&plan, project, &plain.config.dir)? }).map_err(wrong)?;
        if past {
            knows_the_past(&plugins).map_err(wrong)?;
        }
        let the_loop = plugins.the_loop();
        if !the_loop.version.satisfies(Version(1, 3)) {
            eprintln!(
                "  The loop `{}` of the profile `{}` speaks loop {} and cannot say whose fault a failure is, so a provider that is away \
                 counts against this profile.",
                the_loop.id, project.profile, the_loop.version
            );
        }
    }
    let whole = snapshot.restore(&plan.source.place, plan.source.at, None)?;
    room_for(whole.bytes * all as u64)?;

    if plan.part.is_some() {
        return write_down(plain, plan, projects, store, snapshot, screen)?.run(false);
    }
    eprintln!("  {} profiles, {} tries each: {}", plan.profiles.len(), plan.tries, names.join(", "));
    eprintln!("  {}", budget_line(&plan, all));
    eprintln!("  {} copies of {}, {} in all.", all, size(whole.bytes), size(whole.bytes * all as u64));
    for (project, line) in projects.iter().filter_map(|p| Some((p, p.other_effort()?))) {
        eprintln!("  {}: {}", project.profile, term::safe(&line));
    }
    say_left_out(&plan.source.left_out(&whole.missing));
    if let Some(cut) = &from_cut {
        cannot_be_rewound(&cut.outside, screen).iter().for_each(|l| eprintln!("  {l}"));
    }
    if !plan.off.is_empty() {
        eprintln!(
            "  Off in this comparison, because they work outside the copies: {}. For all profiles: --allow \"{}/*\"",
            plan.off.join(", "),
            plan.off[0]
        );
    }
    eprintln!("  Nobody is asked during a comparison: what is not allowed beforehand is refused and counted.");
    eprintln!(
        "  Each try has a copy of the files, and its commands run in a fence around that: nothing else on this PC, no network."
    );
    if plan.checks.is_empty() {
        eprintln!("  There are no checks, so nobody can win. This will only compare.");
    }
    if ask.usd.is_none() && term::someone_is_here() {
        eprint!("\n  {} start   {} leave it > ", screen.bold("y"), screen.bold("n"));
        let go = term::key("yn", &Cancel::default()) == Some('y');
        eprintln!("{}", if go { "start" } else { "leave it" });
        if !go {
            return Err("the comparison was not started".into());
        }
    }
    write_down(plain, plan, projects, store, snapshot, screen)?.run(ask.json)
}

fn write_down<'a>(
    plain: &Project,
    plan: Plan,
    projects: Vec<Project>,
    mut store: Box<dyn StorePlugin>,
    snapshot: Box<dyn SnapshotPlugin>,
    screen: &'a Screen,
) -> Result<Comparison<'a>, String> {
    let seq = store.append(PROJECT, now_ms(), "comparison.started", &json!(plan))?;
    let comparisons = comparisons(&mut *store)?;
    let n = comparisons.iter().position(|(e, _)| e.seq == seq).ok_or("the comparison was not written down")? as u64 + 1;
    if !plan.allow.is_empty() {
        trust::started_here(&comparisons[n as usize - 1].0)?;
    }
    let lock = RunLock::take(&lock_name(&plain.file, n))?;
    let turned = BTreeSet::new();
    Ok(Comparison { n, plan, projects, store, snapshot, tries: vec![], turned, screen, _lock: lock })
}

pub(super) fn budget_line(plan: &Plan, all: u32) -> String {
    let amount = |l: &Limits| {
        let list = [l.usd.map(|u| format!("${u:.2}")), l.tokens.map(tokens)];
        let list: Vec<_> = list.into_iter().flatten().collect();
        if list.is_empty() { "no limit in money or tokens".into() } else { list.join(" and ") }
    };
    format!(
        "All {all} tries together: at most {}. One try: at most {}, {} steps, {}. {} at a time.",
        amount(&plan.total),
        amount(&Limits { usd: plan.total.usd.map(|t| plan.each.usd.map_or(t, |e| e.min(t))), ..plan.each }),
        plan.each.steps,
        seconds(plan.each.seconds as f64),
        plan.at_once
    )
}

/// What one try is asked, in `folder`.
pub(super) fn task(plan: &Plan, project: &Project, folder: &Path) -> Result<Task, String> {
    let grants = [project.grants(), plan.allow.clone()].concat();
    // In practice the model does not hear how it is checked. In a new job nobody would tell it either, and a path to the
    // check can be a path to the answer.
    let told_checks: &[String] = if plan.part.is_some() { &[] } else { &plan.checks };
    let mut told = project.tell(folder, told_checks, Some(&grants));
    if plan.from.is_some() {
        told += &moved(&plan.source.place, folder);
    }
    Ok(Task {
        goal: plan.goal.clone(),
        workspace: folder.into(),
        max_steps: plan.each.steps,
        max_seconds: plan.each.seconds,
        max_tokens: plan.each.tokens,
        max_usd: plan.each.usd,
        instructions: Some(told),
        checks: plan.checks.iter().map(|c| check(c)).collect(),
        grants,
        max_fixes: if plan.part.is_some() { 0 } else { 2 },
    })
}
