//! The person's side of a run: what they see and what they are asked. A terminal is one, a page in a
//! browser can be another, and a test can be a third. The core never decides on the person's behalf:
//! where nobody answers, the answer is no.

use crate::contract::*;
use crate::proc::Stop;
use serde_json::Value;
use std::path::Path;

/// A tool call waiting for a yes. `args` is exactly what will run.
pub struct Question<'a> {
    pub call: &'a str,
    pub tool: &'a str,
    pub effect: Effect,
    pub args: &'a Value,
    /// The value of the tool's `subject` argument, such as the command line.
    pub subject: Option<&'a str>,
    pub workspace: &'a Path,
    /// What the tool proposes to change, if it offers a preview.
    pub preview: Option<Result<Preview, String>>,
    /// Why the policy did not decide this alone.
    pub why: &'a str,
    /// What "this session" and "this project" would cover, in words. Empty if only this one call can be answered.
    pub covers: &'a str,
    /// What the call wants besides the workspace, in one word. Empty: nothing, it stays in the fence. None: there is no fence.
    pub needs: Option<&'a str>,
    /// What `Wider` would cover. Empty if there is no such answer.
    pub wider: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// This call and no other.
    Once,
    /// Everything `covers` says, until the run ends.
    Run,
    /// The same, in every run of this project until it is taken away.
    Project,
    /// Everything `wider` says, in every run of this project until it is taken away.
    Wider,
    /// With a word for the model about what to do instead, if any.
    No(String),
    /// There was nobody to ask.
    Nobody,
}

/// Tools of a plugin that are not what a person agreed to before.
pub struct ToolNews<'a> {
    pub plugin: &'a str,
    /// (tool id, what it says now)
    pub new: Vec<(String, ToolSpec)>,
    /// (tool id, what it said, what it says now)
    pub changed: Vec<(String, Value, ToolSpec)>,
}

pub trait Frontend {
    /// Called with every event right after it is committed.
    fn event(&mut self, e: &Event);
    /// Text as it arrives. Not stored.
    fn live(&mut self, _: &Live) {}
    /// Must return soon after `stop.cancel` is set. The time budget waits for the answer.
    fn ask(&mut self, _: &Question, _: &Stop) -> Answer {
        Answer::Nobody
    }
    /// May these tools be used? Until then they are left out, and the model never reads their new text.
    fn agree(&mut self, _: &ToolNews, _: &Stop) -> bool {
        false
    }
}

/// Just watching.
impl<F: FnMut(&Event)> Frontend for F {
    fn event(&mut self, e: &Event) {
        self(e)
    }
}
