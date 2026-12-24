use harewire::chat::{Chat, once, one_more, resume};
use harewire::fork::{fork, in_a_copy, setup_for, thought_with, worked_with};
use harewire::history::{self, find_run};
use harewire::plugins::registry;
use harewire::project::{FILE, Project, find, load_task_with};
use harewire::screen::Screen;
use harewire::setup::{self, build};
use harewire::{app, catalogue, compare, copies, practice, profiles, show, skills, term, trust};
use harewire_core::{
    assembly::open_store,
    contract::Event,
    log::{numbered, read_project},
    proc::{Cancel, cancel_on_ctrl_c, contain_self},
    run::{self, Outcome, Status},
};
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str = "harewire: an agent harness made of plugins

  harewire                      talk; /help inside shows more
  harewire \"do this\"            do one thing and stop
  harewire app                  the same in a window, with all sessions of this folder side by side
  harewire init [plan]          set this folder up: go, commandcode or local
  harewire doctor               what is wrong and how to fix it

  harewire sessions [--all]     earlier work, the last used first
  harewire show [session]       what happened, step by step
  harewire diff [session]       what it changed in files
  harewire undo [session]       take its file changes back (--unsure: also those that somebody else may have made)
  harewire chat [session]       go on with a conversation
  harewire chat <session> \"…\"   say one more thing in it and stop
  harewire resume [session]     let a session that was cut off go on
  harewire allowed              what runs without asking (--forget <number>)

  harewire fork <session> [\"…\"]  try again from before its last request, or --at <step>, in a copy
  harewire --copy \"do this\"     work in a copy; nothing in the project changes
  harewire apply [session]      bring what a session did in its copy into the project
  harewire copies               the copies there are (--remove <id> or all)
  harewire models               the models you can pick, with effort levels and prices (--refresh: get the newest list)
  harewire profiles             other ways to work, from profiles/<name>.toml
  harewire skills [name]        notes on how to do one kind of job, from skills/<name>; also: on, off, remove
  harewire compare \"…\"          the same task with several profiles (--profiles a,b); only checks say who won
  harewire practice <session> …  a job went wrong: find out on copies what would have helped, and keep that
  harewire practice             what was practised; --go-on [number] finishes one, --forget <number> removes its copies
  harewire compare [number]     earlier comparisons; --go-on finishes one, --forget removes its copies

  harewire run <task.toml>      run a task from a file, printing every event
  harewire plugins              the plugins in this config, or all built-in ones
  harewire key <NAME>           store a key for this Windows user (--forget)

A session is its number from `harewire sessions`, which never changes, or the start of its id, or `last`:
the one where something last happened, the tries of comparisons aside. That is also the one meant if you name none.

  --model <name>     another model, for this time: one from the config, or go/glm-5.4 as `harewire models` lists it
  --effort <level>   how hard it thinks, for this time: a level that `harewire models` shows, or default
  --allow <grant>    let this run without asking, e.g. \"file.*\" or \"shell = cargo test\" (can be repeated)
  --check <command>  must succeed before the work counts as done (can be repeated)
  --profile <name>   with this profile instead of the plain setup
  --config <file>    instead of harewire.toml in this folder or above
  --trust            I know this folder's harewire.toml and agree to what it does, now and later

For compare: --tries <n> of each profile (3), --usd <most> for all of it, --at-once <n> (3), --json,
and --from <session> [--at <step>] to start from the middle of an earlier session. Later: compare <number>
--go-on, with more --tries or another --usd if you like.

For practice: --usd <most> for all of it, --tries, --at-once, --check, --scripts (proposals may bring Python scripts, which
run in the copies), --teach (write notes also if a setting is enough), --improver <model or setting>, --from-step (try from
the step where it went wrong, not from the start), --json.

For app: --no-window (only print the address), --port <n> (instead of a free one). --profile, --model, --allow and --check then
hold for every new request in it.

Exit code: 0 done, 1 it ran and did not finish, 2 it never started.";

/// The words that are commands. A request that starts with one of them needs quotes.
const COMMANDS: &[&str] = &[
    "init", "doctor", "app", "sessions", "runs", "show", "trace", "diff", "undo", "chat", "resume", "allowed", "run",
    "plugins", "key", "help", "fork", "apply", "copies", "profiles", "compare", "try", "skills", "practice", "models",
];

fn main() -> ExitCode {
    match cli() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("harewire: {}", term::safe(&e));
            ExitCode::from(2)
        }
    }
}

#[derive(Default)]
struct Options {
    config: Option<PathBuf>,
    model: Option<String>,
    effort: Option<String>,
    refresh: bool,
    allow: Vec<String>,
    checks: Vec<String>,
    trust: bool,
    all: bool,
    unsure: bool,
    forget: bool,
    profile: Option<String>,
    copy: bool,
    at: Option<u64>,
    remove: Option<String>,
    profiles: Vec<String>,
    tries: Option<u32>,
    at_once: Option<usize>,
    usd: Option<f64>,
    from: Option<String>,
    go_on: bool,
    json: bool,
    teach: bool,
    scripts: bool,
    from_step: bool,
    improver: Option<String>,
    no_window: bool,
    port: Option<u16>,
    /// A model is going to work, so what it does not get has to be said.
    works: bool,
}

impl Options {
    /// The config, and a yes to it.
    fn plain(&self) -> Result<Project, String> {
        let file = self.config.clone().or_else(find);
        let file = file
            .ok_or(format!("there is no {FILE} in this folder or above it. Set this folder up with: harewire init"))?;
        let mut project = Project::load(&file)?;
        trust::check(&project, self.trust, &Screen::new())?;
        for note in skills::switch_on(&mut project)?.iter().filter(|_| self.works) {
            eprintln!("  {}", term::safe(note));
        }
        Ok(project)
    }

    fn project(&self) -> Result<Project, String> {
        self.project_as(&[])
    }

    /// With the profile, the model and the effort of an earlier session, unless the command line names others.
    fn project_as(&self, events: &[Event]) -> Result<Project, String> {
        let (profile, model) = worked_with(events);
        // As with the model: a profile that is named now is tried as it is.
        let level = thought_with(events).zip(model.clone());
        let level = level.filter(|_| self.effort.is_none() && self.profile.is_none());
        let mut project = self.plain()?;
        // A profile that is named now brings its own model, or it would be tried with the one of another profile.
        let kept = model.filter(|_| self.model.is_none() && self.profile.is_none());
        if let Some(model) = kept.as_ref().filter(|m| self.works && project.model.as_ref() != Some(m)) {
            eprintln!("  With the model {}, as before. --model picks another.", term::safe(model));
        }
        let profile = self.profile.clone().or(profile).filter(|k| !k.eq_ignore_ascii_case(profiles::PLAIN));
        let model = self.model.clone().or(kept);
        match (profile, model) {
            (Some(profile), model) => {
                profiles::load(&project.file, &profile)?.apply(&profile, model.as_deref(), &mut project)?;
                trust::check(&project, self.trust, &Screen::new())?;
                profiles::no_borrowed_yes(&project, &read_project(&mut *history::store(&project)?)?.grants)?;
            }
            (None, Some(model)) => project.choose(&model)?,
            (None, None) => {}
        }
        if let Some(level) = &self.effort {
            project.set_effort(catalogue::typed(level))?;
        } else if let Some((level, of)) = level {
            project.wish_effort(&level, &of);
            if self.works && project.other_effort().is_none() {
                eprintln!("  With the effort {level}, as before. --effort picks another.");
            }
        }
        if let Some(line) = project.other_effort().filter(|_| self.works) {
            eprintln!("  {}", term::safe(&line));
        }
        project.allow.extend(self.allow.clone());
        project.checks.extend(self.checks.clone());
        Ok(project)
    }
}

/// Is one of the flags given that only some commands know? Better said than ignored.
fn out_of_place(o: &Options, words: &[&str]) -> Option<String> {
    let first = words.first().copied().unwrap_or_default();
    let command = if COMMANDS.contains(&first) { first } else { "" };
    if command == "resume" && (!o.allow.is_empty() || !o.checks.is_empty()) {
        return Some(
            "resume keeps the saved grants and checks. For --allow or --check use `harewire chat <session> \"…\"`"
                .into(),
        );
    }
    let flags = [
        (o.at.is_some(), "--at", &["fork", "compare"][..]),
        (o.copy, "--copy", &[""]),
        (o.remove.is_some(), "--remove", &["copies"]),
        (!o.profiles.is_empty(), "--profiles", &["compare"]),
        (o.tries.is_some(), "--tries", &["compare", "practice"]),
        (o.at_once.is_some(), "--at-once", &["compare", "practice"]),
        (o.usd.is_some(), "--usd", &["compare", "practice"]),
        (o.from.is_some(), "--from", &["compare"]),
        (o.go_on, "--go-on", &["compare", "practice"]),
        (o.json, "--json", &["compare", "practice"]),
        (o.teach, "--teach", &["practice"]),
        (o.scripts, "--scripts", &["practice"]),
        (o.from_step, "--from-step", &["practice"]),
        (o.improver.is_some(), "--improver", &["practice"]),
        (o.no_window, "--no-window", &["app"]),
        (o.port.is_some(), "--port", &["app"]),
        (o.profile.is_some(), "--profile", &["", "app", "chat", "fork", "resume", "run", "plugins"]),
        (o.refresh, "--refresh", &["models"]),
        // Practice says itself why not.
        (
            o.effort.is_some(),
            "--effort",
            &["", "app", "chat", "fork", "resume", "run", "plugins", "models", "compare", "practice"],
        ),
    ];
    let wrong = flags.into_iter().find(|(given, _, known)| *given && !known.contains(&command))?;
    let what = if command.is_empty() { "a request".into() } else { format!("`harewire {command}`") };
    Some(format!("{} means nothing for {what}. `harewire --help` shows what there is", wrong.1))
}

fn cli() -> Result<ExitCode, String> {
    let mut o = Options::default();
    let mut words: Vec<String> = vec![];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{a} needs {what}"));
        match a.as_str() {
            "--config" => o.config = Some(value("a file")?.into()),
            "--model" => o.model = Some(value("a name that `harewire models` shows")?),
            "--effort" => o.effort = Some(value("a level, such as high")?),
            "--refresh" => o.refresh = true,
            "--allow" => o.allow.push(value("a grant, such as \"file.*\"")?),
            "--check" => o.checks.push(value("a command")?),
            "--trust" => o.trust = true,
            "--all" => o.all = true,
            "--unsure" => o.unsure = true,
            "--forget" => o.forget = true,
            "--profile" => o.profile = Some(value("the name of a profile")?),
            "--copy" => o.copy = true,
            "--at" => o.at = Some(number("--at", &value("the number of a step")?, 1.0, 1e9)? as u64),
            "--remove" => o.remove = Some(value("the id of a copy, or `all`")?),
            "--profiles" => o.profiles.extend(value("names of profiles, such as a,b")?.split(',').map(str::to_string)),
            "--tries" => o.tries = Some(number("--tries", &value("a number")?, 1.0, 50.0)? as u32),
            "--at-once" => o.at_once = Some(number("--at-once", &value("a number")?, 1.0, 16.0)? as usize),
            "--usd" => o.usd = Some(number("--usd", &value("an amount in US dollars")?, 0.0, 1e6)?),
            "--from" => o.from = Some(value("a session")?),
            "--go-on" => o.go_on = true,
            "--teach" => o.teach = true,
            "--scripts" => o.scripts = true,
            "--from-step" => o.from_step = true,
            "--improver" => o.improver = Some(value("a model from [models], or a setting such as thinking")?),
            "--json" => o.json = true,
            "--no-window" => o.no_window = true,
            "--port" => o.port = Some(number("--port", &value("a number")?, 1.0, 65535.0)? as u16),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            "-V" | "--version" => {
                println!("harewire {}", env!("CARGO_PKG_VERSION"));
                return Ok(ExitCode::SUCCESS);
            }
            "--" => words.extend(args.by_ref()),
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option {flag}. `harewire --help` shows what there is"));
            }
            _ => words.push(a),
        }
    }
    contain_self().map_err(|e| format!("cannot contain child processes: {e}"))?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if let Some(why) = out_of_place(&o, &words) {
        return Err(why);
    }
    let first = words.first().copied().unwrap_or("chat");
    o.works =
        !COMMANDS.contains(&first) || ["app", "chat", "fork", "resume", "run", "compare", "practice"].contains(&first);
    let done = |ok: bool| Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE });
    let ended = |o: Outcome| Ok(if o.status == Status::Done { ExitCode::SUCCESS } else { ExitCode::FAILURE });
    // The session a command is about, the last one if none is named.
    let pick =
        |project: &Project, which: Option<&&str>| find_run(&mut *history::store(project)?, which.unwrap_or(&"last"));

    match words[..] {
        [] if o.copy => Err("say what to do in the copy: harewire --copy \"do this\"".into()),
        [] | ["chat"] | ["chat", _] => {
            let mut project = if words.is_empty() { o.project()? } else { o.plain()? };
            if words.get(1).is_some_and(|w| w.contains(char::is_whitespace)) {
                return Err(
                    "say in which conversation: harewire chat last \"…\", or its number from `harewire sessions`"
                        .into(),
                );
            }
            if !term::someone_is_here() {
                return Err("a chat needs a terminal. For one request: harewire \"do this\", and to go on with it: \
                     harewire chat <session> \"and this\""
                    .into());
            }
            let run = if words.is_empty() { None } else { Some(pick(&project, words.get(1))?) };
            if let Some(run) = &run {
                project = o.project_as(&history::store(&project)?.events(run)?)?;
            }
            Chat::open(project, run)?.talk()?;
            done(true)
        }
        ["app"] => {
            let project = o.project()?;
            let effort = o.effort.as_deref().map(catalogue::typed).map(str::to_string);
            let said = app::Said { profile: o.profile, model: o.model, effort, allow: o.allow, checks: o.checks };
            app::run(project, said, o.port.unwrap_or(0), !o.no_window)?;
            done(true)
        }
        ["chat", which, text] => {
            let project = o.plain()?;
            let run = pick(&project, Some(&which))?;
            let events = history::store(&project)?.events(&run)?;
            let project = o.project_as(&events)?;
            ended(one_more(&project, &run, text, &o.checks)?)
        }
        ["fork", which] | ["fork", which, _] => {
            let project = o.plain()?;
            let run = pick(&project, Some(&which))?;
            let events = history::store(&project)?.events(&run)?;
            let project = o.project_as(&events)?;
            ended(fork(&project, &o.checks, (&run, which), o.at, words.get(2).copied())?)
        }
        ["apply"] | ["apply", _] => {
            let project = o.plain()?;
            // An `apply` that was refused is not what the next one is about.
            let run = match words.get(1) {
                None | Some(&"last") => history::last_run(&mut *history::store(&project)?, true)?,
                which => pick(&project, which)?,
            };
            let all = numbered(&mut *history::store(&project)?).unwrap_or_default(); // a 1.0 store cannot count
            let name = all.iter().position(|r| *r == run).map_or(run.clone(), |n| (n + 1).to_string());
            println!("{}", copies::apply(&project, &run, &name, &Screen::new())?);
            done(true)
        }
        ["copies"] => {
            // Also from outside any project: they are all in one place.
            let project = if o.config.is_some() || find().is_some() { Some(o.plain()?) } else { None };
            match &o.remove {
                Some(which) => println!("{}", copies::clean(which, project.as_ref())?),
                None => copies::list(project.as_ref(), &Screen::new())?,
            }
            done(true)
        }
        ["models"] => {
            let mut fine = true;
            // Before the config is read: it may name a model that only the new list has.
            if o.refresh {
                match catalogue::refresh() {
                    Ok(true) => eprintln!("  The list of models was brought up to date."),
                    Ok(false) if catalogue::offline() => {
                        eprintln!("  Nothing was fetched, because HAREWIRE_OFFLINE is set.")
                    }
                    Ok(false) => eprintln!("  The list of models is up to date."),
                    Err(e) => {
                        fine = false;
                        eprintln!("  The list of models stays as it is: {}", term::safe(&e));
                    }
                }
            }
            catalogue::show(&o.project()?, &Screen::new());
            done(fine)
        }
        ["profiles"] => done(profiles::show(&o.plain()?, &Screen::new())),
        ["skills", ref rest @ ..] => done(skills::command(&o.plain()?, rest, o.trust, &Screen::new())?),
        ["try", folder] => done(compare::one_try(folder.as_ref())?),
        ["compare", ..] if o.at.is_some() && o.from.is_none() => {
            Err("--at says at which step of which session to begin, so it needs --from <session>".into())
        }
        ["compare"] if o.from.is_none() => {
            let new = !o.profiles.is_empty() || !o.checks.is_empty() || o.tries.is_some() || o.usd.is_some();
            if new || o.go_on || o.forget {
                return Err("say what the comparison is about: harewire compare \"do this\" --profiles a,b --check \"…\", or the number of a comparison".into());
            }
            compare::list(&o.plain()?, o.json, &Screen::new()).and_then(|()| done(true))
        }
        ["compare", n] if n.parse::<u64>().is_ok() && o.profiles.is_empty() && o.from.is_none() => {
            if !o.checks.is_empty()
                || !o.allow.is_empty()
                || o.model.is_some()
                || o.effort.is_some()
                || o.at_once.is_some()
            {
                return Err(
                    "a comparison keeps the checks, the model and what was allowed when it began. Start a new one for others"
                        .into(),
                );
            }
            if !o.go_on && (o.tries.is_some() || o.usd.is_some()) {
                return Err("--tries and --usd change this comparison only together with --go-on".into());
            }
            let (project, n) = (o.plain()?, n.parse().unwrap_or(0));
            match (o.go_on, o.forget) {
                (true, _) => done(compare::go_on(&project, n, o.usd, o.tries, o.trust, o.json, &Screen::new())?),
                (_, true) => {
                    println!("{}", compare::forget(&project, n)?);
                    done(true)
                }
                _ => compare::show(&project, n, o.json, &Screen::new()).and_then(|()| done(true)),
            }
        }
        ["compare"] | ["compare", _] => {
            let project = o.plain()?;
            let from = match &o.from {
                Some(which) => Some((pick(&project, Some(&which.as_str()))?, o.at)),
                None => None,
            };
            let effort = o.effort.as_deref().map(catalogue::typed).filter(|word| !word.is_empty());
            let effort = effort.map(catalogue::level).transpose()?;
            let ask = compare::Ask {
                goal: words.get(1).copied(),
                profiles: &o.profiles,
                tries: o.tries.unwrap_or(3),
                at_once: o.at_once.unwrap_or(3),
                checks: &o.checks,
                allow: &o.allow,
                usd: o.usd,
                model: o.model.as_deref(),
                effort: effort.as_deref(),
                from,
                trust: o.trust,
                json: o.json,
                own: &[],
                part: None,
                off: &[],
            };
            done(compare::start(&project, &ask, &Screen::new())?)
        }
        ["practice", ref which @ ..] => {
            let project = o.plain()?;
            let mut ask = practice::Ask {
                runs: vec![],
                checks: &o.checks,
                allow: &o.allow,
                usd: o.usd,
                tries: o.tries.unwrap_or(3),
                at_once: o.at_once.unwrap_or(3),
                improver: o.improver.as_deref(),
                teach: o.teach,
                scripts: o.scripts,
                from_step: o.from_step,
                trust: o.trust,
                json: o.json,
            };
            let count = |n: &&str| n.parse::<u64>().map_err(|_| format!("`{n}` is not the number of a practice"));
            let fixed = [
                (o.tries.is_some(), "--tries"),
                (o.at_once.is_some(), "--at-once"),
                (o.scripts, "--scripts"),
                (!o.checks.is_empty(), "--check"),
                (!o.allow.is_empty(), "--allow"),
            ];
            if o.model.is_some() || o.effort.is_some() {
                return Err("practice works with the model and the effort that the sessions had. For others, do the job with them first: harewire --model … --effort … \"…\"".into());
            }
            if let Some((_, flag)) = fixed.iter().find(|(given, _)| *given && o.go_on) {
                return Err(format!(
                    "{flag} cannot be changed for a practice that has begun, because its tries would not compare. Without it, it goes on"
                ));
            }
            match which {
                [] if o.go_on => done(practice::go_on(&project, None, &ask, &Screen::new())?),
                [n] if o.go_on => done(practice::go_on(&project, Some(count(n)?), &ask, &Screen::new())?),
                _ if o.go_on => Err("one practice at a time: harewire practice --go-on <number>".into()),
                [] if o.forget => Err("say which one: harewire practice --forget <number>".into()),
                all if o.forget => {
                    for n in all {
                        println!("{}", practice::forget(&project, count(n)?)?);
                    }
                    done(true)
                }
                [] => practice::list(&project, o.json, &Screen::new()).and_then(|()| done(true)),
                all => {
                    for which in all {
                        let run = pick(&project, Some(which))?;
                        if !ask.runs.contains(&run) {
                            ask.runs.push(run);
                        }
                    }
                    done(practice::start(&project, &ask, &Screen::new())?)
                }
            }
        }
        ["init"] | ["init", _] => done(setup::init(words.get(1).copied(), &mut Screen::new())?),
        ["doctor"] => done(setup::doctor(o.config.as_deref(), o.trust, &mut Screen::new())?),
        ["key", name] if o.forget => {
            let gone = harewire::keys::forget(name);
            println!("{}", if gone { "Forgotten." } else { "There was no such key." });
            done(gone)
        }
        ["key", name] => setup::store_key(name).and_then(|()| done(true)),
        ["sessions" | "runs"] => {
            history::runs(&o.project()?, if o.all { usize::MAX } else { 20 }, &Screen::new()).and_then(|()| done(true))
        }
        ["diff"] | ["diff", _] => {
            let project = o.project()?;
            history::show_changes(&project, &pick(&project, words.get(1))?, &Screen::new())?;
            done(true)
        }
        ["undo"] | ["undo", _] => {
            let project = o.project()?;
            println!("{}", history::take_back(&project, &pick(&project, words.get(1))?, o.unsure)?);
            done(true)
        }
        ["allowed"] | ["allowed", _] => {
            let which = words.get(1).copied();
            if which.is_some() != o.forget {
                return Err("say it like this: harewire allowed --forget <number>".into());
            }
            history::allowed(&o.project()?, which).and_then(|()| done(true))
        }
        ["run", file] if file.ends_with(".toml") => {
            let project = o.project()?;
            let mut extra = project.grants();
            extra.retain(|g| !project.allow.contains(g));
            extra.extend(o.allow);
            let mut task = load_task_with(file.as_ref(), extra, &o.checks)?;
            task.instructions = task.instructions.map(|told| project.and_more(told));
            let mut plugins = build(&project)?;
            traced(&o.config, |cancel, frontend| run::start(&mut plugins, task, cancel, frontend))
        }
        ["resume"] | ["resume", _] => {
            let project = o.plain()?;
            let run = pick(&project, words.get(1))?;
            let events = history::store(&project)?.events(&run)?;
            let (project, _hold) = setup_for(&o.project_as(&events)?, &events)?;
            Screen::new().remind_of_stop(&events);
            ended(once(&project, |plugins, cancel, frontend| {
                resume(&project, &events, plugins, &run, cancel, frontend)
            })?)
        }
        ["trace" | "show"] | ["trace" | "show", _] => {
            let project = o.project()?;
            let mut store = open_store(&project.config, &registry()).map_err(|p| p.join("; "))?;
            let id = find_run(&mut *store, words.get(1).unwrap_or(&"last"))?;
            let events = run::trace(&mut *store, &id)?;
            println!("session {id}");
            let shown: Vec<_> = events.iter().filter_map(|e| show::line(e, events[0].ts)).collect();
            println!("{}", shown.join("\n"));
            if shown.len() < events.len() {
                println!("({} entries kept for resume are not shown)", events.len() - shown.len());
            }
            done(true)
        }
        ["plugins"] => {
            if o.config.is_some() || find().is_some() {
                let project = o.project()?;
                setup::show_plugins(&build(&project)?, &project);
            } else {
                for m in registry().manifests() {
                    let needs: Vec<_> = m.needs.iter().map(|n| format!("needs {} {}", n.contract, n.version)).collect();
                    println!("{:<10}{:<18}{}  {}", m.contract, m.id, m.version, needs.join(", "));
                }
            }
            done(true)
        }
        // There is one text for all of it, so asking about one command is no mistake.
        ["help"] => {
            println!("{USAGE}");
            done(true)
        }
        ["help", which] if COMMANDS.contains(&which) => {
            println!("{USAGE}");
            done(true)
        }
        [first] | [first, _]
            if !COMMANDS.contains(&first)
                && let Some(meant) = COMMANDS.iter().find(|c| one_slip(first, c)) =>
        {
            // The old name still works, but nobody should learn it now.
            let meant = if *meant == "runs" { "sessions" } else { meant };
            Err(format!(
                "there is no command `{first}`. Did you mean `harewire {}`? If it is a request, put it in quotes",
                [&[meant], &words[1..]].concat().join(" ")
            ))
        }
        // One word that is not a command is more often a typing mistake than a request worth paying for.
        [word] if !word.contains(char::is_whitespace) && !COMMANDS.contains(&word) => Err(format!(
            "there is no command `{word}`. `harewire --help` shows what there is. If you mean it as a request, say a little more"
        )),
        [first, ..] if COMMANDS.contains(&first) => Err(format!(
            "I do not understand `harewire {}`. `harewire --help` shows how `{first}` works. If it is a request, put it in quotes",
            words.join(" ")
        )),
        _ => {
            let project = o.project()?;
            if o.copy {
                return ended(in_a_copy(&project, &words.join(" "))?);
            }
            let task = project.task(&words.join(" "))?;
            ended(once(&project, |plugins, cancel, frontend| run::start(plugins, task, cancel, frontend))?)
        }
    }
}

fn number(flag: &str, text: &str, least: f64, most: f64) -> Result<f64, String> {
    let n = text.trim_start_matches('$').parse::<f64>().ok().filter(|n| (least..=most).contains(n));
    n.ok_or(format!("{flag} needs a number from {least} to {most}, not `{text}`"))
}

/// `typed` is `word` with one letter too many, missing, wrong or swapped with its neighbour, but not the first.
fn one_slip(typed: &str, word: &str) -> bool {
    let (a, b) = (typed.as_bytes(), word.as_bytes());
    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[same..], &b[same..]);
    word.len() > 3
        && same > 0
        && match a.len() as i64 - b.len() as i64 {
            1 => &a[1..] == b,
            -1 => a == &b[1..],
            0 if a.is_empty() => false,
            0 => a[1..] == b[1..] || (a.len() > 1 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..]),
            _ => false,
        }
}

/// Run with Ctrl+C wired to cancel and every event printed as it is committed.
fn traced(
    config: &Option<PathBuf>,
    go: impl FnOnce(Cancel, &mut dyn harewire_core::frontend::Frontend) -> Result<Outcome, String>,
) -> Result<ExitCode, String> {
    let cancel = Cancel::default();
    cancel_on_ctrl_c(&cancel);
    let mut start = None;
    let outcome = go(cancel, &mut |e: &Event| {
        if let Some(line) = show::line(e, *start.get_or_insert(e.ts)) {
            println!("{line}");
        }
    })?;
    println!("session {}", outcome.run);
    if matches!(outcome.status, Status::Cancelled | Status::Failed) {
        let with = config.as_ref().map_or(String::new(), |c| format!(" --config {}", c.display()));
        println!("continue it with: harewire resume {}{with}", outcome.run);
    }
    Ok(if outcome.status == Status::Done { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

#[cfg(test)]
mod tests {
    use super::one_slip;

    #[test]
    fn a_slip_of_the_finger_is_told_from_another_word() {
        for (typed, word) in [
            ("shwo", "show"),
            ("docter", "doctor"),
            ("rnus", "runs"),
            ("sesions", "sessions"),
            ("session", "sessions"),
            ("undoo", "undo"),
            ("dif", "diff"),
        ] {
            assert!(one_slip(typed, word), "{typed}");
        }
        for (typed, word) in
            [("show", "show"), ("what", "chat"), ("that", "chat"), ("write", "init"), ("ran", "run"), ("", "init")]
        {
            assert!(!one_slip(typed, word), "{typed}");
        }
    }
}
