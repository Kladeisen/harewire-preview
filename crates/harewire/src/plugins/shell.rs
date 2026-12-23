//! `shell`: one `cmd.exe` command line, started in the workspace.
//!
//! With `fence = true` in the config it runs in a fence (`crate::fence`): the project is all it can use. Without that line it
//! runs as the user and can read, change or send anything the user can.
//! Either way: it needs a grant, its environment holds no keys from ours, and it and everything it starts are dead when the
//! call returns.

use crate::fence::{self, Needs, Rules};
use harewire_core::contract::*;
use harewire_core::fence::Fence;
use harewire_core::proc::{Contained, POLL, Stop, clean_env, spawn};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
};
use windows_sys::Win32::Globalization::{CP_ACP, CP_OEMCP, MultiByteToWideChar};

/// Bytes kept from the start and from the end of long output. The end is where programs say what went wrong.
const HEAD: usize = 8 * 1024;
const TAIL: usize = 24 * 1024;

fn from_code_page(bytes: &[u8], page: u32) -> String {
    let mut wide = vec![0u16; bytes.len()]; // code pages never need more
    let (from, to) = (bytes.len() as i32, wide.len() as i32);
    let n = unsafe { MultiByteToWideChar(page, 0, bytes.as_ptr(), from, wide.as_mut_ptr(), to) };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

/// Programs write UTF-8 or the console's old code page, sometimes both in one command (`dir` and
/// `type`). So line by line: UTF-8 if it is valid, else the code page.
fn decode(bytes: &[u8]) -> String {
    let line = |raw: &[u8]| match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(e) if e.error_len().is_none() => String::from_utf8_lossy(raw).into_owned(), // we cut it here
        Err(_) => from_code_page(raw, CP_OEMCP),
    };
    bytes.split_inclusive(|b| *b == b'\n').map(line).collect()
}

/// A file as text for looking into, also if a few of its letters cannot be told. `None` if it is no text.
pub fn file_text(bytes: &[u8]) -> Option<String> {
    let known = crate::encoding::read(bytes).map(|(text, _)| text);
    known.or_else(|| (!bytes.contains(&0)).then(|| from_code_page(bytes, CP_ACP)))
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shell {
    /// Refuse commands that look as if they reach out of this PC, for practice.
    inside_only: bool,
    /// Except what these grants cover.
    but: Vec<String>,
    /// Refuse commands that name one of these places, as `flat` writes them.
    keep_out: Vec<String>,
    /// For who writes scripts in `skill/`: they run only if they do what a script from practice may do.
    sift: bool,
    /// Commands run in a fence, by these rules. `setup::build` puts it here, and nobody else can.
    fence: Option<Rules>,
}

/// A command or a path so that two ways to write it are the same: small letters, `/`, and never two of them.
pub fn flat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.to_lowercase().replace('\\', "/").chars() {
        if c != '/' || !out.ends_with('/') {
            out.push(c);
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    command: String,
    /// Only with a fence. Without one there is nothing to need.
    needs: Option<String>,
}

pub enum Ran {
    /// It never started, so nothing happened.
    Never(String),
    Done(ToolReply),
}

impl ToolSet for Shell {
    fn tools(&mut self, _: Option<&Stop>) -> Result<Vec<NamedTool>, String> {
        Ok(vec![NamedTool { name: String::new(), spec: spec(self.fence.as_ref()) }])
    }

    fn call(&mut self, _: &str, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String> {
        let command = args["command"].as_str().unwrap_or_default();
        if !self.keep_out.is_empty()
            && self.keep_out.iter().any(|place| flat(&expand(command)).contains(place.as_str()))
        {
            return Ok(ToolReply::error(
                "refused: that is where the work is checked, and this is practice. Do the job from the files in this folder",
            ));
        }
        if self.sift
            && let Some(why) = crate::practice::not_yet_a_script(command, workspace)
        {
            return Ok(ToolReply::error(format!("refused: {why}")));
        }
        if self.inside_only
            && let Some(why) = reaches_out(command, workspace)
            && !self
                .but
                .iter()
                .any(|g| super::policies::covers(g, &as_asked(command, args, workspace, self.fence.is_some())))
        {
            return Ok(ToolReply::error(format!(
                "refused: {why}, and this is practice, where nothing is sent. Go on without it"
            )));
        }
        Ok(match self.run(args, workspace, stop, false)? {
            Ran::Never(why) => ToolReply::error(why),
            Ran::Done(reply) => reply,
        })
    }

    fn check(&mut self, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String> {
        match self.run(args, workspace, stop, true)? {
            Ran::Never(why) => Err(why),
            Ran::Done(reply) => Ok(reply),
        }
    }
}

/// A call of this tool, as a policy would be asked about it.
fn as_asked<'a>(command: &'a str, args: &'a Value, workspace: &'a Path, fenced: bool) -> Ask<'a> {
    let (effect, subject) = (Effect::Exec, Some(command));
    let needs = fenced.then(|| args["needs"].as_str().unwrap_or_default());
    Ask { tool: "shell", effect, args, grants: &[], workspace, subject, file: false, needs }
}

/// Programs whose purpose is to reach another computer.
const OUTWARD: &[&str] = &[
    "curl",
    "wget",
    "ssh",
    "scp",
    "sftp",
    "ftp",
    "telnet",
    "nc",
    "ncat",
    "rsync",
    "gh",
    "msg",
    "mail",
    "sendmail",
    "bitsadmin",
    "certutil",
    "invoke-webrequest",
    "invoke-restmethod",
    "iwr",
    "irm",
    "send-mailmessage",
    "start-bitstransfer",
];
/// The same for programs that do it only with some words.
const OUTWARD_WITH: &[(&str, &[&str])] = &[
    ("git", &["push", "fetch", "pull", "clone", "send-email"]),
    ("npm", &["publish", "install", "i", "ci"]),
    ("npx", &[]),
    ("pip", &["install", "download"]),
    ("cargo", &["publish", "install"]),
    ("docker", &["push", "pull"]),
    ("twine", &["upload"]),
];
/// What a script that sends something has in it.
const SENDS: &[&str] = &[
    "smtplib",
    "urllib.request",
    "from urllib import request",
    "http.client",
    "import requests",
    "from requests",
    "httpx",
    "aiohttp",
    "socket",
    "ftplib",
    "paramiko",
    "webbrowser",
    "win32com",
    "fetch(",
    "node:http",
    "node:net",
    "require('http",
    "require(\"http",
    "axios",
    "nodemailer",
    "xmlhttprequest",
    "invoke-webrequest",
    "invoke-restmethod",
    "send-mailmessage",
    "system.net",
    "curl ",
    "wget ",
];

/// Write out `%TEMP%` and the like, as cmd.exe does.
pub fn expand(command: &str) -> String {
    let mut out = String::new();
    let mut rest = command;
    while let Some((before, after)) = rest.split_once('%') {
        out += before;
        match after.split_once('%').and_then(|(name, more)| Some((std::env::var(name).ok()?, more))) {
            Some((value, more)) => (out, rest) = (out + &value, more),
            None => (out, rest) = (out + "%", after),
        }
    }
    out + rest
}

/// What in this text visibly sends something.
pub fn sends(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase();
    SENDS.iter().find(|s| low.contains(**s)).map(|s| s.trim())
}

/// These start what stands behind them, or take it as a program of its own.
const STARTERS: &[&str] = &["call", "start", "cmd", "powershell", "pwsh", "bash", "sh", "wsl"];
/// A program can stand in the command line of these.
const CODES: &[&str] = &["python", "python3", "py", "node", "powershell", "pwsh", "perl", "ruby", "php", "deno", "bun"];

/// The words of a command, in small letters, and whether a program can stand there. `type mail.txt` is not sending mail, and
/// what stands in quotes is only text, unless a program is started that takes it as a command.
fn words(command: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = vec![];
    // The next word begins a command, and so many words behind a starter can: `start /wait x`, `powershell -Policy y -Command x`.
    let (mut first, mut behind) = (true, 0);
    let take = |word: &str, out: &mut Vec<(String, bool)>, first: &mut bool, behind: &mut u32| {
        if word.is_empty() {
            return;
        }
        let module = out.last().is_some_and(|(w, _)| w == "-m");
        let can = *first || *behind > 0 || module;
        out.push((word.to_string(), can));
        if can && STARTERS.contains(&program_name(word)) {
            *behind = 4;
        } else if !word.starts_with(['-', '/']) {
            *behind = behind.saturating_sub(1);
        }
        *first = false;
    };
    for (i, part) in command.to_lowercase().split('"').enumerate() {
        if i % 2 == 1 {
            // `"C:\Program Files\Git\cmd\git.exe" push` is one word, `powershell -c "irm x"` is a command of its own.
            match behind > 0 && part.contains(char::is_whitespace) {
                true => out.extend(words(part)),
                false => take(part, &mut out, &mut first, &mut behind),
            }
            continue;
        }
        let mut word = String::new();
        for c in part.chars().chain([' ']) {
            if c.is_whitespace() || "'&|<>()^;,=\n".contains(c) {
                take(&word, &mut out, &mut first, &mut behind);
                word.clear();
                if "&|(;\n".contains(c) {
                    (first, behind) = (true, 0);
                }
            } else {
                word.push(c);
            }
        }
    }
    out
}

fn program_name(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    [".exe", ".cmd", ".bat"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name)
}

/// Why a command looks as if it reaches out of this PC. It looks at the command and at the scripts it names, no deeper: this
/// catches what is said openly, not what hides.
pub fn reaches_out(command: &str, workspace: &Path) -> Option<String> {
    let low = command.to_lowercase();
    if let Some(at) = low.find("://") {
        let from = low[..at].rfind(|c: char| !c.is_ascii_alphabetic()).map_or(0, |i| i + 1);
        return Some(format!("the command names the address {}", low[from..].split([' ', '"', '\'']).next()?));
    }
    let words = words(command);
    // A program that stands in the command itself. Elsewhere these are only words, as in `git commit -m "curl fixes"`.
    let codes = |(w, _): &(String, bool)| CODES.contains(&program_name(w));
    if let Some(sign) = sends(command).filter(|_| words.iter().any(codes)) {
        return Some(format!("the command uses `{sign}`"));
    }
    for (i, (word, can_be_a_program)) in words.iter().enumerate() {
        // `\\server\share`, and not `\\?\C:\` or `\\.\pipe`.
        let mut share = word.strip_prefix(r"\\").unwrap_or_default().split('\\');
        let named = |part: Option<&str>| part.is_some_and(|p| p.starts_with(|c: char| c.is_ascii_alphanumeric()));
        if named(share.next()) && named(share.next()) {
            return Some(format!("{word} is on another computer"));
        }
        let name = program_name(word);
        if *can_be_a_program && OUTWARD.contains(&name) {
            return Some(format!("`{name}` reaches other computers"));
        }
        let with = OUTWARD_WITH.iter().find(|(program, _)| *program == name).filter(|_| *can_be_a_program);
        if let Some((program, verbs)) = with
            && (verbs.is_empty() || words[i + 1..].iter().any(|(w, _)| verbs.contains(&w.as_str())))
        {
            return Some(format!("`{program}` reaches other computers when it is used like that"));
        }
        let ends = [".py", ".js", ".mjs", ".cjs", ".ps1", ".bat", ".cmd", ".sh", ".rb", ".pl"];
        if ends.iter().any(|e| word.ends_with(e))
            && let Ok(text) = std::fs::read(workspace.join(word))
            && let Some(sign) = sends(&String::from_utf8_lossy(&text[..text.len().min(1 << 20)]))
        {
            return Some(format!("{word} uses `{sign}`, so it can send something"));
        }
    }
    None
}

fn spec(fence: Option<&Rules>) -> ToolSpec {
    let mut spec = ToolSpec {
        description: "Run one Windows cmd.exe command line in the workspace. Returns its output. \
                          Anything it leaves running is stopped when it returns. A program or script in the \
                          workspace itself needs its path, such as .\\build.cmd"
            .into(),
        effect: Effect::Exec,
        parameters: json!({"type": "object", "additionalProperties": false, "required": ["command"],
                "properties": {"command": {"type": "string"}}}),
        subject: Some("command".into()),
        ..Default::default()
    };
    if fence.is_some() {
        in_a_fence(&mut spec);
    }
    spec
}

/// Say what the fence is, and how to ask for more.
pub fn in_a_fence(spec: &mut ToolSpec) {
    spec.description += " It runs in a fence: it can use the workspace and %TEMP%, read installed programs, and nothing else. \
                         There is no network, except to programs that the same command started, and no `ping`: to wait, \n                         use `powershell Start-Sleep 5`.";
    spec.parameters["properties"]["needs"] = json!({"type": "string", "enum": fence::WORDS, "description":
        "Only if the job cannot be done inside. A person is asked. internet: also the internet. this-pc: also servers on this \
         computer. everything: outside the fence"});
    spec.needs = Some("needs".into());
}

/// What a call asks for, and what becomes of it. `Err`: say that instead of running it.
pub fn around(
    rules: Option<&Rules>,
    needs: &str,
    workspace: &Path,
    check: &str,
) -> Result<(Option<Fence>, Note), String> {
    let Some(rules) = rules else { return Ok((None, Note(None))) };
    let needs: Option<Needs> =
        Needs::parse(needs).ok_or_else(|| format!("`needs` can be: {}. Or leave it out", fence::WORDS.join(", ")))?;
    let made = rules.fence(workspace, needs, check).map_err(|e| no_fence(&e))?;
    let network = made.as_ref().map(|f| f.network);
    Ok((made, Note(network)))
}

/// Never run it without: whoever asked for a fence relies on it.
fn no_fence(why: &str) -> String {
    format!(
        "the command did not run: it has to run in a fence, and that cannot be made here: {why}. This is for the person to put \
         right, `harewire doctor` says more. Do not try it in another way"
    )
}

/// Says after a command what the fence had to do with how it ended.
pub struct Note(Option<harewire_core::fence::Network>);

impl Note {
    pub fn on(&self, ran: Ran) -> Ran {
        match (ran, self.0) {
            (Ran::Done(mut reply), Some(network)) if !reply.killed => {
                let code =
                    reply.output.rsplit_once("[exit code ").and_then(|(_, n)| n.trim_end_matches(']').parse().ok());
                let code = if reply.is_error { code } else { Some(0) };
                if let Some(note) = fence::refusal(&reply.output, code, network) {
                    reply.output += &format!("\n{note}");
                }
                Ran::Done(reply)
            }
            (ran, _) => ran,
        }
    }
}

impl Shell {
    fn run(&self, args: &Value, workspace: &Path, stop: &Stop, check: bool) -> Result<Ran, String> {
        let (command, needs) = match super::parse::<Args>(args) {
            Ok(a) if a.command.contains(['\n', '\r', '\0']) => {
                // cmd would run the first line and silently drop the rest.
                return Ok(Ran::Never("refused: the command must be a single line".into()));
            }
            Ok(a) => (a.command, a.needs.unwrap_or_default()),
            Err(e) => return Ok(Ran::Never(e)),
        };
        let named = if check { command.as_str() } else { "" };
        let (fence, note) = match around(self.fence.as_ref(), &needs, workspace, named) {
            Ok(made) => made,
            Err(why) => return Ok(Ran::Never(why)),
        };
        run(&command, workspace, fence, stop).map(|ran| note.on(ran))
    }
}

fn run(command: &str, workspace: &Path, mut fence: Option<Fence>, stop: &Stop) -> Result<Ran, String> {
    let windows = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
    let mut cmd = Command::new(fence::system().join("cmd.exe"));
    clean_env(&mut cmd).current_dir(workspace).raw_arg(format!("/D /S /C \"{command}\""));
    // cmd looks in the current folder before PATH, so a `git.bat` in the workspace would run instead of the
    // git a person said yes to.
    cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    // Started from Git Bash, PATH has Unix tools first. Their `find /c` walks through all of drive C.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let first = [Path::new(&windows).join("System32"), windows.clone().into()];
    cmd.env("PATH", std::env::join_paths(first.into_iter().chain(std::env::split_paths(&path))).unwrap_or(path));
    if let Some(fence) = &mut fence {
        fence::settle(&mut cmd, fence);
    }
    watch(cmd, fence.as_ref(), "cmd.exe", stop)
}

/// Run a program to its end, or until `stop`. It and everything it starts are dead when this returns. In a fence `cmd` has to
/// be as `harewire_core::fence::spawn` wants it.
pub fn watch(mut cmd: Command, fence: Option<&Fence>, name: &str, stop: &Stop) -> Result<Ran, String> {
    let started = (|| {
        // One pipe for both streams, so their order is kept.
        let (reader, writer) = std::io::pipe().map_err(|e| format!("cannot start {name}: {e}"))?;
        let tree = match fence {
            Some(fence) => harewire_core::fence::spawn(&cmd, fence, &writer).map_err(|e| no_fence(&e.to_string()))?,
            None => (|| {
                cmd.stdin(Stdio::null()).stdout(writer.try_clone()?).stderr(writer);
                spawn(&mut cmd).map(Contained::into_tree)
            })()
            .map_err(|e: std::io::Error| format!("cannot start {name}: {e}"))?,
        };
        Ok::<_, String>((tree, reader))
    })();
    // It holds the writing end of the pipe too. As long as it lives, the output never ends.
    drop(cmd);
    let (mut process, mut reader) = match started {
        Ok(s) => s,
        Err(why) => return Ok(Ran::Never(why)),
    };
    let output = thread::spawn(move || {
        let (mut head, mut tail, mut cut, mut buf) = (vec![], vec![], 0, [0u8; 8192]);
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            let take = n.min(HEAD - head.len());
            head.extend_from_slice(&buf[..take]);
            tail.extend_from_slice(&buf[take..n]);
            if tail.len() > 2 * TAIL {
                cut += tail.len() - TAIL;
                tail.drain(..tail.len() - TAIL);
            }
        }
        if cut == 0 && tail.len() <= TAIL {
            head.extend(tail);
            return decode(&head);
        }
        // Go on at the start of a line, if there is one near.
        let from = tail.len().saturating_sub(TAIL);
        let from = tail[from..].iter().take(1000).position(|b| *b == b'\n').map_or(from, |i| from + i + 1);
        format!("{}\n[... {} bytes cut here ...]\n{}", decode(&head), cut + from, decode(&tail[from..]))
    });

    let (code, halt) = loop {
        if let Some(code) = process.ended().map_err(|e| e.to_string())? {
            break (Some(code), None);
        }
        if let Some(why) = stop.why() {
            break (None, Some(why));
        }
        thread::sleep(POLL);
    };
    // Also ends anything left in the background, which would otherwise hold the pipe open.
    process.kill();
    let mut text = output.join().unwrap_or_default();
    if let Some(why) = halt {
        text += &format!("\n[killed: {why}]");
        return Ok(Ran::Done(ToolReply { killed: true, ..ToolReply::error(text) }));
    }
    if code != Some(0) {
        text += &format!("\n[exit code {}]", code.map_or("unknown".into(), |c| c.to_string()));
    }
    Ok(Ran::Done(ToolReply { is_error: code != Some(0), ..ToolReply::ok(text) }))
}
