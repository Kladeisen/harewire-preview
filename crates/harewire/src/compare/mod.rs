//! `harewire compare`: the same task with several profiles, several times each, side by side in copies.
//!
//! Every try is a process of its own with its own copy and its own log, so a broken profile can spoil nothing but its
//! own try. The comparison itself is written to the project's log as it goes: killed in the middle, it knows what it
//! knows and can go on. Who won is worked out in `verdict`, from passed checks and nothing else.
//!
//! `plan` says what is going to be done and asks. `run` does it, one process for each try. `judge` reads the logs and says
//! who won. `show` is what a person sees of it.

mod judge;
mod plan;
mod run;
mod show;

pub(crate) use judge::with_the_open_call;
pub use judge::{Bill, How, RULE, Row, Try, Verdict, chance, dearest_call, verdict};
pub(crate) use plan::enter;
pub use plan::{Ask, Own, Part, Setup, start};
pub use run::one_try;
pub(crate) use show::hint_for;
pub use show::{list, show};

use crate::copies::{self, Copy, room_for};
use crate::history::store;
use crate::plugins::registry;
use crate::project::Project;
use crate::screen::Screen;
use crate::trust;
use harewire_core::assembly::open_snapshot;
use harewire_core::contract::*;
use harewire_core::digest;
use harewire_core::log::PROJECT;
use harewire_core::proc::RunLock;
use harewire_core::run::now_ms;
use plan::{Plan, budget_line, digest_of, narrow};
use run::Comparison;
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

/// The comparison can reject a raw pass after the try's own log has been copied.
pub(crate) fn judged(store: &mut dyn StorePlugin) -> Result<HashMap<String, Try>, String> {
    Ok(store
        .events(PROJECT)?
        .into_iter()
        .filter(|e| e.kind == "comparison.try")
        .filter_map(|e| serde_json::from_value::<Try>(e.data).ok())
        .map(|t| (t.run.clone(), t))
        .collect())
}

/// What a comparison at work holds. `project`: its config file, however the path is written.
pub fn lock_name(project: &Path, n: u64) -> String {
    format!("comparison-{}-{n}", digest(&json!(trust::place(project))))
}

/// Every comparison in the project's log, the first is number 1: its plan and its tries.
fn comparisons(store: &mut dyn StorePlugin) -> Result<Vec<(Event, Vec<Event>)>, String> {
    let mut all: Vec<(Event, Vec<Event>)> = vec![];
    for e in store.events(PROJECT)? {
        if e.kind == "comparison.started" {
            all.push((e, vec![]));
        } else if e.kind.starts_with("comparison.")
            && let Some((_, later)) =
                e.data["comparison"].as_u64().and_then(|n| all.get_mut((n as usize).wrapping_sub(1)))
        {
            later.push(e);
        }
    }
    Ok(all)
}

fn known(n: u64, store: &mut dyn StorePlugin) -> Result<(Plan, Vec<Try>, Vec<Event>), String> {
    let mut all = comparisons(store)?;
    let at = (n as usize).wrapping_sub(1);
    if at >= all.len() {
        return Err(format!("there is no comparison {n} in this project. `harewire compare` lists them"));
    }
    let (started, later) = all.swap_remove(at);
    let mut plan: Plan =
        serde_json::from_value(started.data).map_err(|e| format!("comparison {n} cannot be read: {e}"))?;
    if let Some(again) = later.iter().rfind(|e| e.kind == "comparison.went_on" && e.data["total"].is_object()) {
        plan.total = serde_json::from_value(again.data["total"].clone()).map_err(|e| e.to_string())?;
        plan.tries = again.data["tries"].as_u64().map_or(plan.tries, |n| n as u32);
    }
    let tries =
        later.iter().filter(|e| e.kind == "comparison.try").filter_map(|e| serde_json::from_value(e.data.clone()).ok());
    Ok((plan, tries.collect(), later))
}

/// A comparison that was made for a practice.
pub struct Held {
    pub n: u64,
    pub part: Part,
    pub names: Vec<String>,
    /// Of each.
    pub tries_each: u32,
    pub tries: Vec<Try>,
    pub finished: bool,
    /// Tries that say nothing yet.
    pub missing: u32,
    /// What its budget is too small for, if it is: money or tokens.
    pub needs: Option<&'static str>,
}

pub fn of_practice(store: &mut dyn StorePlugin, practice: u64) -> Result<Vec<Held>, String> {
    let mut held = vec![];
    for (i, (started, _)) in comparisons(store)?.iter().enumerate() {
        if started.data["part"]["practice"] != practice {
            continue;
        }
        let (plan, tries, later) = known(i as u64 + 1, store)?;
        let missing = run::left(&plan, &tries).len() as u32;
        let needs = run::short_of(&plan, &tries).map(|(what, _)| what);
        held.push(Held {
            missing,
            needs,
            n: i as u64 + 1,
            part: plan.part.unwrap_or_default(),
            names: plan.profiles.into_iter().map(|k| k.name).collect(),
            tries_each: plan.tries,
            tries,
            finished: show::state(&later, "") == "finished",
        });
    }
    Ok(held)
}

/// Is every setup of this comparison still what it was when the comparison began? If not, why.
pub fn still_fits(plain: &Project, n: u64) -> Result<(), String> {
    let (plan, ..) = known(n, &mut *store(plain)?)?;
    for k in &plan.profiles {
        let who = (k.name.as_str(), k.own.as_ref());
        let mut project = enter(plain, who, plan.model.as_deref(), &plan.allow, false)?;
        narrow(&mut project, &plan.off, plan.part.as_ref());
        if digest_of(&project) != k.digest {
            return Err(format!("the setup of `{}` is not what it was when it began", k.name));
        }
    }
    Ok(())
}

/// The person agreed here to what a practice was allowed, so also to it in the comparisons of that practice.
pub fn agreed(plain: &Project, n: u64) -> Result<(), String> {
    trust::started_here(&comparisons(&mut *store(plain)?)?.swap_remove(n as usize - 1).0)
}

/// Go on with a comparison that was cut off, ran out of money, or lost tries to a provider that was away.
pub fn go_on(
    plain: &Project,
    n: u64,
    usd: Option<f64>,
    more: Option<u32>,
    yes: bool,
    as_json: bool,
    screen: &Screen,
) -> Result<bool, String> {
    let mut store = store(plain)?;
    let lock = RunLock::take(&lock_name(&plain.file, n)).map_err(|_| format!("comparison {n} is running right now"))?;
    let (mut plan, tries, _) = known(n, &mut *store)?;
    let started = comparisons(&mut *store)?.swap_remove(n as usize - 1).0;
    trust::check_started(&format!("Comparison {n}"), &started, &plan.allow, yes, screen)?;
    let mut projects = vec![];
    for k in &plan.profiles {
        let who = (k.name.as_str(), k.own.as_ref());
        let mut project = enter(plain, who, plan.model.as_deref(), &plan.allow, yes)?;
        narrow(&mut project, &plan.off, plan.part.as_ref());
        if digest_of(&project) != k.digest {
            return Err(format!(
                "the setup of `{}` is not what it was when comparison {n} began, so the tries would not compare. Start a new comparison",
                k.name
            ));
        }
        projects.push(project);
    }
    if let Some(more) = more {
        if more < plan.tries {
            return Err(format!(
                "comparison {n} has {} tries of each profile already. --tries can only be more",
                plan.tries
            ));
        }
        plan.tries = more;
        let all = plan.profiles.len() as u32 * more;
        plan.total = plan.each.total(all, plan.total.usd, plan.part.is_some())?;
    }
    if usd.is_some() {
        plan.total.usd = usd;
    }
    let mut snapshot = open_snapshot(&plain.config, &registry()).map_err(|p| p.join("; "))?;
    let whole = snapshot.restore(&plan.source.place, plan.source.at, None)?;
    let mut comparison =
        Comparison { n, plan, projects, store, snapshot, tries, turned: BTreeSet::new(), screen, _lock: lock };
    comparison.collect_what_was_cut_off()?;
    let left = comparison.left().len();
    room_for(whole.bytes * left as u64)?;
    if comparison.plan.part.is_none() {
        eprintln!(
            "  {left} tries are left. {}",
            budget_line(&comparison.plan, comparison.plan.profiles.len() as u32 * comparison.plan.tries)
        );
    }
    let again = json!({"comparison": n, "total": comparison.plan.total, "tries": comparison.plan.tries});
    comparison.store.append(PROJECT, now_ms(), "comparison.went_on", &again)?;
    comparison.run(as_json)
}

fn copies_of(project: &Project, n: u64) -> Result<Vec<Copy>, String> {
    let all = copies::all()?.into_iter().filter_map(|(_, copy)| copy);
    Ok(all.filter(|c| c.comparison == Some(n) && trust::place(&c.project) == trust::place(&project.file)).collect())
}

/// Remove a comparison's copies. What it found out stays in the log.
pub fn forget(project: &Project, n: u64) -> Result<String, String> {
    let mut store = store(project)?;
    known(n, &mut *store)?;
    let _lock =
        RunLock::take(&lock_name(&project.file, n)).map_err(|_| format!("comparison {n} is running right now"))?;
    let all = copies_of(project, n)?;
    for copy in &all {
        copies::remove(copy.home())?;
    }
    store.append(PROJECT, now_ms(), "comparison.forgotten", &json!({"comparison": n, "copies": all.len()}))?;
    Ok(format!("Removed {} copies of comparison {n}. What it found out is still in: harewire compare {n}", all.len()))
}
