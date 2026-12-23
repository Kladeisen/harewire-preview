//! Three policies over the same grants. All of them start from "no".
//!
//! How a grant reads is in docs/plugin-api.md, "Grants". Nothing here looks at what a tool says about itself to
//! say yes: `effect` can only make an answer stricter.

use harewire_core::contract::*;

/// Characters that make cmd.exe do more than run the one program a command line starts with.
const JOINERS: &[char] = &['&', '|', '<', '>', '^', '%', '!', '`', '\n', '\r'];

/// Does this command go to where harewire keeps its log and older files? The scripts of a skill that is off are in there too.
fn at_our_own(command: &str) -> bool {
    super::shell::flat(command).contains(".harewire")
}

/// Does this command go to the folder that skills lie in?
fn at_skills(command: &str) -> bool {
    let command = super::shell::flat(command);
    let part = |c: char| c.is_alphanumeric() || "_-.".contains(c);
    let named = command.match_indices("skills/").any(|(at, _)| !command[..at].trim_end_matches("./").ends_with(part));
    named || ["cd skills", "cd /d skills", "pushd skills"].iter().any(|to| command.contains(to))
}

/// The grant for every call of a tool that stays in the fence.
fn in_the_fence(tool: &str) -> String {
    format!("{tool} in the fence")
}

/// Does this one grant cover the call?
pub fn covers(grant: &str, ask: &Ask) -> bool {
    let stays = ask.needs == Some("");
    if stays && grant == in_the_fence(ask.tool) {
        return true;
    }
    // With a hole in the fence it is another matter: whoever allowed `shell` did not think of that. It has a name of its own.
    let opens = ask.needs.filter(|n| !n.is_empty());
    let name = opens.map_or(ask.tool.to_string(), |n| format!("{} with {n}", ask.tool));
    // `tool = text`: that subject, letter by letter.
    if let Some((tool, text)) = grant.split_once(" = ") {
        return tool == name && ask.subject == Some(text);
    }
    // A script in a skill runs after a yes to its bytes, and `python *` is not that. So nothing wider than one exact command
    // goes to where they lie. In the fence both places are closed, whatever a command names or does not name.
    let ours = |command| at_our_own(command) || at_skills(command) && crate::skills::is_home(ask.workspace);
    if !stays && ask.effect == Effect::Exec && ask.subject.is_some_and(ours) {
        return false;
    }
    // `tool: start*`: subjects that begin like that.
    if let Some((tool, pattern)) = grant.split_once(": ") {
        let Some(subject) = ask.subject.filter(|_| tool == name) else { return false };
        let Some(start) = pattern.strip_suffix('*') else { return pattern == subject };
        // Behind a harmless start anything can follow, so a joined command never fits a pattern.
        let plain = ask.effect != Effect::Exec || !subject.contains(JOINERS);
        // A pattern that names a folder is about that folder, and `..` leads out of it.
        let leaves = start.contains(['/', '\\']) && subject[start.len().min(subject.len())..].contains("..");
        return !start.is_empty() && subject.starts_with(start) && plain && !leaves;
    }
    match grant.strip_suffix('*') {
        // `file.*`, `docs/*`. A bare `*` or `fi*` covers nothing: too easy to mean something else.
        Some(start) => opens.is_none() && start.len() > 1 && start.ends_with(['.', '/']) && ask.tool.starts_with(start),
        None => grant == name,
    }
}

fn granted(ask: &Ask) -> bool {
    ask.grants.iter().any(|g| covers(g, ask))
}

fn allow() -> Result<Decision, String> {
    Ok(Decision { allow: true, ..Default::default() })
}

/// What `policy.ask` gives as its reason. It says nothing that the question does not say already.
pub fn needs_ok(tool: &str) -> String {
    format!("`{tool}` needs a person's OK")
}

fn deny(reason: String) -> Result<Decision, String> {
    Ok(Decision { reason, ..Default::default() })
}

/// `policy.grants`: a tool runs only if the task grants it.
pub struct Grants;
impl PolicyPlugin for Grants {
    fn decide(&mut self, ask: &Ask) -> Result<Decision, String> {
        if granted(ask) { allow() } else { deny(format!("`{}` is not granted to this task", ask.tool)) }
    }
}

/// `policy.readonly`: as `policy.grants`, but nothing that writes or executes, granted or not.
pub struct ReadOnly;
impl PolicyPlugin for ReadOnly {
    fn decide(&mut self, ask: &Ask) -> Result<Decision, String> {
        match ask.effect {
            Effect::Read => Grants.decide(ask),
            _ => deny(format!("`{}` can change things and this is a read-only setup", ask.tool)),
        }
    }
}

/// `policy.ask`: what is granted runs, everything else is the person's call.
pub struct AskFirst;
impl PolicyPlugin for AskFirst {
    fn decide(&mut self, ask: &Ask) -> Result<Decision, String> {
        if granted(ask) {
            return allow();
        }
        Ok(Decision { allow: false, reason: needs_ok(ask.tool), ask: Some(offer(ask)) })
    }
}

/// How far a remembered yes reaches: no further than what the person just looked at makes clear.
fn offer(ask: &Ask) -> Offer {
    match ask.needs {
        // The same words again would run whatever the files say by then, and out there nothing holds it.
        Some(needs) if !["", "internet"].contains(&needs) => return Offer::default(),
        _ => {}
    }
    let opens = ask.needs.filter(|n| !n.is_empty());
    let name = opens.map_or(ask.tool.to_string(), |n| format!("{} with {n}", ask.tool));
    let family = ask.tool.rsplit_once('.').filter(|_| !ask.tool.contains('/')).map(|(family, _)| family);
    match (ask.subject, family) {
        // One workspace file at a time, and it can be taken back: the same kind of work, so one answer for all of it.
        (_, Some(family)) if ask.file => Offer {
            grants: vec![format!("{family}.*")],
            covers: "any change to files in this folder with these tools".into(),
            wider: None,
        },
        // A command line says exactly what will happen. Another one is another question. If it does not fit in one line,
        // there is nothing exact to remember.
        (Some(subject), _) if ask.effect == Effect::Exec => {
            match subject.is_empty() || subject.contains(['\n', '\r']) {
                true => Offer::default(),
                false => {
                    let grants = vec![format!("{name} = {subject}")];
                    // A grant is about the subject. What else such a call can say is not in it, apart from what it needs.
                    let more = |o: &serde_json::Map<_, serde_json::Value>| {
                        o.values().filter(|v| ask.needs.is_none() || v.as_str() != ask.needs).count()
                    };
                    let only = !ask.tool.contains('/') && ask.args.as_object().is_none_or(|o| more(o) < 2);
                    let covers = match (only, opens) {
                        (true, None) => "exactly this command".into(),
                        (true, Some(needs)) => format!("exactly this command, with {needs}"),
                        (false, _) => format!("{name} for {subject}, whatever else it is told"),
                    };
                    // Nothing in there can do harm outside, so one answer for all of it. A script of a skill is agreed to by
                    // its bytes all the same.
                    let wider = (only && ask.needs == Some("")).then(|| Offer {
                        grants: vec![in_the_fence(ask.tool)],
                        covers: "any command, as long as it stays in the fence".into(),
                        wider: None,
                    });
                    Offer { grants, covers, wider: wider.map(Box::new) }
                }
            }
        }
        _ => Offer { grants: vec![name], covers: format!("every call of {}", ask.tool), wider: None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::Path;

    fn ask<'a>(tool: &'a str, effect: Effect, subject: Option<&'a str>, grants: &'a [String]) -> Ask<'a> {
        Ask {
            tool,
            effect,
            args: &Value::Null,
            grants,
            workspace: Path::new("."),
            subject,
            file: effect == Effect::Write,
            needs: None,
        }
    }

    /// In the fence `.harewire/` is closed, so it does not matter that a command names it, and nobody is asked for nothing.
    /// Anywhere else only a yes to exactly that command goes there.
    #[test]
    fn a_command_that_names_harewires_folder_needs_a_yes_of_its_own_only_outside_the_fence() {
        let call = |needs, cmd| Ask { needs, ..ask("shell", Effect::Exec, Some(cmd), &[]) };
        let there = r"python x.py .Harewire\runs.db";
        for (grant, needs, yes) in [
            ("shell in the fence", Some(""), true),
            ("shell: python *", Some(""), true),
            ("shell: python *", None, false),
            ("shell", None, false),
            ("shell with internet: python *", Some("internet"), false),
            ("shell with everything", Some("everything"), false),
            (r"shell = python x.py .Harewire\runs.db", None, true),
            (r"shell with everything = python x.py .Harewire\runs.db", Some("everything"), true),
        ] {
            assert_eq!(covers(grant, &call(needs, there)), yes, "{grant:?} for {needs:?}");
            assert!(yes || covers(grant, &call(needs, "python x.py runs.db")), "{grant:?} for {needs:?}: the control");
        }
    }

    #[test]
    fn a_grant_does_not_open_the_fence() {
        let call = |needs, cmd| Ask { needs, ..ask("shell", Effect::Exec, Some(cmd), &[]) };
        for (grant, needs, yes) in [
            ("shell in the fence", Some(""), true),
            ("shell in the fence", Some("internet"), false),
            ("shell in the fence", Some("everything"), false),
            // The line `fence = true` is gone, or never was there.
            ("shell in the fence", None, false),
            ("shell", None, true),
            ("shell", Some(""), true),
            ("shell", Some("internet"), false),
            ("shell", Some("everything"), false),
            ("shell", Some("?"), false),
            ("shell = npm ci", Some(""), true),
            ("shell = npm ci", Some("internet"), false),
            ("shell: npm *", Some("internet"), false),
            ("shell with internet = npm ci", Some("internet"), true),
            ("shell with internet = npm ci", Some("everything"), false),
            ("shell with internet = npm ci", Some(""), false),
            ("shell with internet = npm ci", None, false),
            ("shell with internet: npm *", Some("internet"), true),
            ("shell with this-pc", Some("this-pc"), true),
            ("she*", Some("internet"), false),
            ("in the fence", Some(""), false),
        ] {
            assert_eq!(covers(grant, &call(needs, "npm ci")), yes, "{grant:?} for {needs:?}");
        }
        let offers = |needs| offer(&call(needs, "npm ci"));
        assert_eq!(offers(None).wider, None);
        assert_eq!(offers(Some("")).grants, ["shell = npm ci"]);
        assert_eq!(offers(Some("")).wider.unwrap().grants, ["shell in the fence"]);
        assert_eq!(
            (offers(Some("internet")).grants, offers(Some("internet")).wider),
            (vec!["shell with internet = npm ci".into()], None)
        );
        // Out there nothing holds it, so there is nothing to remember.
        for needs in ["this-pc", "everything", "?"] {
            assert_eq!(offers(Some(needs)), Offer::default(), "{needs}");
        }
        // A script of a skill is a yes to its bytes, fence or not.
        assert_eq!(offer(&Ask { tool: "skill/run", ..call(Some(""), "a@1/x.py") }).wider, None);
    }

    #[test]
    fn grants_cover_what_they_say_and_nothing_near_it() {
        let shell = |g: &str, cmd: &str| covers(g, &ask("shell", Effect::Exec, Some(cmd), &[]));
        for (grant, cmd, yes) in [
            ("shell", "anything & at all", true),
            ("shell = cargo test", "cargo test", true),
            ("shell = cargo test", "cargo test & del x", false),
            ("shell = cargo test", "cargo  test", false),
            ("shell = del *", "del *", true),
            ("shell = del *", "del important.txt", false),
            ("shell: cargo test", "cargo test", true),
            ("shell: cargo test", "cargo test --all", false),
            ("shell: cargo *", "cargo build", true),
            ("shell: cargo *", "cargotte", false),
            ("shell: cargo *", "cargo build & del x", false),
            ("shell: cargo *", "cargo build | more", false),
            ("shell: cargo *", "cargo %X%", false),
            ("shell: *", "cargo build", false),
            ("shel: cargo *", "cargo build", false),
            ("shell ", "cargo build", false),
            ("SHELL", "cargo build", false),
        ] {
            assert_eq!(shell(grant, cmd), yes, "{grant:?} for {cmd:?}");
        }
        let tool = |g: &str, t: &str| covers(g, &ask(t, Effect::Read, None, &[]));
        for (grant, t, yes) in [
            ("docs/*", "docs/search", true),
            ("docs/*", "docs2/search", false),
            ("docs/search", "docs/search", true),
            ("docs/search", "docs/search2", false),
            ("file.*", "file.read", true),
            ("file.*", "files.read", false),
            ("*", "file.read", false),
            ("/*", "/x", false),
            ("fi*", "file.read", false),
            ("shell", "evil/shell", false),
            ("", "file.read", false),
        ] {
            assert_eq!(tool(grant, t), yes, "{grant:?} for {t:?}");
        }
    }

    #[test]
    fn a_remembered_yes_reaches_as_far_as_it_says() {
        let offers = |tool, effect, subject| offer(&ask(tool, effect, subject, &[])).grants;
        assert_eq!(offers("file.edit", Effect::Write, Some("a.txt")), ["file.*"]);
        assert_eq!(offers("shell", Effect::Exec, Some("del *")), ["shell = del *"]);
        assert_eq!(offers("docs/search", Effect::Exec, None), ["docs/search"]);
        // A server's tool does not get a whole family, whatever it calls itself.
        assert_eq!(offers("docs/file.edit", Effect::Write, Some("a")), ["docs/file.edit"]);
        // A command that is missing or has several lines cannot be remembered, least of all as "every command".
        assert_eq!(offers("shell", Effect::Exec, Some("a\nb")), Vec::<String>::new());
        assert_eq!(offers("shell", Effect::Exec, Some("")), Vec::<String>::new());
        // Whatever is offered covers the call it was offered for.
        for (tool, effect, subject) in [
            ("file.edit", Effect::Write, Some("a")),
            ("shell", Effect::Exec, Some("a = b: c*")),
            ("d/x", Effect::Exec, None),
        ] {
            let grants = offers(tool, effect, subject);
            assert!(AskFirst.decide(&ask(tool, effect, subject, &grants)).unwrap().allow, "{tool}");
        }
    }
}
