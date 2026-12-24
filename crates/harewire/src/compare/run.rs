//! The tries of a comparison at work: each in a copy and a process of its own, and one budget over all of them.

use super::judge::{How, Try, judge, review, rows, short, verdict, with_the_open_call};
use super::plan::{Candidate, From, Part, Plan, digest_of, enter, narrow, task};
use super::{copies_of, show::report};
use crate::copies::{Copy, Made, make, ready};
use crate::history::store;
use crate::plugins::registry;
use crate::project::{FILE, Project};
use crate::screen::{Screen, money, seconds};
use crate::setup::build;
use crate::skills;
use crate::term::{self, one_line};
use crate::trust;
use harewire_core::assembly::{Slot, open_store};
use harewire_core::contract::*;
use harewire_core::log::{PROJECT, cut};
use harewire_core::proc::{Cancel, Contained, RunLock, spawn};
use harewire_core::run::{Origin, Status, Task, begin, new_id, now_ms};
use harewire_core::stdio::clip;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

/// What the try's own process is told.
#[derive(Serialize, Deserialize)]
pub(super) struct Job {
    pub(super) comparison: u64,
    pub(super) profile: Candidate,
    pub(super) n: u32,
    pub(super) model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) effort: Option<String>,
    pub(super) off: Vec<String>,
    pub(super) from: Option<From>,
    #[serde(default)]
    pub(super) part: Option<Part>,
    pub(super) copy: Copy,
    pub(super) task: Task,
}
pub(super) const JOB: &str = "try.json";
pub(super) const LOG: &str = "log.db";
pub(super) const SAID: &str = "said.txt";

pub(super) fn log_slot(copy: &Copy) -> Slot {
    let path = copy.home().join(LOG).display().to_string();
    Slot { id: "store.sqlite".into(), config: Some(json!({"path": path})), ..Default::default() }
}

/// `harewire try <folder>`: what a try's own process does.
pub fn one_try(dir: &Path) -> Result<bool, String> {
    let inside = dir.canonicalize().ok().zip(trust::home()?.join("copies").canonicalize().ok());
    if !inside.is_some_and(|(dir, copies)| dir.starts_with(copies)) {
        return Err("this is only for the tries of a comparison".into());
    }
    let bytes = fs::read(dir.join(JOB)).map_err(|e| format!("cannot read what to do: {e}"))?;
    let job: Job = serde_json::from_slice(&bytes).map_err(|e| format!("cannot read what to do: {e}"))?;
    // Read again from the disk, so also asked about again: an earlier try could have been at these files.
    let mut plain = Project::load(&job.copy.project)?;
    skills::switch_on(&mut plain)?;
    if let Some(with) = job.part.as_ref().and_then(|p| p.with.as_ref()) {
        skills::only(&mut plain, with);
    }
    let who = (job.profile.name.as_str(), job.profile.own.as_ref());
    let with = (job.model.as_deref(), job.effort.as_deref());
    let mut project = enter(&plain, who, with, &job.task.grants, false)?;
    narrow(&mut project, &job.off, job.part.as_ref());
    if digest_of(&project) != job.profile.digest {
        return Err(format!("the setup of `{}` was changed while the comparison was running", job.profile.name));
    }
    let mut real_store = store(&project)?;
    let cut = match &job.from {
        Some(from) => {
            let events = crate::practice::comparison_source(&mut *real_store, &from.run, job.part.as_ref())?;
            Some(cut(&from.run, &events, from.step)?)
        }
        None => None,
    };
    let mut project = project.inside(&job.copy.folder);
    project.config.store = log_slot(&job.copy);
    // What the person said yes to for this project, and which tools the person has seen.
    let mut own = open_store(&project.config, &registry()).map_err(|p| p.join("; "))?;
    for e in real_store
        .events(PROJECT)?
        .iter()
        .filter(|e| ["grant.added", "grant.removed", "tool.pinned"].contains(&&*e.kind))
    {
        own.append(PROJECT, e.ts, &e.kind, &e.data)?;
    }
    drop((own, real_store));
    let about = json!({"copy": job.copy, "comparison": {"comparison": job.comparison, "profile": job.profile.name, "try": job.n}});
    let origin = Origin {
        id: Some(job.copy.run.clone()),
        cut,
        quietly: job.from.is_some_and(|f| f.quietly),
        about: about.as_object().cloned().unwrap_or_default(),
    };
    let mut plugins = build(&project)?;
    let done = begin(&mut plugins, job.task, origin, Cancel::default(), &mut |_: &Event| {})?;
    Ok(done.status == Status::Done)
}

pub(super) struct Comparison<'a> {
    pub(super) n: u64,
    pub(super) plan: Plan,
    /// One per profile, in the plan's order.
    pub(super) projects: Vec<Project>,
    pub(super) store: Box<dyn StorePlugin>,
    pub(super) snapshot: Box<dyn SnapshotPlugin>,
    pub(super) tries: Vec<Try>,
    /// What was started since this process took the comparison up.
    pub(super) turned: BTreeSet<(usize, u32)>,
    pub(super) screen: &'a Screen,
    pub(super) _lock: RunLock,
}

pub(super) struct Running {
    pub(super) profile: usize,
    pub(super) n: u32,
    pub(super) most: Most,
    pub(super) copy: Copy,
    pub(super) process: Contained,
}

/// What one try may use.
#[derive(Clone, Copy)]
pub(super) struct Most {
    pub(super) usd: Option<f64>,
    pub(super) tokens: Option<u64>,
}

/// Which tries are to come: one of each profile, then the second of each, so what is left out when the money ends is
/// shared.
pub(super) fn left(plan: &Plan, tries: &[Try]) -> Vec<(usize, u32)> {
    let settled = |profile: &str, n: u32| {
        tries
            .iter()
            .any(|t| t.profile == profile && t.n == n && matches!(t.how, How::Passed | How::Failed | How::Finished))
    };
    let profiles = 0..plan.profiles.len();
    let all = (1..=plan.tries).flat_map(|n| profiles.clone().map(move |k| (k, n)));
    all.filter(|&(k, n)| !settled(&plan.profiles[k].name, n)).collect()
}

/// What one more try may use now, or which limit of the comparison is in the way. `slots`: how many could start now.
pub(super) fn share(plan: &Plan, tries: &[Try], running: &[Most], slots: usize) -> Result<Most, &'static str> {
    let (total, each) = (&plan.total, &plan.each);
    let sum = |f: &dyn Fn(&Try) -> Option<f64>| tries.iter().filter_map(f).sum::<f64>();
    let max = |f: &dyn Fn(&Try) -> Option<f64>| tries.iter().filter_map(f).fold(0.0, f64::max);
    let promised = |f: &dyn Fn(&Most) -> Option<f64>| running.iter().filter_map(f).collect::<Vec<_>>();
    let call = tries.iter().filter_map(|t| t.call).fold(plan.call.unwrap_or(0.0), f64::max);
    let usd = portion(total.usd, each.usd, sum(&Try::cost), &promised(&|m| m.usd), max(&|t| t.usd), slots, call);
    let tokens = portion(
        total.tokens.map(|n| n as f64),
        each.tokens.map(|n| n as f64),
        sum(&|t| Some(t.at_most.map_or(t.tokens, |b| b.tokens) as f64)),
        &promised(&|m| m.tokens.map(|n| n as f64)),
        max(&|t| Some(t.tokens as f64)),
        slots,
        0.0,
    );
    Ok(Most { usd: usd.ok_or("money")?, tokens: tokens.ok_or("tokens")?.map(|n| n as u64) })
}

/// If the comparison's own budget is what keeps the rest from running: which one, and for money, an amount that should
/// do.
pub(super) fn short_of(plan: &Plan, tries: &[Try]) -> Option<(&'static str, Option<f64>)> {
    let left = left(plan, tries).len();
    let what = share(plan, tries, &[], 1).err().filter(|_| left > 0)?;
    // One that the money cut off would have cost more, and nobody knows how much.
    let dear = |t: &Try| t.usd.map(|usd| if t.how == How::NoMoney { 2.0 * usd } else { usd });
    let known = tries.iter().filter_map(dear).fold(0.0, f64::max);
    let guess = |t: &Try| t.at_most.and_then(|b| b.usd);
    let one = if known > 0.0 { Some(known) } else { tries.iter().filter_map(guess).reduce(f64::max) };
    let one = one.map(|one| plan.each.usd.map_or(one, |each| one.min(each))).or(plan.each.usd);
    let enough = |one: f64| {
        let all = tries.iter().filter_map(Try::cost).sum::<f64>() + 1.25 * one * left as f64;
        (all * 100.0).ceil() / 100.0
    };
    Some((what, one.map(enough).filter(|_| what == "money")))
}

/// The most one more try may use of something, so that all of them together stay within `total` even if every one that is
/// running uses all it was promised. `None`: there is not enough left for another one like the biggest so far.
///
/// Nobody knows what a call to the model costs before it was made, so each try can end up to one `call` over what it may use.
/// Side by side that would add up, so all but the last one leave room for it.
pub(super) fn portion(
    total: Option<f64>,
    each: Option<f64>,
    spent: f64,
    promised: &[f64],
    biggest: f64,
    slots: usize,
    call: f64,
) -> Option<Option<f64>> {
    let Some(total) = total else { return Some(each) };
    let each = each.unwrap_or(total);
    let promised: f64 = promised.iter().map(|p| p + call).sum();
    let (free, biggest) = (total - spent - promised, biggest.min(each));
    // Those that could start now share what is free. If a share is too small, one gets all of it.
    let share = free / slots.max(1) as f64;
    let shared = slots > 1 && share >= biggest && share - call > 1e-9;
    let most = if shared { share } else { free };
    (most > 1e-9 && most + 1e-9 >= biggest).then_some(Some((if shared { share - call } else { free }).min(each)))
}

impl Comparison<'_> {
    /// Tries whose process ended with the comparison. What their logs say is still true.
    pub(super) fn collect_what_was_cut_off(&mut self) -> Result<(), String> {
        for copy in copies_of(&self.projects[0], self.n)? {
            if self.tries.iter().any(|t| t.run == copy.run) {
                continue;
            }
            let Some(job) = fs::read(copy.home().join(JOB)).ok().and_then(|b| serde_json::from_slice::<Job>(&b).ok())
            else {
                continue;
            };
            self.collect(&copy, &job.profile.name, job.n)?;
        }
        Ok(())
    }

    /// Copy a try's log into the project's, and write down how it went.
    fn collect(&mut self, copy: &Copy, profile: &str, n: u32) -> Result<(), String> {
        let mut cfg = self.projects[0].config.clone();
        cfg.store = log_slot(copy);
        let events = open_store(&cfg, &registry()).map_err(|p| p.join("; "))?.events(&copy.run)?;
        // Some may be there already, from a comparison that was killed at this very point.
        let have = self.store.events(&copy.run)?.len();
        for e in events.iter().skip(have) {
            self.store.append(&copy.run, e.ts, &e.kind, &e.data)?;
        }
        let said = fs::read(copy.home().join(SAID)).unwrap_or_default();
        let mut t = judge(self.n, profile, n, &copy.run, &events, &String::from_utf8_lossy(&said));
        // The comparison's own budget cut it off, not the one that every request has.
        let each = &self.plan.each;
        let what = match t.limit.as_deref() {
            Some("money") if t.most.is_some_and(|most| each.usd.is_none_or(|each| most < each - 1e-9)) => "money",
            Some("tokens") if t.most_tokens.is_some_and(|most| each.tokens.is_none_or(|each| most < each)) => "tokens",
            _ => "",
        };
        if t.how == How::Failed && !what.is_empty() {
            (t.how, t.why) = (How::NoMoney, format!("the {what} for the comparison were used up in the middle of it"));
        }
        let keep = &self.projects[0].keep;
        if t.how == How::Passed && !keep.is_empty() {
            // In a fork of a copy, copy.start also precedes work inherited from its parent.
            let start = self
                .plan
                .source
                .under
                .as_ref()
                .and_then(|_| events.iter().find(|e| e.kind == "step")?.data["at"].as_u64());
            let net = self.snapshot.take_since(&copy.folder, None, start.unwrap_or(copy.start))?;
            t.check_kept(keep, &events, &net.changes);
        }
        // It had asked the model and nobody heard what that costs.
        if t.usd.is_none()
            && let Some(at) = self.plan.profiles.iter().position(|k| k.name == profile)
            && let Some(model) = self.projects[at].model.as_ref().map(|name| &self.projects[at].models[name])
        {
            t.at_most = Some(with_the_open_call(&events, model));
        }
        self.store.append(PROJECT, now_ms(), "comparison.try", &json!(t))?;
        let sign = match t.how {
            How::Passed | How::Finished => self.screen.paint("\x1b[32m", "✓"),
            How::Failed => self.screen.paint("\x1b[31m", "✗"),
            _ => self.screen.paint("\x1b[33m", "–"),
        };
        let word = match t.how {
            How::Passed => "passed".into(),
            How::Finished => "finished, not checked".into(),
            How::Failed => format!("failed: {}", short(&t.why, 140)),
            How::NotCounted => format!("does not count: {}", clip(&one_line(&t.why), 160)),
            How::NoMoney => format!("does not count: {}", t.why),
            How::CutOff => "cut off".into(),
        };
        let facts = format!("{} · {}", seconds(t.seconds), money(t.usd));
        eprintln!("  {sign} {profile} {n}  {word}  {}", self.screen.dim(&facts));
        self.tries.push(t);
        Ok(())
    }

    /// What is still to run now. A try that did not count gets one more chance each time the comparison goes on, not
    /// one after the other.
    pub(super) fn left(&self) -> Vec<(usize, u32)> {
        let mut left = left(&self.plan, &self.tries);
        left.retain(|t| !self.turned.contains(t));
        left
    }

    /// The next try and what it may use, or `None` if nothing can start now.
    fn next(&self, running: &[Running]) -> Option<(usize, u32, Most)> {
        let left = self.left();
        let &(profile, n) = left.first().filter(|_| running.len() < self.plan.at_once.max(1))?;
        let slots = left.len().min(self.plan.at_once.max(1) - running.len());
        let promised: Vec<Most> = running.iter().map(|r| r.most).collect();
        share(&self.plan, &self.tries, &promised, slots).ok().map(|most| (profile, n, most))
    }

    fn launch(&mut self, profile: usize, n: u32, most: Most) -> Result<Running, String> {
        self.turned.insert((profile, n));
        let (project, candidate) = (&self.projects[profile], self.plan.profiles[profile].clone());
        let run = new_id();
        let what = format!("comparison {}, {} {n}: {}", self.n, candidate.name, self.plan.goal);
        let Made { mut copy, .. } = make(project, &mut *self.snapshot, &self.plan.source, &run, &what, Some(self.n))?;
        let failed = |e: std::io::Error| format!("cannot start a try of `{}`: {e}", project.profile);
        // What was learned before is not lying about in the folder of somebody who is to do without it, and what says how
        // the work is checked is not there either.
        if self.plan.part.is_some() {
            if skills::is_home(&copy.folder) {
                fs::remove_dir_all(copy.folder.join("skills")).map_err(failed)?;
            }
            let _ = fs::remove_file(copy.folder.join(FILE));
            ready(&mut copy, &mut *self.snapshot)?;
        }
        let job = Job {
            comparison: self.n,
            profile: candidate,
            n,
            model: self.plan.model.clone(),
            effort: self.plan.effort.clone(),
            off: self.plan.off.clone(),
            from: self.plan.from.clone(),
            part: self.plan.part.clone(),
            task: Task { max_usd: most.usd, max_tokens: most.tokens, ..task(&self.plan, project, &copy.folder)? },
            copy: copy.clone(),
        };
        fs::write(copy.home().join(JOB), json!(job).to_string()).map_err(failed)?;
        let said = fs::File::create(copy.home().join(SAID)).map_err(failed)?;
        let mut command = Command::new(std::env::current_exe().map_err(failed)?);
        command.arg("try").arg(copy.home()).current_dir(&project.config.dir);
        command.env("HAREWIRE_HOME", std::path::absolute(trust::home()?).map_err(failed)?);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(said);
        let process = spawn(&mut command).map_err(failed)?;
        eprintln!("  {}", self.screen.dim(&format!("· {} {n} started", project.profile)));
        Ok(Running { profile, n, most, copy, process })
    }

    pub(super) fn run(mut self, as_json: bool) -> Result<bool, String> {
        let cancel = term::cancel();
        let mut running: Vec<Running> = vec![];
        while !cancel.is_cancelled() {
            if let Some(i) = running.iter_mut().position(|r| !matches!(r.process.child.try_wait(), Ok(None))) {
                self.end(running.swap_remove(i))?;
                continue;
            }
            match self.next(&running) {
                Some((profile, n, most)) => running.push(self.launch(profile, n, most)?),
                None if running.is_empty() => break,
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        for r in running {
            self.end(r)?;
        }
        if !cancel.is_cancelled() {
            let rows = rows(&self.plan, &self.tries);
            let v = verdict(&rows, !self.plan.checks.is_empty());
            let review = review(v.winner.as_deref(), &self.tries);
            let end = json!({"comparison": self.n, "winner": v.winner, "because": v.because, "profiles": rows, "review": review});
            self.store.append(PROJECT, now_ms(), "comparison.finished", &end)?;
        }
        let all = rows(&self.plan, &self.tries).iter().all(|r| r.counted >= self.plan.tries);
        if self.plan.part.is_some() {
            return Ok(all); // practice has a table of its own
        }
        report(&mut *self.store, self.n, "", as_json, self.screen)?;
        Ok(all)
    }

    fn end(&mut self, r: Running) -> Result<(), String> {
        let Running { profile, n, copy, process, .. } = r;
        drop(process); // whatever it left running ends here, before anybody reads what it did
        let name = self.plan.profiles[profile].name.clone();
        self.collect(&copy, &name, n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a comparison of `n` tries, `at_once` side by side, that each need `need` and pay for one more call when
    /// they are stopped. Returns what was spent, and how many got to their end.
    fn play(total: f64, each: f64, n: usize, at_once: usize, need: f64, call: f64) -> (f64, usize) {
        let (mut spent, mut done, mut biggest, mut left) = (0.0, 0, 0.0_f64, n);
        let mut running: Vec<f64> = vec![];
        loop {
            while left > 0 && running.len() < at_once {
                let slots = (at_once - running.len()).min(left);
                let Some(most) = portion(Some(total), Some(each), spent, &running, biggest, slots, call) else { break };
                running.push(most.unwrap());
                left -= 1;
            }
            if running.is_empty() {
                return (spent, done);
            }
            let most = running.remove(0);
            let cost = if need <= most { need } else { most + call };
            done += (need <= most) as usize;
            spent += cost;
            biggest = biggest.max(cost.min(each));
        }
    }

    #[test]
    fn side_by_side_never_costs_more_than_one_call_too_much_and_does_not_stop_with_money_left() {
        for at_once in [1, 2, 3, 5, 9] {
            for n in [1, 2, 3, 9, 18] {
                for call in [0.0, 0.0005, 0.002, 0.01] {
                    for total in [0.001, 0.02, 0.05, 0.1, 0.3, 1.0, 5.0] {
                        for each in [0.05, 0.5, 5.0] {
                            for need in [0.003, 0.02, 0.09] {
                                let (spent, done) = play(total, each, n, at_once, need, call);
                                let which = format!(
                                    "total {total} each {each} n {n} at once {at_once} need {need} call {call}"
                                );
                                assert!(spent <= total + call + 1e-6, "spent {spent}: {which}");
                                let ample = 1.25 * need * n as f64 + (at_once as f64 + 1.0) * (call + need);
                                if need <= each && total >= ample {
                                    assert_eq!(done, n, "stopped early, spent {spent}: {which}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
