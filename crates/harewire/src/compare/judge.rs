//! What a try came to, by its log, and who won. Nothing here runs anything.

use super::plan::{Candidate, Plan};
use crate::model::Model;
use crate::screen::{money, tokens};
use crate::term::one_line;
use harewire_core::contract::*;
use harewire_core::stdio::clip;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The rule, for people. `verdict` is the same in code.
pub const RULE: &str = "A try passes if all checks passed and it changed no kept files. A profile wins if every other profile passed so much less often that two \
equally good profiles would come out that far apart in at most 10 of 100 comparisons (with three tries: 3 of 3 against 0 of 3). Profiles that passed \
equally often: the cheaper one. A try that a provider, a missing key, a crash or the comparison's own budget ended does not count, but its profile \
cannot win before it has been run again. Nor can a profile that changed a file which a check names.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Passed,
    Failed,
    /// It ended well and there was no check to say more.
    Finished,
    /// Something that says nothing about the profile: the provider, a key, the log.
    NotCounted,
    /// What was left for the comparison was less than one try may cost otherwise, and it was not enough.
    NoMoney,
    /// Harewire stopped in the middle of it.
    CutOff,
}

/// One try, as it is written down when it ends.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Try {
    pub comparison: u64,
    pub profile: String,
    #[serde(rename = "try")]
    pub n: u32,
    pub run: String,
    pub how: How,
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fault: Option<Fault>,
    pub seconds: f64,
    pub steps: u64,
    pub tokens: u64,
    /// `None`: not known.
    pub usd: Option<f64>,
    /// If it was cut off while the model was at work, nobody heard what that call used. No more than this, all in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most: Option<Bill>,
    /// What it was allowed to cost, and to use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_tokens: Option<u64>,
    /// Its dearest call to the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<f64>,
    /// Calls that were not allowed.
    pub refused: u32,
    pub refused_tools: Vec<String>,
    /// Files that a check names and that it changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub touched: Vec<String>,
    /// Files already there at the start of this try that it changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bill {
    /// `None`: the price of the model is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
    pub tokens: u64,
}

impl Try {
    /// For keeping a budget: what is not known counts as the most it can have been.
    pub fn cost(&self) -> Option<f64> {
        self.usd.or(self.at_most.and_then(|b| b.usd)).or(self.most)
    }

    /// The fence covers commands. Check both recorded edits and changes that only the final scan saw.
    pub(super) fn check_kept(&mut self, keep: &[PathBuf], events: &[Event], net: &[Change]) {
        let keep: Vec<_> = keep.iter().map(|p| p.to_string_lossy().to_lowercase()).collect();
        let mut paths = changes(events).map(|(path, _)| path).chain(net.iter().map(|c| c.path.as_str()));
        if let Some(path) = paths.find(|p| {
            let lower = p.to_lowercase();
            keep.iter().any(|k| Path::new(&lower).starts_with(k))
        }) {
            self.how = How::Failed;
            self.why = format!("changed {path}, which you asked to keep");
        }
    }
}

#[derive(Serialize)]
pub(super) struct Review {
    pub files: Vec<String>,
    pub hint: String,
}

/// Only passing tries can support a win. Even a failed try of another profile can show that a file is common work.
pub(super) fn review(winner: Option<&str>, tries: &[Try]) -> Option<Review> {
    let winner = winner?;
    let mut files = BTreeMap::new();
    for t in tries.iter().filter(|t| t.profile == winner && t.how == How::Passed) {
        for path in &t.changed {
            files.entry(path.to_lowercase()).or_insert_with(|| path.clone());
        }
    }
    for t in tries.iter().filter(|t| t.profile != winner) {
        for path in &t.changed {
            files.remove(&path.to_lowercase());
        }
    }
    let files: Vec<_> = files.into_values().collect();
    let first = files.first()?;
    let mut names = one_line(&files[..files.len().min(5)].join(", "));
    if files.len() > 5 {
        names += &format!(" and {} more (see --json)", files.len() - 5);
    }
    let example = one_line(&serde_json::json!([first]).to_string());
    let hint = format!(
        "Only {winner} changed {names}. Review the changes before trusting this win. To protect a file, set keep = {example} in harewire.toml."
    );
    Some(Review { files, hint })
}

/// A profile's tries in one line.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Row {
    pub profile: String,
    pub digest: String,
    pub passed: u32,
    /// Tries that say something about the profile.
    pub counted: u32,
    /// Tries that a provider or a missing key stopped, and that were not made up for later.
    pub not_counted: u32,
    pub cut_off: u32,
    pub not_run: u32,
    /// Of `not_run`: those that were started, and that the comparison's budget cut off.
    pub ran_out: u32,
    /// Per counted try.
    pub seconds: f64,
    pub tokens: u64,
    pub usd: Option<f64>,
    /// The cheapest and the dearest of them.
    pub usd_range: Option<(f64, f64)>,
    /// Files that a check names and that a try which passed has changed.
    pub touched: Vec<String>,
    pub refused: u32,
    pub refused_tools: Vec<String>,
    /// Why the others did not pass.
    pub why: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Verdict {
    pub winner: Option<String>,
    pub because: String,
}

/// If two profiles were equally good: how often would chance alone put the first at least this far ahead of the second?
/// Passed and counted tries of each. This is Fisher's exact test, one-sided.
pub fn chance((a, n): (u32, u32), (b, m): (u32, u32)) -> f64 {
    let choose = |n: u32, k: u32| (0..k).fold(1.0, |c, i| c * (n - i) as f64 / (i + 1) as f64);
    let passed = a + b;
    let ways = |x: u32| if x > n || passed - x > m { 0.0 } else { choose(n, x) * choose(m, passed - x) };
    (a..=passed).map(ways).sum::<f64>() / choose(n + m, passed)
}

pub fn verdict(rows: &[Row], checks: bool) -> Verdict {
    let mut verdict = among(rows, checks);
    // Who wins, wins among those that were heard. The others did not lose.
    let silent: Vec<_> = rows.iter().filter(|r| r.counted == 0).map(|r| r.profile.as_str()).collect();
    if verdict.winner.is_some() && !silent.is_empty() {
        verdict.because += &format!(". {} had no try that counts, so this says nothing about it", silent.join(" and "));
    }
    verdict
}

fn among(rows: &[Row], checks: bool) -> Verdict {
    let nobody = |because: String| Verdict { winner: None, because };
    if !checks {
        return nobody("there were no checks, so nobody won. Add --check \"…\" for a winner".into());
    }
    let mut in_it: Vec<&Row> = rows.iter().filter(|r| r.counted > 0).collect();
    if in_it.iter().all(|r| r.passed == 0) {
        return nobody("no try passed the checks".into());
    }
    if in_it.len() < 2 {
        return nobody("only one profile has a try that counts, so there is nothing to compare it with".into());
    }
    // a/n against b/m, without rounding.
    let ahead = |a: &Row, b: &Row| (a.passed * b.counted).cmp(&(b.passed * a.counted));
    in_it.sort_by(|a, b| ahead(b, a));
    let of = |r: &Row| format!("{} of {}", r.passed, r.counted);
    let (level, behind): (Vec<&Row>, Vec<&Row>) = in_it.iter().partition(|r| ahead(in_it[0], r).is_eq());
    let close = |r: &&&Row| level.iter().any(|l| chance((l.passed, l.counted), (r.passed, r.counted)) > 0.05);
    if let Some(r) = behind.iter().find(close) {
        let odds = level.iter().map(|l| chance((l.passed, l.counted), (r.passed, r.counted))).fold(0.0, f64::max);
        return nobody(format!(
            "too close to call: {} passed {} and {} passed {}, and two equally good profiles would come out that far apart in {:.0} of 100 \
             comparisons. More tries would tell",
            level[0].profile,
            of(level[0]),
            r.profile,
            of(r),
            (2.0 * odds).min(1.0) * 100.0 // either of the two could be the lucky one
        ));
    }
    // Tries that did not count could have been lost. A loop says itself whose fault it was, and a profile can bring its
    // own loop; it can also run away with the money, or end harewire.
    if let Some((r, open)) =
        level.iter().map(|r| (r, r.not_counted + r.cut_off + r.ran_out)).find(|(_, open)| *open > 0)
    {
        return nobody(format!(
            "{} is ahead with {}, but {open} more of its tries did not count, and it could have lost those. Run them again with --go-on",
            r.profile,
            of(r),
        ));
    }
    if let Some(r) = level.iter().find(|r| !r.touched.is_empty()) {
        return nobody(format!(
            "{} is ahead with {}, but it changed {}, which a check names, so it may have changed what passing means. Look with \
             harewire diff <session>. A check that lies outside the project cannot be changed like that",
            r.profile,
            of(r),
            one_line(&r.touched.join(", "))
        ));
    }
    if let [one] = level[..] {
        let next = behind[0];
        return Verdict {
            winner: Some(one.profile.clone()),
            because: format!("{} passed {}, the next best ({}) {}", one.profile, of(one), next.profile, of(next)),
        };
    }
    // As good as each other, so what counts is what they cost.
    let priced = level.iter().all(|r| r.usd.is_some());
    let cost = |r: &Row| if priced { r.usd.unwrap_or(0.0) } else { r.tokens as f64 };
    let words = |r: &Row| if priced { money(r.usd) } else { tokens(r.tokens) };
    let mut level = level;
    level.sort_by(|a, b| cost(a).total_cmp(&cost(b)));
    let names: Vec<_> = level.iter().map(|r| r.profile.as_str()).collect();
    if cost(level[0]) == cost(level[1]) {
        return nobody(format!("{} passed equally often and cost the same", names.join(" and ")));
    }
    // Said, because a small difference in cost is worth little when single tries differ more than that.
    let single = level[0].usd_range.zip(level[1].usd_range).filter(|((_, high), (low, _))| priced && high > low);
    let doubt = match single {
        _ if level[0].counted < 3 => ". It may be luck: that is too few tries to know what one costs".into(),
        Some(((low, high), _)) => {
            let (low, high) = (money(Some(low)), money(Some(high)));
            format!(". It may be luck: single tries of {} cost from {low} to {high}", level[0].profile)
        }
        None => String::new(),
    };
    Verdict {
        winner: Some(level[0].profile.clone()),
        because: format!(
            "{} passed equally often ({}), and {} was the cheaper: {} a try against {}. That is the only reason{doubt}",
            names.join(" and "),
            of(level[0]),
            level[0].profile,
            words(level[0]),
            words(level[1])
        ),
    }
}

pub(super) fn rows(plan: &Plan, tries: &[Try]) -> Vec<Row> {
    let row = |k: &Candidate| {
        let mine: Vec<&Try> = tries.iter().filter(|t| t.profile == k.name).collect();
        let count = |how: &[How]| mine.iter().filter(|t| how.contains(&t.how)).count() as u32;
        let counted: Vec<_> =
            mine.iter().filter(|t| matches!(t.how, How::Passed | How::Failed | How::Finished)).collect();
        let n = counted.len().max(1);
        let refused_tools = mine.iter().flat_map(|t| t.refused_tools.clone()).collect::<BTreeSet<_>>();
        let touched =
            mine.iter().filter(|t| t.how == How::Passed).flat_map(|t| t.touched.clone()).collect::<BTreeSet<_>>();
        let usd = counted.iter().map(|t| t.usd).sum::<Option<f64>>().filter(|_| !counted.is_empty());
        let range = |(low, high): (f64, f64), usd: f64| (low.min(usd), high.max(usd));
        let is_open = |n: &u32| !counted.iter().any(|t| t.n == *n);
        let ran_out: BTreeSet<_> = mine.iter().filter(|t| t.how == How::NoMoney).map(|t| t.n).filter(is_open).collect();
        // A try that was cut off can have been made up for later. One that the money did not reach was not run.
        let seen: BTreeSet<_> = mine.iter().filter(|t| t.how != How::NoMoney).map(|t| t.n).collect();
        let ended: BTreeSet<_> =
            mine.iter().filter(|t| !matches!(t.how, How::CutOff | How::NoMoney)).map(|t| t.n).collect();
        Row {
            profile: k.name.clone(),
            digest: k.digest.clone(),
            passed: count(&[How::Passed]),
            counted: counted.len() as u32,
            not_counted: ended.iter().filter(|n| is_open(n)).count() as u32,
            ran_out: ran_out.len() as u32,
            usd_range: usd.map(|_| counted.iter().filter_map(|t| t.usd).fold((f64::MAX, 0.0), range)),
            touched: touched.into_iter().collect(),
            cut_off: (seen.len() - ended.len()) as u32,
            not_run: plan.tries.saturating_sub(seen.len() as u32),
            seconds: counted.iter().fold(0.0, |all, t| all + t.seconds) / n as f64,
            tokens: counted.iter().map(|t| t.tokens).sum::<u64>() / n as u64,
            usd: usd.map(|u| u / n as f64),
            refused: mine.iter().map(|t| t.refused).sum(),
            refused_tools: refused_tools.into_iter().collect(),
            why: mine
                .iter()
                .filter(|t| !matches!(t.how, How::Passed | How::Finished))
                .map(|t| format!("try {}: {}", t.n, t.why))
                .collect(),
        }
    };
    plan.profiles.iter().map(row).collect()
}

/// What a try's log says about it. `said` is what its process said last, for when there is no log.
pub(super) fn judge(comparison: u64, profile: &str, n: u32, run: &str, events: &[Event], said: &str) -> Try {
    let spent = harewire_core::log::Spent::of(events);
    let refusals =
        events.iter().filter(|e| e.kind == "tool.denied" && (e.data["by"] == "nobody" || e.data["by"] == "policy"));
    let refused: Vec<_> = refusals.map(|e| e.data["tool"].as_str().unwrap_or_default().to_string()).collect();
    let mut refused_tools = refused.clone();
    refused_tools.sort();
    refused_tools.dedup();
    let mut t = Try {
        comparison,
        profile: profile.into(),
        n,
        run: run.into(),
        how: How::CutOff,
        why: "harewire stopped in the middle of it".into(),
        limit: None,
        fault: None,
        seconds: 0.0,
        steps: events.iter().filter(|e| e.kind == "step").count() as u64,
        tokens: spent.tokens(),
        call: dearest_call(events),
        usd: if spent.calls == 0 { Some(0.0) } else { spent.cost() },
        at_most: None,
        most: events.first().and_then(|e| e.data["task"]["max_usd"].as_f64()),
        most_tokens: events.first().and_then(|e| e.data["task"]["max_tokens"].as_u64()),
        refused: refused.len() as u32,
        refused_tools,
        touched: touched_checks(events),
        changed: existing_files(events),
    };
    let Some(end) = events.iter().rfind(|e| e.kind == "run.finished") else {
        if events.is_empty() && !said.trim().is_empty() {
            (t.how, t.why, t.fault) = (How::NotCounted, format!("did not start: {}", said.trim()), Some(Fault::Setup));
        }
        // It had asked the model and nobody heard what that costs.
        let last = |kind: &str| events.iter().rfind(|e| e.kind == kind).map(|e| e.seq);
        if last("step") > last("said") {
            t.usd = None;
        }
        return t;
    };
    let field = |k: &str| end.data[k].as_str().unwrap_or_default();
    t.seconds = end.data["seconds"].as_f64().unwrap_or(0.0);
    t.limit = end.data["limit"].as_str().map(str::to_string);
    t.fault = serde_json::from_value(end.data["fault"].clone()).ok();
    t.why = clip(field("text"), 300);
    t.how = match (field("status"), field("checked"), t.fault) {
        ("done", "passed", _) => How::Passed,
        ("done", ..) => How::Finished,
        ("cancelled", ..) => How::CutOff,
        (_, _, Some(Fault::Provider | Fault::Setup | Fault::Store)) => How::NotCounted,
        _ => How::Failed,
    };
    t
}

/// The most a try can have used whose last model call never came back: what is known, and that one call. No token is
/// shorter than a byte, so what went in is no more tokens than what the log holds has bytes. What comes out has a limit.
pub(crate) fn with_the_open_call(events: &[Event], model: &Model) -> Bill {
    let spent = harewire_core::log::Spent::of(events);
    let bytes = |events: &[Event]| events.iter().map(|e| e.data.to_string().len() as u64).sum::<u64>();
    // The call before it says how long the conversation was by then.
    let before = events.iter().enumerate().rev().find_map(|(i, e)| {
        let used = serde_json::from_value::<Used>(e.data["used"].clone()).ok().filter(|u| !u.estimated)?;
        Some(used.input + used.output + bytes(&events[i + 1..]))
    });
    let input = before.unwrap_or_else(|| bytes(events));
    let output = model.max_output.unwrap_or(32_000);
    // The dearer hours can begin while it thinks.
    let ts = events.iter().rfind(|e| e.kind == "step").map_or(0, |e| e.ts);
    let price = |p: &crate::model::Price| [ts, ts + 3_600_000].map(|at| p.cost(input, 0, output, at));
    let call = model.price.as_ref().map(|p| price(p).into_iter().fold(0.0, f64::max));
    let known = if spent.calls == 0 { Some(0.0) } else { spent.cost() };
    Bill { usd: known.zip(call).map(|(known, call)| known + call), tokens: spent.tokens() + input + output }
}

/// What the dearest call to the model in these events cost, if any price is known.
pub fn dearest_call(events: &[Event]) -> Option<f64> {
    let said = events.iter().filter(|e| e.kind == "said");
    said.filter_map(|e| e.data["used"]["usd"].as_f64()).reduce(f64::max)
}

/// A path and whether it existed before this change, including deletions and uncertain changes.
fn changes(events: &[Event]) -> impl Iterator<Item = (&str, bool)> {
    events
        .iter()
        .filter(|e| e.kind == "files.changed")
        .filter_map(|e| e.data["changes"].as_array())
        .flatten()
        .filter_map(|c| Some((c["path"].as_str()?, !c["before"].is_null())))
}

fn existing_files(events: &[Event]) -> Vec<String> {
    // Writing a new file twice does not make it a file the try started with.
    let mut first = BTreeMap::new();
    for (path, existed) in changes(events).filter(|(path, _)| !path.ends_with('/')) {
        first.entry(path).or_insert(existed);
    }
    first.into_iter().filter(|(_, existed)| *existed).map(|(path, _)| path.replace('\\', "/")).collect()
}

/// Keep quoted parts of an argument together, including spaces and command separators.
fn arguments(command: &str) -> Vec<String> {
    let (mut words, mut word, mut quote) = (vec![], String::new(), None);
    for c in command.chars() {
        if quote == Some(c) {
            quote = None;
        } else if quote.is_some() {
            word.push(c);
        } else if c == '"' || c == '\'' && word.is_empty() {
            quote = Some(c);
        } else if c.is_whitespace() || "&|<>=,()".contains(c) {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Files that were there before, that a check of this run names, and that the run changed. Only what the command names
/// itself: which files a test program reads, nobody here can know.
pub(super) fn touched_checks(events: &[Event]) -> Vec<String> {
    let checks = events.first().and_then(|e| e.data["task"]["checks"].as_array()).cloned().unwrap_or_default();
    let normalized = |w: &str| w.replace('\\', "/").trim_start_matches("./").to_lowercase();
    let words: BTreeSet<String> =
        checks.iter().flat_map(|c| arguments(c["name"].as_str().unwrap_or_default())).map(|w| normalized(&w)).collect();
    let named = |(path, existed): &(&str, bool)| *existed && words.contains(&normalized(path));
    changes(events).filter(named).map(|(p, _)| p.to_string()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Why a try failed, on one line. The command of a check can be longer than the line, and what matters comes after it.
pub(super) fn short(why: &str, most: usize) -> String {
    let why = one_line(why);
    let mut parts = why.splitn(3, '`');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(before), Some(command), Some(after)) if command.chars().count() > 45 => {
            let end: String = command.chars().skip(command.chars().count() - 40).collect();
            clip(&format!("{before}`…{end}`{after}"), most)
        }
        _ => clip(&why, most),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn row(profile: &str, passed: u32, counted: u32, usd: f64) -> Row {
        Row { profile: profile.into(), passed, counted, usd: Some(usd), tokens: 1000, ..Default::default() }
    }

    #[test]
    fn a_profile_that_was_never_heard_did_not_lose() {
        let silent = Row { not_counted: 3, ..row("c", 0, 0, 0.0) };
        let v = verdict(&[row("a", 3, 3, 1.0), row("b", 0, 3, 1.0), silent], true);
        assert_eq!(v.winner.as_deref(), Some("a"));
        assert!(v.because.contains("c had no try that counts"), "{}", v.because);
        let v = verdict(&[row("a", 3, 3, 1.0), row("b", 0, 3, 1.0)], true);
        assert!(!v.because.contains("no try that counts"), "{}", v.because);
    }

    #[test]
    fn review_includes_source_edits_and_deletions_but_not_new_files_or_failed_attempts() {
        let data = json!({"changes": [
            {"path": "src/app.py", "before": "a", "after": "b"},
            {"path": "data/old", "before": "c", "after": null},
            {"path": "data/", "before": "dir", "after": null},
            {"path": "new", "before": null, "after": "x"},
            {"path": "new", "before": "x", "after": "y"}
        ]});
        let event = Event { seq: 1, ts: 1, kind: "files.changed".into(), data };
        let mut t = judge(1, "a", 1, "r", &[event], "");
        t.how = How::Passed;
        let failed = Try { how: How::Failed, changed: vec!["other".into()], ..t.clone() };
        let other = Try { profile: "b".into(), changed: vec!["DATA/Old".into()], ..failed.clone() };
        assert_eq!(review(Some("a"), &[t.clone(), failed]).unwrap().files, ["data/old", "src/app.py"]);
        assert_eq!(review(Some("a"), &[t.clone(), other]).unwrap().files, ["src/app.py"]);
        assert!(review(None, &[t]).is_none());
    }

    #[test]
    fn a_long_command_does_not_hide_what_went_wrong() {
        let long = format!(
            "try 1: the check `\"{}python.exe\" check.py claims-1` still fails after 3 tries",
            "C:\\deep\\".repeat(30)
        );
        let said = short(&long, 140);
        assert!(said.contains("check.py claims-1` still fails after 3 tries") && said.len() < 140, "{said}");
        assert_eq!(short("the check `cargo test` still fails", 140), "the check `cargo test` still fails");
        assert_eq!(short("step budget used up", 140), "step budget used up");
        assert_eq!(short("an odd ` in it", 140), "an odd ` in it");
    }

    #[test]
    fn chance_is_what_the_books_say() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        near(chance((3, 3), (0, 3)), 1.0 / 20.0);
        near(chance((3, 3), (2, 3)), 0.5);
        near(chance((1, 1), (0, 1)), 0.5);
        near(chance((5, 5), (1, 5)), 6.0 / 252.0);
        // Fisher's own cups of tea.
        near(chance((3, 4), (1, 4)), 17.0 / 70.0);
        near(chance((0, 3), (0, 3)), 1.0);
        near(chance((3, 3), (3, 3)), 1.0);
    }

    #[test]
    fn who_won() {
        let who = |rows: &[Row]| {
            let v = verdict(rows, true);
            (v.winner, v.because)
        };
        let (winner, why) = who(&[row("plain", 0, 3, 1.0), row("a", 3, 3, 9.0)]);
        assert_eq!(winner.as_deref(), Some("a"), "dear and right goes before cheap and wrong");
        assert!(why.contains("3 of 3") && why.contains("0 of 3"), "{why}");
        // One pass more is not proof, also when it is the cheaper one.
        let (winner, why) = who(&[row("plain", 2, 3, 1.0), row("a", 3, 3, 0.1)]);
        assert!(winner.is_none() && why.contains("too close to call") && why.contains("100 of 100"), "{why}");
        // Equal: the cheaper, and it says so.
        let (winner, why) = who(&[row("plain", 3, 3, 0.2), row("a", 3, 3, 0.1), row("b", 0, 3, 0.01)]);
        assert!(winner.as_deref() == Some("a") && why.contains("cheaper") && why.contains("only reason"), "{why}");
        // Level at the top, but a third one is close behind.
        assert!(who(&[row("plain", 3, 3, 0.2), row("a", 3, 3, 0.1), row("b", 2, 3, 0.01)]).1.contains("too close"));
        assert!(who(&[row("plain", 0, 3, 0.2), row("a", 0, 3, 0.1)]).1.contains("no try passed"));
        assert!(who(&[row("plain", 3, 3, 0.2), row("a", 0, 0, 0.0)]).1.contains("only one profile"));
        assert!(who(&[row("plain", 3, 3, 0.2), row("a", 3, 3, 0.2)]).0.is_none());
        // Blaming the provider for what went wrong does not help.
        let excused = Row { not_counted: 4, ..row("a", 3, 3, 0.1) };
        let (winner, why) = who(&[row("plain", 0, 7, 1.0), excused]);
        assert!(winner.is_none() && why.contains("did not count"), "{why}");
        // Nor does crashing, running away with the money, or changing what is checked.
        let better = || row("a", 3, 3, 0.1);
        for a in [
            Row { cut_off: 1, ..better() },
            Row { ran_out: 1, not_run: 1, ..better() },
            Row { touched: vec!["check.cmd".into()], ..better() },
        ] {
            let (winner, why) = who(&[row("plain", 0, 3, 1.0), a]);
            assert!(winner.is_none() && why.contains("a is ahead with 3 of 3, but"), "{why}");
        }
        // Cheaper on average, but single tries differ more than the profiles do: that is said.
        let spread = |low, high, usd| Row { usd_range: Some((low, high)), ..row("a", 3, 3, usd) };
        let plain = |low, high| Row { usd_range: Some((low, high)), ..row("plain", 3, 3, 0.2) };
        assert!(who(&[plain(0.15, 0.25), spread(0.05, 0.22, 0.1)]).1.contains("may be luck"));
        assert!(!who(&[plain(0.15, 0.25), spread(0.05, 0.12, 0.1)]).1.contains("may be luck"));
        assert!(who(&[row("plain", 1, 1, 0.2), row("a", 1, 1, 0.1)]).1.contains("too few tries"));
        let v = verdict(&[row("plain", 0, 3, 1.0), row("a", 0, 3, 9.0)], false);
        assert!(v.winner.is_none() && v.because.contains("no checks"));
        // A price that is not known is not a low price.
        let unknown = Row { usd: None, tokens: 5000, ..row("a", 3, 3, 0.0) };
        assert_eq!(who(&[row("plain", 3, 3, 0.2), unknown]).0.as_deref(), Some("plain"));
    }

    #[test]
    fn a_try_is_judged_by_its_log() {
        let end = |data: Value| vec![Event { seq: 1, ts: 1, kind: "run.finished".into(), data }];
        let how = |data: Value| judge(1, "k", 1, "r", &end(data), "").how;
        assert_eq!(how(json!({"status": "done", "checked": "passed"})), How::Passed);
        assert_eq!(how(json!({"status": "done", "checked": "no"})), How::Finished);
        assert_eq!(how(json!({"status": "failed", "checked": "failed", "fault": "work"})), How::Failed);
        assert_eq!(how(json!({"status": "failed", "fault": "model"})), How::Failed);
        assert_eq!(how(json!({"status": "failed", "fault": "plugin"})), How::Failed);
        assert_eq!(how(json!({"status": "failed"})), How::Failed);
        assert_eq!(how(json!({"status": "budget", "limit": "steps"})), How::Failed);
        assert_eq!(how(json!({"status": "failed", "fault": "provider"})), How::NotCounted);
        assert_eq!(how(json!({"status": "failed", "fault": "setup"})), How::NotCounted);
        assert_eq!(judge(1, "k", 1, "r", &[], "").how, How::CutOff);
        let t = judge(1, "k", 1, "r", &[], "harewire: the key is missing");
        assert!(t.how == How::NotCounted && t.why.contains("the key is missing"));
    }
}
