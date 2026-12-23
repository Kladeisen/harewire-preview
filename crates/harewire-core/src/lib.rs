//! Harewire's core: contracts, composition, budgets, the policy gate, the event log and processes
//! that cannot outlive it. It holds no model, provider or tool logic, and it cannot: the plugins
//! live in a crate that depends on this one, not the other way round.

pub mod contract;
mod host;
pub use host::digest;
pub mod assembly;
pub mod fence;
pub mod frontend;
pub mod log;
pub mod proc;
pub mod run;
pub mod stdio;
