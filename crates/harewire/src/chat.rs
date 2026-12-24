//! `harewire` on its own: a conversation. Each message is one more request in the same run, so the whole chat
//! is one log, survives closing the window, and can be taken up again with another model or loop.

use crate::catalogue;
use crate::copies::Copy;
use crate::fork::{moved, setup_for};
use crate::history::{self, asked, find_run, take_back};
use crate::profiles::PLAIN;
use crate::project::Project;
use crate::screen::{Screen, money, tokens};
use crate::setup::build;
use crate::term;
use harewire_core::assembly::PluginSet;
use harewire_core::contract::Event;
use harewire_core::frontend::Frontend;
use harewire_core::log::{PROJECT, Spent, latest_request, numbered};
use harewire_core::proc::{Cancel, RunLock, cancel_on_ctrl_c};
use harewire_core::run::{self, Checked, Outcome, Status};
use harewire_core::stdio::clip;
use std::path::PathBuf;

const HELP: &str =
    "  /model [name]     which model, or switch to another one; /model go/glm-5.4 high also says how hard it thinks
  /effort [level]   how hard it thinks, or change that; default: as the config says
  /check [command]  run this project's checks, or this command, until they pass
  /diff             the whole copy's plan, or the last request with file changes
  /undo             take those changes back; again for the request before
  /cost             tokens and money so far
  /sessions         earlier work    /resume [number]  go on with it
  /new              start over with an empty conversation
  /exit             leave (the chat is kept)
  Ctrl+C stops the work, not the chat. Pasted lines stay together as one message.";

pub struct Chat {
    project: Project,
    plugins: PluginSet,
    /// The folder this conversation works in, including a task's own workspace.
    place: PathBuf,
    /// Nobody removes that copy while we are in it.
    _hold: Option<RunLock>,
    /// The run this conversation lives in, once something was said.
    run: Option<String>,
    screen: Screen,
    cancel: Cancel,
}

enum Then {
    Go,
    Leave,
}

/// Where a conversation works.
pub(crate) fn workspace(project: &Project, events: &[Event]) -> PathBuf {
    latest_request(events)
        .first()
        .and_then(|e| e.data["task"]["workspace"].as_str())
        .map_or_else(|| project.config.dir.clone(), PathBuf::from)
}

impl Chat {
    pub fn open(project: Project, run: Option<String>) -> Result<Chat, String> {
        let events = run.as_ref().map_or(Ok(vec![]), |run| history::store(&project)?.events(run))?;
        let (inside, _hold) = setup_for(&project, &events)?;
        let place = workspace(&project, &events);
        let plugins = build(&inside)?;
        let cancel = Cancel::default();
        term::hear_ctrl_c();
        cancel_on_ctrl_c(&cancel);
        let screen = Screen::on(&project.file);
        Ok(Chat { project, plugins, place, _hold, run, screen, cancel })
    }

    /// Another conversation, or another model. The plugins only start again if that makes a difference.
    fn turn_to(&mut self, run: Option<String>, again: bool) -> Result<(), String> {
        let events = run.as_ref().map_or(Ok(vec![]), |run| self.plugins.store.events(run))?;
        let (project, hold) = setup_for(&self.project, &events)?;
        let place = workspace(&self.project, &events);
        if again || place != self.place {
            (self.plugins, self.place) = (build(&project)?, place);
        }
        (self.run, self._hold) = (run, hold);
        Ok(())
    }

    /// Go on with another model or level, or stay as it was if that does not work.
    fn change(&mut self, how: impl FnOnce(&mut Project) -> Result<(), String>) -> Result<(), String> {
        let before = self.project.clone();
        let done = how(&mut self.project).and_then(|()| self.turn_to(self.run.clone(), true));
        done.map_err(|e| {
            self.project = before;
            format!("still on {}: {e}", self.project.model_line())
        })
    }

    fn say_other_effort(&self) {
        if let Some(line) = self.project.other_effort() {
            println!("  {}", term::safe(&line));
        }
    }

    fn show_where_we_are(&mut self) -> Result<(), String> {
        let folder = self.place.file_name().unwrap_or_default().to_string_lossy().to_string();
        let copy = if self._hold.is_some() { " (a copy)" } else { "" };
        let profile =
            if self.project.profile == PLAIN { String::new() } else { format!(" · profile {}", self.project.profile) };
        let line = format!("{} · {folder}{copy}{profile}", self.project.model_line());
        println!("{} {}", self.screen.bold("harewire"), self.screen.dim(&format!("· {line} · /help")));
        let Some(run) = self.run.clone() else {
            if let Ok(last) = find_run(&mut *self.plugins.store, "last") {
                let events = self.plugins.store.events(&last)?;
                println!(
                    "{}",
                    self.screen.dim(&format!("last time: {}   /resume goes on with it", clip(&asked(&events), 60)))
                );
            }
            return Ok(());
        };
        // The last exchange, so the person knows where it was.
        let events = self.plugins.store.events(&run)?;
        let said = |kind: &str| events.iter().rfind(|e| e.kind == kind);
        let last = said("message").filter(|e| e.data["from"] == "person").or(events.first());
        let goal = last.and_then(|e| e.data["task"]["goal"].as_str()).unwrap_or_default();
        println!("{}", self.screen.dim(&format!("> {}", clip(&term::safe(goal), 500))));
        self.screen.remind_of_stop(&events);
        match said("run.finished").filter(|e| last.is_none_or(|l| e.seq > l.seq)) {
            Some(e) => println!("{}", clip(&term::safe(e.data["text"].as_str().unwrap_or_default()), 2000)),
            None => println!(
                "{}",
                self.screen.dim("This was cut off in the middle. Press Enter to let it go on, or say something else.")
            ),
        }
        Ok(())
    }

    /// A conversation that begins with something harewire says for the person.
    pub fn begin_with(&mut self, text: &str) -> Result<(), String> {
        self.show_where_we_are()?;
        self.send(text, None)?;
        self.listen()
    }

    pub fn talk(&mut self) -> Result<(), String> {
        self.show_where_we_are()?;
        self.listen()
    }

    fn listen(&mut self) -> Result<(), String> {
        loop {
            self.cancel.reset();
            term::idle(true);
            let ask = format!("\n{} ", self.screen.paint("\x1b[36m", ">"));
            let text = term::line(&ask);
            term::idle(false);
            let Some(text) = text else { return Ok(()) };
            let result = match text.strip_prefix('/') {
                // A path or a regular expression can start with a slash too, but then more follows.
                Some(command)
                    if !command.contains('/') || ["check ", "model "].iter().any(|c| command.starts_with(c)) =>
                {
                    self.command(command)
                }
                _ if text.is_empty() => self.go_on().map(|()| Then::Go),
                _ => self.send(&text, None).map(|()| Then::Go),
            };
            match result {
                Ok(Then::Go) => {}
                Ok(Then::Leave) => return Ok(()),
                Err(e) => println!("  {}", self.screen.paint("\x1b[31m", &term::safe(&e))),
            }
        }
    }

    fn send(&mut self, text: &str, checks: Option<Vec<String>>) -> Result<(), String> {
        // In a chat most messages are questions. Checks run when asked for.
        let task = self.project.task_in(text, &self.place, checks.as_deref().unwrap_or_default())?;
        println!();
        let cancel = self.cancel.clone();
        let outcome = match self.run.clone() {
            None => run::start(&mut self.plugins, task, cancel, &mut self.screen),
            Some(run) => run::say(&mut self.plugins, &run, task, cancel, &mut self.screen),
        }?;
        self.end(outcome)
    }

    /// An empty message only means something when the last request was cut off.
    fn go_on(&mut self) -> Result<(), String> {
        let Some(run) = self.run.clone() else { return Ok(()) };
        let events = self.plugins.store.events(&run)?;
        let finished = events.iter().rfind(|e| e.kind == "run.finished" || e.kind == "message");
        match finished {
            Some(e) if e.kind == "run.finished" && ["done", "budget"].iter().any(|s| e.data["status"] == *s) => Ok(()),
            _ => {
                println!();
                let outcome =
                    resume(&self.project, &events, &mut self.plugins, &run, self.cancel.clone(), &mut self.screen)?;
                self.end(outcome)
            }
        }
    }

    fn end(&mut self, o: Outcome) -> Result<(), String> {
        let events = self.plugins.store.events(&o.run)?;
        self.screen.ending(&o, &events);
        if o.status == Status::Budget {
            println!("{}", self.screen.dim("  Say \"go on\" to give it another round with a fresh budget."));
        }
        self.run = Some(o.run);
        Ok(())
    }

    fn command(&mut self, command: &str) -> Result<Then, String> {
        let (name, rest) = command.split_once(' ').map_or((command, ""), |(a, b)| (a, b.trim()));
        match (name, rest) {
            ("help" | "h" | "?", _) => println!("{HELP}"),
            ("exit" | "quit" | "q", _) => return Ok(Then::Leave),
            ("new" | "clear", _) => {
                self.turn_to(None, false)?;
                println!("  A new conversation. The old one is kept: /sessions");
            }
            ("model", "") => {
                let now = self.project.model.as_deref();
                let own = self.project.names();
                for name in own.iter().copied().chain(now.filter(|name| !own.contains(name))) {
                    let mark = if now == Some(name) { ">" } else { " " };
                    println!("  {mark} {name}  {}", self.screen.dim(&self.project.models[name].model));
                }
                let more = "All that their providers have: `harewire models` in another window. Pick one: /model go/glm-5.4 high";
                println!("  {}", self.screen.dim(more));
            }
            ("model", words) => {
                // A name in the config can have spaces in it.
                let (name, level) = match words.rsplit_once(char::is_whitespace) {
                    Some((name, level)) if !self.project.models.contains_key(words) => (name.trim(), Some(level)),
                    _ => (words, None),
                };
                self.change(|project| {
                    project.choose(name)?;
                    level.map_or(Ok(()), |level| project.set_effort(catalogue::typed(level)).map(|_| ()))
                })?;
                println!("  Now talking to {}. It knows this conversation.", self.project.model_line());
                self.say_other_effort();
            }
            ("effort", "") => {
                let used = Some(self.project.effort()).filter(|level| !level.is_empty());
                let model = self.project.model_line();
                println!(
                    "  {model}: {}",
                    used.map_or("no effort level is set".into(), |level| format!("effort {level}"))
                );
                match self.project.effort_levels() {
                    Some(levels) if levels.is_empty() => println!("  It has no effort levels."),
                    Some(levels) => println!("  It has: {}", levels.join(", ")),
                    None => println!("  I do not know which levels it has. Usual are: low, medium, high"),
                }
            }
            ("effort", level) => {
                self.change(|project| project.set_effort(catalogue::typed(level)).map(|_| ()))?;
                match self.project.effort() {
                    level if level.is_empty() => println!("  No effort level is set now."),
                    level => println!("  Effort {level} from now on."),
                }
                self.say_other_effort();
            }
            ("check", command) => {
                let checks = if command.is_empty() { self.project.checks.clone() } else { vec![command.to_string()] };
                if checks.is_empty() {
                    return Err(
                        "this project has no `checks` in harewire.toml. Say which command: /check cargo test".into()
                    );
                }
                let text = "Make sure the checks pass. Run them, fix what fails, and stop when they pass.";
                self.send(text, Some(checks))?;
            }
            ("diff", _) => match &self.run {
                Some(run) => history::show_changes(&self.project, run, &self.screen)?,
                None => println!("  Nothing was done yet."),
            },
            ("undo", rest) => match &self.run {
                Some(run) => println!("  {}", take_back(&self.project, run, rest == "--unsure")?),
                None => println!("  Nothing was done yet."),
            },
            ("cost", _) => match &self.run {
                Some(run) => {
                    let spent = Spent::of(&self.plugins.store.events(run)?);
                    let cached = (spent.cached * 100).checked_div(spent.input).unwrap_or(0);
                    println!(
                        "  {} model calls, {} ({} out, {cached}% of the input was cached), {}",
                        spent.calls,
                        tokens(spent.tokens()),
                        tokens(spent.output),
                        money(spent.cost())
                    );
                }
                None => println!("  Nothing was spent yet."),
            },
            ("sessions" | "runs", _) => history::runs(&self.project, 15, &self.screen)?,
            ("resume", which) => {
                let which = if which.is_empty() { "last" } else { which };
                let run = find_run(&mut *self.plugins.store, which)?;
                self.turn_to(Some(run), false)?;
                self.show_where_we_are()?;
            }
            (other, _) => return Err(format!("there is no /{}. /help shows what there is", clip(other, 40))),
        }
        Ok(Then::Go)
    }
}

/// Use today's profile with the saved task. Keep practice checks out of the instructions as in the original try.
pub fn resume(
    project: &Project,
    events: &[Event],
    plugins: &mut PluginSet,
    run: &str,
    cancel: Cancel,
    frontend: &mut dyn Frontend,
) -> Result<Outcome, String> {
    // A resume keeps the saved budget, even if harewire.toml or the chosen model has changed.
    let _hold;
    if let Some(name) = &project.model
        && project.models[name].price.is_none()
    {
        // The core takes this same thread's Windows mutex again when it resumes the request.
        _hold = RunLock::take(run)?;
        let saved = plugins.store.events(run)?;
        if latest_request(&saved).first().is_some_and(|e| e.data["task"]["max_usd"].is_number()) {
            return Err(format!(
                "this request has a money budget, but the price of `{name}` is not known. Pick another model"
            ));
        }
    }
    let copy = Copy::of_run(events.first());
    let practice = match copy.as_ref().and_then(|c| c.comparison) {
        Some(n) => plugins
            .store
            .events(PROJECT)?
            .iter()
            .filter(|e| e.kind == "comparison.started")
            .nth(n.saturating_sub(1) as usize)
            .is_none_or(|e| e.data["part"].is_object()),
        None => false,
    };
    let forked = events.first().is_some_and(|e| e.data["from"]["events"].as_u64().unwrap_or(0) > 0);
    let withdrawn = plugins.withdrawn.clone();
    run::resume_with(plugins, run, cancel, frontend, |task| {
        let checks = task.checks.iter().filter(|_| !practice).map(|c| c.name.clone()).collect::<Vec<_>>();
        let grants = task.grants.iter().filter(|g| !withdrawn.contains(g)).cloned().collect();
        let mut told = project.tell(&task.workspace, &checks, (!project.person).then_some(&grants));
        if let Some(copy) = copy.filter(|_| forked) {
            told += &moved(&copy.of, &copy.folder);
        }
        Some(told)
    })
}

/// One more message in a conversation, from one command: for a script, or for an app that shows the conversation itself. As in the
/// open chat it works where the run works, and runs only the checks that are named now.
pub fn one_more(project: &Project, run: &str, text: &str, checks: &[String]) -> Result<Outcome, String> {
    let events = history::store(project)?.events(run)?;
    let (inside, _hold) = setup_for(project, &events)?;
    let task = project.task_in(text, &workspace(project, &events), checks)?;
    once(&inside, |plugins, cancel, frontend| run::say(plugins, run, task, cancel, frontend))
}

/// Run one request and show it. Returns the outcome after the closing line.
pub fn once(
    project: &Project,
    go: impl FnOnce(&mut PluginSet, Cancel, &mut dyn Frontend) -> Result<Outcome, String>,
) -> Result<Outcome, String> {
    let mut plugins = build(project)?;
    let cancel = Cancel::default();
    term::hear_ctrl_c();
    cancel_on_ctrl_c(&cancel);
    let mut screen = Screen::on(&project.file);
    let o = go(&mut plugins, cancel, &mut screen)?;
    let events = plugins.store.events(&o.run)?;
    // Streamed already if somebody watches. Otherwise the answer, and only that, is the output.
    if !std::io::IsTerminal::is_terminal(&std::io::stdout()) && o.status == Status::Done {
        println!("{}", o.text);
    }
    screen.ending(&o, &events);
    if !screen.would_help.is_empty() {
        eprintln!("  Some calls needed your OK and nobody was here. These would allow them beforehand:");
        for grant in screen.would_help.iter().take(3) {
            // Quotes inside quotes come out differently in every shell. In the config they do not.
            match grant.contains(['"', '%']) {
                false => eprintln!("    --allow \"{grant}\""),
                true => eprintln!("    allow = ['{grant}']   in harewire.toml"),
            }
        }
    }
    // By its number: when several things run at once, `last` can be another one.
    let all = numbered(&mut *plugins.store).unwrap_or_default(); // a 1.0 store cannot count
    let which = all.iter().position(|r| *r == o.run).map_or(o.run.clone(), |n| (n + 1).to_string());
    let next = match o.status {
        Status::Cancelled | Status::Failed => {
            format!("Go on with it: harewire resume {which} · or talk about it: harewire chat {which}")
        }
        Status::Budget => format!("Give it another round: harewire chat {which} \"go on\""),
        Status::Done => format!("Say more: harewire chat {which} \"…\""),
    };
    eprintln!("  {}", screen.dim(&next));
    if o.checked == Checked::Failed && project.config.snapshot.is_some() {
        eprintln!(
            "  {}",
            screen.dim("Find out on copies what would make a job like this go right: harewire practice last")
        );
    }
    if Copy::of_run(events.first()).is_some() {
        eprintln!(
            "  {}",
            screen.dim("This was done in a copy. Look: harewire diff · bring it into the project: harewire apply")
        );
    }
    Ok(o)
}
