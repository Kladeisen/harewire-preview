//! Events as readable lines. `run` prints them live and `trace` prints them later, the same way.

use crate::screen::fenced;
use crate::term::one_line;
use harewire_core::{
    contract::Event,
    stdio::{LAST_WORDS, clip},
};
use serde_json::Value;

/// One terminal-safe line: control characters are escaped, long text is cut.
fn flat(text: &str, max: usize) -> String {
    one_line(&clip(text.trim_end(), max)).replace('\t', "\\t")
}

fn s2<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

pub(crate) fn partial_reason(reason: &str) -> &'static str {
    match reason {
        "length" => "output limit",
        "empty" => "empty answer",
        _ => "interrupted",
    }
}

/// `None` for events that only matter to a resume.
pub fn line(e: &Event, start: u64) -> Option<String> {
    let d = &e.data;
    let s = |k: &str| d[k].as_str().unwrap_or_default();
    // The last words of a program that fell over say why, somewhere, and can be seen nowhere else. So they are shown whole.
    let cut = |k: &str, max| flat(s(k), if s(k).contains(LAST_WORDS) { usize::MAX } else { max });
    let list = |v: &Value| {
        let all = v.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
        flat(&all, 2000)
    };
    let what = match e.kind.as_str() {
        "loop.saved" => return None,
        "run.created" => {
            let t = &d["task"];
            let mut text = format!(
                "{}  {}\n{:24}grants: [{}]  budget: {} steps, {} s\n{:24}workspace: {}",
                s("run"),
                flat(t["goal"].as_str().unwrap_or_default(), 300),
                "",
                list(&t["grants"]),
                t["max_steps"],
                t["max_seconds"],
                "",
                flat(t["workspace"].as_str().unwrap_or_default(), 300)
            );
            let mut more = |line: String| text += &format!("\n{:24}{line}", "");
            if let Some((run, step)) = crate::fork::comes_from(d) {
                more(format!("goes on from session {}, before its step {step}", flat(&run, 100)));
            }
            if d["copy"].is_object() {
                more(format!("works in a copy of {}", flat(s2(&d["copy"], "of"), 300)));
            }
            if d["comparison"].is_object() {
                more(format!(
                    "try {} of the profile {} in comparison {}",
                    d["comparison"]["try"],
                    flat(s2(&d["comparison"], "profile"), 100),
                    d["comparison"]["comparison"]
                ));
            }
            if d["applied"].is_object() {
                more(format!("the files come from session {}", flat(s2(&d["applied"], "run"), 100)));
            }
            text
        }
        "history" => format!("{} events of the session it goes on from", d["events"].as_array().map_or(0, Vec::len)),
        "run.started" => {
            let profile = if d["profile"].is_string() {
                format!("profile {} ({})  ", flat(s("profile"), 100), flat(s("digest"), 20))
            } else {
                String::new()
            };
            let fence = if d["fence"] == true { "  commands and checks run in the fence" } else { "" };
            format!("attempt {}  {profile}{}{fence}", d["attempt"], list(&d["plugins"]))
        }
        "told" => {
            let tools = d["tools"].as_array().into_iter().flatten().map(|t| t["id"].clone()).collect::<Value>();
            format!("the instructions and these tools ({}): {}", flat(s("digest"), 20), list(&tools))
        }
        "step" => format!("{}", d["n"]),
        "question" if d["call"].is_string() => {
            format!("{} {}?", flat(s("tool"), 200), flat(&d["args"].to_string(), 300))
        }
        "question" => format!("use the tools of {} as they are now?", flat(s("plugin"), 200)),
        "said" => {
            let used = &d["used"];
            let mut out = flat(s("text"), 600);
            if d["incomplete"].is_string() {
                let why = partial_reason(s("incomplete"));
                out = format!("[partial: {why}] {out}");
            }
            if used.is_object() {
                let usd = used["usd"].as_f64().map_or("price unknown".into(), |usd| format!("${usd:.6}"));
                let about = if used["estimated"] == true { "about " } else { "" };
                out += &format!(
                    "  [{} {about}{} in ({} cached), {} out, {usd}]",
                    s2(used, "model"),
                    used["input"],
                    used["cached"],
                    used["output"]
                );
            }
            out
        }
        "message" => format!("from {}: {}", s("from"), flat(s("text"), 600)),
        "approval" => {
            let covers = if d["covers"].is_string() { format!(" ({})", flat(s("covers"), 200)) } else { String::new() };
            let instead =
                if d["instead"].is_string() { format!(": {}", flat(s("instead"), 300)) } else { String::new() };
            format!(
                "{} -> {}{covers}{instead}",
                flat(&format!("{} {}", flat(s("tool"), 200), d["args"]), 300),
                if s("answer") == "run" { "session" } else { s("answer") }
            )
        }
        "files.changed" => {
            let change = |c: &Value| {
                let sign = if c["before"].is_null() {
                    "+"
                } else if c["after"].is_null() {
                    "-"
                } else {
                    "~"
                };
                format!("{sign}{}", flat(c["path"].as_str().unwrap_or_default(), 200))
            };
            let files: Vec<_> = d["changes"].as_array().into_iter().flatten().take(20).map(change).collect();
            let unsure = if d["unsure"] == true { " (after a crash, so maybe by somebody else)" } else { "" };
            format!("{}{unsure}  {}", files.join(" "), list(&d["skipped"]))
        }
        "check.started" => format!("{} (try {})", flat(s("name"), 300), d["try"]),
        "check.unknown" => format!("{} had no known result, retrying", flat(s("name"), 300)),
        "check.finished" => {
            let how = if d["unavailable"] == true {
                "unavailable"
            } else if d["passed"] == true {
                "passed"
            } else {
                "FAILED"
            };
            format!("{} {how} in {} ms: {}", flat(s("name"), 300), d["ms"], flat(s("output"), 300))
        }
        "tool.intent" => {
            let place = match fenced(d["needs"].as_str()) {
                "" => String::new(),
                place => format!("[{place}] "),
            };
            format!("{} {place}{}", flat(s("tool"), 200), flat(&d["args"].to_string(), 300))
        }
        "tool.outcome" => {
            let how = if d["killed"] == true {
                "KILLED, outcome unknown"
            } else if d["is_error"] == true {
                "ERROR"
            } else {
                "ok"
            };
            format!("{} {how} in {} ms: {}", flat(s("tool"), 200), d["ms"], cut("output", 300))
        }
        "tool.denied" => format!(
            "{} {}  -> {} (by {})",
            flat(s("tool"), 200),
            flat(&d["args"].to_string(), 300),
            cut("output", 300),
            s("by")
        ),
        "tool.unknown" if d["killed"] == true => {
            format!("{} {}", flat(s("tool"), 200), flat(s("output"), s("output").len()))
        }
        "tool.unknown" | "tool.repeat" => format!("{} {}", flat(s("tool"), 200), cut("output", 300)),
        "tool.changed" if d["why"].is_string() => {
            format!("the tools of {} cannot be used: {}", flat(s("plugin"), 200), cut("why", 300))
        }
        "run.finished" => {
            let checked = match d["checked"].as_str() {
                Some("passed") => ", checks passed",
                Some("failed") => ", checks failed",
                Some(_) => ", not checked",
                None => "",
            };
            let (how, steps) = (s("status").to_uppercase(), &d["steps"]);
            let warning =
                d["overrun"].as_str().map(|w| format!(", over budget ({})", flat(w, 160))).unwrap_or_default();
            format!("{how} after {steps} steps, {} s{checked}{warning}: {}", d["seconds"], cut("text", 1000))
        }
        // Whatever a loop notes: its text first, then the rest as it is.
        _ => {
            let mut rest = d.clone();
            let text = rest.as_object_mut().and_then(|o| o.remove("text"));
            let mut out = text.as_ref().and_then(Value::as_str).map(|t| flat(t, 600)).unwrap_or_default();
            if rest.as_object().is_some_and(|o| !o.is_empty()) {
                out += &format!("  {}", flat(&rest.to_string(), 300));
            }
            out
        }
    };
    Some(format!("{:>4} {:>7.2}s  {:<13} {what}", e.seq, e.ts.saturating_sub(start) as f64 / 1000.0, e.kind))
}
