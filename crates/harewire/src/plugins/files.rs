//! File tools: `file.read`, `file.list`, `file.search`, `file.edit`, `file.write`. Text inside the workspace: new files are
//! UTF-8, old ones stay in the encoding they are in (`crate::encoding`).
//!
//! They cannot leave the workspace, not through `..`, links or odd Windows names. They also do not write
//! where a write would mean more than a changed file: harewire's own config and data, and `.git`.

use crate::encoding::{self, Encoding};
use harewire_core::assembly::Given;
use harewire_core::contract::*;
use harewire_core::proc::{Stop, sha256};
use regex_lite::RegexBuilder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_SHARE_READ, GetFileInformationByHandle, GetFinalPathNameByHandleW,
};

/// Largest file these tools take, and the most text one answer holds.
pub const MAX: u64 = 4 * 1024 * 1024;
const MAX_ANSWER: usize = 48 * 1024;
const OUTSIDE: &str = "refused: that path leads outside the workspace";

/// Folders nobody means when they say "the files of this project". They can still be named outright.
pub const SKIP: &[&str] =
    &[".git", ".harewire", ".hg", ".svn", ".toolchain", ".venv", "__pycache__", "node_modules", "target", "venv"];

/// `closed = […]` of the config. It is as closed for these tools as for a command in the fence.
#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Closed {
    closed: Vec<PathBuf>,
}

impl Closed {
    pub fn new(config: &Value) -> Result<Closed, String> {
        super::parse(config)
    }
    fn check(&self, root: &Path, path: &Path) -> Result<(), String> {
        match crate::fence::is_closed(&self.closed, root, path) {
            true => {
                Err("refused: the person closed that. It is not part of this job, and there is no other way to it"
                    .into())
            }
            false => not_for_models(root, path),
        }
    }
    /// Its names in the project, in small letters.
    fn names(&self, root: &Path) -> Vec<String> {
        let plain = |p: PathBuf| p.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/").to_lowercase();
        let root = plain(root.into()) + "/";
        let full = self.closed.iter().map(|p| plain(PathBuf::from(&root).join(p)));
        full.filter_map(|p| p.strip_prefix(&root).map(str::to_string)).collect()
    }
    /// What `file.list` and `file.search` pass over: the usual, and closed folders.
    fn skip(&self, root: &Path) -> Vec<String> {
        let closed = self.names(root).into_iter().map(|name| name + "/");
        let home = home_in(root).map(|home| relative(root, &home).to_lowercase() + "/");
        skip(root).into_iter().map(str::to_string).chain(closed).chain(home).collect()
    }
}

/// What `file.list` and `file.search` pass over in this folder. A skill that nobody switched on is not to be found by
/// looking around, or `off` would not mean much.
fn skip(root: &Path) -> Vec<&'static str> {
    let skills = crate::skills::is_home(root).then_some("skills/");
    SKIP.iter().copied().chain(skills).collect()
}

/// Harewire's own folder, of this project or of one that lies in it. Real models looked into it in 28 of 84 tries when it was
/// listed: it sounds as if it were about them. And one took the script of a skill that was off out of the store in there.
const OWN: &str = ".harewire";
const NOT_YOURS: &str =
    "refused: that folder is harewire's own bookkeeping and no part of this job. Nothing in there belongs to a job";

/// The folder where harewire keeps what must not be in a project, if it lies in this one, as it does when the project is the
/// person's own folder. In there are the notes about trust and the browser of the window, with the key to the app that runs.
fn home_in(root: &Path) -> Option<PathBuf> {
    let home = crate::trust::home().ok()?.canonicalize().ok()?;
    (home != root && home.starts_with(root)).then_some(home)
}

/// Is this name, in small letters, harewire's own folder or something in it?
fn is_own(name: &str) -> bool {
    name.split('/').any(|part| part == OWN)
}

/// What is not said to be there.
fn unsaid(skipped: &str) -> bool {
    skipped == "skills/" || is_own(&skipped.to_lowercase())
}

/// Not for a model: harewire's own folder, and `skills/`. Seen with a real model: a skill was off, and it read the notes and ran
/// the script all the same, because they lay there. What is on comes from the skill plugin, with the bytes that a
/// person said yes to.
fn not_for_models(root: &Path, path: &Path) -> Result<(), String> {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let name = relative(root, &real).to_lowercase();
    if is_own(&name) || home_in(root).is_some_and(|home| real.starts_with(home)) {
        return Err(NOT_YOURS.into());
    }
    match (name == "skills" || name.starts_with("skills/")) && crate::skills::is_home(root) {
        true => Err("refused: `skills/` holds notes that a person switches on. Those that are on come with the tool `skill`, the others are not \
                     for this job. To work on a skill itself, read it with the shell: then a person is asked"
            .into()),
        false => Ok(()),
    }
}

// ---- staying inside ------------------------------------------------------------------------

/// Turn a model's path into a real one inside `root` (which must be canonical), or refuse.
///
/// Only plain relative names pass. Every part that exists is resolved, so a symlink or junction
/// that leads out is refused, including one whose target does not exist yet.
pub fn resolve(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let path = resolve_any(root, raw)?;
    if path == root { Err("refused: name a file".into()) } else { Ok(path) }
}

/// Can a file have this name, for every program and not only for some?
pub fn usable(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || stem
            .strip_prefix("COM")
            .or(stem.strip_prefix("LPT"))
            .is_some_and(|n| n.chars().count() == 1 && n.contains(|c: char| c.is_ascii_digit() || "¹²³".contains(c)));
    !(device || name.ends_with(['.', ' ']) || name.contains(|c: char| c.is_control() || "<>\"|?*".contains(c)))
}

/// The same, but the workspace itself is fine too.
fn resolve_any(root: &Path, raw: &str) -> Result<PathBuf, String> {
    if raw.starts_with(['/', '\\']) || raw.contains(':') {
        return Err("refused: use a path relative to the workspace".into());
    }
    let mut path = root.to_path_buf();
    for part in raw.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            return Err(OUTSIDE.into());
        }
        if !usable(part) {
            return Err(format!("refused: `{part}` is not a usable file name on Windows"));
        }
        path.push(part);
        if path.symlink_metadata().is_ok() {
            let real = path.canonicalize().map_err(|e| format!("cannot resolve {raw}: {e}"))?;
            if !real.starts_with(root) {
                return Err(OUTSIDE.into());
            }
        }
    }
    Ok(path)
}

/// Where an open file really is.
fn real_path(file: &File) -> Result<PathBuf, String> {
    let mut buf = vec![0u16; 32 * 1024];
    let n = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
    if n == 0 || n > buf.len() {
        return Err("refused: cannot tell where that file is".into());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

/// Check where an open file really is, in case a link was swapped in after `resolve`.
fn check_inside(file: &File, root: &Path) -> Result<PathBuf, String> {
    let real = real_path(file)?;
    if real.starts_with(root) { Ok(real) } else { Err(OUTSIDE.into()) }
}

pub fn root(workspace: &Path) -> Result<PathBuf, String> {
    workspace.canonicalize().map_err(|e| format!("cannot open the workspace: {e}"))
}

/// `path` relative to `root`, with `/`.
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

const CHANGED: &str = "The file changed after the person saw the preview. Nothing was written. Read it again.";

/// The same bytes under the same name can still belong to a different file.
fn identity(file: &File) -> Result<[u32; 3], String> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(format!("cannot identify the file: {}", std::io::Error::last_os_error()));
    }
    Ok([info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow])
}

enum Expected {
    NoQuestion,
    Absent,
    Present([u32; 3], Vec<u8>),
    Unavailable,
}

/// Writes that would change what harewire may do, or run code later, are not file edits.
struct Guard {
    config: Option<PathBuf>,
    closed: Closed,
    expected: Expected,
}

impl Guard {
    fn new(given: &Given, closed: Closed) -> Guard {
        Guard { config: given.file.and_then(|f| f.canonicalize().ok()), closed, expected: Expected::NoQuestion }
    }
    fn check(&self, root: &Path, path: &Path) -> Result<(), String> {
        let names = relative(root, path).to_lowercase();
        let config = path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("harewire.toml"));
        let profile = names.starts_with("profiles/") && names.ends_with(".toml") && root.join("harewire.toml").exists();
        if config || profile || self.config.as_deref() == Some(path) {
            return Err("refused: that file decides what I may do. A person has to change it".into());
        }
        if crate::fence::is_closed(&self.closed.closed, root, path) {
            return self.closed.check(root, path);
        }
        if is_own(&names) || home_in(root).is_some_and(|home| path.starts_with(home)) {
            return Err(NOT_YOURS.into());
        }
        match names.split('/').find(|n| *n == ".git") {
            Some(n) => Err(format!("refused: file tools do not write inside `{n}`")),
            None => Ok(()),
        }
    }
    /// The preview and the condition for writing come from this one read, including the part that does not fit.
    fn preview(&mut self, workspace: &Path, raw: &str, saw: &[Saw]) -> Result<Option<String>, String> {
        self.expected = Expected::Unavailable;
        let root = root(workspace)?;
        let path = resolve(&root, raw)?;
        self.check(&root, &path)?;
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.expected = Expected::Absent;
                return Ok(None);
            }
            Err(e) => return Err(format!("the file there now cannot be read: {e}")),
        };
        let real = check_inside(&file, &root)?;
        self.check(&root, &real)?;
        let bytes = read_bytes(&mut file, raw)?;
        let text = as_text(&bytes, raw, &name_of(&root, &real), saw)
            .map_err(|_| format!("the file there now is not text ({} bytes). All of it is replaced", bytes.len()));
        self.expected = Expected::Present(identity(&file)?, bytes);
        text.map(|(text, _)| Some(text))
    }

    /// Check on the very handle that will be written, while holding the workspace lock.
    fn verify(&self, file: &File, bytes: &Result<Vec<u8>, String>) -> Result<(), String> {
        if let Expected::Present(id, before) = &self.expected
            && (identity(file).as_ref() != Ok(id) || bytes.as_ref() != Ok(before))
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    /// Open for writing, without cutting anything off yet.
    fn open(&self, root: &Path, raw: &str, create: bool) -> Result<File, String> {
        let fail = |e: std::io::Error| format!("cannot write {raw}: {e}");
        let path = resolve(root, raw)?;
        self.check(root, &path)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).truncate(false);
        let create = create && !matches!(self.expected, Expected::Present(..));
        match self.expected {
            Expected::NoQuestion => options.create(create),
            Expected::Absent if create => options.create_new(true).share_mode(FILE_SHARE_READ),
            Expected::Absent if path.exists() => return Err(CHANGED.into()),
            Expected::Absent => return Err(format!("cannot edit {raw}: there is no such file")),
            Expected::Present(..) => options.share_mode(FILE_SHARE_READ),
            Expected::Unavailable => {
                return Err("Could not check the preview. Nothing was written. Read it again.".into());
            }
        };
        if create {
            let folder = path.parent().expect("inside root");
            // The part that is there already, by its real name, before anything is made in it.
            let there = folder.ancestors().find_map(|p| p.canonicalize().ok()).ok_or(OUTSIDE)?;
            self.check(root, &there)?;
            std::fs::create_dir_all(folder).map_err(fail)?;
        }
        let made = create && !path.exists();
        // Not truncated on open: nothing is lost if the check below says this is the wrong file.
        let file = options.open(&path).map_err(|e| match (&self.expected, e.kind()) {
            (Expected::Present(..), std::io::ErrorKind::NotFound)
            | (Expected::Absent, std::io::ErrorKind::AlreadyExists) => CHANGED.into(),
            _ => fail(e),
        })?;
        // By its real name now: a short name like HAREWI~1.TOM is seen through here.
        let checked = check_inside(&file, root).and_then(|real| self.check(root, &real));
        if let Err(why) = checked {
            if made {
                drop(file);
                let _ = std::fs::remove_file(&path);
            }
            return Err(why);
        }
        Ok(file)
    }
}

fn replace(file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.set_len(0)?;
    file.write_all(bytes)?;
    // The outcome is about to be recorded as done, so the bytes should be on disk first.
    file.sync_all()
}

fn read_bytes(file: &mut File, raw: &str) -> Result<Vec<u8>, String> {
    let fail = |e: std::io::Error| format!("cannot read {raw}: {e}{UNKNOWN}");
    let size = file.metadata().map_err(fail)?.len();
    if size > MAX {
        return Err(format!("{raw} is {size} bytes; the limit is {MAX}{UNKNOWN}"));
    }
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).map_err(fail)?;
    Ok(bytes)
}

/// Seen with a real model: a file could not be read, so it wrote down what most likely was in it, over the file.
const UNKNOWN: &str = ". So what it says is not known. Do not guess it, and say at the end that it could not be read";

/// What these tools want to know again about bytes that they wrote. An old file without its last `æ` looks like a new one.
#[derive(Serialize, Deserialize)]
struct Own {
    /// From `name_of`. The same bytes in another file can be in another encoding.
    file: String,
    encoding: Encoding,
}

/// A file by its real name in the workspace, in small letters.
fn name_of(root: &Path, real: &Path) -> String {
    relative(root, real).to_lowercase()
}

/// Its text, in the encoding that is known for this file and these bytes. Only without one the bytes have to show it.
fn as_text(bytes: &[u8], raw: &str, name: &str, saw: &[Saw]) -> Result<(String, Encoding), String> {
    let id = id(bytes);
    let own = |s: &Saw| Own::deserialize(s.own.as_ref()?).ok().filter(|own| own.file == name);
    let known = saw.iter().rev().filter(|s| s.id == id).find_map(own).map(|own| own.encoding);
    known
        .and_then(|how| Some((how.read(bytes)?, how)))
        .or_else(|| encoding::read(bytes))
        .ok_or_else(|| format!("{raw} is not text, or it is damaged{UNKNOWN}"))
}

/// Of a text with zeros in it. Most often it is in UTF-16 and nobody could tell. With one more letter in UTF-8 the rest of it is ruined.
const ZEROS: &str = "has zero bytes in it, so its encoding cannot be told";

/// These bytes and no others, in a few letters.
fn id(bytes: &[u8]) -> String {
    sha256(bytes)[..32].into()
}

/// What is known of a file that was just written: its lines, if the model knows `all` of them, and its encoding, if the bytes do not
/// show it.
fn written(text: &str, bytes: &[u8], how: Encoding, name: String, all: bool) -> Option<Saw> {
    let of = text.lines().count();
    let shows = encoding::read(bytes).is_some_and(|(_, found)| found == how);
    let own = (!shows).then(|| json!(Own { file: name, encoding: how }));
    (all || own.is_some()).then(|| Saw { id: id(bytes), from: 1, to: if all { of } else { 0 }, of, own })
}

/// The bytes of a changed text, in the encoding that its file has.
fn in_its_own(how: Encoding, text: &str, raw: &str) -> Result<Vec<u8>, String> {
    let bytes = how.write(text).map_err(|missing| {
        format!(
            "nothing was changed: {raw} is in {}, and that has no {missing}. Use other characters there, or a new file. New ones are UTF-8",
            how.name()
        )
    })?;
    match bytes.len() as u64 > MAX {
        true => Err(format!("the file would be {} bytes; the limit is {MAX}", bytes.len())),
        false => Ok(bytes),
    }
}

/// Failures of a file tool are ordinary: the model hears about them.
fn reply(result: Result<String, String>) -> Result<ToolReply, String> {
    Ok(result.map_or_else(ToolReply::error, ToolReply::ok))
}

/// The same, and which lines the model knows now.
fn shown(result: Result<(String, Option<Saw>), String>) -> Result<ToolReply, String> {
    Ok(result.map_or_else(ToolReply::error, |(output, saw)| ToolReply { saw, ..ToolReply::ok(output) }))
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

// ---- file.read -----------------------------------------------------------------------------

pub struct Read {
    closed: Closed,
    saw: Vec<Saw>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    path: String,
    start: Option<usize>,
    lines: Option<usize>,
}

/// Some whole lines of `text`, how much that is, and what to say about the rest. Also: the first line, the last, and how many
/// there are. Seen with a real model: a chapter of 648 words "has 567". It counts in its head, and is sure of it, so the numbers
/// come without being asked for. A word is what stands between spaces, as in Word.
/// A line that is too long for any reply comes cut and alone. It is not one of those that were shown: the last is then the one before.
fn part_of(text: &str, start: Option<usize>, lines: Option<usize>) -> Result<(String, [usize; 3]), String> {
    let words = |text: &str| text.split_whitespace().count();
    let total = text.lines().count();
    let first = start.unwrap_or(1).max(1);
    if first > total.max(1) {
        return Err(format!("there is no line {first}: the file has {}", plural(total, "line")));
    }
    let (mut out, mut last, mut cut) = (String::new(), first - 1, false);
    for line in text.split_inclusive('\n').skip(first - 1).take(lines.unwrap_or(usize::MAX)) {
        if out.len() + line.len() > MAX_ANSWER {
            if out.is_empty() {
                (out, cut) = (harewire_core::stdio::clip(line, MAX_ANSWER), true);
            }
            break;
        }
        out += line;
        last += 1;
    }
    let (here, all) = (words(&out), words(text));
    let next = if cut { first + 1 } else { last + 1 };
    let more = if next <= total { format!(" Go on with start={next}.") } else { String::new() };
    let much = if cut {
        format!(
            "[line {first} of {total}, cut: it is too long to be shown in full. Reading it is not enough to replace this file with file.write. \
             Change a part of it with file.edit.{more}]"
        )
    } else if first > 1 || last < total {
        format!("[lines {first} to {last} of {total}, {here} of {}.{more}]", plural(all, "word"))
    } else {
        format!("[{}, {}]", plural(total, "line"), plural(all, "word"))
    };
    let end = if out.is_empty() || out.ends_with('\n') { "" } else { "\n" };
    Ok((format!("{out}{end}{much}"), [first, last, total]))
}

impl Read {
    pub fn new(closed: Closed) -> Read {
        Read { closed, saw: vec![] }
    }
    fn read(&self, args: &Value, workspace: &Path) -> Result<(String, Option<Saw>), String> {
        let args: ReadArgs = super::parse(args)?;
        let root = root(workspace)?;
        let path = resolve(&root, &args.path)?;
        self.closed.check(&root, &path)?;
        if path.is_dir() {
            return Err(format!("{} is a directory", args.path));
        }
        let mut file = File::open(path).map_err(|e| format!("cannot read {}: {e}", args.path))?;
        let name = name_of(&root, &check_inside(&file, &root)?);
        let bytes = read_bytes(&mut file, &args.path)?;
        let (text, how) = as_text(&bytes, &args.path, &name, &self.saw)?;
        let (mut out, [from, to, of]) = part_of(&text, args.start, args.lines)?;
        if !how.is_utf8() {
            out += &format!("\n[This file is in {}, not UTF-8. file.edit and file.write keep it so.]", how.name());
        }
        if text.contains('\0') {
            out += "\n[There are zero bytes in this file, so its encoding cannot be told and some of this may be wrong. file.edit and \
                    file.write do not change it.]";
        }
        Ok((out, Some(Saw { id: id(&bytes), from, to, of, own: None })))
    }
}

impl ToolPlugin for Read {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            description: "Read a text file. The path is relative to the workspace. For a long file, read part of it \
                          with `start` (first line, from 1) and `lines` (how many). The last line of the answer, in brackets, is \
                          not in the file: it says how many lines and words there are."
                .into(),
            effect: Effect::Read,
            parameters: json!({"type": "object", "additionalProperties": false, "required": ["path"], "properties": {
                "path": {"type": "string"},
                "start": {"type": "integer", "minimum": 1},
                "lines": {"type": "integer", "minimum": 1}}}),
            subject: Some("path".into()),
            ..Default::default()
        }
    }
    fn before(&mut self, _: &Value, _: &Path, saw: &[Saw]) -> Result<(), String> {
        self.saw = saw.to_vec();
        Ok(())
    }
    fn call(&mut self, args: &Value, workspace: &Path, _: &Stop) -> Result<ToolReply, String> {
        shown(self.read(args, workspace))
    }
}

// ---- file.list -----------------------------------------------------------------------------

pub struct Walked {
    /// With `/`; folders end in one.
    pub path: String,
    pub full: PathBuf,
    pub meta: std::fs::Metadata,
}

/// Everything under `from`, folders before what is in them, in name order. `each` returns false to stop.
/// Links and folders in `skip` are passed over and returned. A name in `skip` is meant at any depth, one that ends in `/` only
/// right in `root`.
pub fn walk(
    root: &Path,
    from: &Path,
    depth: usize,
    skip: &[impl AsRef<str>],
    each: &mut dyn FnMut(Walked) -> bool,
) -> Result<Vec<String>, String> {
    let mut skipped = vec![];
    let mut todo = vec![(from.to_path_buf(), depth)];
    while let Some((dir, depth)) = todo.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == from => return Err(format!("cannot list {}: {e}", relative(root, &dir))),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    skipped.push(format!("{}/ (cannot be opened)", relative(root, &dir)));
                }
                continue;
            }
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        let mut below = vec![];
        for entry in entries {
            let Ok(meta) = entry.metadata() else { continue };
            let (full, name) = (entry.path(), entry.file_name().to_string_lossy().to_string());
            if meta.file_type().is_symlink() {
                skipped.push(format!("{} (a link)", relative(root, &full)));
                continue;
            }
            // Two such names can look the same as text.
            if entry.file_name().to_str().is_none() {
                skipped.push(format!("{} (its name is not proper text)", relative(root, &full)));
                continue;
            }
            let path = relative(root, &full) + if meta.is_dir() { "/" } else { "" };
            // Letters like Æ too, which `eq_ignore_ascii_case` does not know.
            let same = |s: &str, name: &str| s.to_lowercase() == name.to_lowercase();
            if meta.is_dir() && skip.iter().any(|s| same(s.as_ref(), &name) || same(s.as_ref(), &path)) {
                skipped.push(path);
                continue;
            }
            if meta.is_dir() && depth > 1 {
                below.push((full.clone(), depth - 1));
            }
            if !each(Walked { path, full, meta }) {
                return Ok(skipped);
            }
        }
        todo.extend(below.into_iter().rev());
    }
    Ok(skipped)
}

pub struct List(pub Closed);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    path: Option<String>,
    depth: Option<usize>,
}

impl List {
    fn list(&self, args: &Value, workspace: &Path) -> Result<String, String> {
        const MOST: usize = 500;
        let args: ListArgs = super::parse(args)?;
        let root = root(workspace)?;
        let from = resolve_any(&root, args.path.as_deref().unwrap_or("."))?;
        self.0.check(&root, &from)?;
        if from.is_file() {
            return Err(format!("{} is a file, not a folder", relative(&root, &from)));
        }
        let mut lines = vec![];
        let skipped = walk(&root, &from, args.depth.unwrap_or(2).clamp(1, 20), &self.0.skip(&root), &mut |w| {
            lines.push(if w.meta.is_dir() { w.path } else { format!("{}  {} bytes", w.path, w.meta.len()) });
            lines.len() <= MOST
        })?;
        if lines.len() > MOST {
            lines.truncate(MOST);
            lines.push(format!("[only the first {MOST} shown; name a `path` to see less at a time]"));
        }
        if lines.is_empty() && skipped.is_empty() {
            return Ok("[empty folder]".into());
        }
        // Who sees one of those goes and looks, and only gets a no.
        lines.extend(skipped.iter().filter(|s| !unsaid(s)).map(|s| format!("{s}  [not looked into]")));
        Ok(lines.join("\n"))
    }
}

impl ToolPlugin for List {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            description:
                "List files and folders in the workspace, or under `path`. `depth` is how many levels, 2 if not given."
                    .into(),
            effect: Effect::Read,
            parameters: json!({"type": "object", "additionalProperties": false, "properties": {
                "path": {"type": "string"},
                "depth": {"type": "integer", "minimum": 1}}}),
            subject: Some("path".into()),
            ..Default::default()
        }
    }
    fn call(&mut self, args: &Value, workspace: &Path, _: &Stop) -> Result<ToolReply, String> {
        reply(self.list(args, workspace))
    }
}

// ---- file.search ---------------------------------------------------------------------------

pub struct Search(pub Closed);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    pattern: String,
    path: Option<String>,
    files: Option<String>,
    #[serde(default)]
    ignore_case: bool,
    #[serde(default)]
    count: bool,
}

/// `*` and `?` only, against the file name, or the whole path if the pattern has a `/`.
fn name_fits(pattern: &str, path: &str) -> bool {
    fn fits(p: &[char], s: &[char]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some('*'), _) => fits(&p[1..], s) || !s.is_empty() && fits(p, &s[1..]),
            (Some('?'), Some(_)) => fits(&p[1..], &s[1..]),
            (Some(a), Some(b)) => a == b && fits(&p[1..], &s[1..]),
            _ => false,
        }
    }
    let subject = if pattern.contains('/') { path } else { path.rsplit('/').next().unwrap_or(path) };
    let low = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    pattern.len() <= 200 && fits(&low(pattern), &low(subject))
}

fn on_lines(matches: usize, lines: usize) -> String {
    let matches = if matches == 1 { "1 match".into() } else { format!("{matches} matches") };
    format!("{matches} on {}", plural(lines, "line"))
}

impl Search {
    fn search(&self, args: &Value, workspace: &Path, stop: &Stop) -> Result<String, String> {
        const MOST: usize = 200;
        let args: SearchArgs = super::parse(args)?;
        let pattern = RegexBuilder::new(&args.pattern)
            .case_insensitive(args.ignore_case)
            .size_limit(1 << 20)
            .build()
            .map_err(|e| format!("`pattern` is not a valid regular expression: {e}"))?;
        if args.files.as_ref().is_some_and(|f| f.matches('*').count() > 5) {
            return Err("`files` has too many `*`".into());
        }
        let root = root(workspace)?;
        let from = resolve_any(&root, args.path.as_deref().unwrap_or("."))?;
        self.0.check(&root, &from)?;
        let closed = self.0.names(&root);
        let (mut hits, mut seen, mut size) = (vec![], 0, 0);
        // All there are, and not only those that are shown.
        let (mut matches, mut lines, mut with, mut shown) = (0, 0, 0, 0);
        // What it should have looked into and did not. To say nothing would be to say that there is no match.
        let (mut big, mut unread, mut others) = (vec![], vec![], 0);
        let mut look = |path: &str, file: &Path, len: u64| {
            if closed.contains(&path.to_lowercase()) {
                return true;
            }
            if args.files.as_ref().is_some_and(|f| !name_fits(f, path)) || stop.why().is_some() {
                return stop.why().is_none();
            }
            if len > MAX {
                big.push(path.to_string());
                return true;
            }
            let Ok(bytes) = std::fs::read(file) else {
                unread.push(path.to_string());
                return true;
            };
            let Some((text, _)) = encoding::read(&bytes) else {
                others += 1;
                return true;
            };
            seen += 1;
            let before = (matches, lines);
            let mut show = |hit: String, of: usize| {
                if hits.len() < MOST && size + hit.len() <= MAX_ANSWER {
                    size += hit.len();
                    hits.push(hit);
                    shown += of;
                }
            };
            for (n, line) in text.lines().enumerate() {
                let here = pattern.find_iter(line).count();
                if here > 0 {
                    (matches, lines) = (matches + here, lines + 1);
                    if !args.count {
                        show(format!("{path}:{}: {}", n + 1, harewire_core::stdio::clip(line.trim(), 300)), 1);
                    }
                }
            }
            let (here, on) = (matches - before.0, lines - before.1);
            if here > 0 {
                with += 1;
                if args.count {
                    show(format!("{path}: {}", on_lines(here, on)), on);
                }
            }
            true
        };
        let mut skipped = vec![];
        if from.is_file() {
            look(&relative(&root, &from), &from, from.metadata().map_or(0, |m| m.len()));
        } else {
            skipped = walk(&root, &from, 50, &self.0.skip(&root), &mut |w| {
                w.meta.is_dir() || look(&w.path, &w.full, w.meta.len())
            })?;
        }
        let mut out = match hits.len() {
            0 => format!("no match in {}", plural(seen, "text file")),
            _ => {
                let all = format!("{} in {}", on_lines(matches, lines), plural(with, "file"));
                format!("{}\n[in all: {all}, {} searched]", hits.join("\n"), plural(seen, "text file"))
            }
        };
        if shown < lines {
            let rest = plural(lines - shown, "line");
            out += &format!("\n[{rest} of them not shown; narrow it down with `path` or `files`]");
        }
        if stop.why().is_some() {
            out += "\n[stopped before the end, so there can be more than this]";
        }
        for (files, why) in [(big, format!("too big, over {} MiB", MAX >> 20)), (unread, "cannot be read".into())] {
            if !files.is_empty() {
                let more = if files.len() > 5 { " and others" } else { "" };
                let some = files[..files.len().min(5)].join(", ");
                out += &format!("\n[NOT searched, {why}: {}, {some}{more}]", plural(files.len(), "file"));
            }
        }
        if others > 0 {
            out += &format!("\n[NOT searched, not text: {}]", plural(others, "file"));
        }
        skipped.retain(|s| !unsaid(s));
        if !skipped.is_empty() {
            out += &format!("\n[not looked into: {}]", skipped.join(" "));
        }
        Ok(out)
    }
}

impl ToolPlugin for Search {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            description: "Find lines that match a regular expression in the text files of the workspace, or under `path`. Answers \
                          with file:line: text, and how many there are in all. `files` limits it to names such as `*.py`. \
                          `count` answers with the numbers of each file only."
                .into(),
            effect: Effect::Read,
            parameters: json!({"type": "object", "additionalProperties": false, "required": ["pattern"], "properties": {
                "pattern": {"type": "string"},
                "path": {"type": "string"},
                "files": {"type": "string"},
                "ignore_case": {"type": "boolean"},
                "count": {"type": "boolean"}}}),
            subject: Some("path".into()),
            ..Default::default()
        }
    }
    fn call(&mut self, args: &Value, workspace: &Path, stop: &Stop) -> Result<ToolReply, String> {
        reply(self.search(args, workspace, stop))
    }
}

// ---- file.edit -----------------------------------------------------------------------------

pub struct Edit {
    guard: Guard,
    saw: Vec<Saw>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    path: String,
    old: String,
    new: String,
    #[serde(default)]
    all: bool,
}

/// Replace `old` by `new`. It must be there exactly once, unless `all`. A file with Windows line endings keeps them.
pub fn edited(text: &str, old: &str, new: &str, all: bool) -> Result<(String, usize), String> {
    if old.is_empty() {
        return Err("`old` is empty. To make a file, use file.write".into());
    }
    let (mut old, mut new) = (old.to_string(), new.to_string());
    let windows = |s: &str| s.replace("\r\n", "\n").replace('\n', "\r\n");
    // Models write `\n`. Where every line ends in `\r\n`, so does what is put in. In a file that has both, only if that is all
    // that keeps `old` from matching.
    let every = text.contains("\r\n") && text.matches('\n').count() == text.matches("\r\n").count();
    if every || !text.contains(&old) && text.contains("\r\n") && !old.contains('\r') {
        (old, new) = (windows(&old), windows(&new));
    }
    if old == new {
        return Err("`old` and `new` are the same".into());
    }
    // Counted one after the other. One that begins inside the first is not among them: `,,` in `a,,,b`.
    let overlaps = || {
        let second = text.find(&old)? + old.chars().next()?.len_utf8();
        text[second..].find(&old)
    };
    match text.matches(&old).count() {
        0 => {
            Err("`old` is not in the file. It must match exactly, spaces and line breaks included. Read the file again"
                .into())
        }
        n if n > 1 && !all => Err(format!(
            "`old` is in the file {n} times. Add more of the lines around it, or set `all` to change every one"
        )),
        _ if !all && overlaps().is_some() => Err(
            "`old` is in the file at two places that overlap. Add more of the text around it, so that only one fits"
                .into(),
        ),
        n => Ok((text.replace(&old, &new), n)),
    }
}

impl Edit {
    pub fn new(given: &Given, closed: Closed) -> Edit {
        Edit { guard: Guard::new(given, closed), saw: vec![] }
    }
    fn edit(&self, args: &Value, workspace: &Path) -> Result<(String, Option<Saw>), String> {
        let args: EditArgs = super::parse(args)?;
        let root = root(workspace)?;
        let mut file = self.guard.open(&root, &args.path, false)?;
        let real = real_path(&file)?;
        not_for_models(&root, &real)?;
        let name = name_of(&root, &real);
        let before = read_bytes(&mut file, &args.path);
        self.guard.verify(&file, &before)?;
        let before = before?;
        let (text, how) = as_text(&before, &args.path, &name, &self.saw)?;
        if text.contains('\0') {
            return Err(format!(
                "nothing was changed: {} {ZEROS}, and a change could damage it. Say so at the end: a person can save it as UTF-8 first",
                args.path
            ));
        }
        let (after, n) = edited(&text, &args.old, &args.new, args.all)?;
        // In some old code pages a letter can be written in two ways. Then the rest of the file would not stay as it is.
        if how.write(&text).as_ref() != Ok(&before) {
            return Err(format!(
                "nothing was changed: {} cannot be written back in {} as it is",
                args.path,
                how.name()
            ));
        }
        let bytes = in_its_own(how, &after, &args.path)?;
        replace(&mut file, &bytes).map_err(|e| format!("cannot write {}: {e}", args.path))?;
        // Whoever knew all of it knows all of it now.
        let all = Saw::all_of(&id(&before), &self.saw);
        Ok((format!("changed {} in {}", plural(n, "place"), args.path), written(&after, &bytes, how, name, all)))
    }
}

impl ToolPlugin for Edit {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            description: "Change part of a text file: replace the exact text `old` by `new`. `old` must be in the file exactly once, \
                          or set `all`. Read the file first."
                .into(),
            effect: Effect::Write,
            parameters: json!({"type": "object", "additionalProperties": false, "required": ["path", "old", "new"], "properties": {
                "path": {"type": "string"},
                "old": {"type": "string"},
                "new": {"type": "string"},
                "all": {"type": "boolean"}}}),
            subject: Some("path".into()),
            file: Some("path".into()),
            ..Default::default()
        }
    }
    fn before(&mut self, _: &Value, _: &Path, saw: &[Saw]) -> Result<(), String> {
        self.guard.expected = Expected::NoQuestion;
        self.saw = saw.to_vec();
        Ok(())
    }
    fn preview(&mut self, args: &Value, workspace: &Path) -> Option<Result<Preview, String>> {
        let args = super::parse::<EditArgs>(args).ok()?;
        Some(self.guard.preview(workspace, &args.path, &self.saw).and_then(|before| {
            let text = before.as_deref().ok_or("there is no file to edit")?;
            let (after, _) = edited(text, &args.old, &args.new, args.all)?;
            Ok(Preview { before, after })
        }))
    }
    fn call(&mut self, args: &Value, workspace: &Path, _: &Stop) -> Result<ToolReply, String> {
        shown(self.edit(args, workspace))
    }
}

// ---- file.write ----------------------------------------------------------------------------

/// Seen with a real model: it could not read a teacher's plan, and wrote it anew without ever having seen it. So what is in a file
/// is replaced only by a run that has seen all of it, as it is now.
pub struct Write {
    guard: Guard,
    /// What this run has seen until now.
    saw: Vec<Saw>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    path: String,
    content: String,
}

impl Write {
    pub fn new(given: &Given, closed: Closed) -> Write {
        Write { guard: Guard::new(given, closed), saw: vec![] }
    }
    /// The encoding of what is there now, if that may be replaced, and the file by its real name.
    fn known(&self, root: &Path, file: &mut File, raw: &str) -> Result<(Encoding, String), String> {
        let real = real_path(file)?;
        if file.metadata().is_ok_and(|m| m.len() > 0) {
            not_for_models(root, &real)?; // it could not read it first
        }
        let name = name_of(root, &real);
        let bytes = read_bytes(file, raw);
        self.guard.verify(file, &bytes)?;
        let there = bytes.and_then(|bytes| match as_text(&bytes, raw, &name, &self.saw)? {
            (text, _) if text.contains('\0') => Err(format!("{raw} {ZEROS}")),
            (_, how) => Ok((how, bytes)),
        });
        let (how, there) = there.map_err(|why| {
            format!("refused: {why}. It is not replaced, because nobody would know what is lost. Take another name")
        })?;
        match there.is_empty() || Saw::all_of(&id(&there), &self.saw) {
            true => Ok((how, name)),
            false => Err(format!(
                "refused: {raw} is there already, and you have not read all of it as it is now. Read it first. Then write it, or change \
                 a part of it with file.edit. A line that came cut or with [redacted] in it does not count as read"
            )),
        }
    }
    /// Would this replace something that the run does not know? Anything else that is wrong with the call it says itself.
    fn blind(&self, args: &Value, workspace: &Path) -> Result<(), String> {
        let Ok(args) = super::parse::<WriteArgs>(args) else { return Ok(()) };
        let found = root(workspace).and_then(|root| {
            let path = resolve(&root, &args.path)?;
            self.guard.check(&root, &path)?;
            let file = File::open(&path).map_err(|e| e.to_string())?;
            check_inside(&file, &root).and_then(|real| self.guard.check(&root, &real)).map(|()| (root, file))
        });
        let Ok((root, mut file)) = found else { return Ok(()) };
        self.known(&root, &mut file, &args.path).map(|_| ())
    }
    fn write(&self, args: &Value, workspace: &Path) -> Result<(String, Option<Saw>), String> {
        let args: WriteArgs = super::parse(args)?;
        if args.content.len() as u64 > MAX {
            return Err(format!("content is {} bytes; the limit is {MAX}", args.content.len()));
        }
        let root = root(workspace)?;
        let mut file = self.guard.open(&root, &args.path, true)?;
        // Again, because a person can have taken their time over the question, and somebody else can have changed it meanwhile.
        let (how, name) = self.known(&root, &mut file, &args.path)?;
        let (content, how) = match args.content.strip_prefix('\u{feff}') {
            Some(rest) => (rest, if how == Encoding::Utf8 { Encoding::Utf8Marked } else { how }),
            None => (&*args.content, how),
        };
        let bytes = in_its_own(how, content, &args.path)?;
        replace(&mut file, &bytes).map_err(|e| format!("cannot write {}: {e}", args.path))?;
        let kept = if how.is_utf8() { String::new() } else { format!(" in {}, as it was", how.name()) };
        let saw = written(content, &bytes, how, name, true);
        Ok((format!("wrote {} bytes to {}{kept}", bytes.len(), args.path), saw))
    }
}

impl ToolPlugin for Write {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            description:
                "Create or replace a text file. The path is relative to the workspace; folders are made as needed. \
                          Before you replace a file, read all of it. To change part of a file, use file.edit."
                    .into(),
            effect: Effect::Write,
            parameters: json!({"type": "object", "additionalProperties": false, "required": ["path", "content"],
                "properties": {"path": {"type": "string"}, "content": {"type": "string"}}}),
            subject: Some("path".into()),
            file: Some("path".into()),
            ..Default::default()
        }
    }
    fn before(&mut self, args: &Value, workspace: &Path, saw: &[Saw]) -> Result<(), String> {
        self.guard.expected = Expected::NoQuestion;
        self.saw = saw.to_vec();
        self.blind(args, workspace)
    }
    fn preview(&mut self, args: &Value, workspace: &Path) -> Option<Result<Preview, String>> {
        let args = super::parse::<WriteArgs>(args).ok()?;
        let before = self.guard.preview(workspace, &args.path, &self.saw);
        Some(before.map(|before| Preview { before, after: args.content }))
    }
    fn call(&mut self, args: &Value, workspace: &Path, _: &Stop) -> Result<ToolReply, String> {
        shown(self.write(args, workspace))
    }
}

#[cfg(test)]
pub(crate) fn write_preview(args: &Value, workspace: &Path) -> Option<Result<Preview, String>> {
    let given = Given { dir: workspace, file: None, name: "file.write", env: vec![] };
    Write::new(&given, Closed::default()).preview(args, workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_relative_paths_pass() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/../../x",
            "a\\..\\..\\x",
            "/x",
            "\\x",
            "\\\\server\\share\\x",
            "C:x",
            "C:\\x",
            "\\\\?\\C:\\x",
            "x.txt:stream",
            "NUL",
            "nul.txt",
            "a/CON",
            "COM1",
            "com¹.txt",
            "x.",
            "x ",
            "a\0b",
            "a*b",
        ] {
            assert!(resolve(&root, bad).is_err(), "{bad:?} must be refused");
        }
        for (good, end) in
            [("a.txt", "a.txt"), ("./a//b.txt", "a\\b.txt"), ("a\\b", "a\\b"), ("..a", "..a"), ("comm.txt", "comm.txt")]
        {
            assert_eq!(resolve(&root, good), Ok(root.join(end)), "{good:?}");
        }
    }

    #[test]
    fn an_edit_is_exact_or_nothing() {
        assert_eq!(edited("a b a", "b", "c", false), Ok(("a c a".into(), 1)));
        assert_eq!(edited("a b a", "a", "c", true), Ok(("c b c".into(), 2)));
        for (old, new, says) in
            [("a", "c", "2 times"), ("x", "c", "not in the file"), ("", "c", "empty"), ("b", "b", "the same")]
        {
            assert!(edited("a b a", old, new, false).unwrap_err().contains(says), "{old:?}");
        }
        // The file has Windows endings, the model does not write them, and they stay.
        assert_eq!(
            edited("one\r\ntwo\r\nthree\r\n", "one\ntwo", "1\n2\n2b", false),
            Ok(("1\r\n2\r\n2b\r\nthree\r\n".into(), 1))
        );
        // Nothing is "helpfully" matched when only the spaces differ.
        assert!(edited("  x = 1\n", "x  = 1", "x = 2", false).is_err());
        // Nor is one of two picked because it comes first. With `all` they are changed one after the other, as everywhere.
        assert!(edited("a,,,b", ",,", ",0,", false).unwrap_err().contains("overlap"));
        assert_eq!(edited("a,,,b", ",,", ",0,", true), Ok(("a,0,,b".into(), 1)));
    }

    #[test]
    fn long_files_come_in_parts_that_say_where_to_go_on() {
        let part_of = |text: &str, start, lines| super::part_of(text, start, lines).map(|(out, _)| out);
        let text: String = (1..=10).map(|n| format!("line {n}\n")).collect();
        assert_eq!(part_of(&text, None, None).unwrap(), format!("{text}[10 lines, 20 words]"));
        assert_eq!(
            part_of(&text, Some(3), Some(2)).unwrap(),
            "line 3\nline 4\n[lines 3 to 4 of 10, 4 of 20 words. Go on with start=5.]"
        );
        assert_eq!(part_of(&text, Some(10), None).unwrap(), "line 10\n[lines 10 to 10 of 10, 2 of 20 words.]");
        assert!(part_of(&text, Some(11), None).unwrap_err().contains("has 10 lines"));
        assert_eq!(part_of("", None, None).unwrap(), "[0 lines, 0 words]");
        let long = "x".repeat(100).to_string() + "\n";
        let part = part_of(&long.repeat(2000), None, None).unwrap();
        assert!(part.len() < MAX_ANSWER + 200 && part.contains("Go on with start="), "{}", part.len());
    }

    #[test]
    fn file_name_patterns() {
        for (pattern, path, fits) in [
            ("*.rs", "src/main.rs", true),
            ("*.rs", "src/main.rs.bak", false),
            ("MAIN.*", "src/main.rs", true),
            ("src/*.rs", "src/a/b.rs", true),
            ("src/*.rs", "lib/b.rs", false),
            ("?.txt", "a.txt", true),
            ("?.txt", "ab.txt", false),
        ] {
            assert_eq!(name_fits(pattern, path), fits, "{pattern} {path}");
        }
    }
}
