//! Reading the config and putting the plugins together. Knows contracts and versions, never a plugin.

use crate::contract::*;
use crate::stdio::{Pipe, scrub};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// One plugin in the config file.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    #[serde(rename = "use")]
    pub id: String,
    /// What a tool plugin's tools are called in this config. Its id if absent.
    pub name: Option<String>,
    /// Present: the plugin is this program, spoken to over stdio. Absent: it is built in.
    pub command: Option<Vec<String>>,
    /// How long an external tool has to answer one call.
    pub timeout_seconds: Option<std::num::NonZeroU64>,
    /// Keys and variables to hand to this plugin, by name. Only this plugin gets them.
    #[serde(default)]
    pub env: Vec<String>,
    /// Passed to the plugin unread.
    pub config: Option<Value>,
    /// Where its program starts, if that is not the config's directory.
    #[serde(skip)]
    pub dir: Option<PathBuf>,
    /// A tool plugin that is only here for the task's own checks. The loop never hears of it.
    #[serde(skip)]
    pub checks_only: bool,
}

impl Slot {
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub r#loop: Slot,
    pub policy: Slot,
    pub store: Slot,
    pub snapshot: Option<Slot>,
    #[serde(default)]
    pub tool: Vec<Slot>,
    /// Directory of the config file. Relative paths and plugin processes start here.
    #[serde(skip)]
    pub dir: PathBuf,
    /// The config file itself, so plugins that write files can keep their hands off it.
    #[serde(skip)]
    pub file: Option<PathBuf>,
    /// Where to look for a name in `env` that is not an environment variable.
    #[serde(skip)]
    pub keys: Option<fn(&str) -> Option<String>>,
    /// Goes into every `run.started` as it is: what the caller calls this set of plugins, and its digest.
    #[serde(skip)]
    pub about: Map<String, Value>,
}

/// What a built-in plugin gets besides its `config`.
pub struct Given<'a> {
    pub dir: &'a Path,
    pub file: Option<&'a Path>,
    pub name: &'a str,
    /// The names in `env` with their values. Never store, show or log these.
    pub env: Vec<(String, String)>,
}

/// Build a plugin from its `config` and its surroundings.
pub type Make = fn(&Value, &Given) -> Result<Plugin, String>;

/// The built-in plugins. The core starts with none; the binary fills it.
#[derive(Default)]
pub struct Registry(Vec<(Manifest, Make)>);

impl Registry {
    pub fn add(&mut self, manifest: Manifest, make: Make) {
        self.0.push((manifest, make));
    }
    pub fn manifests(&self) -> impl Iterator<Item = &Manifest> {
        self.0.iter().map(|(m, _)| m)
    }
}

pub struct NamedToolSet {
    pub name: String,
    pub tools: Box<dyn ToolSet>,
    /// Not offered to the loop.
    pub checks_only: bool,
}

/// A complete, checked set of plugins.
pub struct PluginSet {
    /// The folder the config belongs to, even when the work is done elsewhere.
    pub project: PathBuf,
    pub lineup: Vec<Manifest>,
    /// What each of `lineup` is called in this config, in the same order.
    pub names: Vec<String>,
    pub r#loop: Box<dyn LoopPlugin>,
    pub policy: Box<dyn PolicyPlugin>,
    pub store: Box<dyn StorePlugin>,
    pub snapshot: Option<Box<dyn SnapshotPlugin>>,
    pub tools: Vec<NamedToolSet>,
    /// Values that must not appear in anything stored, shown or sent.
    pub secrets: Vec<String>,
    /// See `Config::about`.
    pub about: Map<String, Value>,
    /// Grants that a run may have in its log and that hold no longer.
    pub withdrawn: Vec<String>,
}

/// Every plugin but the loop, for the host to use while the loop is at work.
pub(crate) struct Rest<'a> {
    pub policy: &'a mut dyn PolicyPlugin,
    pub store: &'a mut dyn StorePlugin,
    pub snapshot: Option<&'a mut dyn SnapshotPlugin>,
    pub tools: &'a mut [NamedToolSet],
    pub secrets: &'a [String],
    pub withdrawn: &'a [String],
}

impl PluginSet {
    /// The loop plugin, for messages about what it can and cannot do.
    pub fn the_loop(&self) -> &Manifest {
        self.lineup.iter().find(|m| m.contract == Contract::Loop).expect("compose checked it")
    }

    pub(crate) fn split(&mut self) -> (&mut dyn LoopPlugin, Rest<'_>) {
        let rest = Rest {
            policy: &mut *self.policy,
            store: &mut *self.store,
            snapshot: match &mut self.snapshot {
                Some(s) => Some(&mut **s),
                None => None,
            },
            tools: &mut self.tools,
            secrets: &self.secrets,
            withdrawn: &self.withdrawn,
        };
        (&mut *self.r#loop, rest)
    }
}

/// Everything wrong with a config, one line per problem, each naming its plugin.
pub type Problems = Vec<String>;

/// The values a slot asks for by name.
fn find_env(slot: &Slot, cfg: &Config) -> Result<Vec<(String, String)>, String> {
    let find = |name: &String| {
        // `set KEY=abc && …` leaves a space behind the key. It is not part of it, and it would keep us from hiding it.
        let set = std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        set.or_else(|| cfg.keys.and_then(|look| look(name)).map(|v| v.trim().to_string())).filter(|v| !v.is_empty())
    };
    slot.env
        .iter()
        .map(|name| {
            let value = find(name).ok_or_else(|| format!("needs environment variable {name}, which is not set"))?;
            Ok((name.clone(), value))
        })
        .collect()
}

fn open(
    slot: &Slot,
    want: Contract,
    reg: &Registry,
    cfg: &Config,
    secrets: &mut Vec<String>,
) -> Result<(Manifest, Plugin), String> {
    let named = |e: String| match slot.name() == slot.id {
        true => format!("{want} plugin `{}`: {e}", slot.id),
        false => format!("{want} plugin `{}` ({}): {e}", slot.name(), slot.id),
    };
    let check = |m: &Manifest| -> Result<(), String> {
        if m.id != slot.id {
            return Err(named(format!("the program says it is `{}`", m.id)));
        }
        if m.contract != want {
            return Err(named(format!("is a {} plugin, not a {want} plugin", m.contract)));
        }
        if !m.version.satisfies(want.required()) {
            let need = want.required();
            return Err(named(format!(
                "speaks {want} {}, but this core needs {want} {need} (same major, minor {} or later)",
                m.version, need.1
            )));
        }
        Ok(())
    };
    if want == Contract::Tool && slot.name().contains(|c: char| c == '/' || c.is_control() || c.is_whitespace()) {
        return Err(named("a name cannot contain `/` or spaces".into()));
    }
    if slot.timeout_seconds.is_some() && (want != Contract::Tool || slot.command.is_none()) {
        return Err(named("`timeout_seconds` belongs on a [[tool]] with a command".into()));
    }
    let dir = slot.dir.as_deref().unwrap_or(&cfg.dir);
    if slot.command.is_some() {
        let env = find_env(slot, cfg).map_err(named)?;
        secrets.extend(env.iter().map(|(_, v)| v.clone()));
        let (manifest, pipe) = Pipe::open(slot, want, dir, env).map_err(named)?;
        check(&manifest)?;
        let plugin = pipe.into_plugin(&manifest).map_err(named)?;
        return Ok((manifest, plugin));
    }
    let (manifest, make) = reg
        .0
        .iter()
        .find(|(m, _)| m.id == slot.id)
        .ok_or_else(|| named("no such built-in plugin, and the config gives no `command` for it".into()))?;
    check(manifest)?;
    let env = find_env(slot, cfg).map_err(named)?;
    secrets.extend(env.iter().map(|(_, v)| v.clone()));
    let given = Given { dir, file: cfg.file.as_deref(), name: slot.name(), env };
    let plugin = make(slot.config.as_ref().unwrap_or(&json!({})), &given).map_err(named)?;
    Ok((manifest.clone(), plugin))
}

pub fn compose(cfg: &Config, reg: &Registry) -> Result<PluginSet, Problems> {
    let mut problems = vec![];
    let mut lineup = vec![];
    let mut secrets = vec![];
    let (mut the_loop, mut policy, mut store, mut snapshot, mut tools) = (None, None, None, None, vec![]);
    let mut names: Vec<&str> = vec![];
    let mut all_names = vec![];

    let slots = [(&cfg.r#loop, Contract::Loop), (&cfg.policy, Contract::Policy), (&cfg.store, Contract::Store)];
    let more = cfg.snapshot.iter().map(|s| (s, Contract::Snapshot));
    for (slot, want) in slots.into_iter().chain(more).chain(cfg.tool.iter().map(|s| (s, Contract::Tool))) {
        if want == Contract::Tool {
            if names.contains(&slot.name()) {
                problems.push(format!("tool plugin `{}`: listed twice", slot.name()));
                continue;
            }
            names.push(slot.name());
        }
        match open(slot, want, reg, cfg, &mut secrets) {
            Err(e) => problems.push(e),
            Ok((manifest, plugin)) => {
                let (name, checks_only) = (slot.name().to_string(), slot.checks_only);
                all_names.push(name.clone());
                match plugin {
                    Plugin::Loop(b) => the_loop = Some(b),
                    Plugin::Policy(b) => policy = Some(b),
                    Plugin::Store(b) => store = Some(b),
                    Plugin::Snapshot(b) => snapshot = Some(b),
                    Plugin::Tool(b) => tools.push(NamedToolSet { name, tools: Box::new(Single(b)), checks_only }),
                    Plugin::Tools(b) => tools.push(NamedToolSet { name, tools: b, checks_only }),
                }
                lineup.push(manifest);
            }
        }
    }
    for m in &lineup {
        for need in &m.needs {
            let mut have = lineup.iter().filter(|p| p.contract == need.contract).peekable();
            if have.peek().is_none() {
                problems.push(format!(
                    "{} plugin `{}`: needs a {} plugin ({} {}), and the config has none",
                    m.contract, m.id, need.contract, need.contract, need.version
                ));
            }
            for p in have.filter(|p| !p.version.satisfies(need.version)) {
                problems.push(format!(
                    "{} plugin `{}`: needs {} {}, but `{}` speaks {}",
                    m.contract, m.id, need.contract, need.version, p.id, p.version
                ));
            }
        }
    }
    // Short values are settings, not keys, and hiding them would garble ordinary text.
    secrets.retain(|s| s.len() >= 8);
    match (the_loop, policy, store) {
        (Some(l), Some(policy), Some(store)) if problems.is_empty() => {
            let about = cfg.about.clone();
            Ok(PluginSet {
                project: cfg.dir.clone(),
                lineup,
                names: all_names,
                r#loop: l,
                policy,
                store,
                snapshot,
                tools,
                secrets,
                about,
                withdrawn: vec![],
            })
        }
        // A registry entry whose `make` returns another kind of plugin than its manifest says.
        _ if problems.is_empty() => Err(vec!["a built-in plugin is registered under the wrong contract".into()]),
        // A server can repeat its key in what it says about itself.
        _ => Err(problems.iter().map(|p| scrub(p, &secrets)).collect()),
    }
}

/// Just the store, for reading a trace without waking the other plugins.
pub fn open_store(cfg: &Config, reg: &Registry) -> Result<Box<dyn StorePlugin>, Problems> {
    match open(&cfg.store, Contract::Store, reg, cfg, &mut vec![]) {
        Ok((_, Plugin::Store(s))) => Ok(s),
        Ok(_) => Err(vec![format!("store plugin `{}` is registered under the wrong contract", cfg.store.id)]),
        Err(e) => Err(vec![e]),
    }
}

/// Just the snapshots, for taking file changes back without waking the other plugins.
pub fn open_snapshot(cfg: &Config, reg: &Registry) -> Result<Box<dyn SnapshotPlugin>, Problems> {
    let slot = cfg
        .snapshot
        .as_ref()
        .ok_or_else(|| vec!["this config has no [snapshot] plugin, so nothing was remembered".into()])?;
    match open(slot, Contract::Snapshot, reg, cfg, &mut vec![]) {
        Ok((_, Plugin::Snapshot(s))) => Ok(s),
        Ok(_) => Err(vec![format!("snapshot plugin `{}` is registered under the wrong contract", slot.id)]),
        Err(e) => Err(vec![e]),
    }
}
