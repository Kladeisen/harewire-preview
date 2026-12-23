//! `loop.scripted`: plays a fixed list of steps. No model, no network, same result every time.

use harewire_core::contract::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Step {
    Say { say: String },
    Call { tool: String, args: Value },
}

pub struct Scripted(Vec<Step>);

impl Scripted {
    pub fn new(config: &Value) -> Result<Self, String> {
        Ok(Scripted(super::parse::<Config>(config)?.steps))
    }
}

impl LoopPlugin for Scripted {
    fn run(&mut self, job: &Job, host: &mut dyn Host) -> Result<String, LoopError> {
        let past = job.resume.clone().unwrap_or_default();
        let mut last = String::new();
        for (i, step) in self.0.iter().enumerate() {
            let call = format!("s{}", i + 1);
            // Finished before, or started before and nobody knows: either way it is not run again.
            if let Some(c) = past.calls.iter().find(|c| c.call == call) {
                last = c.output.clone();
                continue;
            }
            if past.saved.iter().any(|s| s["said"] == call.as_str()) {
                continue;
            }
            host.step()?;
            match step {
                Step::Say { say } => {
                    last = say.clone();
                    host.note(&json!({"text": say}))?;
                    host.save(&json!({"said": call}))?;
                }
                Step::Call { tool, args } => last = host.tool(&call, tool, args)?.output,
            }
        }
        Ok(last)
    }
}
