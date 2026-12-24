//! The project as its files are now. Each request reads them again, so a change to `harewire.toml` counts from the next request on,
//! and only if a person agreed to it.

use super::lock;
use crate::fork::{thought_with, worked_with};
use crate::project::Project;
use crate::{history, profiles, skills, trust};
use harewire_core::assembly::Slot;
use harewire_core::contract::Event;
use harewire_core::log::read_project;
use std::{path::PathBuf, sync::Mutex};

/// What was said on the command line. It holds for every session in the app.
#[derive(Clone, Default)]
pub struct Said {
    pub profile: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub allow: Vec<String>,
    pub checks: Vec<String>,
}

pub struct Source {
    file: PathBuf,
    said: Said,
    /// As it was when it could last be used. The log and snapshot locations stay the same from startup.
    last: Mutex<Project>,
    /// Skills that are not used, and why: all that was said about it until now, and how many of these a page has heard.
    notes: Mutex<(Vec<String>, usize)>,
}

/// What a request asks for. `None`: as the session had it, or as usual.
#[derive(Clone, Default)]
pub struct Wish {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// For a built-in database only the path locates it. An external program can use any of its settings.
fn same_place(a: &Slot, b: &Slot) -> bool {
    if a.id != b.id || a.command != b.command {
        return false;
    }
    if a.command.is_some() {
        return a.config == b.config && a.env == b.env;
    }
    a.config.as_ref().map(|c| &c["path"]) == b.config.as_ref().map(|c| &c["path"])
}

impl Source {
    /// `project` as the command line made it, trusted and all.
    pub fn new(project: Project, said: Said) -> Source {
        let file = project.file.clone();
        let project = Project { person: true, ..project };
        Source { file, said, last: Mutex::new(project), notes: Mutex::default() }
    }

    /// For looking only.
    pub fn last(&self) -> Project {
        lock(&self.last).clone()
    }

    /// The usual setup, for a new session. If the config cannot be used any more, as it was when it could.
    pub fn usual(&self) -> Project {
        self.read(None, &Wish::default(), None).unwrap_or_else(|_| self.last())
    }

    /// The setup for one more request in the session with these events. No events: for a new one.
    pub fn project(&self, events: &[Event], wish: &Wish) -> Result<Project, String> {
        let (profile, model) = worked_with(events);
        if !events.iter().any(|e| e.kind == "run.started") {
            return self.read(None, wish, None);
        }
        // The level that was picked, and the model it was picked for: another one gets the nearest that it has.
        let had = thought_with(events).zip(model.clone());
        let wish = Wish { model: wish.model.clone().or(model), effort: wish.effort.clone() };
        self.read(Some(profile.unwrap_or_else(|| profiles::PLAIN.into())), &wish, had)
    }

    /// As `Options::project_as` for the terminal, where a question can be asked. Here nobody can be. `had`: the level that the
    /// session was last worked on with.
    fn read(&self, profile: Option<String>, wish: &Wish, had: Option<(String, String)>) -> Result<Project, String> {
        let usual = profile.is_none();
        let mut project = Project::load(&self.file)?;
        {
            let old = &lock(&self.last).config;
            let new = &project.config;
            let same = match (&old.snapshot, &new.snapshot) {
                (Some(a), Some(b)) => same_place(a, b),
                (None, None) => true,
                _ => false,
            };
            if !same || !same_place(&old.store, &new.store) {
                return Err("The log or snapshots moved. Start `harewire app` again to use the new location.".into());
            }
        }
        trust::as_agreed(&project)?;
        let notes = skills::switch_on(&mut project)?;
        let mut said = lock(&self.notes);
        let new: Vec<_> = notes.into_iter().filter(|n| !said.0.contains(n)).collect();
        said.0.extend(new);
        drop(said);
        project.person = true;
        let profile = profile.or(self.said.profile.clone()).filter(|p| !p.eq_ignore_ascii_case(profiles::PLAIN));
        let model = wish.model.clone().or(self.said.model.clone().filter(|_| usual));
        match (profile, model) {
            (Some(profile), model) => {
                profiles::load(&project.file, &profile)?.apply(&profile, model.as_deref(), &mut project)?;
                trust::as_agreed(&project)?;
                profiles::no_borrowed_yes(&project, &read_project(&mut *history::store(&project)?)?.grants)?;
            }
            (None, Some(model)) => project.choose(&model)?,
            (None, None) => {}
        }
        let said = self.said.effort.clone().filter(|_| usual && wish.model.is_none());
        if let Some(effort) = wish.effort.clone().or(said) {
            project.set_effort(&effort)?;
        } else if let Some((effort, of)) = had {
            // The model can have other levels by now. That is no reason not to go on.
            project.wish_effort(&effort, &of);
        }
        project.allow.extend(self.said.allow.clone());
        project.checks.extend(self.said.checks.clone());
        if usual && wish.model.is_none() && wish.effort.is_none() {
            *lock(&self.last) = project.clone();
        }
        Ok(project)
    }

    /// What has to be said about skills, each thing once.
    pub fn notes(&self) -> Vec<String> {
        let mut said = lock(&self.notes);
        let (notes, heard) = &mut *said;
        let new = notes[*heard..].to_vec();
        *heard = notes.len();
        new
    }
}
