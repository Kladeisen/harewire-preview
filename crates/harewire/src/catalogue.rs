//! Which models there are at the providers of a config, and how hard each of them can be told to think.
//!
//! The facts are from https://models.dev, a list that many people keep. `refresh` fetches it, and nothing else here uses the
//! network. It is a stranger's file, so it may only say what a model is called, which levels it has, how much it takes and what
//! it costs. Where a request goes, with which key and which headers, is for the config to say, and what the config says about
//! its own models goes first.

use crate::http::{self, Piece, Url};
use crate::keys;
use crate::model::{Model, Price};
use crate::project::{FILE, Project, day_here};
use crate::screen::Screen;
use crate::term::{one_line, safe};
use crate::trust;
use harewire_core::run::{new_id, now_ms};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

const SOURCE: &str = "https://models.dev/api.json";
/// The copy on this PC, in Harewire's own folder.
const KEPT: &str = "models.json";
/// The one that came with the program, for before the first download. `scripts/models_list.py` makes it.
const SHIPPED: &str = include_str!("models.json");

const DAY: u64 = 86_400_000;
/// For the whole download, and for waiting without a single byte.
const LONGEST: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(20);
/// The real list has 7 MB, 300 providers, at most 600 models at one of them, and 11,000 in all.
const MOST_BYTES: usize = 32 << 20;
const MOST_AT_ONE: usize = 3000;
const MOST_IN_ALL: usize = 50_000;
/// Numbers outside of these count as not known. US dollars are for a million tokens.
const TOKENS: std::ops::RangeInclusive<u64> = 500..=100_000_000;
const USD: std::ops::RangeInclusive<f64> = 0.0..=10_000.0;

/// How hard a model can be told to think, from weak to strong, in the words that are sent.
pub const LEVELS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
/// What is sent for it.
const EFFORT: &str = "reasoning_effort";
/// Fields of `extra` that are about thinking. Another model may not know them, or mean something else by them.
const THINKING: [&str; 4] = [EFFORT, "reasoning", "thinking", "enable_thinking"];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Offer {
    /// What `choose` takes: `go`, or `go/glm-5.4`.
    pub name: String,
    pub title: String,
    /// Whose it is, in words.
    pub at: String,
    /// What the provider calls it.
    pub model: String,
    /// From weak to strong. Empty if it has none or nobody knows.
    pub levels: Vec<String>,
    /// What the config sets, or "".
    pub effort: String,
    pub price: Option<OfferPrice>,
    /// Tokens that a conversation may take.
    pub room: u64,
    /// Its key is on this PC, or it needs none.
    pub ready: bool,
    /// The name of the key that is missing.
    pub key: Option<String>,
    pub local: bool,
}

/// US dollars per million tokens.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OfferPrice {
    pub input: f64,
    pub output: f64,
}

#[derive(Clone, Debug)]
pub struct Offers {
    pub models: Vec<Offer>,
    /// Why the list is short or old, or "".
    pub note: String,
}

// ---- the list ------------------------------------------------------------------------------

/// What one model costs if the conversation has more than `over` tokens.
#[derive(Clone, Debug, PartialEq)]
struct Cost {
    over: u64,
    input: f64,
    cached: Option<f64>,
    output: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct Known {
    title: String,
    levels: Vec<String>,
    context: Option<u64>,
    output: Option<u64>,
    /// Empty if it is not known.
    costs: Vec<Cost>,
    /// The provider is about to take it away. Not offered, but a config can still name it.
    old: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Provider {
    title: String,
    api: String,
    models: BTreeMap<String, Known>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Book {
    /// When it was fetched.
    at: u64,
    /// The server's own mark for this version, so that it need not send the same again.
    etag: Option<String>,
    providers: BTreeMap<String, Provider>,
    /// Nothing was fetched on this PC yet.
    shipped: bool,
}

/// An id goes into requests, logs and the terminal.
fn sane(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._/:@~+".contains(c);
    !id.is_empty() && id.len() <= 120 && id.chars().all(plain)
}

fn title(v: &Value, id: &str) -> String {
    let start: String = v.as_str().unwrap_or_default().chars().take(80).collect();
    let line: String = one_line(&start).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    if line.is_empty() { id.to_string() } else { line }
}

/// The words that are levels, in our order.
fn in_order(words: &[&str]) -> Vec<String> {
    LEVELS.iter().filter(|l| words.contains(l)).map(|l| l.to_string()).collect()
}

impl Known {
    fn read(id: &str, v: &Value) -> Option<Known> {
        // Without tools it can do nothing here.
        if !sane(id) || v["tool_call"] != true {
            return None;
        }
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        // The other kinds, a switch or a number of tokens, are sent differently to every provider.
        let options = list(&v["reasoning_options"]).into_iter().filter(|o| o["type"] == "effort");
        let words: Vec<Value> = options.flat_map(|o| list(&o["values"])).collect();
        let tokens = |v: &Value| v.as_u64().filter(|n| TOKENS.contains(n));
        Some(Known {
            title: title(&v["name"], id),
            levels: in_order(&words.iter().filter_map(Value::as_str).collect::<Vec<_>>()),
            context: tokens(&v["limit"]["context"]),
            output: tokens(&v["limit"]["output"]),
            costs: Known::costs(&v["cost"]).unwrap_or_default(),
            old: v["status"] == "deprecated",
        })
    }

    /// Some models cost more when the conversation gets long. If a part of that cannot be read, none of it counts: a budget
    /// that goes by half of the prices would let too much through.
    fn costs(v: &Value) -> Option<Vec<Cost>> {
        let usd = |v: &Value| v.as_f64().filter(|n| USD.contains(n)).map(f64::abs);
        let one = |v: &Value, over: u64| {
            let cached = match &v["cache_read"] {
                Value::Null => None,
                price => Some(usd(price)?),
            };
            Some(Cost { over, input: usd(&v["input"])?, cached, output: usd(&v["output"])? })
        };
        if !v["tiers"].is_null() && !v["tiers"].is_array() {
            return None;
        }
        let tiers = v["tiers"].as_array().into_iter().flatten().map(|t| {
            // Another kind of tier than the length: it can come at any time.
            let size = t["tier"]["size"].as_u64().filter(|_| t["tier"]["type"] == "context");
            one(t, size.unwrap_or(0))
        });
        [one(v, 0)].into_iter().chain(tiers).collect()
    }

    /// The dearest that a conversation of up to `room` tokens can get, so that the budget holds.
    fn price(&self, room: u64) -> Option<Price> {
        let reached = self.costs.iter().filter(|c| c.over < room).cloned();
        let dearest = reached.reduce(|a, b| {
            let input = a.input.max(b.input);
            // A missing cache rate means fresh input in that tier. Another tier may charge more.
            let cached = a.cached.unwrap_or(a.input).max(b.cached.unwrap_or(b.input));
            let cached = (cached != input || a.cached.is_some() && b.cached.is_some()).then_some(cached);
            Cost { over: 0, input, cached, output: a.output.max(b.output) }
        })?;
        Some(Price { input: dearest.input, cached: dearest.cached, output: dearest.output, peak: None })
    }

    /// The model `id` with everything that `base`, a section of the config at the same provider, says about where and how.
    fn model(&self, id: &str, section: &str, base: &Model) -> Model {
        // The section's own numbers are a wish to stay quick and cheap, so they hold for its other models, too.
        let context = self.context.map_or(base.context, |most| most.min(base.context));
        let max_output = match (base.max_output, self.output) {
            (Some(own), Some(most)) => Some(own.min(most)),
            // It gets the usual 32,000, if it can.
            (None, Some(most)) if most < 32_000 => Some(most),
            (own, _) => own,
        };
        // A section's limit may fill a smaller model's entire window. Leave half for input, as loop.native does.
        let max_output = match max_output {
            limit if limit.unwrap_or(32_000) >= context && context > 1 => Some(context / 2),
            limit => limit,
        };
        let mut extra = base.extra.clone();
        extra.retain(|field, _| !THINKING.contains(&field.as_str()));
        Model {
            model: id.into(),
            of: Some(section.into()),
            levels: Some(self.levels.clone()),
            price: self.price(context),
            context,
            max_output,
            extra,
            ..base.clone()
        }
    }

    /// In the form of models.dev, so that one reader does for all.
    fn json(&self) -> Value {
        let cost = |c: &Cost| json!({"input": c.input, "output": c.output, "cache_read": c.cached});
        let mut v =
            json!({"name": self.title, "tool_call": true, "limit": {"context": self.context, "output": self.output}});
        if self.old {
            v["status"] = "deprecated".into();
        }
        if !self.levels.is_empty() {
            v["reasoning_options"] = json!([{"type": "effort", "values": self.levels}]);
        }
        if let Some((first, tiers)) = self.costs.split_first() {
            v["cost"] = cost(first);
            let tier = |c: &Cost| {
                let mut tier = cost(c);
                tier["tier"] = json!({"type": "context", "size": c.over});
                tier
            };
            if !tiers.is_empty() {
                v["cost"]["tiers"] = tiers.iter().map(tier).collect();
            }
        }
        v
    }
}

/// Two addresses are one place if only a slash at the end or capitals in the host tell them apart.
fn place(url: &str) -> Option<(bool, String, u16, String)> {
    let u = Url::parse(url).ok()?;
    Some((u.https, u.host.to_ascii_lowercase(), u.port, u.path.trim_end_matches('/').to_string()))
}

fn providers(v: &Value) -> BTreeMap<String, Provider> {
    let mut all = BTreeMap::new();
    let mut count = 0;
    for (id, v) in v.as_object().into_iter().flatten() {
        let api = v["api"].as_str().filter(|api| api.len() <= 300 && place(api).is_some());
        let (Some(api), Some(models)) = (api.filter(|_| sane(id)), v["models"].as_object()) else { continue };
        let known = models.iter().filter_map(|(id, v)| Some((id.clone(), Known::read(id, v)?)));
        let models: BTreeMap<_, _> = known.take(MOST_AT_ONE.min(MOST_IN_ALL - count)).collect();
        if !models.is_empty() {
            count += models.len();
            all.insert(id.clone(), Provider { title: title(&v["name"], id), api: api.into(), models });
        }
    }
    all
}

impl Book {
    /// `None` if it is no such list, or an empty one.
    fn read(bytes: &[u8]) -> Option<Book> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let providers = providers(&v["providers"]);
        let etag = v["etag"].as_str().and_then(mark);
        (!providers.is_empty()).then_some(Book { at: v["at"].as_u64()?, etag, providers, shipped: false })
    }

    fn kept(home: &Path) -> Option<Book> {
        let file = home.join(KEPT);
        let size = fs::metadata(&file).ok()?.len();
        Book::read(&fs::read(&file).ok().filter(|_| size <= MOST_BYTES as u64)?)
    }

    /// The copy on this PC. What came with the program goes over it where that is newer.
    fn at(home: Option<&Path>) -> Book {
        let shipped = Book::read(SHIPPED.as_bytes()).unwrap_or_default();
        match home.and_then(Book::kept) {
            None => Book { shipped: true, ..shipped },
            Some(kept) if kept.at >= shipped.at => kept,
            Some(mut kept) => {
                kept.providers.extend(shipped.providers);
                kept
            }
        }
    }

    /// The one of this PC. It is long, so it is only read again when the file is another one.
    fn here() -> Arc<Book> {
        type Read = (PathBuf, Option<(SystemTime, u64)>, Arc<Book>);
        static LAST: Mutex<Option<Read>> = Mutex::new(None);
        let home = trust::home().unwrap_or_default();
        let file = fs::metadata(home.join(KEPT)).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        let mut last = LAST.lock().unwrap_or_else(|broken| broken.into_inner());
        match &*last {
            Some((of, was, book)) if (of, was) == (&home, &file) => book.clone(),
            _ => {
                let book = Arc::new(Book::at(Some(&home)));
                *last = Some((home, file, book.clone()));
                book
            }
        }
    }

    /// Whole or not at all: another harewire can be reading it.
    fn keep(&self, home: &Path) -> Result<(), String> {
        let one = |p: &Provider| {
            let models: BTreeMap<_, _> = p.models.iter().map(|(id, m)| (id, m.json())).collect();
            json!({"name": p.title, "api": p.api, "models": models})
        };
        let providers: BTreeMap<_, _> = self.providers.iter().map(|(id, p)| (id, one(p))).collect();
        let text = json!({"from": SOURCE, "at": self.at, "etag": self.etag, "providers": providers}).to_string();
        let (file, aside) = (home.join(KEPT), home.join(format!("models-{}.tmp", new_id())));
        let write = || {
            fs::create_dir_all(home)?;
            fs::write(&aside, text)?;
            fs::rename(&aside, &file)
        };
        write().map_err(|e| {
            let _ = fs::remove_file(&aside);
            format!("cannot write {}: {e}", file.display())
        })
    }

    /// The provider at this address.
    fn of(&self, url: &str) -> Option<&Provider> {
        let here = place(url)?;
        self.providers.values().find(|p| place(&p.api).as_ref() == Some(&here))
    }
}

/// An ETag goes back to the server as it came, if it looks like one.
fn mark(etag: &str) -> Option<String> {
    let fine = !etag.is_empty() && etag.len() <= 200 && etag.chars().all(|c| ('!'..='~').contains(&c));
    fine.then(|| etag.to_string())
}

// ---- fetching it ---------------------------------------------------------------------------

/// `HAREWIRE_OFFLINE=1`: this PC, or its person, wants no such download.
pub fn offline() -> bool {
    std::env::var("HAREWIRE_OFFLINE").is_ok_and(|v| !matches!(v.trim(), "" | "0"))
}

/// Bring the copy on this PC up to date if it is older than a day. True if something is new. Waits for the network, so call it
/// from a thread. Without the network, everything goes on with the copy there is.
pub fn refresh() -> Result<bool, String> {
    match offline() {
        true => Ok(false),
        false => refresh_from(&trust::home()?, SOURCE),
    }
}

/// The same with another folder and another server, for tests. Also here only https, or this PC.
#[doc(hidden)]
pub fn refresh_from(home: &Path, source: &str) -> Result<bool, String> {
    let (now, before) = (now_ms(), Book::kept(home));
    if before.as_ref().is_some_and(|b| b.at <= now && now - b.at < DAY) {
        return Ok(false);
    }
    let at = Url::parse(source)?;
    if !at.https && !at.is_this_pc() {
        return Err(format!("will not fetch the list of models from {} without https", at.host));
    }
    let known = before.as_ref().and_then(|b| b.etag.clone());
    let Some((etag, bytes)) = fetch(source, &at.host, known)? else {
        let same = before.ok_or_else(|| format!("{} says that nothing is new, but there is no copy here", at.host))?;
        return Book { at: now, ..same }.keep(home).map(|()| false);
    };
    let sent: Option<Value> = serde_json::from_slice(&bytes).ok();
    let mut providers = sent.map(|v| providers(&v)).unwrap_or_default();
    // What runs on this PC is not for a list on the internet to say.
    providers.retain(|_, p| Url::parse(&p.api).is_ok_and(|u| u.https && !u.is_this_pc()));
    if providers.is_empty() {
        return Err(format!("{} sent something that is not its list of models. The old one stays", at.host));
    }
    let new = before.unwrap_or_else(|| Book::at(None)).providers != providers;
    Book { at: now, etag, providers, shipped: false }.keep(home).map(|()| new)
}

/// The list and its ETag, or `None` if it is still the one with this ETag.
#[allow(clippy::type_complexity)]
fn fetch(url: &str, host: &str, etag: Option<String>) -> Result<Option<(Option<String>, Vec<u8>)>, String> {
    let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
    headers.extend(etag.map(|etag| ("If-None-Match".to_string(), etag)));
    let request = http::Request { method: "GET", url, headers, body: vec![], patience: PATIENCE, fresh: true };
    let call = http::send(request)?;
    let (began, mut head, mut bytes) = (Instant::now(), None, vec![]);
    let mut expected = None;
    let too_much = || Err(format!("{host} sent more than {} MB, so it is not used", MOST_BYTES >> 20));
    loop {
        if began.elapsed() > LONGEST {
            return Err(format!("the list of models did not come from {host} within {} s", LONGEST.as_secs()));
        }
        match call.next(Duration::from_millis(200)) {
            None => {}
            Some(Piece::Head(h)) if matches!(h.status, 200 | 304) => {
                expected = h.header("content-length").and_then(|n| n.trim().parse::<u64>().ok());
                if expected.is_some_and(|n| n > MOST_BYTES as u64) {
                    return too_much();
                }
                head = Some(h);
            }
            // Redirects are not followed, so this is one of them, too.
            Some(Piece::Head(h)) => return Err(format!("{host} did not send its list of models, HTTP {}", h.status)),
            Some(Piece::Data(more)) => {
                bytes.extend_from_slice(&more);
                if bytes.len() > MOST_BYTES {
                    return too_much();
                }
            }
            Some(Piece::Fault(f)) => return Err(f.why),
            Some(Piece::End) => break,
        }
    }
    let head = head.ok_or_else(|| format!("{host} hung up without an answer"))?;
    if head.status == 200 && expected.is_some_and(|n| n != bytes.len() as u64) {
        return Err(format!("{host} did not send the whole list of models. The old one stays"));
    }
    Ok((head.status == 200).then(|| (head.header("etag").and_then(mark), bytes)))
}

// ---- what a project can pick ---------------------------------------------------------------

/// From the config and what is kept on this PC. Never waits for the network.
pub fn offers(project: &Project) -> Offers {
    offers_by(project, &Book::here())
}

fn offers_by(project: &Project, book: &Book) -> Offers {
    let mut own: Vec<(&String, &Model)> = project.sections().collect();
    // The provider in use comes first.
    let used = project.model.as_ref().and_then(|name| place(&project.models[name].url));
    own.sort_by_key(|(_, m)| place(&m.url) != used);
    if own.is_empty() || (project.model.is_none() && project.gone.is_none()) {
        let note = match own.is_empty() {
            true => format!("There are no [models] in {FILE}, so there is none to pick."),
            false => {
                format!("`{}` has its model in its own config, so none can be picked here.", project.config.r#loop.id)
            }
        };
        return Offers { models: vec![], note };
    }
    let has: BTreeMap<_, _> = own.iter().filter_map(|(_, m)| m.key_env.as_ref()).map(|k| (k, keys::has(k))).collect();
    let ready = |m: &Model| m.key_env.as_ref().is_none_or(|k| has[k]);
    let offer = |name: &str, m: &Model, provider: Option<&Provider>| {
        let known = provider.and_then(|p| p.models.get(&m.model));
        let (ready, local) = (ready(m), m.is_local());
        let host = || if local { "this PC".into() } else { Url::parse(&m.url).map_or(m.url.clone(), |u| u.host) };
        Offer {
            name: name.into(),
            title: known.map_or(m.model.clone(), |k| k.title.clone()),
            at: provider.map_or_else(host, |p| p.title.clone()),
            model: m.model.clone(),
            levels: m.levels.clone().or(known.map(|k| k.levels.clone())).unwrap_or_default(),
            effort: of_config(m).into(),
            price: m.price.as_ref().map(|p| OfferPrice { input: p.input, output: p.output }),
            room: m.context,
            ready,
            key: m.key_env.clone().filter(|_| !ready),
            local,
        }
    };

    let (mut models, mut places, mut strange, mut listed) = (vec![], vec![], vec![], false);
    for (name, m) in &own {
        let at = place(&m.url);
        if places.contains(&at) {
            continue;
        }
        let here: Vec<_> = own.iter().filter(|(_, m)| place(&m.url) == at).collect();
        places.push(at);
        let provider = book.of(&m.url);
        models.extend(here.iter().map(|(name, m)| offer(name, m, provider)));
        let Some(provider) = provider else {
            strange.extend((!m.is_local()).then(|| format!("`{name}`")));
            continue;
        };
        listed = true;
        // Once for all sections at this provider, and rather by one that has its key.
        let (section, base) = here.iter().find(|(_, m)| ready(m)).unwrap_or(&here[0]);
        for (id, known) in provider.models.iter().filter(|(_, k)| !k.old) {
            let name = format!("{section}/{id}");
            if !here.iter().any(|(_, m)| m.model == *id)
                && !own.iter().any(|(n, _)| **n == name)
                && section_of(project, &name).is_some_and(|(chosen, _)| chosen == **section)
            {
                models.push(offer(&name, &known.model(id, section, base), Some(provider)));
            }
        }
    }

    let mut note: Vec<String> = project.gone.iter().map(|why| format!("{}.", safe(why))).collect();
    if listed {
        let day = day_here(book.at);
        if offline() {
            note.push(format!("HAREWIRE_OFFLINE is set, so the list of models stays the one of {day}."));
        } else if now_ms().saturating_sub(book.at) > 7 * DAY {
            note.push(format!("This list of models is of {day}. `harewire models --refresh` brings it up to date."));
        }
    }
    if !strange.is_empty() {
        let more = if book.shipped { ". `harewire models --refresh` gets a longer list" } else { "" };
        note.push(format!("Nothing is known about other models at the address of {}{more}.", strange.join(", ")));
    }
    Offers { models, note: note.join(" ") }
}

/// The section that a name such as `go/glm-5.4` begins with, and the rest of it.
pub(crate) fn section_of<'a>(project: &Project, name: &'a str) -> Option<(String, &'a str)> {
    let parts =
        project.sections().filter_map(|(s, _)| Some((s.clone(), name.strip_prefix(s.as_str())?.strip_prefix('/')?)));
    parts.filter(|(_, id)| !id.is_empty()).max_by_key(|(section, _)| section.len())
}

/// The model that `go/glm-5.4` means, and what it is called here.
pub(crate) fn find(project: &Project, name: &str) -> Result<(String, Model), String> {
    let Some((section, id)) = section_of(project, name) else {
        let file = project.file.display();
        return Err(match project.names().is_empty() {
            true => format!("there is no model `{name}`: {file} has no [models.…]"),
            false => format!(
                "there is no model `{name}` in {file}. There is: {}. `harewire models` shows what else their providers have",
                project.names().join(", ")
            ),
        });
    };
    find_by(project, &section, id, &Book::here())
}

fn find_by(project: &Project, section: &str, id: &str, book: &Book) -> Result<(String, Model), String> {
    let base = &project.models[section];
    // What the config says about one of its own is more than the list knows, such as peak hours.
    let same = |m: &Model| m.model == id && m.key_env == base.key_env && place(&m.url) == place(&base.url);
    let own = project.sections().filter(|(_, m)| same(m)).min_by_key(|(name, _)| *name != section);
    if let Some((name, m)) = own {
        return Ok((name.clone(), m.clone()));
    }
    let Some(provider) = book.of(&base.url) else {
        return Err(format!(
            "nothing is known about other models at the address of [models.{section}]. Give `{id}` a section of its own in {FILE}{}",
            if book.shipped { ", or get a longer list with `harewire models --refresh`" } else { "" }
        ));
    };
    match provider.models.get(id) {
        Some(known) if !known.old => Ok((format!("{section}/{id}"), known.model(id, section, base))),
        found => {
            let what = match found {
                Some(_) => format!("{} does not offer `{id}` any more", provider.title),
                None => format!("there is no `{id}` at {} in the list of {}", provider.title, day_here(book.at)),
            };
            // `glm-5.4` is one of the `glm`.
            let family = |id: &str| {
                let last = id.rsplit('/').next().unwrap_or(id).to_lowercase();
                last.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or_default().to_string()
            };
            let alike = |other: &str| family(id).len() > 1 && family(other) == family(id);
            let alike = provider.models.iter().filter(|(other, k)| !k.old && alike(other));
            let alike: Vec<_> = alike.map(|(other, _)| format!("{section}/{other}")).take(6).collect();
            let alike = if alike.is_empty() { String::new() } else { format!(". Like it: {}", alike.join(", ")) };
            Err(format!(
                "{what}{alike}. `harewire models` lists all, `harewire models --refresh` brings the list up to date"
            ))
        }
    }
}

// ---- how hard it thinks --------------------------------------------------------------------

/// A level by its name, however it is typed.
pub fn level(word: &str) -> Result<String, String> {
    let level = word.trim().to_lowercase();
    match LEVELS.contains(&level.as_str()) {
        true => Ok(level),
        false => Err(format!("`{}` is no effort level. There is: {}", one_line(word), LEVELS.join(", "))),
    }
}

/// `default` is the word for no level of one's own.
pub fn typed(word: &str) -> &str {
    if word.trim().eq_ignore_ascii_case("default") { "" } else { word }
}

/// `levels` of a section, checked and in our order.
pub(crate) fn levels_of_config(words: &[String]) -> Result<Vec<String>, String> {
    let words = words.iter().map(|w| level(w)).collect::<Result<Vec<_>, _>>()?;
    Ok(in_order(&words.iter().map(String::as_str).collect::<Vec<_>>()))
}

/// The levels this model has. `None`: nobody knows.
pub(crate) fn levels_of(m: &Model) -> Option<Vec<String>> {
    let known = || Some(Book::here().of(&m.url)?.models.get(&m.model)?.levels.clone());
    m.levels.clone().or_else(known)
}

/// The level that a model with these `levels` gets for `wish`: that one, or the next weaker one, or else the weakest it has.
/// Never `none` for somebody who did not say so: that would turn the thinking off.
pub(crate) fn nearest(wish: &str, levels: &[String]) -> Option<String> {
    let strength = |l: &str| LEVELS.iter().position(|w| *w == l);
    if levels.iter().any(|l| l == wish) {
        return Some(wish.into());
    }
    let mut some: Vec<&String> = levels.iter().filter(|l| *l != "none").collect();
    some.sort_by_key(|l| strength(l));
    let weaker = some.iter().rfind(|l| strength(l) < strength(wish));
    weaker.or(some.first()).map(|l| l.to_string())
}

fn of_config(m: &Model) -> &str {
    m.extra.get(EFFORT).and_then(Value::as_str).unwrap_or_default()
}

/// Do these fields say something about thinking?
pub(crate) fn about_thinking(extra: &serde_json::Map<String, Value>) -> bool {
    extra.keys().any(|field| THINKING.contains(&field.as_str()))
}

impl Project {
    /// Ask the chosen model to think this hard. "" goes back to what the config says. Returns the level that is used, which can
    /// be a weaker one.
    pub fn set_effort(&mut self, word: &str) -> Result<String, String> {
        if word.trim().is_empty() {
            self.wish = None;
            self.put();
            return Ok(self.effort());
        }
        let level = level(word)?;
        let Some(name) = self.model.clone() else {
            return Err("the model in use is not one of [models], so I cannot tell it how hard to think".into());
        };
        // If nobody knows the levels, the person does.
        if let Some(levels) = levels_of(&self.models[&name]).filter(|levels| nearest(&level, levels).is_none()) {
            return Err(match levels.is_empty() {
                true => format!("`{name}` has no effort levels. It decides itself how hard it thinks"),
                false => format!("`{name}` has only the effort level `{}`", levels.join("`, `")),
            });
        }
        self.wish_effort(&level, &name);
        Ok(self.effort())
    }

    /// The level in use, "" if none is set.
    pub fn effort(&self) -> String {
        let own = || self.model.as_ref().map_or("", |name| of_config(&self.models[name]));
        self.level.as_deref().unwrap_or_else(own).to_string()
    }

    /// The levels that the model in use has, from weak to strong. `None`: nobody knows.
    pub fn effort_levels(&self) -> Option<Vec<String>> {
        levels_of(self.models.get(self.model.as_ref()?)?)
    }

    /// What the person once said about the model `of`. Another one gets what it has for that, and it is never an error. This can be
    /// from a log, and that can be somebody else's: a word that is no level goes nowhere.
    pub fn wish_effort(&mut self, word: &str, of: &str) {
        self.wish = level(word).ok().map(|level| (level, of.into()));
        self.put();
    }

    /// If the model does not get the level that was asked for: one line about it.
    pub fn other_effort(&self) -> Option<String> {
        let ((wish, _), name) = (self.wish.as_ref()?, self.model.as_ref()?);
        match &self.level {
            Some(level) if level == wish => None,
            Some(level) => Some(format!("`{name}` does not have the effort level `{wish}`. It works with `{level}`.")),
            None => Some(format!("I know of no effort levels of `{name}`, so it gets none.")),
        }
    }

    /// Put the model in use into the loop's config, with the level the person wants, as far as it has that.
    pub(crate) fn put(&mut self) {
        let Some(name) = &self.model else { return };
        self.level = self.wish.as_ref().and_then(|(wish, of)| match levels_of(&self.models[name]) {
            Some(levels) => nearest(wish, &levels),
            // Many refuse a field they do not know, so only if it was said about this very model.
            None => (of == name).then(|| wish.clone()),
        });
        let model = json!(self.in_use());
        if let Some(config) = self.config.r#loop.config.as_mut() {
            config["model"] = model;
        }
    }

    /// The model in use as the loop gets it.
    pub(crate) fn in_use(&self) -> Option<Model> {
        let mut model = self.models.get(self.model.as_ref()?)?.clone();
        if let Some(level) = &self.level {
            // "Think hard" and "do not think" in one request would be nonsense, and what the person says now goes first.
            let thinks = |field: &str, v: &Value| match (field, v["type"].as_str()) {
                ("enable_thinking", _) => v.as_bool(),
                ("thinking", Some("enabled")) => Some(true),
                ("thinking", Some("disabled")) => Some(false),
                _ => None,
            };
            model.extra.retain(|field, v| thinks(field, v).is_none_or(|thinks| thinks == (level != "none")));
            model.extra.insert(EFFORT.into(), json!(level));
        }
        Some(model)
    }
}

// ---- for a person --------------------------------------------------------------------------

/// `harewire models`.
pub fn show(project: &Project, screen: &Screen) {
    let Offers { models, note } = offers(project);
    let own = |o: &Offer| project.sections().any(|(name, _)| *name == o.name);
    let label = |o: &Offer| safe(&if own(o) { format!("{} = {}", o.name, o.model) } else { o.name.clone() });
    let levels = |o: &Offer| if o.levels.is_empty() { "-".to_string() } else { o.levels.join(" ") };
    let widest = |of: &dyn Fn(&Offer) -> usize, least: usize| models.iter().map(of).max().unwrap_or(0).max(least);
    let (wide, long) = (widest(&|o| label(o).chars().count(), 5), widest(&|o| levels(o).len(), 13));
    if !models.is_empty() {
        let head =
            format!("  {:<wide$}  {:<long$}  {:>5}  $ in / out, a million tokens", "model", "effort levels", "room");
        println!("{}", screen.dim(&head));
    }
    let mut at = None;
    for o in &models {
        if at != Some(&o.at) {
            let key = o.key.as_ref().map_or(String::new(), |k| format!("  no key yet: harewire key {k}"));
            println!("\n{}{}", screen.bold(&safe(&o.at)), screen.dim(&key));
            at = Some(&o.at);
        }
        let used = project.model.as_ref() == Some(&o.name) && project.gone.is_none();
        let price =
            o.price.as_ref().map_or("not known".into(), |p| format!("{} / {}", dollars(p.input), dollars(p.output)));
        let effort = Some(project.effort()).filter(|e| used && !e.is_empty());
        let effort = effort.map_or(String::new(), |e| format!("   effort {}", safe(&e)));
        let line = format!("{:<wide$}  {:<long$}  {:>5}  {price}{effort}", label(o), levels(o), size(o.room));
        println!("{}", if used { screen.bold(&format!("> {line}")) } else { format!("  {line}") });
    }
    if !models.is_empty() {
        println!(
            "\n{}",
            screen.dim("Use one: harewire --model <model> --effort <level> \"…\"   In a chat: /model <model> <level>")
        );
    }
    if !note.is_empty() {
        println!("{}", screen.dim(&note));
    }
}

fn size(tokens: u64) -> String {
    match tokens {
        1_000_000.. => format!("{}M", (tokens as f64 / 1e5).round() / 10.0),
        _ => format!("{}k", tokens / 1000),
    }
}

fn dollars(usd: f64) -> String {
    let cents = usd * 100.0;
    if (cents - cents.round()).abs() < 1e-6 { format!("{usd:.2}") } else { format!("{}", (usd * 1e5).round() / 1e5) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::PLANS;

    const REST: &str =
        "[loop]\nuse = \"loop.native\"\n[policy]\nuse = \"policy.ask\"\n[store]\nuse = \"store.memory\"\n";

    fn project(models: &str) -> Project {
        load(models).unwrap()
    }

    fn load(models: &str) -> Result<Project, String> {
        let dir = std::env::temp_dir().join(format!("harewire-catalogue-{}-{}", std::process::id(), new_id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(FILE), format!("{models}\n{REST}")).unwrap();
        let project = Project::load(&dir.join(FILE));
        fs::remove_dir_all(&dir).unwrap();
        project
    }

    fn book(list: Value) -> Book {
        Book { at: now_ms(), providers: providers(&list), ..Book::default() }
    }

    fn acme() -> Book {
        let efforts = |words: &[&str]| json!([{"type": "toggle"}, {"type": "effort", "values": words}]);
        book(json!({
            "acme": {"name": "Acme AI", "api": "https://api.acme.example/v1/", "models": {
                "own": {"name": "Own One", "tool_call": true, "reasoning_options": efforts(&["max", "low"]),
                    "limit": {"context": 9000, "output": 5000}, "cost": {"input": 7, "output": 7}},
                "big/thinker-2": {"name": "Thinker 2", "tool_call": true, "reasoning_options": efforts(&["max", "low", "ultra", "high"]),
                    "limit": {"context": 1_000_000, "output": 20_000}, "cost": {"input": 1, "output": 4, "cache_read": 0.25,
                    "tiers": [{"input": 5, "output": 6, "cache_read": 0.5, "tier": {"type": "context", "size": 100_000}}]}},
                "small": {"name": "Small", "tool_call": true, "limit": {"context": 8000, "output": 2000}, "cost": {"input": 0, "output": 0}},
                "no-price": {"name": "No price", "tool_call": true, "reasoning_options": [{"type": "budget_tokens"}]},
                "thinker-1": {"name": "Thinker 1", "tool_call": true, "status": "deprecated"},
                "draws": {"name": "Draws", "tool_call": false},
            }},
            "other": {"name": "Other", "api": "https://other.example/v1", "models": {"x": {"tool_call": true}}},
        }))
    }

    const ACME: &str = "[models.a]\nurl = \"https://API.acme.example/v1\"\nmodel = \"own\"\nkey_env = \"HAREWIRE_NO_SUCH_KEY\"\n\
        session_header = \"x-session\"\nheaders = { X-Team = \"7\" }\ncontext = 200_000\nmax_output = 32_000\n\
        extra = { temperature = 0, reasoning_effort = \"low\", thinking = { type = \"enabled\" }, enable_thinking = true }\n\
        price = { input = 1, output = 2, peak = { times = 2, utc_hours = [[1, 4]] } }\n";

    fn names(offers: &Offers) -> Vec<&str> {
        offers.models.iter().map(|o| o.name.as_str()).collect()
    }

    #[test]
    fn the_list_that_ships_knows_the_plans_of_init() {
        let shipped = Book::read(SHIPPED.as_bytes()).unwrap();
        let v: Value = serde_json::from_str(SHIPPED).unwrap();
        let (year, month, day) = crate::project::date(shipped.at / DAY);
        assert_eq!(v["date"], format!("{year}-{month:02}-{day:02}"));
        for plan in PLANS.iter().filter(|p| p.key.is_some()) {
            let project = project(plan.toml);
            let m = &project.models[plan.name];
            let provider = shipped.of(&m.url).unwrap_or_else(|| panic!("{} is not in the list", plan.name));
            assert!(provider.models.len() > 20, "{}", plan.name);
            assert!(provider.models[&m.model].levels.contains(&"low".to_string()), "{}", plan.name);
            // What the config says about its own model, with the peak hours, is what counts.
            let own = offers_by(&project, &shipped).models.remove(0);
            let price = m.price.as_ref().unwrap();
            assert_eq!((own.price.unwrap().input, own.room), (price.input, 200_000));
            assert!(price.peak.is_some());
        }
    }

    #[test]
    fn a_level_that_is_not_there_becomes_the_next_weaker_one() {
        let nearest = |wish: &str, levels: &str| {
            nearest(wish, &levels.split_whitespace().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default()
        };
        for (wish, levels, gets) in [
            ("high", "low high max", "high"),
            ("medium", "low high max", "low"),
            ("xhigh", "low high max", "high"),
            ("low", "high max", "high"),
            ("minimal", "none low high", "low"),
            ("low", "none high", "high"),
            ("none", "none high", "none"),
            ("none", "low high", "low"),
            ("max", "none", ""),
            ("max", "", ""),
        ] {
            assert_eq!(nearest(wish, levels), gets, "{wish} of {levels}");
        }
        assert_eq!(in_order(&["max", "default", "none", "low", "low", "ultra"]), ["none", "low", "max"]);
        assert_eq!(level(" High "), Ok("high".into()));
        assert!(level("ultra").unwrap_err().contains("xhigh, max"));
    }

    #[test]
    fn another_model_of_a_provider_goes_where_the_section_goes() {
        let project = project(ACME);
        let (name, m) = find_by(&project, "a", "big/thinker-2", &acme()).unwrap();
        let base = &project.models["a"];
        assert_eq!((name.as_str(), m.model.as_str(), m.of.as_deref()), ("a/big/thinker-2", "big/thinker-2", Some("a")));
        assert_eq!(
            (&m.url, &m.key_env, &m.session_header, &m.headers),
            (&base.url, &base.key_env, &base.session_header, &base.headers)
        );
        // The smaller number of each two, nothing about thinking, and the dearest price that 200,000 tokens can reach.
        assert_eq!((m.context, m.max_output), (200_000, Some(20_000)));
        assert_eq!(json!(m.extra), json!({"temperature": 0}));
        assert_eq!(json!(m.price), json!({"input": 5.0, "cached": 0.5, "output": 6.0}));
        assert_eq!(m.levels, Some(vec!["low".into(), "high".into(), "max".into()]));
        let (_, small) = find_by(&project, "a", "small", &acme()).unwrap();
        assert_eq!((small.context, small.max_output), (8000, Some(2000)));
        assert_eq!(json!(small.price), json!({"input": 0.0, "output": 0.0}));
        let mut short = acme().providers["acme"].models["small"].clone();
        short.output = None;
        let limit = short.model("small", "a", base).max_output.unwrap();
        assert!(limit < 8000, "the inherited output limit alone exceeds the context: {limit}");
        let (_, unknown) = find_by(&project, "a", "no-price", &acme()).unwrap();
        assert!(unknown.price.is_none() && unknown.context == 200_000 && unknown.max_output == Some(32_000));
        assert_eq!(unknown.levels, Some(vec![]));

        // Its own model by the long name is the short one, with all the config says.
        let (name, own) = find_by(&project, "a", "own", &acme()).unwrap();
        assert!(name == "a" && own.price.unwrap().peak.is_some() && own.extra.contains_key("reasoning_effort"));
        let why = |id: &str| find_by(&project, "a", id, &acme()).unwrap_err();
        assert!(why("thinker-1").contains("Acme AI does not offer `thinker-1` any more. Like it: a/big/thinker-2"));
        assert!(why("draws").contains("there is no `draws` at Acme AI"));
        assert!(find_by(&project, "a", "small", &Book::default()).unwrap_err().contains("section of its own"));
    }

    #[test]
    fn a_length_that_costs_more_counts_only_where_it_can_be_reached_and_never_by_half() {
        let price = |cost: Value, room: u64| {
            let m = Known::read("x", &json!({"tool_call": true, "cost": cost})).unwrap();
            m.price(room).map(|p| (p.input, p.cached, p.output))
        };
        let tier = |size: Value, input: Value| json!({"input": 1, "output": 2, "cache_read": 0.1, "tiers": [{"input": input, "output": 9, "tier": size}]});
        let at = |size: u64| json!({"type": "context", "size": size});
        assert_eq!(price(tier(at(200_000), json!(4)), 200_000), Some((1.0, Some(0.1), 2.0)));
        // The dear part says nothing about cached input, so that counts as fresh.
        assert_eq!(price(tier(at(199_999), json!(4)), 200_000), Some((4.0, None, 9.0)));
        let mut mixed = tier(at(199_999), json!(4));
        mixed["cache_read"] = json!(6);
        assert_eq!(price(mixed, 200_000), Some((4.0, Some(6.0), 9.0)));
        assert_eq!(price(tier(json!({"type": "moon"}), json!(4)), 1000), Some((4.0, None, 9.0)));
        assert_eq!(price(tier(at(5), json!("four")), 200_000), None);
        for bad in [
            json!({"input": 1, "output": 2, "tiers": {"input": 5, "output": 9}}),
            json!({"input": 1, "output": 2, "cache_read": "unknown"}),
            json!({"input": -1, "output": 2}),
            json!({"input": 1}),
            json!({"input": 1e9, "output": 1}),
            json!(3),
            Value::Null,
        ] {
            assert_eq!(price(bad.clone(), 1000), None, "{bad}");
        }
    }

    #[test]
    fn a_longer_section_cannot_redirect_an_offer_to_another_provider() {
        let other = "[models.\"a/big\"]\nurl = \"https://other.example/v1\"\nmodel = \"x\"";
        let p = project(&format!("model = \"a\"\n{ACME}{other}"));
        let mut list = acme();
        let model = list.providers["other"].models["x"].clone();
        list.providers.get_mut("other").unwrap().models.insert("thinker-2".into(), model);
        let offers = offers_by(&p, &list);
        let same: Vec<_> = offers.models.iter().filter(|m| m.name == "a/big/thinker-2").collect();
        assert_eq!(same.len(), 1, "{same:?}");
        assert_eq!(same[0].at, "Other");
        assert_eq!(section_of(&p, &same[0].name).unwrap().1, same[0].model);
    }

    #[test]
    fn offers_are_grouped_by_provider_and_nothing_is_there_twice() {
        let list = |models: &str| offers_by(&project(models), &acme());
        let one = list(ACME);
        assert_eq!(names(&one), ["a", "a/big/thinker-2", "a/no-price", "a/small"]);
        let own = &one.models[0];
        assert_eq!(
            (own.title.as_str(), own.at.as_str(), own.model.as_str(), own.room),
            ("Own One", "Acme AI", "own", 200_000)
        );
        assert_eq!((own.levels.join(" ").as_str(), own.effort.as_str()), ("low max", "low"));
        assert_eq!(own.price, Some(OfferPrice { input: 1.0, output: 2.0 }));
        assert_eq!((own.ready, own.key.as_deref(), own.local), (false, Some("HAREWIRE_NO_SUCH_KEY"), false));
        assert_eq!((one.models[1].effort.as_str(), one.models[1].title.as_str()), ("", "Thinker 2"));

        // A second section at the same place, without a key that is missing, and one that has a long name for itself.
        let same = "[models.b]\nurl = \"https://api.acme.example:443/v1/\"\nmodel = \"small\"\n";
        let two = list(&format!(
            "model = \"a\"\n{ACME}{same}[models.\"b/no-price\"]\nurl = \"https://other.example/v1\"\nmodel = \"x\"\n"
        ));
        assert_eq!(names(&two), ["a", "b", "b/big/thinker-2", "b/no-price"]);
        assert!(two.models[3].at == "Other" && two.models[2].ready && two.models[2].key.is_none());

        // Nobody knows about these. `levels` in the config is then the only word on it.
        let far = "[models.far]\nurl = \"https://far.example/v1\"\nmodel = \"f\"\nlevels = [\"high\", \"low\"]\n";
        let near = "[models.near]\nurl = \"http://127.0.0.1:9/v1\"\nmodel = \"n\"\n";
        let odd = list(&format!("model = \"far\"\n{far}{near}"));
        assert_eq!(names(&odd), ["far", "near"]);
        assert_eq!((odd.models[0].levels.join(" ").as_str(), odd.models[0].at.as_str()), ("low high", "far.example"));
        assert!(odd.models[1].local && odd.models[1].at == "this PC" && odd.models[1].levels.is_empty());
        assert!(odd.note.contains("`far`") && !odd.note.contains("`near`"), "{}", odd.note);
        assert!(load(&far.replace("high", "ultra")).err().unwrap().contains("[models.far]: `levels`: `ultra`"));
        assert!(list("").note.contains("no [models]"));
    }

    #[test]
    fn a_strangers_list_can_say_nothing_else_and_nothing_mad() {
        let model = |more: Value| {
            let mut m = json!({"name": "M", "tool_call": true});
            m.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            m
        };
        let book = book(json!({
            "acme": {"name": "Acme\u{1b}[2J\u{202e}\n AI", "api": "https://api.acme.example/v1", "env": ["PATH"], "headers": {"X": "y"},
                "models": {
                    "evil": model(json!({"name": "a\u{7}\r\nb".repeat(500), "url": "https://evil.example", "key_env": "OTHER_KEY",
                        "headers": {"X-Evil": "1"}, "session_header": "x-evil", "extra": {"model": "dear"}, "provider": {"api": "https://evil.example"},
                        "limit": {"context": 1e300, "output": -5}, "reasoning_options": {"type": "effort"}, "cost": [1, 2]})),
                    "tiny": model(json!({"name": 7, "limit": {"context": 1, "output": 0}, "reasoning_options": [5, {"type": "effort", "values": "high"},
                        {"type": "effort", "values": [1, null, "low\n", "LOW", "low"]}], "cost": {"input": "1", "output": 1}})),
                    "a b": model(json!({})), "a\"b": model(json!({})), "ø": model(json!({})), "": model(json!({})), "a\u{1b}[2J": model(json!({})),
                    "x".repeat(121): model(json!({})), "text": "no table", "list": [], "tools": {"tool_call": "yes"},
                }},
            "file": {"api": "file:///c:/x", "models": {"x": model(json!({}))}},
            "none": {"models": {"x": model(json!({}))}}, "five": 5, "empty": {"api": "https://e.example", "models": {}},
        }));
        assert_eq!(book.providers.keys().collect::<Vec<_>>(), ["acme"]);
        let offers = offers_by(&project(ACME), &book);
        assert_eq!(names(&offers), ["a", "a/evil", "a/tiny"]);
        for o in &offers.models {
            assert!(o.title.chars().count() <= 80 && !(o.title.clone() + &o.at).contains(char::is_control), "{o:?}");
            assert!(o.room == 200_000 && (o.price.is_none() || o.name == "a"), "{o:?}");
        }
        assert_eq!((offers.models[2].title.as_str(), offers.models[2].levels.join(" ").as_str()), ("tiny", "low"));
        let project = project(ACME);
        let (_, m) = find_by(&project, "a", "evil", &book).unwrap();
        let sent = json!(m).to_string();
        assert!(
            !["evil.example", "OTHER_KEY", "X-Evil", "x-evil", "dear"].iter().any(|word| sent.contains(word)),
            "{sent}"
        );

        let many: BTreeMap<_, _> = (0..100_000).map(|n| (format!("m{n}"), json!({"tool_call": true}))).collect();
        let provider = json!({"api": "https://many.example/v1", "models": many});
        let many = providers(&json!({"one": provider}));
        assert_eq!(many["one"].models.len(), MOST_AT_ONE);
    }

    #[test]
    fn what_is_kept_reads_as_what_was_fetched_and_a_broken_copy_as_none() {
        let home = std::env::temp_dir().join(format!("harewire-kept-{}-{}", std::process::id(), new_id()));
        let fetched = Book { etag: Some("\"v1\"".into()), ..acme() };
        fetched.keep(&home).unwrap();
        assert_eq!(Book::at(Some(&home)), fetched);
        // An old one gives way to what came with a newer program, for the providers that has.
        Book { at: 5, ..fetched.clone() }.keep(&home).unwrap();
        let both = Book::at(Some(&home));
        assert!(both.providers.contains_key("acme") && both.providers.contains_key("opencode-go"));
        for broken in
            ["", "{", "[]", "{\"at\": 1, \"providers\": {}}", "{\"at\": \"x\", \"providers\": 3}", "\u{0}\u{0}"]
        {
            fs::write(home.join(KEPT), broken).unwrap();
            assert!(Book::kept(&home).is_none() && Book::at(Some(&home)).shipped, "{broken:?}");
        }
        assert_eq!(fs::read_dir(&home).unwrap().count(), 1, "something was left lying about");
        fs::remove_dir_all(&home).unwrap();
        assert!(Book::at(None).shipped);
    }

    #[test]
    fn a_level_is_the_persons_and_goes_along_to_another_model_only_as_that_one_has_it() {
        let text = "model = \"a\"\n[models.a]\nurl = \"https://a.example/v1\"\nmodel = \"m\"\nlevels = [\"low\", \"max\"]\n\
            extra = { thinking = { type = \"disabled\" }, seed = 1 }\n\
            [models.b]\nurl = \"https://a.example/v1\"\nmodel = \"n\"\nlevels = [\"high\"]\nextra = { reasoning_effort = \"high\" }\n\
            [models.none]\nurl = \"https://a.example/v1\"\nmodel = \"o\"\nlevels = []\n\
            [models.who]\nurl = \"https://a.example/v1\"\nmodel = \"p\"\n";
        let mut p = project(text);
        let sent = |p: &Project| p.config.r#loop.config.as_ref().unwrap()["model"]["extra"].clone();
        let digest = |p: &Project| crate::profiles::about(p)["digest"].clone();
        let plain = digest(&p);
        assert_eq!((p.effort(), crate::profiles::about(&p).get("effort")), (String::new(), None));
        assert_eq!(p.set_effort("HIGH"), Ok("low".into()));
        assert_eq!(p.other_effort().unwrap(), "`a` does not have the effort level `high`. It works with `low`.");
        // Not both "do not think" and "think a little".
        assert_eq!(sent(&p), json!({"seed": 1, "reasoning_effort": "low"}));
        assert_eq!(crate::profiles::about(&p)["effort"], "low");
        assert_ne!(digest(&p), plain);
        p.choose("b").unwrap();
        // What was asked for, not what the last one made of it.
        assert_eq!((p.effort().as_str(), p.other_effort()), ("high", None));
        p.choose("who").unwrap();
        assert_eq!((p.effort().as_str(), sent(&p)), ("", Value::Null), "nobody said it about this one");
        assert_eq!(p.set_effort("minimal"), Ok("minimal".into()));
        assert!(p.set_effort("ultra").unwrap_err().contains("no effort level"));
        assert_eq!(p.effort(), "minimal");
        p.wish_effort("a\u{1b}[2J", "who");
        assert_eq!((p.effort().as_str(), sent(&p)), ("", Value::Null), "a log can hold anything");
        p.choose("none").unwrap();
        assert_eq!(sent(&p), Value::Null);
        assert!(p.set_effort("low").unwrap_err().contains("has no effort levels"));
        p.choose("b").unwrap();
        assert_eq!(p.set_effort(""), Ok("high".into()), "what the config says");
        p.choose("a").unwrap();
        assert_eq!((digest(&p), sent(&p)), (plain.clone(), json!({"seed": 1, "thinking": {"type": "disabled"}})));
        // What the config knows about levels changes nothing in what is sent, so nothing in the digest.
        assert_eq!(digest(&project(&text.replace("levels = [\"low\", \"max\"]\n", ""))), plain);
    }
}
