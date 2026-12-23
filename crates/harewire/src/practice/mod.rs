//! `harewire practice`: a job went wrong. Do it again on copies, find out what would have helped, and keep that.
//!
//! First a few settings, because they cost nobody any reading. If none of them is enough, two improvers write notes, each
//! from its own point of view, and a third makes one set of notes of both. All of them are tried, with plain in the
//! comparison, and code chooses by passed checks. No model judges anything here.
//!
//! The project's log is the only state. Every step first looks there whether it was done already, so going on after a kill
//! is the same as beginning: what is there is not done again. What was proposed lies in the log too, and `skills/` gets
//! only what won, as a draft that nobody uses until a person says so.

mod choose;
mod end;
mod gate;
mod improve;
mod plan;

pub use choose::{Choice, Tally, choose};
pub use end::list;
pub use gate::{Values, problems};
pub use improve::not_yet_a_script;
pub(crate) use plan::comparison_source;
pub use plan::{Ask, Job, go_on, start};

use crate::compare::{self, Held, How, Own, Part, Setup};
use crate::copies::{self};
use crate::history::store;
use crate::profiles::PLAIN;
use crate::project::Project;
use crate::screen::Screen;
use crate::skills::{Files, Skill, from_json};
use crate::term::{self, one_line, safe};
use choose::enough;
use harewire_core::contract::*;
use harewire_core::log::{PROJECT, cut, numbered, touched};
use harewire_core::proc::RunLock;
use harewire_core::stdio::clip;
use improve::{Order, Proposal, Record, Unwritten, cost, improve};
use plan::*;
use std::collections::BTreeSet;

const PROPOSED: &str = "practice.proposed";
/// The points of view, in the order they are asked, and what they are called for people.
const VIEWS: [(&str, &str); 3] =
    [("work", "how the agent works"), ("field", "what somebody in the field knows"), ("both", "one from both")];
/// An improver reads all the records. In the runs this was made with it cost about as much as this many tries.
const IMPROVER: f64 = 16.0;
/// Settings that are tried besides plain. More of them cost more than they tell.
const MOST_SETTINGS: usize = 3;

/// The skill with this digest, as it was proposed.
pub fn proposed(events: &[Event], digest: &str) -> Result<Skill, String> {
    let found = events.iter().rfind(|e| e.kind == PROPOSED && e.data["skill"]["digest"] == digest);
    let data = &found.ok_or_else(|| format!("nobody proposed a skill with the digest {digest} here"))?.data["skill"];
    let files = from_json(&data["files"]).ok_or("the proposal in the log cannot be read")?;
    let skill = Skill::new(data["name"].as_str().unwrap_or_default(), files)?;
    // The log is a file in the project, so it is not believed about this.
    if skill.digest == digest { Ok(skill) } else { Err("the proposal in the log was changed since".into()) }
}

/// Remove what it left in copies. What it found out stays.
pub fn forget(plain: &Project, n: u64) -> Result<String, String> {
    let mut store = store(plain)?;
    let events = store.events(PROJECT)?;
    let (_, later) = known(&events, n)?;
    let _lock = RunLock::take(&lock_name(plain, n)).map_err(|_| format!("practice {n} is running right now"))?;
    for held in compare::of_practice(&mut *store, n)? {
        compare::forget(plain, held.n)?;
    }
    let runs: Vec<_> =
        later.iter().filter(|e| e.kind == "practice.asked").filter_map(|e| e.data["run"].as_str()).collect();
    for (dir, copy) in copies::all()? {
        if copy.is_some_and(|c| runs.contains(&c.run.as_str())) {
            copies::remove(&dir)?;
        }
    }
    Ok(format!("Removed the copies of practice {n}. What it found out is still in: harewire practice"))
}

struct Practice<'a> {
    n: u64,
    plan: Plan,
    jobs: Vec<Job>,
    plain: &'a Project,
    store: Box<dyn StorePlugin>,
    screen: &'a Screen,
    trust: bool,
    json: bool,
    /// Comparisons this process has taken up. One that a provider spoiled gets one more chance each time somebody goes
    /// on.
    tried: BTreeSet<u64>,
    /// See `work_files`.
    work: Option<BTreeSet<String>>,
}

/// Why it does not go on to the next step.
enum Halt {
    /// Ctrl+C. Nothing is written down as finished.
    Stopped,
    NoMoney,
    /// The provider was away, or something is wrong with the setup.
    Trouble(String),
    Wrong(String),
}

impl From<String> for Halt {
    fn from(e: String) -> Halt {
        Halt::Wrong(e)
    }
}

impl Practice<'_> {
    fn later(&mut self) -> Result<Vec<Event>, String> {
        Ok(known(&self.store.events(PROJECT)?, self.n)?.1)
    }

    fn held(&mut self) -> Result<Vec<Held>, String> {
        compare::of_practice(&mut *self.store, self.n)
    }

    fn proposals(&mut self) -> Result<Vec<Proposal>, String> {
        let all = self.later()?.into_iter().filter(|e| e.kind == PROPOSED);
        Ok(all.filter_map(|e| serde_json::from_value(e.data).ok()).collect())
    }

    /// What was spent so far, as far as it is known, and never less than it can have been. And whether all of it is known.
    fn spent(&mut self) -> Result<(f64, bool), String> {
        let held = self.held()?;
        let mut all: Vec<Option<f64>> = held.iter().flat_map(|h| &h.tries).map(|t| t.cost()).collect();
        let improver = self.improver()?.1;
        for e in self.later()?.iter().filter(|e| e.kind == "practice.asked") {
            all.push(cost(&self.store.events(e.data["run"].as_str().unwrap_or_default())?, &improver).usd);
        }
        Ok((all.iter().flatten().sum(), all.iter().all(Option::is_some)))
    }

    fn left(&mut self) -> Result<Option<f64>, String> {
        let spent = self.spent()?.0;
        Ok(self.plan.usd.map(|usd| usd - spent))
    }

    /// Files that a check names and that are the work all the same: this job, or the same one earlier, wrote them. The
    /// program that checks is never the work.
    fn work_files(&mut self) -> Result<BTreeSet<String>, String> {
        if let Some(known) = &self.work {
            return Ok(known.clone());
        }
        let mut work: BTreeSet<String> = BTreeSet::new();
        let runs = numbered(&mut *self.store).unwrap_or_default();
        for i in 0..self.jobs.len() {
            let (goal, own) = (self.jobs[i].goal.clone(), self.jobs[i].run.clone());
            let checks: Vec<_> = self.jobs[i].checks.iter().filter_map(|c| improve::program(c)).collect();
            for run in runs.iter().rev().take(50).chain([&own]) {
                let log;
                let events = if let Some(job) = self.jobs.iter().find(|j| &j.run == run) {
                    &job.events
                } else {
                    log = self.store.events(run)?;
                    &log
                };
                let begun = events.first().map(|e| &e.data);
                let same = begun.is_some_and(|d| d["task"]["goal"] == goal.as_str() && d["comparison"].is_null());
                if *run != own && !same {
                    continue;
                }
                let changed =
                    touched(events).into_iter().flat_map(|t| t.changes.into_iter().chain(t.unsure)).map(|c| c.path);
                // One that wrote what was there already changed nothing.
                let wrote = events.iter().filter(|e| e.kind == "tool.intent" && e.data["effect"] != "read");
                let wrote = wrote.filter_map(|e| e.data["file"].as_str().map(str::to_string));
                let names = changed.chain(wrote).map(|p| p.replace('\\', "/").trim_start_matches("./").to_lowercase());
                work.extend(names.filter(|p| !checks.contains(p)));
            }
        }
        self.work = Some(work.clone());
        Ok(work)
    }

    /// How `name` did in these rounds, over all jobs.
    fn tally(&mut self, name: &str, rounds: &[&str]) -> Result<Tally, String> {
        let held = self.held()?;
        let tries: Vec<_> = held
            .iter()
            .filter(|h| rounds.contains(&h.part.round.as_str()))
            .flat_map(|h| &h.tries)
            .filter(|t| t.profile == name)
            .collect();
        let counted: Vec<_> =
            tries.iter().filter(|t| matches!(t.how, How::Passed | How::Failed | How::Finished)).collect();
        let passed: Vec<_> = counted.iter().filter(|t| t.how == How::Passed).collect();
        let n = counted.len().max(1) as f64;
        let work = self.work_files()?;
        let changed = passed.iter().flat_map(|t| t.touched.clone()).filter(|p| !work.contains(&p.to_lowercase()));
        let usd = counted.iter().map(|t| t.usd).sum::<Option<f64>>().filter(|_| !counted.is_empty()).map(|u| u / n);
        Ok(Tally {
            name: name.into(),
            passed: passed.len() as u32,
            counted: counted.len() as u32,
            wanted: self.plan.tries * self.jobs.len() as u32,
            usd,
            seconds: counted.iter().map(|t| t.seconds).sum::<f64>() / n,
            size: 0,
            touched: changed.collect::<BTreeSet<_>>().into_iter().collect(),
        })
    }

    /// Compare these setups on every job, as far as that was not done already.
    fn round(&mut self, round: &str, setups: &[Setup], from: &[Option<u64>]) -> Result<(), Halt> {
        for i in 0..self.jobs.len() {
            let find = |held: Vec<Held>| held.into_iter().find(|h| h.part.round == round && h.part.job == i);
            let left = self.left()?;
            match find(self.held()?) {
                Some(h) if h.finished && h.needs.is_none() && (h.missing == 0 || self.tried.contains(&h.n)) => {}
                Some(h) => {
                    let mine: f64 = h.tries.iter().filter_map(|t| t.cost()).sum();
                    self.tried.insert(h.n);
                    compare::go_on(self.plain, h.n, left.map(|l| l + mine), None, self.trust, false, self.screen)?;
                }
                None => {
                    if left.is_some_and(|l| l <= 0.0) {
                        return Err(Halt::NoMoney);
                    }
                    let job = &self.jobs[i];
                    let names: Vec<_> = setups.iter().map(|s| s.name.as_str()).collect();
                    let which = if self.jobs.len() > 1 { format!(" on job {}", i + 1) } else { String::new() };
                    eprintln!(
                        "  {}{which}: {}, {} tries each",
                        self.screen.bold(round),
                        names.join(", "),
                        self.plan.tries
                    );
                    // Scripts of a proposal are allowed for this comparison, by their bytes.
                    let events = self.store.events(PROJECT)?;
                    let mut allow = self.plan.allow.clone();
                    for digest in setups.iter().filter_map(|s| s.own.skill.as_ref()).filter(|_| self.plan.scripts) {
                        allow.extend(proposed(&events, digest)?.grants());
                    }
                    let keep_out = improve::outside(&job.checks, &self.plain.config.dir);
                    let with = Some(self.plan.skills.clone());
                    let part = Part { practice: self.n, round: round.into(), job: i, but: self.but(), keep_out, with };
                    let ask = compare::Ask {
                        goal: None,
                        profiles: &[],
                        tries: self.plan.tries,
                        at_once: self.plan.at_once,
                        checks: &job.checks,
                        allow: &allow,
                        usd: left,
                        model: self.plan.model.as_deref(),
                        from: Some((job.run.clone(), from[i])),
                        trust: self.trust,
                        json: false,
                        own: setups,
                        part: Some(part),
                        off: &self.plan.off,
                    };
                    compare::start(self.plain, &ask, self.screen)?;
                }
            }
            if term::cancel().is_cancelled() {
                return Err(Halt::Stopped);
            }
            let held = find(self.held()?).ok_or_else(|| "a comparison was not written down".to_string())?;
            self.tried.insert(held.n);
            if held.needs.is_some() {
                return Err(Halt::NoMoney);
            }
        }
        Ok(())
    }

    /// Why tries of these rounds did not count, if they get another chance. After two of them somebody has to go on without:
    /// a provider that refuses something always will.
    fn open(&mut self, rounds: &[&str]) -> Result<Option<String>, String> {
        for h in self.held()?.iter().filter(|h| rounds.contains(&h.part.round.as_str()) && h.missing > 0) {
            for (name, n) in h.names.iter().flat_map(|name| (1..=h.tries_each).map(move |n| (name, n))) {
                let mine: Vec<_> = h.tries.iter().filter(|t| t.profile == *name && t.n == n).collect();
                let settled = mine.iter().any(|t| matches!(t.how, How::Passed | How::Failed | How::Finished));
                // Also one that ends harewire each time.
                let lost: Vec<_> = mine.iter().filter(|t| matches!(t.how, How::NotCounted | How::CutOff)).collect();
                if !settled && lost.len() < 2 {
                    let why = lost.last().map_or("it was cut off".to_string(), |t| clip(&one_line(&t.why), 200));
                    return Ok(Some(format!("a try of `{name}` did not count: {why}")));
                }
            }
        }
        Ok(None)
    }

    /// The setup says that the model is not to think, and it thought all the same. Some providers ignore a switch they do not
    /// know without a word, and then settings that look different are the same.
    fn ignored(&mut self) -> Result<bool, String> {
        let own = Own { on: self.plan.profile.clone(), ..Own::default() };
        let model = self.plan.model.as_deref();
        let project = compare::enter(self.plain, (PLAIN, Some(&own)), model, &self.plan.allow, self.trust)?;
        let off = project.model.as_ref().is_some_and(|m| told_not_to_think(&project.models[m].extra));
        if !off {
            return Ok(false);
        }
        let held = self.held()?;
        let plain =
            held.iter().filter(|h| h.part.round == "settings").flat_map(|h| &h.tries).filter(|t| t.profile == PLAIN);
        for run in plain.map(|t| t.run.clone()).collect::<Vec<_>>() {
            let thought = |e: &Event| {
                e.kind == "said" && e.data["own"]["reasoning"].as_str().is_some_and(|r| !r.trim().is_empty())
            };
            if self.store.events(&run)?.iter().any(thought) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Grants the person gave for this practice that are about the shell.
    fn but(&self) -> Vec<String> {
        self.plan.allow.iter().filter(|g| g.starts_with("shell")).cloned().collect()
    }

    /// Who writes the notes: whom the person named, or what did best on these jobs.
    fn improver(&mut self) -> Result<(String, Project), String> {
        let mut own = Own { on: self.plan.profile.clone(), ..Own::default() };
        let mut name = self.plan.improver.clone().unwrap_or_default();
        if name.is_empty() {
            let mut best: Vec<Tally> = vec![];
            for s in self.plan.settings.clone() {
                best.push(self.tally(&s.name, &["settings"])?);
            }
            // If they did equally well: the first that is not plain, because the list begins with what promises most.
            best.rotate_left(1);
            // One that never got an answer is no choice.
            if best.iter().any(|t| t.counted > 0) {
                best.retain(|t| t.counted > 0);
            }
            best.sort_by_key(|t| std::cmp::Reverse(t.passed * 1000 / t.counted.max(1)));
            name = best[0].name.clone();
        }
        match self.plan.settings.iter().find(|s| s.name == name) {
            Some(setup) => own = setup.own.clone(),
            None => own.model = Some(name.clone()),
        }
        let project =
            compare::enter(self.plain, (&name, Some(&own)), self.plan.model.as_deref(), &self.plan.allow, self.trust)?;
        Ok((name, project))
    }

    /// Have these views written, those that are not there yet, side by side.
    fn propose(&mut self, views: &[&str], rounds: &[&str]) -> Result<(), Halt> {
        let there: Vec<_> = self.proposals()?.into_iter().map(|p| p.view).collect();
        let views: Vec<&str> = views.iter().copied().filter(|v| !there.iter().any(|t| t == v)).collect();
        if views.is_empty() {
            return Ok(());
        }
        let left = self.left()?;
        if left.is_some_and(|l| l <= 0.0) {
            return Err(Halt::NoMoney);
        }
        let (who, project) = self.improver()?;
        let sets = self.sets()?;
        let events = self.store.events(PROJECT)?;
        let mut records = vec![];
        for h in self.held()?.iter().filter(|h| rounds.contains(&h.part.round.as_str())) {
            for t in &h.tries {
                // Plain, and the notes. Records of other settings say nothing about how this one goes wrong.
                let kind = t.profile == PLAIN || sets.iter().any(|(name, _)| *name == t.profile);
                if kind && matches!(t.how, How::Passed | How::Failed) {
                    records.push(Record {
                        name: format!("{}-{}", t.profile, t.n),
                        job: h.part.job,
                        run: t.run.clone(),
                        passed: t.how == How::Passed,
                    });
                }
            }
        }
        for view in &views {
            let what = VIEWS.iter().find(|(v, _)| v == view).map_or("", |(_, what)| what);
            eprintln!("  {} {what}, by {who} …", self.screen.bold("notes:"));
        }
        let but = self.but();
        let lessons = end::lessons(&events, self.n);
        // Each can go one call over what it may use. Side by side they leave room for that.
        let seen = self.held()?.iter().flat_map(|h| &h.tries).filter_map(|t| t.call).fold(0.0, f64::max);
        let room = if views.len() > 1 { seen.max(self.plan.call.unwrap_or(0.0)) } else { 0.0 };
        let usd = left.map(|l| (l / views.len() as f64 - room).max(1e-6));
        let (jobs, practice, scripts) = (&self.jobs, self.n, self.plan.scripts);
        let order = |view| Order {
            practice,
            view,
            project: &project,
            jobs,
            records: &records,
            sets: if view == "both" { &sets } else { &[] },
            lessons: &lessons,
            scripts,
            usd,
            but: &but,
        };
        let orders: Vec<_> = views.iter().map(|v| order(v)).collect();
        let done: Vec<_> = std::thread::scope(|scope| {
            let all: Vec<_> = orders.iter().map(|order| scope.spawn(move || improve(order))).collect();
            all.into_iter()
                .map(|t| t.join().unwrap_or_else(|_| Err("an improver ended in the middle".into())))
                .collect()
        });
        if term::cancel().is_cancelled() {
            return Err(Halt::Stopped);
        }
        let mut halt = None;
        for result in done {
            match result? {
                Ok(p) => {
                    let what = match &p.skill {
                        Some(s) => {
                            format!("{} ({} KB)  {}", s.name, s.size.div_ceil(1024), self.screen.dim(&safe(&p.why)))
                        }
                        None => safe(&p.why),
                    };
                    eprintln!("  {} {what}", if p.skill.is_some() { "✓" } else { "–" });
                    if !p.aside.is_empty() {
                        eprintln!(
                            "    not taken, because only notes and their scripts are: {}",
                            safe(&one_line(&p.aside.join(", ")))
                        );
                    }
                }
                Err(Unwritten::Money) => halt = Some(Halt::NoMoney),
                Err(Unwritten::Trouble(why)) => halt = halt.or(Some(Halt::Trouble(why))),
            }
        }
        halt.map_or(Ok(()), Err)
    }

    /// The proposals as they are compared, by the name of their view.
    fn setups(&mut self, views: &[&str]) -> Result<Vec<Setup>, String> {
        let profile = self.plan.profile.clone();
        let one = |p: Proposal| {
            let skill = p.skill.filter(|_| views.contains(&p.view.as_str()))?;
            let own =
                Own { on: profile.clone(), skill: Some(skill.digest), instead_of: skill.instead_of, ..Own::default() };
            Some(Setup { name: p.view, why: skill.name, own })
        };
        Ok(self.proposals()?.into_iter().filter_map(one).collect())
    }

    fn sets(&mut self) -> Result<Vec<(String, Files)>, String> {
        let events = self.store.events(PROJECT)?;
        let one =
            |s: &Setup| Ok((s.name.clone(), proposed(&events, s.own.skill.as_deref().unwrap_or_default())?.files));
        self.setups(&["work", "field"])?.iter().map(one).collect()
    }

    /// Where each job is taken up. From the start, unless the proposals point to a step.
    fn from(&mut self) -> Result<Vec<Option<u64>>, String> {
        let mut from = vec![None; self.jobs.len()];
        if !self.plan.from_step {
            return Ok(from);
        }
        for (job, step) in self.proposals()?.into_iter().filter(|p| p.view != "both").filter_map(|p| p.step) {
            // The earlier one, so that neither begins after its own mistake.
            from[job] = Some(from[job].map_or(step, |now: u64| now.min(step)));
        }
        for (job, step) in from.iter_mut().enumerate() {
            let job = &self.jobs[job];
            // The improver counts from the first step of this request.
            *step = step.and_then(|s| (job.position.step - 1).checked_add(s));
            // A step nobody can go back to is no step.
            if step.is_some_and(|s| cut(&job.run, &job.events, Some(s)).is_err()) {
                *step = None;
            }
        }
        Ok(from)
    }

    fn steps(&mut self) -> Result<end::End, Halt> {
        let settings = self.plan.settings.clone();
        let start = vec![None; self.jobs.len()];
        self.round("settings", &settings, &start)?;
        let plain = self.tally(PLAIN, &["settings"])?;
        if plain.counted < plain.wanted {
            return Err(Halt::Trouble(
                "tries of the setup as it was did not count, so there is nothing to compare with".into(),
            ));
        }
        let mut others = vec![];
        for s in &settings[1..] {
            others.push(self.tally(&s.name, &["settings"])?);
        }
        if plain.passed == plain.counted {
            return Ok(end::End::Luck);
        }
        let works = enough(&plain, &others);
        if let Some(works) = works.filter(|_| !self.plan.teach) {
            return Ok(end::End::Setting(works.name));
        }
        self.propose(&["work", "field"], &["settings"])?;
        let from = self.from()?;
        let as_it_was = settings[..1].iter().filter(|_| from.iter().any(Option::is_some)).cloned();
        let first: Vec<_> = as_it_was.chain(self.setups(&["work", "field"])?).collect();
        if first.iter().all(|s| s.own.skill.is_none()) {
            return Ok(end::End::Nothing);
        }
        self.round("proposals", &first, &from)?;
        if let Some(why) = self.open(&["proposals"])? {
            return Err(Halt::Trouble(why));
        }
        self.propose(&["both"], &["settings", "proposals"])?;
        let both = self.setups(&["both"])?;
        if !both.is_empty() {
            self.round("combined", &both, &from)?;
            if let Some(why) = self.open(&["combined"])? {
                return Err(Halt::Trouble(why));
            }
        }
        Ok(end::End::Chosen)
    }

    fn work(mut self) -> Result<bool, String> {
        match self.steps() {
            Ok(end) => self.finish(end),
            Err(Halt::Wrong(e)) => {
                Err(format!("practice {} stopped: {e}. Then: harewire practice --go-on {}", self.n, self.n))
            }
            Err(Halt::NoMoney) => self.finish(end::End::NoMoney),
            Err(Halt::Stopped) => {
                eprintln!(
                    "  Stopped. Nothing is lost and nothing was switched on. Go on with: harewire practice --go-on {}",
                    self.n
                );
                Ok(false)
            }
            Err(Halt::Trouble(why)) => {
                eprintln!("  It cannot go on now: {}. Later: harewire practice --go-on {}", safe(&why), self.n);
                Ok(false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_proposal_in_the_log_is_believed_only_if_its_digest_fits() {
        let files: Files = [("SKILL.md".to_string(), b"---\ndescription: x\n---\ntext".to_vec())].into();
        let skill = Skill::new("s", files).unwrap();
        let event = |files: Value| Event {
            seq: 1,
            ts: 1,
            kind: PROPOSED.into(),
            data: json!({"skill": {"name": "s", "digest": skill.digest, "files": files}}),
        };
        assert_eq!(proposed(&[event(crate::skills::to_json(&skill.files))], &skill.digest).unwrap(), skill);
        let other = json!({"SKILL.md": {"text": "---\ndescription: x\n---\nother"}});
        assert!(proposed(&[event(other)], &skill.digest).unwrap_err().contains("changed since"));
        assert!(proposed(&[], &skill.digest).is_err());
    }
}
