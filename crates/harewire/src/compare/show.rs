//! Comparisons as a person sees them: the table, the list, and the same as JSON.

use super::judge::{How, RULE, Row, Verdict, rows, short, verdict};
use super::run::short_of;
use super::{comparisons, known, lock_name};
use crate::history::{first_words, store};
use crate::project::Project;
use crate::screen::{Screen, money, seconds, tokens};
use crate::term::{one_line, safe};
use harewire_core::contract::*;
use harewire_core::log::numbered;
use harewire_core::proc::working;
use serde_json::{Value, json};

pub fn show(project: &Project, n: u64, as_json: bool, screen: &Screen) -> Result<(), String> {
    report(&mut *store(project)?, n, &lock_name(&project.file, n), as_json, screen)
}

/// An earlier win no longer stands once the comparison goes on.
fn finished(later: &[Event]) -> Option<&Value> {
    let last = later.iter().rfind(|e| matches!(e.kind.as_str(), "comparison.went_on" | "comparison.finished"))?;
    (last.kind == "comparison.finished").then_some(&last.data)
}

pub(crate) fn hint_for(store: &mut dyn StorePlugin, n: u64, run: &str) -> Result<Option<String>, String> {
    let all = comparisons(store)?;
    let Some((_, later)) = all.get((n as usize).wrapping_sub(1)) else { return Ok(None) };
    let Some(end) = finished(later) else { return Ok(None) };
    let won = later.iter().any(|e| {
        e.kind == "comparison.try"
            && e.data["run"] == run
            && e.data["profile"] == end["winner"]
            && e.data["how"] == "passed"
    });
    Ok(end["review"]["hint"].as_str().filter(|_| won).map(one_line))
}

/// `lock`: what a comparison at work holds, to tell one that is running from one that was cut off.
pub(super) fn state(later: &[Event], lock: &str) -> &'static str {
    match finished(later).is_some() {
        true => "finished",
        false if !lock.is_empty() && working(lock) => "running",
        false => "cut off",
    }
}

pub(super) fn report(
    store: &mut dyn StorePlugin,
    n: u64,
    lock: &str,
    as_json: bool,
    screen: &Screen,
) -> Result<(), String> {
    let (plan, tries, later) = known(n, store)?;
    let rows = rows(&plan, &tries);
    let state = state(&later, lock);
    let mut v = verdict(&rows, !plan.checks.is_empty());
    if state != "finished" {
        v = Verdict { winner: None, because: format!("the comparison is {state}, so nobody has won yet") };
    }
    let usd: Option<f64> = tries.iter().map(|t| t.usd).sum();
    let used: u64 = tries.iter().map(|t| t.tokens).sum();
    // Of a try that was cut off, only what it was billed for is certain.
    let least: f64 = tries.iter().map(|t| t.usd.unwrap_or(0.0)).sum();
    let most: Option<f64> = tries.iter().map(|t| t.usd.or(t.at_most.and_then(|b| b.usd))).sum();
    let lacks = if state == "running" { None } else { short_of(&plan, &tries) };
    let review = finished(&later).map_or(&Value::Null, |end| &end["review"]);
    if as_json {
        let all = json!({"comparison": n, "state": state, "goal": plan.goal, "from": plan.from, "checks": plan.checks,
            "each": plan.each, "total": plan.total, "spent": {"usd": usd, "least": least, "most": most, "tokens": used}, "off": plan.off,
            "needs": lacks.map(|(what, usd)| json!({"what": what, "usd": usd})),
            "profiles": rows, "tries": tries, "winner": v.winner, "because": v.because, "review": review, "rule": RULE});
        println!("{}", serde_json::to_string_pretty(&all).unwrap_or_default());
        return Ok(());
    }
    // A 1.0 store cannot count its runs. Their ids will do.
    let numbers = numbered(store).unwrap_or_default();
    let number = |run: &str| numbers.iter().position(|r| r == run).map_or(run.into(), |n| (n + 1).to_string());
    println!("\n{}  {}\n", screen.bold(&format!("Comparison {n}")), safe(&first_words(&one_line(&plan.goal), 90)));
    println!(
        "  {}",
        screen.dim(&format!(
            "{:<16}{:<10}{:>8}  {:>13}  {:>9}  {:>7}",
            "profile", "passed", "time", "tokens", "money", "refused"
        ))
    );
    let wide = |r: &Row| {
        if plan.checks.is_empty() { format!("- of {}", r.counted) } else { format!("{} of {}", r.passed, r.counted) }
    };
    for r in &rows {
        let facts = match r.counted {
            0 => format!("{:>8}  {:>13}  {:>9}", "-", "-", "-"),
            _ => format!("{:>8}  {:>13}  {:>9}", seconds(r.seconds), tokens(r.tokens), money(r.usd)),
        };
        println!("  {:<16}{:<10}{facts}  {:>7}", r.profile, wide(r), r.refused);
        let mine = tries.iter().filter(|t| t.profile == r.profile);
        let runs: Vec<_> = mine
            .map(|t| {
                let sign = match t.how {
                    How::Passed => "passed",
                    How::Finished => "finished",
                    How::Failed => "failed",
                    How::NotCounted => "not counted",
                    How::NoMoney => "no money",
                    How::CutOff => "cut off",
                };
                format!("{} {sign}", number(&t.run))
            })
            .collect();
        if !runs.is_empty() {
            println!("      {}", screen.dim(&format!("sessions: {}", runs.join(", "))));
        }
        r.why.iter().for_each(|w| println!("      {}", screen.dim(&short(w, 200))));
        if r.refused > 0 {
            println!("      {}", screen.dim(&format!("not allowed: {}", one_line(&r.refused_tools.join(", ")))));
        }
        for (count, what) in [(r.not_run, "not run"), (r.cut_off, "cut off")] {
            if count > 0 {
                println!("      {}", screen.dim(&format!("{count} {what}")));
            }
        }
    }
    match &v.winner {
        Some(profile) => println!("\n  {} {}: {}.", screen.bold("Winner:"), profile, v.because),
        None => println!("\n  {} {}.", screen.bold("No winner:"), v.because),
    }
    if let Some(hint) = review["hint"].as_str() {
        println!("  {}", one_line(hint));
    }
    let sum = match (usd, most) {
        (None, Some(most)) => {
            format!("{} to {}, because calls that were cut off have no bill", money(Some(least)), money(Some(most)))
        }
        _ => money(usd),
    };
    if let Some((what, enough)) = lacks {
        let all = match what {
            "money" => format!("{} is for all of this comparison", money(plan.total.usd)),
            _ => format!("{} are for all of this comparison", tokens(plan.total.tokens.unwrap_or(0))),
        };
        let more = enough.map_or("Start a new comparison for more".into(), |usd| {
            format!(
                "This should be enough: harewire compare {n} --go-on --usd {usd:.2} (what was spent so far is part of it)"
            )
        });
        println!("  {} No {what} for the tries that are missing: {all}. {more}", screen.paint("\x1b[33m", "!"));
    }
    println!("  {}", screen.dim(&format!("Time, tokens and money are per try. In all: {}, {sum}.", tokens(used))));
    println!("  {}", screen.dim(RULE));
    let left = lacks.is_none() && rows.iter().any(|r| r.not_run + r.cut_off + r.not_counted > 0);
    let more = if left { format!("harewire compare {n} --go-on: run what is missing · ") } else { String::new() };
    println!(
        "  {}",
        screen.dim(&format!(
            "{more}harewire apply <session>: bring one result in · harewire compare {n} --forget: remove its copies"
        ))
    );
    Ok(())
}

pub fn list(project: &Project, as_json: bool, screen: &Screen) -> Result<(), String> {
    let mut store = store(project)?;
    let all = comparisons(&mut *store)?;
    if as_json {
        let one = |(i, (started, later)): (usize, &(Event, Vec<Event>))| {
            let end = finished(later);
            json!({"comparison": i + 1, "ts": started.ts, "goal": started.data["goal"], "profiles": started.data["profiles"],
                "state": state(later, &lock_name(&project.file, i as u64 + 1)), "winner": end.map(|e| &e["winner"]),
                "review": end.map(|e| &e["review"])})
        };
        let all: Vec<_> = all.iter().enumerate().map(one).collect();
        println!("{}", serde_json::to_string_pretty(&all).unwrap_or_default());
        return Ok(());
    }
    if all.is_empty() {
        println!(
            "No comparisons in this project yet. Try: harewire compare \"…\" --profiles <name>,<name> --check \"…\""
        );
    }
    let mut parts = 0;
    for (i, (started, later)) in all.iter().enumerate().rev() {
        if started.data["part"].is_object() {
            parts += 1;
            continue;
        }
        let n = i as u64 + 1;
        let end = finished(later);
        let how = match state(later, &lock_name(&project.file, n)) {
            "finished" => match end.and_then(|e| e["winner"].as_str()) {
                Some(profile) => format!("winner {profile}"),
                None => "no winner".into(),
            },
            other => other.into(),
        };
        let profiles: Vec<_> =
            started.data["profiles"].as_array().into_iter().flatten().filter_map(|k| k["name"].as_str()).collect();
        let goal = first_words(&one_line(started.data["goal"].as_str().unwrap_or_default()), 60);
        println!(
            "{n:>3}  {:<11} {how:<20} {goal}  {}",
            crate::history::ago(started.ts),
            screen.dim(&profiles.join(", "))
        );
        if let Some(hint) = end.and_then(|e| e["review"]["hint"].as_str()) {
            println!("     {}", one_line(hint));
        }
    }
    if parts > 0 {
        println!("     and {parts} comparisons that were part of a practice: `harewire practice`");
    }
    Ok(())
}
