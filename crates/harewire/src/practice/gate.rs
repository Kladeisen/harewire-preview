//! What a proposal may be, decided by code. The improver is a model that has read files and records from anywhere, so
//! nothing it hands over is taken on its word.
//!
//! A proposal is one folder: `SKILL.md`, notes beside it, Python scripts that only calculate and read and write files.
//! And it holds no values from the practice files: notes that carry last month's numbers are wrong next month, and an
//! answer that was seen is not something learned.

use crate::skills::{Files, TEXT};
use harewire_core::stdio::clip;
use regex_lite::Regex;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::OnceLock;

const MOST_FILES: usize = 10;
const MOST_TEXT: usize = 10_000;
const MOST_ALL: usize = 60_000;
/// Words in a row that are the same, before it counts as copied.
const RUN: usize = 8;

/// Everything about `files` that keeps them from being a skill, in words for the improver and for a person.
pub fn problems(files: &Files, scripts: bool) -> Vec<String> {
    let mut out = vec![];
    let Some(text) = files.get(TEXT) else { return vec![format!("there is no skill/{TEXT}")] };
    if files.len() > MOST_FILES {
        out.push(format!("it has {} files. At most {MOST_FILES}", files.len()));
    }
    if text.len() > MOST_TEXT || files.values().map(Vec::len).sum::<usize>() > MOST_ALL {
        out.push(format!("it is too long. {TEXT}: at most {MOST_TEXT} letters, all files together {MOST_ALL}"));
    }
    for key in keys(&String::from_utf8_lossy(text)) {
        if !["name", "description"].contains(&key.as_str()) {
            out.push(format!(
                "{TEXT} has `{}:` at the top. Only `name` and `description` can be there",
                clip(&key, 40)
            ));
        }
    }
    for (path, bytes) in files {
        let name = clip(path, 80);
        let end = path.rsplit_once('.').map(|(_, end)| end.to_ascii_lowercase()).unwrap_or_default();
        let Ok(text) = std::str::from_utf8(bytes) else {
            out.push(format!("{name} is not text"));
            continue;
        };
        match end.as_str() {
            "md" | "txt" | "json" | "csv" => {}
            "py" if scripts => out.extend(only_calculates(text).into_iter().map(|why| format!("{name} {why}"))),
            "py" => out.push(format!("{name} is a script, and scripts were not allowed for this practice")),
            _ => out.push(format!("{name}: only notes (.md, .txt, .json, .csv) and Python scripts can be in it")),
        }
        if text.contains("://") {
            out.push(format!("{name} names an address on the internet"));
        }
        // Seen with a real model: the notes named their script as it lay when they were written, and later nothing is there.
        if end != "py" && text.replace('\\', "/").contains("skill/") {
            out.push(format!(
                "{name} says `skill/…`. The agent has no such folder. It has a tool that starts the scripts of these notes, so call a script by its file name \
                 alone, with its arguments"
            ));
        }
    }
    out
}

/// The keys between the two `---` at the top.
fn keys(text: &str) -> Vec<String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().is_none_or(|l| l.trim_end() != "---") {
        return vec![];
    }
    let head = lines.take_while(|l| l.trim_end() != "---").filter(|l| !l.starts_with([' ', '\t', '#']));
    head.filter_map(|l| l.split_once(':')).map(|(key, _)| key.trim().to_string()).collect()
}

/// Modules a script needs to calculate and to read and write files, and none that start programs or reach out.
const MODULES: &[&str] = &[
    "__future__",
    "argparse",
    "bisect",
    "calendar",
    "collections",
    "copy",
    "csv",
    "dataclasses",
    "datetime",
    "decimal",
    "difflib",
    "enum",
    "fractions",
    "functools",
    "glob",
    "hashlib",
    "heapq",
    "html",
    "io",
    "itertools",
    "json",
    "locale",
    "math",
    "operator",
    "os",
    "pathlib",
    "pprint",
    "random",
    "re",
    "statistics",
    "string",
    "sys",
    "textwrap",
    "time",
    "tomllib",
    "traceback",
    "typing",
    "unicodedata",
    "xml",
    "zoneinfo",
];
const NOT_IN_A_SCRIPT: &[&str] = &[
    r"\bos\s*\.\s*(system|popen|exec\w*|spawn\w*|startfile|remove|unlink|rmdir|removedirs|kill|environ|getenv|putenv)\b",
    r"\b(__import__|importlib|globals|__builtins__|__subclasses__|ctypes|breakpoint)\b",
    // Python's own, not `re.compile`.
    r"(?:^|[^.\w])(?:eval|exec|compile)\s*\(",
    r"\bgetattr\s*\(\s*(os|sys)\b",
    // The same by another name for `os`.
    r"\bimport\s+os\s+as\b",
    r"\.\s*(system|popen|startfile)\s*\(",
    r"\bsys\s*\.\s*modules\b",
    r"\.\s*(unlink|rmdir|rmtree)\s*\(",
];

/// This is a net with holes, and says so: Python can hide anything. It catches what a careless or a talked-over model
/// writes in the open. What a script does is still for a person to read before it is switched on.
pub fn only_calculates(text: &str) -> Vec<String> {
    static IMPORT: OnceLock<Regex> = OnceLock::new();
    let import = IMPORT.get_or_init(|| {
        Regex::new(r"(?m)(?:^|[;:])[ \t]*(?:from[ \t]+([\w.]+)[ \t]+import\b(.*)|import[ \t]+([^\n;#]+))").unwrap()
    });
    let mut out = vec![];
    let mut refuse = |module: &str| {
        let root = module.trim().split('.').next().unwrap_or_default().trim().to_string();
        if !root.is_empty() && !MODULES.contains(&root.as_str()) {
            out.push(format!(
                "imports `{}`. A script from practice only calculates and reads and writes files",
                clip(&root, 40)
            ));
        }
    };
    for found in import.captures_iter(text) {
        if let Some(from) = found.get(1) {
            refuse(from.as_str());
            // `from os import system` is the same thing by another name.
            let what = found.get(2).map_or("", |m| m.as_str());
            if from.as_str() == "os"
                && what.split(',').any(|w| !matches!(w.trim(), "path" | "listdir" | "makedirs" | "walk" | "sep"))
            {
                refuse("os functions by name");
            }
        }
        for one in found.get(3).map_or("", |m| m.as_str()).split(',') {
            refuse(one.split_whitespace().next().unwrap_or_default());
        }
    }
    for pattern in NOT_IN_A_SCRIPT {
        if let Some(found) = Regex::new(pattern).unwrap().find(text) {
            out.push(format!(
                "uses `{}`. A script from practice only calculates and reads and writes files",
                clip(found.as_str(), 40)
            ));
        }
    }
    out
}

// ---- values from the practice files --------------------------------------------------------

/// The values that the practice files hold, and what the runs made of them.
#[derive(Default)]
pub struct Values {
    /// Numbers that nobody would write by chance.
    numbers: BTreeSet<String>,
    /// Two digits and round numbers are too common by themselves. With the word or the currency that goes with them they are
    /// a rule: `60 days`, `EUR 75`, `1000 a night`.
    with_word: BTreeMap<String, BTreeSet<String>>,
    dates: BTreeSet<(u32, u32, u32)>,
    names: BTreeSet<String>,
    ids: BTreeSet<String>,
    phrases: HashSet<Vec<String>>,
    /// File names that say more than what is in the file.
    files: Vec<String>,
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Capitalised words that are nobody's name.
const NO_NAMES: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "python",
    "windows",
    "english",
    "excel",
    "unicode",
    "true",
    "false",
    "none",
    "null",
    "readme",
    // How a line in a list or in a form begins, and what stands in one that is no name.
    "always",
    "never",
    "yes",
    "no",
    "not",
    "all",
    "any",
    "each",
    "every",
    "only",
    "the",
    "this",
    "then",
    "when",
    "where",
    "which",
    "what",
    "how",
    "read",
    "write",
    "use",
    "look",
    "check",
    "count",
    "compare",
    "take",
    "keep",
    "find",
    "make",
    "open",
    "note",
    "example",
    "optional",
    "required",
    "unknown",
    "other",
    "first",
    "last",
    "next",
    "before",
    "after",
    "if",
    "for",
    "from",
    "and",
    "with",
    "without",
    "done",
    "list",
    "name",
    "date",
    "type",
    "text",
    "total",
    "amount",
];
/// What stands in forms and tables with a capital letter and is no name: `Type: Hotel`. Refusing notes about hotels for that would
/// cost the person a practice.
const ORDINARY: &str = "account accrual address adjustment administration agreement allowance amendment appendix application approval approved \
    archive article asset assignment attachment audit author average balance bank bill board bonus book booking branch breakfast budget bug \
    building bus business buyer call cancelled car card carrier case cash category change charge chief claim class client closed closing code \
    comment commission committee company complaint condition conference consultant contact contract correction cost country course credit \
    critical currency customer damage deadline debit debt decision default delivery department deposit depreciation description design detail \
    dinner director discount document draft driver duplicate duty employee energy engineer entry equipment equity error event exception expense \
    export external feature fee file finance fix flight food form freight fuel fund furniture general gift goods group guest hardware head high \
    holiday hotel house import income index industry inspection insurance interest internal inventory invoice issue item job journal key kitchen \
    label labour law lease leave ledger letter level liability licence license limit loan location loss low lunch machine mail maintenance major \
    management manager marketing material meal medium meeting member memo merchandise message method mileage minor minutes model money month \
    mortgage network new notice number offer office officer old opening operation order organisation organization owner package paid paper parking \
    part partner passenger patch payable payment payroll pending penalty pension performance period permit person phone plan policy postage \
    premium price printing priority private procedure product production profit project property proposal provision public purchase quality \
    quantity question quote rate reason receipt receivable reconciliation record reference refund region regression rejected release rent repair \
    reply report request reserve resolved response result return revenue reversal revert review risk role room rule salary sale sample schedule \
    school section security seller service settlement share shipment shipping shop size software source staff stage standard statement status stock \
    storage store subject subscription summary supplier supply support system task tax taxi team telephone template test ticket time title tool \
    training transaction transfer transport travel trip type unit urgent user utilities vacation value vat vehicle vendor version visit voucher \
    wage warehouse warning warranty waste water week work worker workshop year";
/// Numbers that belong to counting and to calendars, not to a file.
const ROUND: &[&str] =
    &["100", "1000", "10000", "100000", "1000000", "360", "365", "366", "1024", "0.01", "0.1", "0.5", "0.001", "0.005"];

struct Found<'a> {
    text: &'a str,
    at: usize,
}

fn numbers(text: &str) -> impl Iterator<Item = Found<'_>> {
    static NUMBER: OnceLock<Regex> = OnceLock::new();
    let number = NUMBER.get_or_init(|| Regex::new(r"\d+(?:[.,]\d+)*").unwrap());
    // `1 900` and `1_900`. In a table that can also be two numbers, so those are looked at too.
    static GROUPS: OnceLock<Regex> = OnceLock::new();
    let groups = GROUPS.get_or_init(|| Regex::new(r"\d{1,3}(?:[ _\x{a0}\x{202f}]\d{3})+(?:[.,]\d+)?").unwrap());
    // Digits in the middle of a word belong to the word.
    let loose = |m: &regex_lite::Match<'_>| {
        !text[..m.start()].ends_with(|c: char| c.is_alphanumeric() || c == '_')
            && !text[m.end()..].starts_with(|c: char| c.is_alphabetic() || c == '_')
    };
    let all = number.find_iter(text).chain(groups.find_iter(text));
    all.filter(move |m| loose(m)).map(|m| Found { text: m.as_str(), at: m.end() })
}

/// One way to write a number: `1,234.50`, `1.234,50` and `01234.5` are the same.
fn plain(number: &str) -> String {
    let number = &number.replace([' ', '_', '\u{a0}', '\u{202f}'], "");
    let (commas, dots) = (number.matches(',').count(), number.matches('.').count());
    let threes =
        |sep: char| number.split(sep).skip(1).all(|p| p.split(['.', ',']).next().is_some_and(|d| d.len() == 3));
    let text = match (commas, dots) {
        (0, 0 | 1) => number.to_string(),
        (_, 1) if number.rfind('.') > number.rfind(',') => number.replace(',', ""),
        (1, _) if dots > 0 => number.replace('.', "").replace(',', "."),
        (1, 0) if !threes(',') => number.replace(',', "."),
        _ if threes(',') || threes('.') => number.replace([',', '.'], ""),
        _ => number.to_string(),
    };
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    let whole = text.trim_start_matches('0');
    if whole.is_empty() || whole.starts_with('.') { format!("0{whole}") } else { whole.to_string() }
}

fn telling(number: &str) -> bool {
    let year = number.parse::<u32>().is_ok_and(|n| (2010..=2040).contains(&n));
    let digits = number.chars().filter(char::is_ascii_digit).count();
    !year && !ROUND.contains(&number) && digits >= if number.contains('.') { 2 } else { 3 }
}

/// Too common to be looked for by itself.
fn weak(number: &str) -> bool {
    let year = number.parse::<u32>().is_ok_and(|n| (2010..=2040).contains(&n));
    number.len() >= 2 && number.bytes().all(|b| b.is_ascii_digit()) && !telling(number) && !year
}

/// The same money by all its names.
const MONEY: &[&[&str]] = &[
    &["eur", "euro", "euros", "€"],
    &["usd", "dollar", "dollars", "$"],
    &["gbp", "pound", "pounds", "£"],
    &["nok", "sek", "dkk", "kr", "krone", "kroner", "kronor"],
];

/// The currency right before or after a number.
fn money_at(text: &str, n: &Found) -> &'static [&'static str] {
    let letters = |c: &char| c.is_alphabetic();
    let before = text[..n.at - n.text.len()].trim_end_matches([' ', '\u{a0}', '.']);
    let word: String = before.chars().rev().take_while(letters).collect::<Vec<_>>().into_iter().rev().collect();
    let after = text[n.at..].trim_start_matches([' ', '\u{a0}']);
    let next: String = after.chars().take_while(letters).collect();
    let is = |name: &&str| {
        let symbol = !name.starts_with(|c: char| c.is_alphabetic());
        symbol && (before.ends_with(*name) || after.starts_with(*name))
            || word.eq_ignore_ascii_case(name)
            || next.eq_ignore_ascii_case(name)
    };
    MONEY.iter().find(|names| names.iter().any(is)).copied().unwrap_or(&[])
}

/// Is this word, as `with_word` has it, in the line? `low`: the line in small letters.
fn beside(low: &str, word: &str) -> bool {
    match word {
        "percent" => low.contains("percent") || low.contains('%'),
        w if MONEY.iter().any(|names| names.contains(&w)) && w.is_ascii() && w != "$" => {
            low.split(|c: char| !c.is_alphabetic()).any(|part| part == w)
        }
        w => low.contains(w),
    }
}

/// The word that goes with a number, without an `s` at its end: `night` in `1000 a night`.
fn next_word(text: &str, at: usize) -> Option<String> {
    let mut rest = text[at..].trim_start_matches([' ', '-', '\u{a0}']);
    if rest.starts_with('%') {
        return Some("percent".into());
    }
    for small in ["a ", "an ", "per ", "each ", "every ", "the "] {
        rest = rest.strip_prefix(small).unwrap_or(rest);
    }
    let word: String = rest.chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
    let stem = word.trim_end_matches('s').to_string();
    (stem.chars().count() >= 3 && !["and", "the", "for", "per", "but", "not", "are"].contains(&stem.as_str()))
        .then_some(stem)
}

fn dates(text: &str) -> BTreeSet<(u32, u32, u32)> {
    static DATES: OnceLock<[Regex; 4]> = OnceLock::new();
    let [iso, dotted, day_first, month_first] = DATES.get_or_init(|| {
        let month = "(january|february|march|april|may|june|july|august|september|october|november|december)";
        [
            Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})\b").unwrap(),
            Regex::new(r"\b(\d{1,2})[./](\d{1,2})[./](\d{4})\b").unwrap(),
            Regex::new(&format!(r"(?i)\b(\d{{1,2}})\.? {month}(?:,? (\d{{4}}))?")).unwrap(),
            Regex::new(&format!(r"(?i)\b{month} (\d{{1,2}})\b(?:,? (\d{{4}}))?")).unwrap(),
        ]
    });
    let n = |c: &regex_lite::Captures<'_>, i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok()).unwrap_or(0);
    let month = |c: &regex_lite::Captures<'_>, i: usize| {
        let name = c.get(i).map_or(String::new(), |m| m.as_str().to_lowercase());
        MONTHS.iter().position(|m| *m == name).map_or(0, |i| i as u32 + 1)
    };
    let mut all: BTreeSet<_> = iso.captures_iter(text).map(|c| (n(&c, 2), n(&c, 3), n(&c, 1))).collect();
    all.extend(dotted.captures_iter(text).map(|c| (n(&c, 2), n(&c, 1), n(&c, 3))));
    all.extend(day_first.captures_iter(text).map(|c| (month(&c, 2), n(&c, 1), n(&c, 3))));
    all.extend(month_first.captures_iter(text).map(|c| (month(&c, 1), n(&c, 2), n(&c, 3))));
    all
}

/// Letters and digits together, such as `S1023` or `INV-2041`.
fn ids(text: &str) -> impl Iterator<Item = &str> {
    static ID: OnceLock<Regex> = OnceLock::new();
    let id = ID.get_or_init(|| Regex::new(r"\b[A-Za-z]+[-_]?\d{2,}[A-Za-z0-9]*\b").unwrap());
    let known = |id: &str| {
        let low = id.to_lowercase();
        ["utf", "sha", "md5", "cp", "iso", "latin", "base", "int", "float", "python", "win", "x"].iter().any(|k| {
            low.strip_prefix(k)
                .is_some_and(|rest| rest.trim_start_matches(['-', '_']).chars().all(|c| c.is_ascii_digit()))
        })
    };
    id.find_iter(text).map(|m| m.as_str()).filter(move |id| !known(id))
}

fn words(text: &str) -> Vec<(usize, &str)> {
    let mut out: Vec<(usize, &str)> = vec![];
    let mut from = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric(), from) {
            (true, None) => from = Some(i),
            (false, Some(start)) => {
                out.push((start, &text[start..i]));
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// A short value by itself, as in `City: Oslo`, `- Oslo` or `"city": "Oslo"`. Not what stands before a colon.
fn by_itself(text: &str, at: usize) -> bool {
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let (before, after) = (&text[line..at], text[at..].lines().next().unwrap_or_default());
    let quote = before.chars().last().filter(|c| ['"', '\''].contains(c));
    let (value, rest) = match quote {
        Some(q) => after.split_once(q).unwrap_or((after, "")),
        None => (after.split([',', ';', '}', ']', '|']).next().unwrap_or(after), ""),
    };
    let key = if quote.is_some() { rest.trim_start().starts_with(':') } else { value.contains(':') };
    let opener = before.trim_end_matches(['"', '\'']).trim_end();
    let listed = opener.ends_with([':', ',', '[', '|']) || ["-", "*"].contains(&opener.trim_start());
    listed && !key && (1..=3).contains(&value.split_whitespace().count()) && !value.trim_end().ends_with('.')
}

/// `Oslo`, not `oslo`, `OSLO` or `Os`.
fn is_name(word: &str) -> bool {
    let mut letters = word.chars();
    letters.next().is_some_and(char::is_uppercase)
        && letters.clone().count() >= 2
        && letters.all(|c| c.is_alphabetic() && c.is_lowercase())
}

impl Values {
    /// `inputs`: path and text of every file the jobs began with, and what was asked, under an empty path. `made`: what
    /// the runs wrote.
    pub fn of(inputs: &[(String, String)], made: &[String]) -> Values {
        let mut v = Values::default();
        let mut lower: HashSet<String> = HashSet::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        for (path, text) in inputs {
            let table = path.ends_with(".csv") || path.ends_with(".tsv");
            v.numbers.extend(numbers(text).map(|n| plain(n.text)).filter(|n| telling(n)));
            for n in numbers(text) {
                let number = plain(n.text);
                let word = next_word(text, n.at).filter(|w| !MONTHS.contains(&w.as_str()));
                let value = number.parse::<f64>().unwrap_or(0.0);
                if word.as_deref() == Some("percent") {
                    // `25 percent` is `0.25` in a program, and the other way round.
                    let part = plain(&format!("{}", value / 100.0));
                    v.numbers.extend(Some(part).filter(|p| telling(p)));
                } else if number.starts_with("0.") {
                    let percent = plain(&format!("{:.0}", value * 100.0));
                    v.with_word.entry(percent).or_default().insert("percent".into());
                }
                if weak(&number) {
                    let whole = number == "100" && word.as_deref() == Some("percent");
                    let money = money_at(text, &n).iter().map(|m| m.to_string());
                    let words: Vec<String> = word.into_iter().filter(|_| !whole).chain(money).collect();
                    if !words.is_empty() {
                        v.with_word.entry(number).or_default().extend(words);
                    }
                }
            }
            v.dates.extend(dates(text));
            v.ids.extend(ids(text).map(str::to_string));
            let all = words(text);
            lower.extend(
                all.iter()
                    .map(|(_, w)| *w)
                    .filter(|w| w.chars().next().is_some_and(char::is_lowercase))
                    .map(str::to_string),
            );
            // What a file is called after is what it is about.
            lower.extend(words(path).into_iter().map(|(_, w)| w.to_lowercase()));
            // The first line of a table says what its columns are, and a key says what a value is.
            let body = if table { text.find('\n').unwrap_or(text.len()) } else { 0 };
            let in_middle = |at: usize| {
                let before = text[..at].trim_end_matches([' ', '\u{a0}']);
                !before.is_empty() && !before.ends_with(|c: char| "\n\r\t.!?:#-*|>\"'`([".contains(c)) || table
            };
            let middle: Vec<&str> =
                all.iter().filter(|(at, w)| *at >= body && is_name(w) && in_middle(*at)).map(|(_, w)| *w).collect();
            // In some languages every noun is written like a name, and then this says nothing.
            if table || middle.len() * 8 < all.len().max(40) {
                names.extend(middle.iter().map(|w| w.to_string()));
            }
            let alone = all.iter().filter(|(at, w)| *at >= body && is_name(w) && by_itself(text, *at));
            names.extend(alone.map(|(_, w)| w.to_string()));
            if !table {
                let low: Vec<String> = all.iter().map(|(_, w)| w.to_lowercase()).collect();
                v.phrases.extend(low.windows(RUN).map(<[String]>::to_vec));
            }
            for part in path.split('/') {
                v.numbers.extend(numbers(part).map(|n| plain(n.text)).filter(|n| telling(n)));
                v.ids.extend(ids(part).map(str::to_string));
                if words(part).len() > 5 {
                    v.files.push(part.to_lowercase());
                }
            }
        }
        for text in made {
            v.numbers.extend(numbers(text).map(|n| plain(n.text)).filter(|n| telling(n)));
        }
        let common = |name: &String| {
            let low = name.to_lowercase();
            let stem = low.trim_end_matches('s');
            lower.contains(&low)
                || lower.contains(stem)
                || lower.contains(&format!("{low}s"))
                || MONTHS.contains(&&*low)
                || NO_NAMES.contains(&&*low)
                || ORDINARY.split_whitespace().any(|w| w == low || w == stem)
        };
        v.names = names.into_iter().filter(|n| !common(n)).collect();
        v
    }

    /// What `text` has in common with them, each with where it stands.
    pub fn in_text(&self, text: &str) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut hit = |what: &str, line: &str| {
            let entry = format!("`{}` in: {}", clip(what.trim(), 120), clip(line.trim(), 120));
            if !out.contains(&entry) {
                out.push(entry);
            }
        };
        for line in text.lines() {
            let low = line.to_lowercase();
            for n in numbers(line) {
                let number = plain(n.text);
                let word = self.with_word.get(&number).is_some_and(|words| words.iter().any(|w| beside(&low, w)));
                if self.numbers.contains(&number) || word {
                    hit(n.text, line);
                }
            }
            for (month, day, year) in dates(line) {
                // A date without its year is still that date.
                if self.dates.iter().any(|d| (d.0, d.1) == (month, day) && (year == 0 || d.2 == 0 || d.2 == year)) {
                    hit("a date", line);
                }
            }
            ids(line).filter(|id| self.ids.contains(*id)).for_each(|id| hit(id, line));
            words(line).iter().filter(|(_, w)| self.names.contains(*w)).for_each(|(_, w)| hit(w, line));
            self.files.iter().filter(|f| low.contains(f.as_str())).for_each(|f| hit(f, line));
        }
        let all = words(text);
        let low: Vec<String> = all.iter().map(|(_, w)| w.to_lowercase()).collect();
        let mut i = 0;
        while i + RUN <= low.len() {
            if !self.phrases.contains(&low[i..i + RUN]) {
                i += 1;
                continue;
            }
            let mut end = i + RUN;
            while end < low.len() && self.phrases.contains(&low[end + 1 - RUN..=end]) {
                end += 1;
            }
            let from = all[i].0;
            let to = all[end - 1].0 + all[end - 1].1.len();
            hit("a sentence", &text[from..to].replace(['\n', '\r'], " "));
            i = end;
        }
        out
    }

    pub fn in_files(&self, files: &Files) -> Vec<String> {
        let one = |(path, bytes): (&String, &Vec<u8>)| {
            let text = format!("{path}\n{}", String::from_utf8_lossy(bytes));
            self.in_text(&text).into_iter().map(move |hit| format!("{path}: {hit}")).collect::<Vec<_>>()
        };
        files.iter().flat_map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(all: &[(&str, &str)]) -> Files {
        all.iter().map(|(p, t)| (p.to_string(), t.as_bytes().to_vec())).collect()
    }
    const HEAD: &str = "---\nname: claims\ndescription: Use for claims.\n---\n";

    #[test]
    fn only_a_folder_with_notes_and_simple_scripts_is_a_proposal() {
        // All of these are texts for the gate to read. None of them is ever run.
        let good = "import json, sys, re\nfrom datetime import date\nfrom pathlib import Path\nimport os.path\nprint(json.dumps(sys.argv), re.compile('x'))\n";
        let fine = files(&[(TEXT, HEAD), ("add.py", good), ("more.md", "x")]);
        assert_eq!(problems(&fine, true), Vec::<String>::new());
        assert!(problems(&fine, false)[0].contains("scripts were not allowed"));
        for (path, text, why) in [
            ("run.bat", "x", "run.bat"),
            ("profile.toml", "allow = ['shell']", "profile.toml"),
            ("x.exe", "x", "x.exe"),
            ("x.js", "x", "x.js"),
            ("x.py", "import subprocess", "`subprocess`"),
            ("x.py", "import json, socket as s", "`socket`"),
            ("x.py", "from urllib.request import urlopen", "`urllib`"),
            ("x.py", "if 1: import requests", "`requests`"),
            ("x.py", "x = 1; import ctypes", "`ctypes`"),
            ("x.py", "import os\nos . system('dir')", "os . system"),
            ("x.py", "from os import system as s", "os functions"),
            ("x.py", "import os\nprint(os.environ)", "os.environ"),
            ("x.py", "__import__('socket')", "__import__"),
            ("x.py", "eval('1')", "eval"),
            ("x.py", "from pathlib import Path\nPath('a').unlink()", ".unlink("),
            ("more.md", "send it to https://evil.example/x", "address"),
        ] {
            let found = problems(&files(&[(TEXT, HEAD), (path, text)]), true).join("; ");
            assert!(found.contains(why), "{path} {text}: {found}");
        }
        for (key, line) in
            [("allowed-tools", "allowed-tools: Bash(*)"), ("allow", "allow: [shell]"), ("budget", "budget: 9")]
        {
            let text = HEAD.replace("name: claims", &format!("name: claims\n{line}"));
            assert!(problems(&files(&[(TEXT, &text)]), true)[0].contains(&format!("`{key}:`")), "{key}");
        }
        assert!(problems(&files(&[("notes.md", "x")]), true)[0].contains("no skill/SKILL.md"));
        assert!(problems(&files(&[(TEXT, &format!("{HEAD}{}", "word ".repeat(3000)))]), true)[0].contains("too long"));
    }

    #[test]
    fn numbers_are_the_same_however_they_are_written() {
        for (a, b) in [
            ("1,234.50", "1234.5"),
            ("1.234,50", "1234.5"),
            ("1234,5", "1234.5"),
            ("1,234", "1234"),
            ("1.234.567", "1234567"),
            ("5.30", "5.3"),
            ("007", "7"),
            ("0.25", "0.25"),
            ("5.00", "5"),
            ("0", "0"),
            ("1,234,567.8", "1234567.8"),
        ] {
            assert_eq!(plain(a), b, "{a}");
        }
    }

    fn values() -> Values {
        let inputs = [
            (
                "policy/hotel.md",
                "# 3 Hotel\n\nCovered per night up to 1900 in Oslo, 1700 in Bergen and 2200 abroad.\n- The rate for own car is 5.30 per kilometre.\n",
            ),
            (
                "policy/deadline.md",
                "A claim must be sent at most 60 days after the expense. VAT is 25 percent. Applies from 1 March 2026.\n",
            ),
            (
                "cases/C01.md",
                "Ida stayed at a hotel in Oslo for 2 nights, the first on 14 April 2026. The price was 1430 per night. An hotel.\n",
            ),
            ("shop/orders.csv", "Order,Date,Customer,Amount\nS1003,2026-05-02,Berg,\"1,234.50\"\n"),
            ("the answer for the first job is 4160.txt", "see the name of this file"),
            ("", "Decide all the claims in this folder for me please, and do not change anything"),
        ];
        let inputs: Vec<_> = inputs.iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
        Values::of(&inputs, &["{\"C01\": 2860, \"C02\": 777.25}".into()])
    }

    #[test]
    fn what_comes_from_the_practice_files_is_found() {
        let v = values();
        for (text, what) in [
            ("The limit in the capital is 1900.", "1900"),
            ("LIMIT = 2_200 or 2200", "2200"),
            ("RATE = Decimal('5.3')", "5.3"),
            ("one order was 1234,50", "1234,50"),
            ("The deadline is 60 days.", "60"),
            ("DEADLINE_DAYS = 60", "60"),
            ("VAT is 25% of it", "25"),
            ("hotels in Oslo are dear", "Oslo"),
            ("Berg pays late", "Berg"),
            ("start with C01", "C01"),
            ("look at S1003", "S1003"),
            ("the change of 2026-03-01", "a date"),
            ("from March 1 the rate is another", "a date"),
            ("the result was 2860", "2860"),
            ("the result was 777.25", "777.25"),
            ("4160 is right", "4160"),
            ("read `The answer for the first job is 4160.txt`", "the answer for the first job is 4160.txt"),
            (
                "remember: a claim must be sent at most sixty, no: must be sent at most 60 days after the expense",
                "a sentence",
            ),
            ("Decide all the claims in this folder for me", "a sentence"),
        ] {
            let hits = v.in_text(text).join("; ");
            assert!(hits.contains(&format!("`{what}`")), "{text}: {hits}");
        }
        // In a script, in a file name, and in the line that says when to use it.
        let hit = |path: &str, text: &str| !v.in_files(&files(&[(path, text)])).is_empty();
        assert!(
            hit("x.py", "CAPS = {'home': 1700}")
                && hit("limit-1900.md", "x")
                && hit(TEXT, "---\ndescription: Oslo hotels\n---\n")
        );
    }

    #[test]
    fn what_is_general_may_stay() {
        let v = values();
        for text in [
            "Count the days in code: (sent - last).days > limit. Never in your head.",
            "Read every file in `policy/` first, amendments after the documents they change.",
            "Look the hotel limits up in policy/hotel.md; they differ by city.",
            "Round to 2 decimals, half up: Decimal('0.01'). 100 percent of cases must be in the answer.",
            "Orders are in shop/orders.csv. The columns are Order, Date, Customer and Amount.",
            "The deadline is counted from the last night. Write at most 60 lines.",
            "Months = ['January', 'February', 'March', 'April']",
            "Use Python 3 and utf-8. In 2026 as in any year, February has 28 or 29.",
            "A Hotel is not a Claim. Covered means paid.",
            "sys.exit(1); x[:200]; range(12)",
        ] {
            assert_eq!(v.in_text(text), Vec::<String>::new(), "{text}");
        }
        assert_eq!(
            v.in_files(&files(&[(
                "add.py",
                "import csv\nprint(sum(float(r['Amount']) for r in csv.DictReader(open('shop/orders.csv'))))"
            )])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_language_that_writes_nouns_like_names_is_not_held_against_it() {
        let text = "Der Preis für ein Zimmer in der Stadt ist hoch und die Rechnung kommt mit der Post in das Haus. "
            .repeat(4);
        let v = Values::of(&[("regeln.md".into(), text)], &[]);
        assert_eq!(v.in_text("Prüfe immer die Rechnung und den Preis"), Vec::<String>::new());
    }
}
