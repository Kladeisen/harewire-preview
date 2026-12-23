//! Built-in plugins. To add one: write it in its own file, then add one line to `registry`.

pub mod files;
mod mcp;
mod native;
pub mod policies;
mod scripted;
pub mod shell;
mod skill;
mod snapshot;
mod stores;

use harewire_core::assembly::Registry;
use harewire_core::contract::{Contract, Manifest, Need, Plugin, Version};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub fn registry() -> Registry {
    use Contract::*;
    let mut r = Registry::default();
    let needs_tools = vec![Need { contract: Tool, version: Version(1, 0) }];
    r.add(manifest("loop.native", Loop, 3), |c, g| Ok(Plugin::Loop(Box::new(native::Native::new(c, g)?))));
    r.add(Manifest { needs: needs_tools, ..manifest("loop.scripted", Loop, 0) }, |c, _| {
        Ok(Plugin::Loop(Box::new(scripted::Scripted::new(c)?)))
    });
    r.add(manifest("file.read", Tool, 1), |c, _| Ok(Plugin::Tool(Box::new(files::Read::new(files::Closed::new(c)?)))));
    r.add(manifest("file.list", Tool, 1), |c, _| Ok(Plugin::Tool(Box::new(files::List(files::Closed::new(c)?)))));
    r.add(manifest("file.search", Tool, 1), |c, _| Ok(Plugin::Tool(Box::new(files::Search(files::Closed::new(c)?)))));
    r.add(manifest("file.edit", Tool, 1), |c, g| {
        Ok(Plugin::Tool(Box::new(files::Edit::new(g, files::Closed::new(c)?))))
    });
    r.add(manifest("file.write", Tool, 1), |c, g| {
        Ok(Plugin::Tool(Box::new(files::Write::new(g, files::Closed::new(c)?))))
    });
    r.add(manifest("shell", Tool, 1), |c, _| Ok(Plugin::Tools(Box::new(parse::<shell::Shell>(c)?))));
    r.add(manifest("skill", Tool, 1), |c, _| Ok(Plugin::Tools(Box::new(skill::Skills::new(c)?))));
    r.add(manifest("mcp", Tool, 1), |c, g| Ok(Plugin::Tools(Box::new(mcp::Mcp::new(c, g)?))));
    r.add(manifest("policy.ask", Policy, 1), |c, _| bare(c, Plugin::Policy(Box::new(policies::AskFirst))));
    r.add(manifest("policy.grants", Policy, 0), |c, _| bare(c, Plugin::Policy(Box::new(policies::Grants))));
    r.add(manifest("policy.readonly", Policy, 0), |c, _| bare(c, Plugin::Policy(Box::new(policies::ReadOnly))));
    r.add(manifest("store.sqlite", Store, 2), |c, g| Ok(Plugin::Store(Box::new(stores::Sqlite::open(c, g)?))));
    r.add(manifest("store.memory", Store, 2), |c, _| bare(c, Plugin::Store(Box::new(stores::Memory::default()))));
    r.add(manifest("snapshot.local", Snapshot, 2), |c, g| Ok(Plugin::Snapshot(Box::new(snapshot::Local::open(c, g)?))));
    r
}

/// For a plugin without settings: refuse config rather than ignore it.
fn bare(config: &Value, plugin: Plugin) -> Result<Plugin, String> {
    if config.as_object().is_some_and(|c| c.is_empty()) { Ok(plugin) } else { Err("takes no `config`".into()) }
}

/// Speaks version 1.`minor` of its contract.
fn manifest(id: &str, contract: Contract, minor: u16) -> Manifest {
    Manifest { id: id.into(), contract, version: Version(1, minor), needs: vec![] }
}

/// Read a plugin's `config`, or a tool's arguments, into a typed struct.
fn parse<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|e| e.to_string())
}
