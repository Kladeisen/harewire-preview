//! What a command in the fence may touch, on this PC and in this project. The fence itself is `harewire_core::fence`.
//!
//! | | |
//! |---|---|
//! | Use | the project, and a folder for temporary files that Windows makes for each command and removes after it |
//! | Read | Windows, Program Files, the folders on PATH and what belongs to them, and `read = […]` of the config |
//! | Only read | what decides about harewire, and what somebody else starts later: the config, `profiles/`, git's hooks
//! and settings, the config's programs |
//! | Closed | harewire's own folders, `skills/`, and `closed = […]` of the config |
//! | Network | off, unless a person says yes to it for one command |
//!
//! What widens it comes from the person: the config they agreed to, or an answer. No profile, no skill and no file in
//! the project can. So a tool that a project has in its own `.venv` still finds its Python only where a person
//! installed Pythons.

use crate::plugins::shell::{Ran, watch};
use crate::project::{FILE, Project};
use crate::{skills, trust};
use harewire_core::assembly::Slot;
use harewire_core::fence::{Fence, Network, is_here};
use harewire_core::proc::{Cancel, Stop, clean_env};
use harewire_core::run::new_id;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Component, Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FindClose, FindFirstFileNameW, FindNextFileNameW},
};

/// What a call can ask for besides the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Needs {
    Internet,
    ThisPc,
    Everything,
}

pub const WORDS: [&str; 3] = ["internet", "this-pc", "everything"];

impl Needs {
    /// `None`: that is not one of them.
    pub fn parse(word: &str) -> Option<Option<Needs>> {
        match word {
            "" => Some(None),
            "internet" => Some(Some(Needs::Internet)),
            "this-pc" => Some(Some(Needs::ThisPc)),
            "everything" => Some(Some(Needs::Everything)),
            _ => None,
        }
    }
}

/// A check can say that it needs more: `with internet: npm test`. The person wrote it, so nobody is asked.
pub fn of_check(check: &str) -> (&str, &str) {
    let parts = check.strip_prefix("with ").and_then(|rest| rest.split_once(": "));
    parts.filter(|(word, _)| WORDS.contains(word)).map_or(("", check), |(word, command)| (word, command.trim_start()))
}

/// What the person's config says about the fence.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// More that may be read. Full paths.
    pub read: Vec<PathBuf>,
    /// What is closed: full paths, or names in the project.
    pub closed: Vec<PathBuf>,
    /// Names in the project that decide what harewire does: its config, and the programs that it starts.
    pub keep: Vec<PathBuf>,
    /// This is one try of several, in a copy: there is no way out of the fence, whoever says so.
    pub copy: bool,
}

// ---- places --------------------------------------------------------------------------------

/// One name for a path: with its links followed if it is there, and without `\\?\`.
fn real(path: &Path) -> PathBuf {
    let full = path.canonicalize().unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.into()));
    let text = full.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => PathBuf::from(text.trim_start_matches(r"\\?\")),
    }
}

/// Windows does not tell `C:\Users` from `c:\users`.
fn low(path: &Path) -> PathBuf {
    path.to_string_lossy().replace('/', "\\").to_lowercase().into()
}

/// Is `path` the same as `folder`, or in it?
fn within(path: &Path, folder: &Path) -> bool {
    low(path).starts_with(low(folder))
}

fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn user() -> Option<PathBuf> {
    variable("USERPROFILE").map(|u| real(&u))
}

/// `~/x` and `C:/x`.
pub fn full_path(text: &str) -> Option<PathBuf> {
    let rest = text.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(['/', '\\']));
    let path = match rest {
        Some(rest) => variable("USERPROFILE")?.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(text),
    };
    path.is_absolute().then_some(path)
}

/// Would this folder let everything in? With it, the fence would be one in name only.
fn too_wide(path: &Path) -> Option<&'static str> {
    if path.parent().is_none() {
        return Some("a whole drive");
    }
    let holds = |inner: Option<PathBuf>| inner.is_some_and(|i| within(&i, path));
    if holds(user()) {
        return Some("your user folder, with everything in it");
    }
    if holds(trust::home().ok().map(|h| real(&h))) {
        return Some("a folder that holds harewire's own files, with what you agreed to");
    }
    None
}

/// Can a person's `read = […]` have this? Returns where it really is, so that the person agrees to that place and not to a
/// link, which can lead somewhere else tomorrow.
pub fn may_read(text: &str) -> Result<PathBuf, String> {
    let path = real(&full_path(text).ok_or("give the whole path, such as `C:/data` or `~/data`")?);
    match too_wide(&path) {
        Some(why) => Err(format!("that is {why}. Name the folders in it that commands need")),
        None => Ok(path),
    }
}

/// Can `closed = […]` have this?
pub fn may_close(text: &str) -> Result<PathBuf, String> {
    let path = full_path(text).unwrap_or_else(|| text.into());
    let plain = path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    match path.is_absolute() || plain && !text.trim().is_empty() && !text.contains(['*', '?', ':']) {
        true => Ok(path.components().filter(|c| *c != Component::CurDir).collect()),
        false => Err("give a name in this folder, such as `.env`, or a whole path. Patterns do not work here".into()),
    }
}

/// Why no fence can be around this folder.
pub fn no_place(folder: &Path) -> Option<String> {
    let root = real(folder);
    let system = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|n| variable(n));
    let why = match system.into_iter().any(|s| within(&root, &s)) {
        true => Some("a folder of Windows"),
        false if root.parent().is_none() => Some("a whole drive"),
        // Harewire's own folder can lie in a project. Then it is closed there.
        false => user().filter(|u| within(u, &root)).map(|_| "your user folder, with everything in it"),
    }?;
    Some(format!("the project is {why}, and a fence around that keeps nothing out. Work in a folder of its own"))
}

/// A folder with programs, or something they cannot do without.
struct Program {
    path: PathBuf,
    /// The folder on PATH that led to it.
    from: PathBuf,
    /// Installed for everybody, so everybody may read it anyway.
    everybodys: bool,
}

/// The folders on PATH, and what belongs to them. Looked up once: PATH does not change while we run.
fn programs() -> &'static [Program] {
    static ALL: OnceLock<Vec<Program>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|n| variable(n)).collect();
        // Where Visual Studio says what of it is installed. Without it nothing finds the linker.
        all.extend(variable("ProgramData").map(|d| d.join(r"Microsoft\VisualStudio")));
        // Pythons that a `.venv` can come from, though they are not on PATH.
        all.extend(variable("LOCALAPPDATA").map(|d| d.join(r"Programs\Python")));
        all.extend(variable("APPDATA").map(|d| d.join(r"uv\python")));
        let everybodys = true;
        let mut all: Vec<_> = all.into_iter().map(|path| Program { from: path.clone(), path, everybodys }).collect();
        for folder in std::env::split_paths(&variable("PATH").unwrap_or_default()) {
            let with = belongs_to(&folder).into_iter().chain([folder.clone()]);
            all.extend(with.map(|path| Program { path, from: real(&folder), everybodys: false }));
        }
        let mut out: Vec<Program> = vec![];
        for Program { path, from, everybodys } in all.into_iter().filter(|p| p.path.is_absolute() && p.path.exists()) {
            // Where it is, and not a link to there: nobody can follow one that lies outside. See `path_in_there`.
            let path = real(&path);
            let long = path.as_os_str().len() > 250;
            if !long && too_wide(&path).is_none() && !out.iter().any(|p| within(&path, &p.path)) {
                out.push(Program { path, from, everybodys });
            }
        }
        out
    })
}

/// What a program folder needs that lies beside it.
fn belongs_to(folder: &Path) -> Vec<PathBuf> {
    let Some(above) = folder.parent() else { return vec![] };
    let mut out = vec![];
    // Python: `Scripts` is in the folder of Python itself, or of a venv that names it.
    if above.join("python.exe").is_file() {
        out.push(above.into());
    }
    if let Ok(venv) = fs::read_to_string(above.join("pyvenv.cfg")) {
        let home = venv.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "home");
        out.extend(home.map(|(_, v)| PathBuf::from(v.trim())));
        out.push(above.into());
    }
    // Git: `cmd`, `mingw64\bin` and `usr\bin` are parts of one folder.
    out.extend(folder.ancestors().skip(1).take(3).find(|f| f.join(r"cmd\git.exe").is_file()).map(Path::to_path_buf));
    // Rust: not all of `.cargo`, it can hold the key for publishing.
    if folder.join("cargo.exe").is_file() {
        out.extend(["registry", "git", "config.toml"].map(|part| above.join(part)));
        out.extend(above.parent().map(|user| user.join(".rustup")));
    }
    // Small starters in one folder, the programs in another.
    const STARTERS: [(&str, &str); 7] = [
        (r"scoop\shims", "apps"),
        (r"chocolatey\bin", "lib"),
        (r".volta\bin", "tools"),
        (r"winget\links", "Packages"),
        (r"mise\shims", "installs"),
        (r"pyenv-win\shims", "versions"),
        (r"pyenv-win\bin", "versions"),
    ];
    let starters = STARTERS.iter().filter(|(end, _)| low(folder).ends_with(end));
    out.extend(starters.map(|(_, beside)| above.join(beside)));
    out
}

/// A program on PATH by its full name, as Windows would find it, but never one from the project.
pub fn find_program(name: &str, workspace: &Path) -> Option<PathBuf> {
    let root = real(workspace);
    let path = std::env::split_paths(&variable("PATH")?).collect::<Vec<_>>();
    let there = path.into_iter().filter(|f| f.is_absolute() && !within(&real(f), &root));
    there.map(|f| f.join(format!("{name}.exe"))).find(|p| p.is_file())
}

/// Places outside the project that a check names: the program that marks the work, with its folder.
fn named_in(check: &str, root: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for (i, part) in check.split('"').enumerate() {
        let words: Vec<_> = if i % 2 == 1 { vec![part] } else { part.split(|c: char| c.is_whitespace()).collect() };
        for path in words.into_iter().map(Path::new).filter(|p| p.is_absolute() && p.exists()) {
            let folder = path.parent().filter(|f| path.is_file() && too_wide(&real(f)).is_none());
            let path = folder.unwrap_or(path);
            if too_wide(&real(path)).is_none() && !within(&real(path), root) {
                out.push(real(path));
            }
        }
    }
    out
}

/// Files looked at for other names, in all folders of one rule.
const MOST: usize = 2000;

/// The other names in the project of this file, or of the files in this folder. A rule goes by name, and a hard link that was
/// made before is a second name for the same file.
fn other_names(path: &Path, root: &Path) -> Vec<PathBuf> {
    let (mut out, mut todo, mut left) = (vec![], vec![path.to_path_buf()], MOST);
    while let Some(path) = todo.pop() {
        let Ok(meta) = path.symlink_metadata() else { continue };
        if meta.is_dir() {
            todo.extend(fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path()));
        } else if meta.is_file() {
            let names = names_of(&path);
            out.extend(names.into_iter().filter(|n| within(n, root) && low(n) != low(&path)));
        }
        left -= 1;
        if left == 0 {
            break;
        }
    }
    out
}

/// Every name that Windows has for a file.
fn names_of(file: &Path) -> Vec<PathBuf> {
    let Some(Component::Prefix(drive)) = file.components().next() else { return vec![] };
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut out = vec![];
    let mut name = vec![0u16; 32 * 1024];
    let mut size = name.len() as u32;
    unsafe {
        let find = FindFirstFileNameW(wide.as_ptr(), 0, &mut size, name.as_mut_ptr());
        if find == INVALID_HANDLE_VALUE {
            return out;
        }
        loop {
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            let mut full = drive.as_os_str().to_os_string();
            full.push(std::ffi::OsString::from_wide(&name[..end]));
            out.push(full.into());
            size = name.len() as u32;
            if FindNextFileNameW(find, &mut size, name.as_mut_ptr()) == 0 {
                break;
            }
        }
        FindClose(find);
    }
    out
}

/// What in the project decides which programs git starts, when the person uses it later and outside: its settings, its hooks,
/// and wherever those send it. All of it may only be read.
fn of_git(root: &Path) -> Vec<PathBuf> {
    let git = root.join(".git");
    // In a worktree and in a submodule it is a file that says where the rest is.
    if git.is_file() {
        return vec![git];
    }
    // The last two are not there in most projects. Whoever makes one tells git to look elsewhere for the first two.
    const DECIDE: [&str; 4] = ["config", "hooks", "commondir", "config.worktree"];
    let mut out: Vec<_> = DECIDE.iter().map(|name| git.join(name)).collect();
    // A submodule has the same again. Its name can have a `/` in it.
    let mut todo = vec![(git.join("modules"), 0)];
    while let Some((folder, depth)) = todo.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            if entry.join("HEAD").is_file() {
                out.extend(DECIDE.iter().map(|name| entry.join(name)));
                todo.push((entry.join("modules"), 0));
            } else if depth < 4 {
                todo.push((entry, depth + 1));
            }
        }
    }
    let own = fs::read_to_string(git.join("config")).unwrap_or_default();
    let named = own.lines().filter_map(|line| line.split_once('=')).filter_map(|(key, value)| {
        let value = value.trim().trim_matches('"').replace("\\\\", "\\");
        match key.trim().rsplit([' ', ']', '\t']).next()?.to_lowercase().as_str() {
            "hookspath" => Some(root.join(full_path(&value).unwrap_or(value.into()))),
            // `[include]`: more settings.
            "path" => Some(git.join(full_path(&value).unwrap_or(value.into()))),
            _ => None,
        }
    });
    let everywhere = git_settings().and_then(|s| s.hooks).map(|hooks| root.join(hooks));
    for path in named.chain(everywhere).map(|p| real(&p)) {
        // husky puts starters in `.husky/_`, and what they start lies beside that.
        let above = path.file_name().filter(|n| *n == "_").and_then(|_| path.parent()).map(Path::to_path_buf);
        out.extend([Some(path), above].into_iter().flatten().filter(|p| within(p, root) && low(p) != low(root)));
    }
    out
}

impl Rules {
    /// The fence for one command in this folder. `None`: a person said yes to everything.
    pub fn fence(&self, workspace: &Path, needs: Option<Needs>, check: &str) -> Result<Option<Fence>, String> {
        if needs == Some(Needs::Everything) {
            return match self.copy && check.is_empty() {
                true => Err("in a try nothing runs outside the fence".into()),
                false => Ok(None),
            };
        }
        if let Some(why) = no_place(workspace) {
            return Err(why);
        }
        let root = real(workspace);
        let home = real(&trust::home()?);
        let mut closed = vec![home.clone(), root.join(".harewire")];
        if skills::is_home(&root) {
            closed.push(root.join("skills"));
        }
        for path in &self.closed {
            let path = root.join(path);
            // Closed by this name, and by the one it leads to.
            let leads_to = real(&path);
            if leads_to != path {
                closed.push(leads_to);
            }
            closed.push(path);
        }
        closed.retain(|c| !within(&root, c) || *c == home);
        let others: Vec<_> = closed.iter().filter(|c| within(c, &root)).flat_map(|c| other_names(c, &root)).collect();
        closed.extend(others);

        let mut read: Vec<PathBuf> = vec![];
        for name in [Path::new(FILE), Path::new("profiles")].into_iter().chain(self.keep.iter().map(PathBuf::as_path)) {
            read.push(root.join(name));
        }
        // In a copy nobody commits, and no `.git` of it ever leaves it.
        if !self.copy {
            read.extend(of_git(&root));
        }
        let others: Vec<_> = read.iter().flat_map(|p| other_names(p, &root)).collect();
        read.extend(others);
        let given = self.read.iter().filter(|p| p.exists()).map(|p| real(p));
        let more = given.chain(named_in(check, &root)).filter(|p| too_wide(&real(p)).is_none());
        // A folder on PATH that lies in the project names nothing outside: what is in there, a command can have written.
        // One that holds something closed, such as this project, would open its neighbours.
        let holds = |p: &Program| !p.everybodys && closed.iter().any(|c| within(c, &p.path));
        let programs = programs().iter().filter(|p| !within(&p.from, &root) && !holds(p)).map(|p| p.path.clone());
        // And to be only read would be less than it has, for what lies in the project.
        read.extend(programs.chain(more).filter(|p| !within(&real(p), &root)));
        let hidden = |p: &Path| closed.iter().any(|c| within(p, c) && !(within(p, &root) && within(&root, c)));
        let mut seen = vec![];
        read.retain(|p| {
            !hidden(p) && !seen.contains(&low(p)) && {
                seen.push(low(p));
                true
            }
        });
        // Copies lie in harewire's home, and Node looks at every folder above its script. Closed by name, the home would be in its
        // way. It stays closed without that, because nobody has opened it: a folder that holds it cannot be given.
        if within(&root, &home) && !read.iter().any(|p| within(&home, p)) {
            closed.retain(|c| *c != home);
        }
        let network = Network { internet: needs == Some(Needs::Internet), this_pc: needs == Some(Needs::ThisPc) };
        Ok(Some(Fence { work: vec![root], read, closed, network }))
    }
}

// ---- making everyday tools work ------------------------------------------------------------

/// PATH with every link replaced by where it leads: fnm and nvm put one on PATH, and in the fence nobody can follow a link
/// that lies outside of it.
fn path_in_there(path: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let folders = std::env::split_paths(path).map(|f| if f.is_absolute() && f.exists() { real(&f) } else { f });
    std::env::join_paths(folders).ok()
}

/// What tools have to be told so that they work in there without more settings.
pub fn settle(cmd: &mut Command, fence: &mut Fence) {
    if let Some(git) = git_settings() {
        cmd.env("GIT_CONFIG_GLOBAL", &git.settings);
        fence.read.extend([git.settings, git.ignore]);
    }
    let path = cmd.get_envs().find(|(name, _)| name.eq_ignore_ascii_case("PATH"));
    if let Some(path) = path.and_then(|(_, value)| path_in_there(value?)) {
        cmd.env("PATH", path);
    }
    // A project can be reached through a link too.
    if let Some(project) = fence.work.first() {
        cmd.current_dir(project);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
        .env("npm_config_update_notifier", "false");
    if fence.network == Network::default() {
        // Say at once that there is no network, and do not try for a minute.
        cmd.env("CARGO_NET_OFFLINE", "true").env("PIP_RETRIES", "0").env("npm_config_fetch_retries", "0");
    }
}

/// What there is to know about the person's git.
#[derive(Clone)]
struct Git {
    settings: PathBuf,
    ignore: PathBuf,
    /// Where their settings look for hooks, in every project.
    hooks: Option<PathBuf>,
}

/// The person's name for git, the few settings that change files, and what git passes over, in a file of our own. Their
/// `.gitconfig` is not opened: it can hold a key.
fn git_settings() -> Option<Git> {
    static FILES: OnceLock<Option<Git>> = OnceLock::new();
    FILES
        .get_or_init(|| {
            const HARMLESS: [&str; 10] = [
                "user.name",
                "user.email",
                "core.autocrlf",
                "core.eol",
                "core.safecrlf",
                "core.longpaths",
                "core.quotepath",
                "init.defaultbranch",
                "merge.conflictstyle",
                "diff.algorithm",
            ];
            let home = real(&trust::home().ok()?).join("fence");
            fs::create_dir_all(&home).ok()?;
            let mut cmd = Command::new(find_program("git", &home)?);
            clean_env(&mut cmd).current_dir(&home).raw_arg("config --global --list -z");
            // Without a `.gitconfig` this fails, and there is nothing to apply from it.
            let Ok(Ran::Done(reply)) = watch(cmd, None, "git", &soon(10)) else { return None };
            let quoted = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
            let mut text = String::from("# Written by harewire for commands in its fence. Changes here are lost.\n");
            let mut ignore = variable("USERPROFILE").map(|u| u.join(r".config\git\ignore"));
            let mut hooks = None;
            for (key, value) in reply.output.split('\0').filter_map(|entry| entry.split_once('\n')) {
                let Some((section, name)) = key.split_once('.') else { continue };
                match key {
                    "core.excludesfile" => ignore = full_path(value),
                    "core.hookspath" => hooks = Some(full_path(value).unwrap_or(value.into())),
                    _ => {}
                }
                if HARMLESS.contains(&key) && !value.contains('\n') {
                    text += &format!("[{section}]\n\t{name} = \"{}\"\n", quoted(value));
                }
            }
            // Closed, so git would complain each time that it cannot look into it.
            let ignored = ignore.and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
            let ignore = keep(&home.join("gitignore"), &format!("{ignored}\n.harewire/\n"))?;
            text += &format!("[core]\n\texcludesfile = \"{}\"\n", quoted(&ignore.to_string_lossy()));
            Some(Git { settings: keep(&home.join("gitconfig"), &text)?, ignore, hooks })
        })
        .clone()
}

/// Write a file that others may be reading, if it is not like that already.
fn keep(file: &Path, text: &str) -> Option<PathBuf> {
    if fs::read_to_string(file).is_ok_and(|now| now == text) {
        return Some(file.into());
    }
    let aside = file.with_extension(format!("{}.tmp", new_id()));
    fs::write(&aside, text).and_then(|()| fs::rename(&aside, file)).ok()?;
    Some(file.into())
}

fn soon(max_seconds: u64) -> Stop {
    Stop { cancel: Cancel::default(), deadline: Instant::now() + Duration::from_secs(max_seconds), max_seconds }
}

// ---- words ---------------------------------------------------------------------------------

/// What the fence said no to, if a command failed and its output looks like it. Nobody tells us: a refusal looks to a program
/// like any other error, so this goes by the words that it has for it, also in the language of this Windows.
pub fn refusal(output: &str, code: Option<i32>, network: Network) -> Option<String> {
    if code == Some(0) {
        return None;
    }
    static HERE: OnceLock<(String, Vec<String>)> = OnceLock::new();
    let (denied, unreachable) = HERE.get_or_init(|| {
        let says = |code| {
            let text = std::io::Error::from_raw_os_error(code).to_string().to_lowercase();
            text.split(" (os error").next().unwrap_or_default().trim_end_matches('.').to_string()
        };
        // Not allowed to connect, no such address, no answer, the host is not known.
        (says(5), [10013, 10060, 11001, 11002].map(says).to_vec())
    });
    const FILES: [&str; 9] = [
        "access is denied",
        "permission denied",
        "permissionerror",
        "eacces",
        "eperm",
        "winerror 5]",
        "os error 5)",
        // A worktree, whose repository lies in another folder.
        "not a git repository: ",
        "gitfile does not point to a valid repository",
    ];
    const NET: [&str; 12] = [
        "could not resolve host",
        "couldn't connect to server",
        "could not connect to server",
        "network access is denied",
        "enotfound",
        "etimedout",
        "eai_again",
        "getaddrinfo",
        "winerror 10013",
        "winerror 10060",
        "failed to establish a new connection",
        "no matching distribution found",
    ];
    let low = output.to_lowercase();
    let has = |signs: &[&str]| signs.iter().any(|s| low.contains(s));
    // Programs that cannot load a part of themselves end like this, without a word.
    let silent = matches!(code.map(|c| c as u32), Some(0xc000_0022 | 0xc000_0135 | 0xc000_0142));
    let files = has(&FILES) || low.contains(denied.as_str()) || silent;
    let net = network == Network::default() && (has(&NET) || unreachable.iter().any(|s| low.contains(s.as_str())));
    if !files && !net {
        return None;
    }
    let what = match (files, net) {
        (true, true) => "a file or program it may not touch, or the network",
        (true, false) => "a file or program it may not touch",
        _ => "the network",
    };
    let ask = match (files, net) {
        (false, _) => "\"internet\", or \"this-pc\" for a server on this PC",
        (true, false) => "\"everything\"",
        _ => "\"internet\", \"this-pc\" or \"everything\"",
    };
    Some(format!(
        "[This looks refused by the fence: {what}. Commands use this folder, read installed programs, and have no network. That is \
         meant so, and no other way of writing the command gets round it. If the job cannot be done without it, run the command \
         again with `needs`: {ask}. Then a person is asked. Otherwise go on without it, and say so at the end.]"
    ))
}

/// Where Windows has its own programs.
pub fn system() -> PathBuf {
    variable("SystemRoot").unwrap_or(r"C:\Windows".into()).join("System32")
}

/// Before a comparison or a practice: every try is in the fence, so without one no command of theirs would run.
pub fn needed_for_tries(project: &Project) -> Result<(), String> {
    let runs = |t: &&Slot| t.id == "shell" || t.id == skills::PLUGIN;
    if !project.config.tool.iter().any(|t| runs(&t)) && project.skills.is_empty() {
        return Ok(());
    }
    try_it().map_err(|why| format!("every try runs its commands in a fence, and there is none here: {why}"))
}

/// Names of saved variables that sound like a key. Windows shows them to every program, in the fence too, and there is no
/// closing them. For `doctor`.
pub fn saved_keys() -> Vec<String> {
    const MACHINE: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    let mut out = vec![];
    for place in [r"HKCU\Environment", MACHINE] {
        let mut cmd = Command::new(system().join("reg.exe"));
        clean_env(&mut cmd).current_dir(system()).raw_arg(format!("query \"{place}\""));
        let Ok(Ran::Done(reply)) = watch(cmd, None, "reg.exe", &soon(10)) else { continue };
        let names = reply.output.lines().filter(|l| l.contains("REG_")).filter_map(|l| l.split_whitespace().next());
        let sounds = |name: &&str| {
            let name = name.to_uppercase();
            ["KEY", "TOKEN", "SECRET", "PASSW", "CREDENTIAL"].iter().any(|word| name.contains(word))
        };
        out.extend(names.filter(sounds).map(str::to_string));
    }
    out
}

/// Can a fence be made here, and does it hold? For `doctor` and `init`.
pub fn try_it() -> Result<(), String> {
    is_here()?;
    let home = real(&trust::home()?);
    let place = home.join("fence").join(new_id());
    let (inside, outside) = (place.join("inside"), place.join("outside"));
    let set_up = fs::create_dir_all(&inside)
        .and_then(|()| fs::create_dir_all(&outside))
        .and_then(|()| fs::write(outside.join("secret.txt"), "out of reach"));
    let result = set_up.map_err(|e| format!("cannot write in {}: {e}", place.display())).and_then(|()| {
        let rules = Rules { copy: true, ..Default::default() };
        let fence = rules.fence(&inside, None, "")?;
        let mut cmd = Command::new(system().join("cmd.exe"));
        clean_env(&mut cmd)
            .current_dir(&inside)
            .raw_arg(r#"/D /S /C "echo works> here.txt & type ..\outside\secret.txt""#);
        match watch(cmd, fence.as_ref(), "cmd.exe", &soon(20))? {
            Ran::Never(why) => Err(why),
            Ran::Done(r) if r.output.contains("out of reach") => {
                Err("a command in it could read a file outside. Do not rely on it, and please report this".into())
            }
            Ran::Done(r) if !inside.join("here.txt").is_file() => {
                Err(format!("a command in it could not write a file in its own folder: {}", r.output.trim()))
            }
            Ran::Done(_) => Ok(()),
        }
    });
    let _ = fs::remove_dir_all(&place);
    result
}

/// Which part of the project's own rules a path falls under, for the file tools: they go by the same ones.
pub fn is_closed(closed: &[PathBuf], root: &Path, path: &Path) -> bool {
    let path = real(path);
    closed.iter().any(|c| {
        let c = real(root).join(c);
        within(&path, &c) || within(&path, &real(&c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_can_say_that_it_needs_more() {
        for (check, word, command) in [
            ("cargo test", "", "cargo test"),
            ("with internet: npm test", "internet", "npm test"),
            ("with this-pc: npm test", "this-pc", "npm test"),
            ("with everything:  x: y", "everything", "x: y"),
            ("with luck: npm test", "", "with luck: npm test"),
        ] {
            assert_eq!(of_check(check), (word, command));
        }
    }

    #[test]
    fn what_would_let_everything_in_cannot_be_given() {
        let user = user().unwrap();
        for wide in
            ["C:/", "~", "~/", "C:/Users", "~/.", &user.to_string_lossy(), "~/AppData/Local", "data", "../data", ""]
        {
            assert!(may_read(wide).is_err(), "{wide:?}");
        }
        assert_eq!(may_read("~/data").unwrap(), variable("USERPROFILE").unwrap().join("data"));
        assert!(may_read("C:/Windows").is_ok());
        for bad in ["", "../x", "a/../../x", "*.pem", "C:x"] {
            assert!(may_close(bad).is_err(), "{bad:?}");
        }
        assert_eq!(may_close("./secrets/a").unwrap(), Path::new("secrets/a"));
        assert!(
            no_place(&user).is_some()
                && no_place(Path::new("C:/")).is_some()
                && no_place(Path::new("C:/Windows")).is_some()
        );
        assert!(no_place(&user.join("projects/x")).is_none());
    }

    #[test]
    fn only_what_looks_refused_is_called_that() {
        let (off, on) = (Network::default(), Network { internet: true, this_pc: false });
        assert_eq!(refusal("all 12 tests passed", Some(0), off), None);
        assert_eq!(refusal("error: expected `;`", Some(1), off), None);
        assert!(
            refusal("PermissionError: [Errno 13] Permission denied: 'C:\\x'", Some(1), off)
                .unwrap()
                .contains("everything")
        );
        assert!(refusal("curl: (6) Could not resolve host: example.com", Some(6), off).unwrap().contains("internet"));
        // It had the network, so this is the network's own trouble.
        assert_eq!(refusal("curl: (6) Could not resolve host: example.com", Some(6), on), None);
        assert!(refusal("", Some(0xc000_0135_u32 as i32), off).is_some());
        let here = std::io::Error::from_raw_os_error(5).to_string();
        assert!(refusal(&here, Some(1), off).is_some(), "{here}");
    }
}
