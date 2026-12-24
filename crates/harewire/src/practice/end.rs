//! How a practice ends: what is kept, what it showed, what it cost, and what later ones should not try again.

use super::improve::{Proposed, right};
use super::{Choice, IMPROVER, Practice, Tally, VIEWS, all, choose, enough, finished, lock_name, proposed};
use crate::catalogue::about_thinking;
use crate::compare::{self, How, Own};
use crate::history::{ago, first_words, store};
use crate::profiles::PLAIN;
use crate::project::{FILE, Project};
use crate::screen::{Screen, money, seconds};
use crate::skills::{self, Skill, evidence_name};
use crate::term::{one_line, safe};
use harewire_core::contract::*;
use harewire_core::log::{PROJECT, latest_request};
use harewire_core::proc::working;
use harewire_core::run::now_ms;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

pub enum End {
    /// Plain passed every time now.
    Luck,
    /// This setting is enough.
    Setting(String),
    /// Nobody proposed notes that could be tried.
    Nothing,
    NoMoney,
    /// Everything was tried. Code chooses.
    Chosen,
}

/// Lines of earlier practices, for the next improver. Of each practice only what it said last: before it went on, it knew
/// less.
pub fn lessons(events: &[Event], but: u64) -> Vec<String> {
    let ends = events.iter().filter(|e| e.kind == "practice.finished" && e.data["practice"] != but);
    let last: BTreeMap<u64, &Event> = ends.map(|e| (e.data["practice"].as_u64().unwrap_or(0), e)).collect();
    let lines = last.values().flat_map(|e| e.data["lessons"].as_array().cloned().unwrap_or_default());
    let mut lines: Vec<String> = lines.filter_map(|l| l.as_str().map(str::to_string)).collect();
    let old = lines.len().saturating_sub(20);
    lines.drain(..old);
    lines
}

/// After how many jobs has it paid for itself, if each saves this much?
fn pays_after(cost: f64, saves: f64) -> Option<u64> {
    (saves > 1e-7).then(|| (cost / saves).ceil() as u64)
}

fn odds(o: f64) -> String {
    match o {
        o if o < 0.01 => "less than 1 of 100".into(),
        o => format!("up to {:.0} of 100", o * 100.0),
    }
}

/// Up to the next cent.
fn cents(usd: f64) -> f64 {
    (usd * 100.0).ceil() / 100.0
}

/// What all of it cost. `None`: some of it is not known.
fn all_cost(usd: Option<f64>) -> String {
    match usd {
        Some(usd) => format!("Practice cost {}.", money(Some(usd))),
        None => "Practice cost an amount that nobody knows, because the config has no `price` for the model.".into(),
    }
}

/// One set of notes in all its tries.
struct Idea<'a> {
    tally: Tally,
    skill: &'a Proposed,
    why: &'a str,
}

/// Put bytes in a file whole or not at all.
fn write_whole(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let aside = file.with_extension("new");
    fs::write(&aside, bytes)?;
    fs::rename(&aside, file)
}

impl Practice<'_> {
    /// What it would take to do the rest, a little more than it should be.
    fn rest(&mut self) -> Result<f64, String> {
        let held = self.held()?;
        let each = self.plan.tries * self.jobs.len() as u32;
        let tries = |round: &str, names: &[&str]| -> Vec<compare::Try> {
            let of =
                held.iter().filter(|h| (h.part.round == "settings") == (round == "settings")).flat_map(|h| &h.tries);
            of.filter(|t| names.contains(&t.profile.as_str())).cloned().collect()
        };
        // One that the money cut off would have cost more, and nobody knows how much.
        let one = |t: &compare::Try| t.usd.map(|usd| if t.how == How::NoMoney { 2.0 * usd } else { usd });
        let dear = |all: &[compare::Try]| all.iter().filter_map(one).fold(0.0, f64::max);
        let done = |all: &[compare::Try]| {
            all.iter().filter(|t| matches!(t.how, How::Passed | How::Failed | How::Finished)).count() as u32
        };
        let mut plain = dear(&tries("settings", &[PLAIN])).max(self.plan.per_try.unwrap_or(0.0));
        if plain == 0.0 {
            plain = held.iter().flat_map(|h| &h.tries).filter_map(|t| t.cost()).fold(0.0, f64::max);
        }
        let mut rest = 0.0;
        let mut costs = BTreeMap::new();
        for (i, s) in self.plan.settings.iter().enumerate() {
            let mine = tries("settings", &[&s.name]);
            let cost = Some(dear(&mine)).filter(|c| *c > 0.0);
            let cost = cost.unwrap_or(plain * self.plan.weights.get(i).copied().unwrap_or(1.0));
            costs.insert(s.name.clone(), cost);
            rest += cost * each.saturating_sub(done(&mine)) as f64;
        }
        // With notes there is more to read.
        let notes = tries("", &["work", "field", "both"]);
        let cost = dear(&notes).max(1.5 * plain);
        rest += cost * (3 * each).saturating_sub(done(&notes)) as f64;
        if self.plan.from_step {
            rest += plain * each.saturating_sub(done(&tries("", &[PLAIN]))) as f64;
        }
        let views = VIEWS.len().saturating_sub(self.proposals()?.len()) as f64;
        let writer = self.improver()?.0;
        rest += views * IMPROVER * costs.get(&writer).copied().unwrap_or(plain);
        Ok(1.25 * rest)
    }

    /// The model that plain works with, as its provider calls it.
    fn model(&self) -> Result<String, String> {
        let own = Own { on: self.plan.profile.clone(), ..Own::default() };
        let project = compare::enter(self.plain, (PLAIN, Some(&own)), self.plan.with(), &self.plan.allow, self.trust)?;
        let name = project.model.as_ref().map(|m| project.models[m].model.clone());
        Ok(name.unwrap_or_else(|| "the model of its loop".into()))
    }

    pub(super) fn finish(mut self, end: End) -> Result<bool, String> {
        let mut rows = vec![];
        for s in self.plan.settings.clone() {
            rows.push((self.tally(&s.name, &["settings"])?, s.why));
        }
        let settings: Vec<Tally> = rows[1..].iter().map(|(t, _)| t.clone()).collect();
        let mut plain = rows[0].0.clone();
        let proposals = self.proposals()?;
        // Tries from the middle of a run compare only with others from there.
        let midway = self.tally(PLAIN, &["proposals"])?;
        if midway.counted > 0 {
            rows.push((
                Tally { name: "plain, midway".into(), ..midway.clone() },
                "from the step where it went wrong".into(),
            ));
            plain = midway;
        }
        let mut ideas: Vec<Idea> = vec![];
        for p in &proposals {
            let Some(skill) = &p.skill else { continue };
            let tally = Tally { size: skill.size, ..self.tally(&p.view, &["proposals", "combined"])? };
            let what = VIEWS.iter().find(|(v, _)| *v == p.view).map_or("", |(_, what)| what);
            rows.push((tally.clone(), format!("notes: {what} ({})", skill.name)));
            // The same notes handed in twice are one idea, and all its tries say something about it.
            match ideas.iter_mut().find(|i| i.skill.digest == skill.digest) {
                Some(same) => same.tally.add(&tally),
                None => ideas.push(Idea { tally, skill, why: &p.why }),
            }
        }
        // Nobody knows anything about one that was never tried.
        ideas.retain(|i| i.tally.counted > 0);
        let tallies: Vec<Tally> = ideas.iter().map(|i| i.tally.clone()).collect();
        let choice = match end {
            End::Chosen | End::NoMoney => choose(&plain, &tallies),
            _ => Choice::default(),
        };
        let (known, all_known) = self.spent()?;
        let spent = all_known.then_some(known);
        let works = enough(&rows[0].0, &settings);

        // One line for each idea, so that nobody has to have it again.
        let day = crate::project::date(now_ms() / 86_400_000);
        let day = format!("{}-{:02}-{:02}", day.0, day.1, day.2);
        let won = |i: &Idea| choice.name.as_ref() == Some(&i.tally.name);
        let kind = ideas.iter().find(|i| won(i)).or(ideas.first()).map(|i| i.skill.when.clone());
        let kind = kind.unwrap_or_else(|| first_words(&one_line(&self.plan.goal), 100));
        let line = |i: &Idea| {
            let word = if won(i) { "kept" } else { "not kept" };
            format!(
                "{day}, on jobs like \"{kind}\": {} ({} right, without it {}; {word})",
                i.why,
                i.tally.of(),
                plain.of()
            )
        };
        let mut lessons: Vec<String> = ideas.iter().map(line).collect();
        let without = proposals.iter().filter(|p| p.skill.is_none());
        lessons.extend(without.map(|p| format!("{day}, on jobs like \"{kind}\": {}", p.why)));

        // ---- the table
        let mut out = vec![];
        for (t, what) in rows.iter().filter(|(t, _)| t.counted > 0) {
            let open =
                if t.counted < t.wanted { format!(" ({} did not count)", t.wanted - t.counted) } else { String::new() };
            out.push(format!(
                "{:<15}{:<9}{:>7}  {:>9}  {what}{open}",
                t.name,
                t.of(),
                seconds(t.seconds),
                money(t.usd)
            ));
        }

        // ---- what it means
        let mut say: Vec<String> = vec![];
        let mut kept = None;
        let mut fine = false;
        let mut word = match &end {
            End::Luck => {
                let failed = self.jobs.iter().any(|job| !right(latest_request(&job.events)));
                say.push(match failed {
                    true => format!("The job went right in {} tries as it was set up. That it failed before was bad luck, and there is nothing to learn from it here.", plain.of()),
                    false => format!("The job goes right as it is set up: {}, and it was right before. There is nothing to learn from it here.", plain.of()),
                });
                "luck"
            }
            End::Setting(name) => {
                let t = settings.iter().find(|t| t.name == *name).cloned().unwrap_or_default();
                let file = self.keep_setting(name, &t, &rows[0].0)?;
                say.push(format!(
                    "A setting is enough: `{name}` was right in {}, plain in {}. No notes were written.",
                    t.of(),
                    rows[0].0.of()
                ));
                say.push(format!("It is a profile now: harewire --profile {file} \"…\"   To make it the usual way, copy its settings from profiles/{file}.toml into {FILE}."));
                let rest = self.rest()?;
                let teach = format!("harewire practice --go-on {} --teach", self.n);
                say.push(match rows[0].0.usd.zip(t.usd) {
                    None => format!("Notes could teach the setup as it was, if that is cheaper or faster: {teach}"),
                    Some((plain, with)) => match pays_after(rest, with - plain) {
                        Some(n) => format!(
                            "Notes could teach the cheaper setup. That costs about {} more and would pay off after about {n} jobs: {teach}{}",
                            money(Some(rest)),
                            self.plan.usd.map_or(String::new(), |_| format!(" --usd {:.2}", cents(known + rest)))
                        ),
                        None => "Notes would not make it cheaper, because the setup as it was costs no less.".into(),
                    },
                });
                kept = Some(json!({"profile": file}));
                fine = true;
                "setting"
            }
            End::Nothing => {
                say.push("No notes came out of it that could be tried:".into());
                say.extend(proposals.iter().map(|p| format!("- {}", p.why)));
                "nothing"
            }
            End::Chosen | End::NoMoney => {
                // What looks better and does not count, and why.
                let mut aside = vec![];
                for t in tallies
                    .iter()
                    .filter(|t| t.passed * plain.counted > plain.passed * t.counted && !won_by(&choice, t))
                {
                    if !t.touched.is_empty() {
                        aside.push(format!(
                            "`{}` was right in {}, but there it changed {}, which a check names. So it may have changed what passing means, and that does not count.",
                            t.name,
                            t.of(),
                            one_line(&t.touched.join(", "))
                        ));
                    } else if t.counted < t.wanted && matches!(end, End::Chosen) {
                        aside.push(format!(
                            "`{}` was right in {}, but {} of its tries did not count, also when they were done again. It could have lost those, so it is not kept.",
                            t.name,
                            t.of(),
                            t.wanted - t.counted
                        ));
                    }
                }
                let found = ideas.iter().find(|i| won(i));
                let word = match found {
                    None => {
                        if matches!(end, End::Chosen) {
                            let first = match aside.is_empty() {
                                true => "Nothing was better than plain, so nothing is kept.",
                                false => "Nothing that counts was better than plain, so nothing is kept.",
                            };
                            say.push(format!("{first} What was tried is remembered, so it is not tried again."));
                        }
                        "nothing"
                    }
                    Some(idea) => {
                        let how = if choice.proven { "That is more than luck" } else { "Helped here, not proven" };
                        let showed = format!("right in {} tries, without it in {}. {how}", idea.tally.of(), plain.of());
                        let more = [
                            format!(
                                "If no idea made a difference, the luckiest of {} would look this good in {} practices.",
                                tallies.len(),
                                odds(choice.odds)
                            ),
                            against(&settings, works.as_ref(), &rows[0].0, &idea.tally, spent),
                        ];
                        let name = self.keep_skill(idea.skill, &idea.tally.name, &showed)?;
                        say.push(format!("Kept as a draft: skills/{name}, {showed}."));
                        say.extend(more);
                        if !proposed(&self.store.events(PROJECT)?, &idea.skill.digest)?.scripts().is_empty() {
                            say.push(
                                "It brings a script. That was tried only on files like those of the practised jobs. If the next ones say the same in other \
                                 words, it can be wrong, so go on using your check."
                                    .into(),
                            );
                        }
                        say.push(format!("Nobody uses it yet. Read it and switch it on: harewire skills on {name}"));
                        kept = Some(json!({"skill": name, "digest": idea.skill.digest, "view": idea.tally.name}));
                        fine = true;
                        "skill"
                    }
                };
                say.extend(aside);
                word
            }
        };
        if self.ignored()? {
            say.push(
                "The config tells this model not to think first, and it thought all the same: the provider ignores that switch. So `plain` and `thinking` \
                 are the same here. Some providers know it as extra = { reasoning_effort = \"off\" }."
                    .into(),
            );
        }
        if matches!(end, End::NoMoney) {
            word = "money";
            let enough = cents(known + self.rest()?);
            say.push(format!(
                "The money ended before everything was tried: {} is for all of it. This should be enough: harewire practice --go-on {} --usd {:.2} \
                 (what was spent so far is part of it)",
                money(self.plan.usd),
                self.n,
                enough
            ));
        }
        let improver = if proposals.is_empty() { Value::Null } else { json!(self.improver()?.0) };
        if !ideas.is_empty() {
            let unread: Vec<_> = proposals.iter().flat_map(|p| p.unread.clone()).collect();
            let table = (out.join("\n"), lessons.as_slice(), day.as_str());
            self.write_evidence(&ideas, &choice, &plain, &say, table, (spent, &improver, unread))?;
        }

        let data = json!({"practice": self.n, "end": word, "kept": kept, "choice": choice, "works": works.as_ref().map(|w| &w.name),
            "rows": rows.iter().map(|(t, _)| t).collect::<Vec<_>>(), "table": out, "text": say, "lessons": lessons, "usd": spent, "improver": improver});
        self.store.append(PROJECT, now_ms(), "practice.finished", &data)?;
        if self.json {
            let comparisons: Vec<_> = self
                .held()?
                .iter()
                .map(|h| json!({"comparison": h.n, "round": h.part.round, "job": h.part.job}))
                .collect();
            let mut data = data;
            data["comparisons"] = json!(comparisons);
            data["proposals"] = json!(proposals.iter().map(|p| json!({"view": p.view, "why": p.why, "refused": p.refused, "run": p.run,
                "step": p.step, "digest": p.skill.as_ref().map(|s| &s.digest), "name": p.skill.as_ref().map(|s| &s.name)})).collect::<Vec<_>>());
            println!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
        } else {
            print(self.n, &self.plan.goal, &data, self.screen);
        }
        Ok(fine)
    }

    /// Write beside every draft of this practice what all of it showed. It can have gone on since the draft was made, and then
    /// something else may be better.
    fn write_evidence(
        &mut self,
        ideas: &[Idea],
        choice: &Choice,
        plain: &Tally,
        say: &[String],
        (table, lessons, day): (String, &[String], &str),
        (spent, improver, unread): (Option<f64>, &Value, Vec<String>),
    ) -> Result<(), String> {
        let model = self.model()?;
        let drafts = self.later()?.into_iter().filter(|e| e.kind == "practice.kept" && e.data["name"].is_string());
        for e in drafts {
            let name = e.data["name"].as_str().unwrap_or_default();
            let there = Skill::load(self.plain, name).is_ok_and(|s| e.data["digest"] == s.digest.as_str());
            let Some(idea) = ideas.iter().find(|i| e.data["digest"] == i.skill.digest.as_str()).filter(|_| there)
            else {
                continue;
            };
            let mut text = format!("# What `{name}` showed\n\n");
            match won_by(choice, &idea.tally) {
                true => text += &format!("{}\n", say.join("\n")),
                false => {
                    text += &format!(
                        "Right in {} tries, without it in {}. When the practice went on, this was not the best any more:\n\n{}\n",
                        idea.tally.of(),
                        plain.of(),
                        say.join("\n")
                    )
                }
            }
            text += &format!("\nIdea: {}\n\n```\n{table}\n```\n\n", idea.why);
            text += "Each row: tries that were right, then time and money for one try.\n\n## Every idea, also the lost ones\n\n";
            lessons.iter().for_each(|l| text += &format!("- {l}\n"));
            let mut unread = unread.clone();
            unread.sort();
            unread.dedup();
            if !unread.is_empty() {
                text += &format!(
                    "\nThese files are too big or no text, so nobody could check that nothing in the notes was copied from them: {}.\n",
                    one_line(&unread.join(", "))
                );
            }
            text += &format!(
                "\nPractice {} on {day}, on {} ({}).\n",
                self.n,
                runs(&self.plan.runs),
                first_words(&one_line(&self.plan.goal), 100)
            );
            text +=
                &format!("Measured with {model}. The notes were written by `{}`.\n", improver.as_str().unwrap_or("?"));
            text += &format!("{} The digest of the skill is {}.\n", all_cost(spent), idea.skill.digest);
            let file = skills::folder(self.plain).join(evidence_name(name));
            write_whole(&file, text.as_bytes()).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        }
        Ok(())
    }

    /// Write a setting down as a profile. Returns its name.
    fn keep_setting(&mut self, name: &str, t: &Tally, plain: &Tally) -> Result<String, String> {
        let before = self.later()?.into_iter().rfind(|e| e.kind == "practice.kept" && e.data["setting"] == name);
        if let Some(file) = before.as_ref().and_then(|e| e.data["profile"].as_str()) {
            return Ok(file.into());
        }
        let setup = self.plan.settings.iter().find(|s| s.name == name).ok_or("that setting is not in the plan")?;
        let text = format!(
            "# From practice {}: right in {}, plain in {}.\n{}",
            self.n,
            t.of(),
            plain.of(),
            profile_text(self.plain, &setup.own, &setup.why, self.plan.with())?
        );
        let dir = self.plain.config.dir.join("profiles");
        let there = |file: &str| fs::read_to_string(dir.join(format!("{file}.toml"))).ok();
        // The same but for the first line, which says where it is from: ours, from an earlier practice or a kill just now.
        let rest = |text: &str| text.split_once('\n').map(|(_, rest)| rest.to_string());
        let free = |file: &String| there(file).is_none_or(|old| rest(&old) == rest(&text));
        // A model can have a name that a profile cannot have.
        let plainly = |c: char| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' };
        let wish: String = name.chars().map(plainly).take(36).collect();
        let file = [wish.clone()].into_iter().chain((2..).map(|i| format!("{wish}-{i}"))).find(free).unwrap_or(wish);
        let wrong = |e: std::io::Error| format!("cannot write profiles/{file}.toml: {e}");
        if there(&file).is_none() {
            fs::create_dir_all(&dir).map_err(wrong)?;
            write_whole(&dir.join(format!("{file}.toml")), text.as_bytes()).map_err(wrong)?;
        }
        self.store.append(
            PROJECT,
            now_ms(),
            "practice.kept",
            &json!({"practice": self.n, "setting": name, "profile": file}),
        )?;
        Ok(file)
    }

    /// Put a proposal in `skills/`, as a draft. Whole or not at all: the folder gets its name when everything is in it, and
    /// only what is written down after that makes it a draft.
    fn keep_skill(&mut self, p: &Proposed, view: &str, showed: &str) -> Result<String, String> {
        let kept = |e: &Event| e.kind == "practice.kept" && e.data["digest"] == p.digest.as_str();
        let before = self.later()?.into_iter().rfind(|e| kept(e));
        if let Some(name) = before.as_ref().filter(|e| e.data["showed"] == showed).and_then(|e| e.data["name"].as_str())
        {
            return Ok(name.into());
        }
        let skill = proposed(&self.store.events(PROJECT)?, &p.digest)?;
        let home = skills::folder(self.plain);
        let same = |name: &str| Skill::load(self.plain, name).is_ok_and(|s| s.digest == p.digest);
        let free = |name: &String| !home.join(name).exists() || same(name);
        let name =
            [p.name.clone()].into_iter().chain((2..).map(|i| format!("{}-{i}", p.name))).find(free).unwrap_or_default();
        let wrong = |e: std::io::Error| format!("cannot write skills/{name}: {e}");
        if !same(&name) {
            let aside = home.join(".new");
            if aside.exists() {
                fs::remove_dir_all(&aside).map_err(wrong)?;
            }
            for (path, bytes) in &skill.files {
                let file = aside.join(path);
                fs::create_dir_all(file.parent().unwrap_or(&aside)).map_err(wrong)?;
                fs::write(file, bytes).map_err(wrong)?;
            }
            let mut tries = 0;
            while let Err(e) = fs::rename(&aside, home.join(&name)) {
                tries += 1;
                if tries == 20 {
                    return Err(wrong(e));
                }
                std::thread::sleep(std::time::Duration::from_millis(50)); // a virus scanner looks at new files
            }
        }
        let instead = p.instead_of.as_ref().filter(|old| **old != name);
        let data = json!({"practice": self.n, "name": name, "digest": p.digest, "view": view, "showed": showed, "instead_of": instead});
        self.store.append(PROJECT, now_ms(), "practice.kept", &data)?;
        Ok(name)
    }
}

fn won_by(choice: &Choice, t: &Tally) -> bool {
    choice.name.as_ref() == Some(&t.name)
}

/// The notes against the cheapest setting that was right every time.
fn against(settings: &[Tally], works: Option<&Tally>, plain: &Tally, notes: &Tally, spent: Option<f64>) -> String {
    let each = |t: &Tally| format!("{} and {}", money(t.usd), seconds(t.seconds));
    if let Some(w) = works {
        let first = format!("The setting `{}` works without notes, for {} a job.", w.name, each(w));
        let (Some(with), Some(without), Some(spent)) = (notes.usd, w.usd, spent) else { return first };
        return match pays_after(spent, without - with) {
            Some(n) => format!(
                "{first} Against it, these notes ({}) have paid for the practice after about {n} jobs.",
                each(notes)
            ),
            None => format!("{first} With these notes it is {}, so in money they never pay off.", each(notes)),
        };
    }
    let always = settings.iter().filter(|t| t.sound() && t.passed == t.counted);
    match always.min_by(|a, b| a.usd.unwrap_or(f64::MAX).total_cmp(&b.usd.unwrap_or(f64::MAX))) {
        Some(t) => format!(
            "The setting `{}` was right in {} too, for {} a job, without any notes. With plain at {} that can still be luck, so I went on. Try it as well.",
            t.name,
            t.of(),
            each(t),
            plain.of()
        ),
        None => "No setting was right every time, so there is no cheaper way to compare it with.".into(),
    }
}

fn runs(all: &[String]) -> String {
    let word = if all.len() == 1 { "session" } else { "sessions" };
    format!("{word} {}", all.join(", "))
}

/// A setting as a profile file: the profile it began with, if any, and what is different.
fn profile_text(
    plain: &Project,
    own: &Own,
    why: &str,
    (model, effort): (Option<&str>, Option<&str>),
) -> Result<String, String> {
    let mut table = toml::Table::new();
    if own.on != PLAIN {
        let file = plain.config.dir.join("profiles").join(format!("{}.toml", own.on));
        let text = fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        table = toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    let why = if own.on == PLAIN { why.to_string() } else { format!("{}, and: {why}", own.on) };
    table.insert("why".into(), toml::Value::String(why));
    // Also if the run was given another model than the config has: that is what was tried.
    let usual = table.get("model").and_then(|m| m.as_str()).or(plain.model.as_deref());
    if let Some(model) = own.model.as_deref().or(model).filter(|m| Some(*m) != usual) {
        table.insert("model".into(), toml::Value::String(model.into()));
    }
    let mut extra = own.extra.clone();
    // The same for the effort level, unless this setting, or the profile that it is on, is about that.
    let own_way = table.get("extra").and_then(|e| serde_json::to_value(e).ok());
    let own_way = own_way.as_ref().and_then(Value::as_object).is_some_and(about_thinking);
    if let Some(level) = effort.filter(|_| !about_thinking(&extra) && !own_way) {
        extra.insert("reasoning_effort".into(), level.into());
    }
    if !extra.is_empty() {
        let extra = toml::Value::try_from(&extra).map_err(|e| e.to_string())?;
        let all = table.entry("extra").or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let (Some(all), Some(extra)) = (all.as_table_mut(), extra.as_table()) {
            all.extend(extra.clone());
        }
    }
    toml::to_string(&table).map_err(|e| e.to_string())
}

fn print(n: u64, goal: &str, data: &Value, screen: &Screen) {
    let lines =
        |key: &str| data[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(safe).collect::<Vec<_>>();
    println!("\n{}  {}\n", screen.bold(&format!("Practice {n}")), safe(&first_words(&one_line(goal), 90)));
    if data["table"].is_array() {
        println!("  {}", screen.dim(&format!("{:<15}{:<9}{:>7}  {:>9}", "tried", "right", "time", "money")));
    }
    lines("table").iter().for_each(|l| println!("  {l}"));
    println!();
    lines("text").iter().for_each(|l| println!("  {l}"));
    if data["table"].is_array() {
        let cost = all_cost(data["usd"].as_f64());
        println!("  {}", screen.dim(&format!("{cost} Time and money above are for one try.")));
    }
}

/// `harewire practice`: what was practised here. The last one in full.
pub fn list(project: &Project, as_json: bool, screen: &Screen) -> Result<(), String> {
    let events = store(project)?.events(PROJECT)?;
    let all = all(&events);
    let state = |n: u64, later: &[Event]| match finished(later) {
        Some(e) => e.data["end"].as_str().unwrap_or_default().to_string(),
        None if working(&lock_name(project, n)) => "running".into(),
        None => "cut off".into(),
    };
    if as_json {
        let one = |(i, (started, later)): (usize, &(Event, Vec<Event>))| {
            json!({"practice": i + 1, "ts": started.ts, "goal": started.data["goal"], "runs": started.data["runs"],
                "state": state(i as u64 + 1, later), "result": finished(later).map(|e| &e.data)})
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&all.iter().enumerate().map(one).collect::<Vec<_>>()).unwrap_or_default()
        );
        return Ok(());
    }
    let Some((started, later)) = all.last() else {
        println!("Nothing was practised here yet. After a job went wrong: harewire practice <session>");
        return Ok(());
    };
    for (i, (started, later)) in all.iter().enumerate() {
        let n = i as u64 + 1;
        let kept = finished(later).map(|e| &e.data["kept"]);
        let name = kept.and_then(|k| {
            k["skill"].as_str().map(|s| format!("skill {s}")).or(k["profile"].as_str().map(|k| format!("profile {k}")))
        });
        let how = match state(n, later).as_str() {
            "luck" => "it was bad luck".into(),
            "nothing" => "nothing helped".into(),
            "changed" => "closed: the setup was changed".into(),
            "money" => name.map_or("ran out of money".into(), |n| format!("{n}, then ran out of money")),
            "skill" | "setting" => name.unwrap_or_default(),
            "cut off" => format!("cut off: harewire practice --go-on {n}"),
            other => other.into(),
        };
        let goal = first_words(&one_line(started.data["goal"].as_str().unwrap_or_default()), 60);
        println!("{n:>3}  {:<11} {how:<30} {}", ago(started.ts), safe(&goal));
    }
    if let Some(end) = finished(later) {
        print(all.len() as u64, started.data["goal"].as_str().unwrap_or_default(), &end.data, screen);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paying_off_is_said_only_if_something_is_saved() {
        assert_eq!(pays_after(0.45, 0.0024), Some(188));
        assert_eq!(pays_after(0.45, 0.0), None);
        assert_eq!(pays_after(0.45, -0.1), None);
        assert_eq!((odds(0.004).as_str(), odds(0.31).as_str()), ("less than 1 of 100", "up to 31 of 100"));
    }
}
