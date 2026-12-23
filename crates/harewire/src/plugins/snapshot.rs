//! `snapshot.local`: remembers the workspace's files in one SQLite file, so changes can be taken back byte for byte.
//!
//! Named writes always recheck the bytes. Full scans reuse files by size and Windows change time. Changes go into a
//! journal, so the state after any look can be worked out later, not only the newest one.
//! Not covered, and said so: folders like `node_modules` and `.git`, very big files, and links.

use super::files::{self, SKIP, Walked, resolve, root, walk};
use super::stores::connect;
use harewire_core::assembly::Given;
use harewire_core::contract::*;
use harewire_core::proc::sha256;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::UNIX_EPOCH,
};
use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CommitTransaction, CreateFileTransactedW, CreateTransaction, DELETE, FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FileBasicInfo, FileRenameInfo,
    GetFileInformationByHandleEx, MoveFileExW, MoveFileTransactedW, OPEN_EXISTING, REPLACEFILE_IGNORE_ACL_ERRORS,
    REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW, SetFileInformationByHandle,
};

pub struct Local {
    db: Connection,
    config: Config,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    path: String,
    /// Bigger files are not remembered.
    #[serde(default = "eight")]
    max_file_mb: u64,
    /// A folder with more files than this is not looked through at all.
    #[serde(default = "many")]
    max_files: usize,
    #[serde(default = "plenty")]
    max_total_mb: u64,
}
fn eight() -> u64 {
    8
}
fn many() -> usize {
    20_000
}
fn plenty() -> u64 {
    500
}

const SCHEMA: &str = "
    CREATE TABLE content (id TEXT PRIMARY KEY, bytes BLOB NOT NULL) STRICT, WITHOUT ROWID;
    CREATE TABLE now (place TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL, time INTEGER NOT NULL, id TEXT NOT NULL,
        PRIMARY KEY (place, path)) STRICT, WITHOUT ROWID;
    CREATE TABLE journal (at INTEGER PRIMARY KEY AUTOINCREMENT, place TEXT NOT NULL, path TEXT NOT NULL, id TEXT) STRICT;
    CREATE INDEX journal_by_path ON journal (place, path, at);
    CREATE TABLE looked (place TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;";

/// Content id of a folder.
const FOLDER: &str = "folder";
/// Content id of a file that is there but not remembered, with why.
const NOT_KEPT: &str = "not kept: ";

/// A file as the last look left it.
#[derive(Clone, PartialEq)]
struct Known {
    size: i64,
    time: i64,
    id: String,
}

fn stamp(meta: &fs::Metadata) -> (i64, i64) {
    let time = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64);
    if meta.is_dir() { (0, 0) } else { (meta.len() as i64, time) }
}

impl Local {
    pub fn open(config: &Value, given: &Given) -> Result<Self, String> {
        let config: Config = super::parse(config)?;
        // A look at thousands of new files takes a while, and the tries of a comparison share this file.
        let db = connect(&given.dir.join(&config.path), 1, SCHEMA, std::time::Duration::from_secs(120))?;
        Ok(Local { db, config })
    }

    /// What is on disk: everything, or one file and the folders it is in.
    fn see(&self, root: &Path, file: Option<&Path>, skipped: &mut Vec<String>) -> Result<Vec<Walked>, String> {
        let mut seen = vec![];
        if let Some(full) = file {
            let inside = full.ancestors().take_while(|p| *p != root).collect::<Vec<_>>();
            for full in inside.into_iter().rev() {
                if let Ok(meta) = full.symlink_metadata()
                    && !meta.file_type().is_symlink()
                {
                    let path = files::relative(root, full) + if meta.is_dir() { "/" } else { "" };
                    seen.push(Walked { path, full: full.to_path_buf(), meta });
                }
            }
            return Ok(seen);
        }
        let left_out = walk(root, root, usize::MAX, SKIP, &mut |w| {
            seen.push(w);
            seen.len() <= self.config.max_files
        })?;
        if seen.len() > self.config.max_files {
            return Err(format!(
                "changes made by commands cannot be taken back here: the folder has more than {} files",
                self.config.max_files
            ));
        }
        let named = left_out.iter().map(String::as_str).filter(|n| !n.starts_with(".harewire"));
        let (folders, links): (Vec<_>, Vec<_>) = named.partition(|n| n.ends_with('/'));
        if !folders.is_empty() {
            skipped.push(format!("not remembered: {}", folders.join(" ")));
        }
        skipped.extend(links.iter().map(|link| format!("not remembered: {link}")));
        Ok(seen)
    }

    /// Content id of a file, keeping its bytes if they are new.
    fn keep(tx: &Connection, w: &Walked, most: u64, skipped: &mut Vec<String>) -> Result<String, String> {
        if w.meta.is_dir() {
            return Ok(FOLDER.into());
        }
        let (size, time) = stamp(&w.meta);
        let mut not_kept = |why: String| {
            skipped.push(format!("not remembered: {} ({why})", w.path));
            // Still notices that it changed, even if it cannot bring it back.
            Ok(format!("{NOT_KEPT}{size} {time}"))
        };
        if w.meta.len() > most {
            return not_kept(format!("{} MB", w.meta.len() >> 20));
        }
        let bytes = match fs::read(&w.full) {
            Ok(bytes) => bytes,
            Err(e) => return not_kept(e.to_string()),
        };
        let id = sha256(&bytes);
        tx.execute("INSERT OR IGNORE INTO content (id, bytes) VALUES (?1, ?2)", params![id, bytes]).map_err(text)?;
        Ok(id)
    }
}

fn text(e: rusqlite::Error) -> String {
    e.to_string()
}

/// When Windows last noted any change to this file. Unlike the time of the last write, a program cannot set it back
/// by accident: a copy that keeps the old time still counts. Asked of the file itself, because the folder's list is late
/// when the file is still open somewhere or was changed through another name (a hard link).
/// `None`: unknown, or so fresh that a second change could get the same time. Then the bytes have to be read.
fn change_time(path: &Path) -> Option<i64> {
    let file = fs::File::options().access_mode(FILE_READ_ATTRIBUTES).open(path).ok()?;
    let mut info = FILE_BASIC_INFO::default();
    // SAFETY: the handle is open, and `info` is what this class of question writes, with its size.
    let ok = unsafe {
        let size = size_of::<FILE_BASIC_INFO>() as u32;
        GetFileInformationByHandleEx(file.as_raw_handle(), FileBasicInfo, (&raw mut info).cast(), size)
    };
    // Counted in 100 ns since 1601. The clock behind it ticks every 16 ms or so.
    let now = UNIX_EPOCH.elapsed().ok()?.as_millis() as i64 + 11_644_473_600_000;
    (ok != 0 && info.ChangeTime > 0 && info.ChangeTime / 10_000 < now - 50).then_some(info.ChangeTime)
}

fn place_of(root: &Path) -> String {
    root.to_string_lossy().to_lowercase()
}

/// Match a full walk even if the tail of the name has yet to be created. Keep the journal
/// case-sensitive so a real rename still has both halves.
fn spelling(root: &Path, full: PathBuf) -> PathBuf {
    for parent in full.ancestors().take_while(|p| *p != root) {
        let Ok(mut real) = parent.canonicalize() else { continue };
        if !real.starts_with(root) || parent.is_symlink() {
            break;
        }
        if parent != full {
            real.push(full.strip_prefix(parent).expect("ancestor"));
        }
        return real;
    }
    full
}

/// The same for a folder that may be gone by now. Its files are still remembered.
fn place_once(workspace: &Path) -> Result<String, String> {
    if let Ok(root) = root(workspace) {
        return Ok(place_of(&root));
    }
    let full = std::path::absolute(workspace).map_err(|e| format!("bad path {}: {e}", workspace.display()))?;
    Ok(format!(r"\\?\{}", full.to_string_lossy().trim_start_matches(r"\\?\")).to_lowercase())
}

impl Local {
    fn scan(&mut self, workspace: &Path, file: Option<&str>, since: Option<u64>) -> Result<Taken, String> {
        let root = root(workspace)?;
        let place = place_of(&root);
        let mut taken = Taken::default();
        let named = if let Some(file) = file {
            let Ok(full) = resolve(&root, file) else { return Ok(taken) };
            Some(spelling(&root, full))
        } else {
            None
        };
        let seen = self.see(&root, named.as_deref(), &mut taken.skipped)?;
        let most = self.config.max_file_mb << 20;

        // Only one writer at a time, and on disk before we return: a tool runs right after.
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(text)?;
        let looked =
            tx.query_row("SELECT 1 FROM looked WHERE place = ?1", [&place], |_| Ok(())).optional().map_err(text)?;
        let looked = looked.is_some();
        let mut known: HashMap<String, Known> = HashMap::new();
        {
            let mut all = tx.prepare("SELECT path, size, time, id FROM now WHERE place = ?1").map_err(text)?;
            let rows = all
                .query_map([&place], |r| Ok((r.get(0)?, Known { size: r.get(1)?, time: r.get(2)?, id: r.get(3)? })))
                .map_err(text)?;
            for row in rows {
                let (path, k): (String, Known) = row.map_err(text)?;
                known.insert(path, k);
            }
        }
        if file.is_none() {
            let new = seen.iter().filter(|w| !known.contains_key(&w.path)).map(|w| w.meta.len()).filter(|n| *n <= most);
            let total = new.sum::<u64>() >> 20;
            if total > self.config.max_total_mb {
                return Err(format!("changes made by commands cannot be taken back here: the folder holds {total} MB"));
            }
        }

        let mut changes = vec![];
        for w in &seen {
            let size = stamp(&w.meta).0;
            let was = known.get(&w.path);
            // Before the bytes: a change in between then shows up at the next look.
            let time = if w.meta.is_dir() { Some(0) } else { change_time(&w.full) };
            let same = |k: &Known| k.size == size && Some(k.time) == time && !k.id.starts_with(NOT_KEPT);
            if file.is_none() && was.is_some_and(same) {
                continue;
            }
            let id = Self::keep(&tx, w, most, &mut taken.skipped)?;
            let time = time.unwrap_or(-1);
            tx.execute(
                "INSERT OR REPLACE INTO now (place, path, size, time, id) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![place, w.path, size, time, id],
            )
            .map_err(text)?;
            if was.is_none_or(|k| k.id != id) {
                changes.push((w.path.clone(), was.map(|k| k.id.clone()), Some(id)));
            }
        }
        // What was there and is not: everywhere, or only along the one path we looked at.
        let here: std::collections::HashSet<&str> = seen.iter().map(|w| w.path.as_str()).collect();
        let along = named.map(|f| files::relative(&root, &f));
        let in_view = |path: &str| match &along {
            None => file.is_none(),
            Some(f) => path == f || path.ends_with('/') && format!("{f}/").starts_with(path),
        };
        for (path, k) in known.iter().filter(|(p, _)| !here.contains(p.as_str()) && in_view(p)) {
            tx.execute("DELETE FROM now WHERE place = ?1 AND path = ?2", params![place, path]).map_err(text)?;
            changes.push((path.clone(), Some(k.id.clone()), None));
        }
        changes.sort();
        for (path, _, id) in &changes {
            tx.execute("INSERT INTO journal (place, path, id) VALUES (?1, ?2, ?3)", params![place, path, id])
                .map_err(text)?;
        }
        if file.is_none() && !looked {
            tx.execute("INSERT INTO looked (place) VALUES (?1)", [&place]).map_err(text)?;
        }
        taken.at =
            tx.query_row("SELECT COALESCE(MAX(at), 0) FROM journal", [], |r| r.get::<_, i64>(0)).map_err(text)? as u64;
        if let Some(since) = since {
            if since > taken.at {
                return Err("the snapshot revision before the interruption is unavailable".into());
            }
            // A scan may already have advanced 'now'. Compare all paths touched since the
            // intent to their last journal entry at that boundary, in the same transaction.
            let mut query = tx
                .prepare(
                    "SELECT d.path,
                    (SELECT id FROM journal WHERE place=?1 AND path=d.path AND at<=?2 ORDER BY at DESC LIMIT 1),
                    (SELECT id FROM now WHERE place=?1 AND path=d.path)
                 FROM (SELECT DISTINCT path FROM journal WHERE place=?1 AND at>?2) AS d ORDER BY d.path",
                )
                .map_err(text)?;
            let rows = query
                .query_map(params![place, since as i64], |r| {
                    Ok(Change { path: r.get(0)?, before: r.get(1)?, after: r.get(2)? })
                })
                .map_err(text)?;
            for row in rows {
                let c = row.map_err(text)?;
                if in_view(&c.path) && c.before != c.after {
                    taken.changes.push(c);
                }
            }
        }
        tx.commit().map_err(text)?;
        if since.is_some() {
            return Ok(taken);
        }
        // At a first look at the whole folder, a file that is new to us is not a new file.
        let first = file.is_none() && !looked;
        let to_change = |(path, before, after)| Change { path, before, after };
        taken.changes = changes.into_iter().map(to_change).filter(|c| !first || c.before.is_some()).collect();
        Ok(taken)
    }
}

impl Local {
    /// These files were written from what is remembered, so the first look at the new folder need not read them again.
    /// Only for a folder that was never looked at: later, every difference has to go through a look.
    fn know(&mut self, into: &Path, written: Vec<(String, PathBuf, String, i64)>) -> Result<(), String> {
        let place = place_of(into);
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(text)?;
        let known = tx.query_row("SELECT 1 FROM journal WHERE place = ?1", [&place], |_| Ok(())).optional();
        if known.map_err(text)?.is_some() {
            return Ok(());
        }
        for (path, full, id, size) in written {
            let time = if id == FOLDER { 0 } else { change_time(&full).unwrap_or(-1) };
            tx.execute("INSERT INTO journal (place, path, id) VALUES (?1, ?2, ?3)", params![place, path, id])
                .and_then(|_| {
                    let row = "INSERT OR REPLACE INTO now (place, path, size, time, id) VALUES (?1, ?2, ?3, ?4, ?5)";
                    tx.execute(row, params![place, path, size, time, id])
                })
                .map_err(text)?;
        }
        tx.commit().map_err(text)
    }
}

impl SnapshotPlugin for Local {
    fn take(&mut self, workspace: &Path, file: Option<&str>) -> Result<Taken, String> {
        self.scan(workspace, file, None)
    }

    fn take_since(&mut self, workspace: &Path, file: Option<&str>, since: u64) -> Result<Taken, String> {
        self.scan(workspace, file, Some(since))
    }

    fn knows_since(&self) -> bool {
        true
    }

    fn put_back(&mut self, workspace: &Path, changes: &[Change]) -> Result<(), String> {
        let root = root(workspace)?;
        // Held to the end: two undos at once would be in each other's way.
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(text)?;
        // By name, and to Windows `Readme` and `README` are one. A run can change thousands of files, so nothing here may
        // go through all of them for each of them.
        let one = |p: &str| p.to_lowercase();
        let mut same: HashMap<String, Vec<&Change>> = HashMap::new();
        for c in changes {
            same.entry(one(&c.path)).or_default().push(c);
        }
        // A file that became a folder, or the other way round: two changes about one name. Each sees only its own kind.
        let swapped = |path: &str| {
            let other = path.strip_suffix('/').map_or_else(|| format!("{path}/"), str::to_string);
            same.contains_key(&one(&other))
        };
        let id_now = |path: &Path, name: &str| -> Option<String> {
            let meta = path.symlink_metadata().ok()?;
            if meta.is_dir() != name.ends_with('/') && swapped(name) {
                return None;
            }
            if meta.is_dir() {
                return Some(FOLDER.into());
            }
            Some(fs::read(path).map_or_else(|e| format!("{NOT_KEPT}{e}"), |bytes| sha256(&bytes)))
        };
        // A rename from `Readme` to `README` looks like one file gone and one new, and taking back the "new" one would
        // delete it. So put the two halves together: a rename and a change.
        let others = |c: &Change| same[&one(&c.path)].iter().copied();
        let half = |c: &Change| others(c).find(|n| n.path != c.path && n.before.is_none() && c.after.is_none());
        let mut names: Vec<(PathBuf, PathBuf)> = vec![];
        let mut whole: Vec<Change> = vec![];
        for c in changes {
            if let Some(new) = half(c) {
                names.push((root.join(new.path.trim_end_matches('/')), root.join(c.path.trim_end_matches('/'))));
                whole.push(Change { path: c.path.clone(), before: c.before.clone(), after: new.after.clone() });
            } else if !others(c).any(|o| half(o).is_some_and(|n| n == c)) {
                whole.push(c.clone());
            }
        }
        // On the same disk as the files, and where no look, no tool and no git goes. A crash may have left one behind;
        // all that is in it is in the database too.
        let dir = resolve(&root, ".harewire/undo")?;
        // Look at all of it first: either everything can go back or nothing is touched.
        let mut trouble = vec![];
        let mut plan: Vec<(PathBuf, &Change, Option<Vec<u8>>)> = vec![];
        for c in &whole {
            let full = resolve(&root, c.path.trim_end_matches('/'))?;
            // Killed between the two halves of a swap: the file is still where it was put aside. Back to its place first.
            let aside = dir.join(aside_name(&c.path));
            if c.before.is_some() && c.after.is_some() && aside.is_file() && full.symlink_metadata().is_err() {
                move_new(&aside, &full)
                    .map_err(|e| format!("nothing was taken back: cannot restore {}: {e}", c.path))?;
            }
            let now = id_now(&full, &c.path);
            if now == c.before {
                continue; // already as it was
            }
            let folder = c.path.ends_with('/');
            let kept = c.before.as_ref().is_none_or(|b| !b.starts_with(NOT_KEPT));
            if !kept || c.after.as_ref().is_some_and(|a| a.starts_with(NOT_KEPT)) {
                trouble.push(format!("{} was not remembered", c.path));
                continue;
            }
            if now != c.after {
                trouble.push(match now {
                    Some(_) => format!("{} was changed since", c.path),
                    None => format!("{} was deleted since", c.path),
                });
                continue;
            }
            // Somebody marked it as not to be changed. Windows would only say "access is denied", and half-way through.
            if !folder && full.metadata().is_ok_and(|m| m.permissions().readonly()) {
                let name = c.path.replace('/', "\\");
                trouble.push(format!("{} is read-only. If it may change, say: attrib -r \"{name}\"", c.path));
                continue;
            }
            let bytes = match &c.before {
                Some(id) if !folder => {
                    let bytes = tx.query_row("SELECT bytes FROM content WHERE id = ?1", [id], |r| r.get(0)).optional();
                    match bytes.map_err(text)? {
                        Some(bytes) => Some(bytes),
                        None => {
                            trouble.push(format!("the old {} is missing from the snapshots", c.path));
                            continue;
                        }
                    }
                }
                _ => None,
            };
            plan.push((full, c, bytes));
        }
        if !trouble.is_empty() {
            return Err(format!("nothing was taken back: {}", trouble.join(", ")));
        }
        // Folders before what goes in them, and after what comes out of them.
        plan.sort_by(|a, b| a.1.path.cmp(&b.1.path));
        names.sort();
        if plan.is_empty() && names.is_empty() {
            return Ok(());
        }
        let fresh = || {
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(".gitignore"), "*\n")
        };
        fresh().map_err(|e| format!("nothing was taken back: cannot write in {}: {e}", dir.display()))?;
        let staged = |i| dir.join(format!("restore-{i}"));
        let backup = |i| dir.join(format!("backup-{i}"));
        let aside = |c: &Change| dir.join(aside_name(&c.path));
        let mut rollback = vec![];
        let mut path = String::new();
        let apply = (|| -> io::Result<()> {
            // Stage complete files and check delete sharing. The actual backups are made at commit.
            for (i, (full, c, bytes)) in plan.iter().enumerate() {
                path.clone_from(&c.path);
                if c.after.is_some() && !c.path.ends_with('/') {
                    fs::File::options().access_mode(DELETE).open(full)?;
                }
                if let Some(bytes) = bytes {
                    stage(&staged(i), bytes)?;
                }
            }
            for (new, old) in &names {
                path = files::relative(&root, old);
                move_new(new, old)?;
                rollback.push(Revert::Rename(old.clone(), new.clone()));
            }
            // What goes, goes first: a folder can be in the way of a file with its name.
            for (i, (full, c, _)) in plan.iter().enumerate().rev().filter(|(_, (_, c, _))| c.before.is_none()) {
                path.clone_from(&c.path);
                if c.path.ends_with('/') {
                    match fs::remove_dir(full) {
                        Ok(()) => rollback.push(Revert::MakeDir(full.clone())),
                        // A new occupant keeps its folder.
                        Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                        Err(e) => return Err(e),
                    }
                } else if let Some(id) = &c.after {
                    displace(full, id, &backup(i), None)?;
                    rollback.push(Revert::Rename(backup(i), full.clone()));
                }
            }
            for (i, (full, c, bytes)) in plan.iter().enumerate() {
                path.clone_from(&c.path);
                if bytes.is_some() {
                    if let Some(dir) = full.parent() {
                        make_parents(dir, &mut rollback)?;
                    }
                    match &c.after {
                        Some(id) => displace(full, id, &aside(c), Some(&staged(i)))?,
                        None => move_new(&staged(i), full)?,
                    }
                    rollback.push(Revert::Installed {
                        full: full.clone(),
                        id: c.before.clone().expect("staged bytes"),
                        aside: staged(i),
                        original: c.after.as_ref().map(|_| aside(c)),
                    });
                } else if c.before.is_some() {
                    make_parents(full, &mut rollback)?;
                }
            }
            Ok(())
        })();

        if let Err(e) = &apply {
            let mut failures = Vec::new();
            for op in rollback.into_iter().rev() {
                if let Err(why) = op.run() {
                    failures.push(format!("{} ({why})", files::relative(&root, op.path())));
                }
            }
            if !failures.is_empty() {
                return Err(format!(
                    "cannot restore {path}: {e}. Could not roll back {}. Check the files and the backups in {}",
                    failures.join(", "),
                    dir.display()
                ));
            }
        }
        let _ = fs::remove_dir_all(&dir);
        let _ = dir.parent().map(fs::remove_dir); // only if there is nothing else in it
        apply.map_err(|e| format!("nothing was taken back: cannot restore {path}: {e}"))
    }

    fn text(&mut self, id: &str) -> Result<Option<String>, String> {
        let bytes = self.db.query_row("SELECT bytes FROM content WHERE id = ?1", [id], |r| r.get::<_, Vec<u8>>(0));
        Ok(bytes.optional().map_err(text)?.and_then(|b| crate::encoding::read(&b)).map(|(text, _)| text))
    }

    fn restore(&mut self, workspace: &Path, at: u64, into: Option<&Path>) -> Result<Restored, String> {
        let (place, most) = (place_once(workspace)?, self.config.max_file_mb << 20);
        let into = into.map(root).transpose()?;
        if let Some(into) = &into
            && fs::read_dir(into).map_err(|e| format!("cannot look into {}: {e}", into.display()))?.next().is_some()
        {
            return Err(format!("{} is not empty, so nothing was written into it", into.display()));
        }
        let tx = self.db.transaction().map_err(text)?;
        // The last word the journal has on each path up to then.
        let mut all = tx
            .prepare(
                "SELECT j.path, j.id, length(c.bytes) FROM journal j LEFT JOIN content c ON c.id = j.id
                 WHERE j.at IN (SELECT MAX(at) FROM journal WHERE place = ?1 AND at <= ?2 GROUP BY path)
                 AND j.id IS NOT NULL ORDER BY j.path",
            )
            .map_err(text)?;
        let rows = all
            .query_map(params![place, at as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?))
            })
            .map_err(text)?;
        let mut bytes_of = tx.prepare("SELECT bytes FROM content WHERE id = ?1").map_err(text)?;
        let (mut done, mut written) = (Restored::default(), vec![]);
        for row in rows {
            let (path, id, size) = row.map_err(text)?;
            if let Some(why) = id.strip_prefix(NOT_KEPT) {
                // As `keep` wrote it: the size and a time.
                let size = why.split(' ').next().and_then(|n| n.parse::<u64>().ok()).filter(|n| *n > most);
                let what = size.map_or("it could not be read then".into(), |n| format!("{} MB, too big", n >> 20));
                done.missing.push(format!("{path} ({what})"));
                continue;
            }
            let Some(size) = size.or((id == FOLDER).then_some(0)) else {
                done.missing.push(format!("{path} (its content is gone from the snapshots)"));
                continue;
            };
            if path.split('/').any(|part| !part.is_empty() && !files::usable(part)) {
                done.missing.push(format!("{path} (not a usable file name on Windows)"));
                continue;
            }
            if let Some(into) = &into {
                // Our own file says where to write, but it lies in the project's folder. Others can have been at it.
                let full =
                    resolve(into, path.trim_end_matches('/')).map_err(|e| format!("cannot write {path}: {e}"))?;
                let mut write = || match id == FOLDER {
                    true => fs::create_dir_all(&full),
                    false => {
                        if let Some(dir) = full.parent() {
                            fs::create_dir_all(dir)?;
                        }
                        let bytes: Vec<u8> = bytes_of.query_row([&id], |r| r.get(0)).map_err(io::Error::other)?;
                        fs::write(&full, bytes)
                    }
                };
                write().map_err(|e| format!("cannot write {}: {e}", full.display()))?;
                written.push((path, full, id.clone(), size));
            }
            if id != FOLDER {
                done.files += 1;
                done.bytes += size as u64;
            }
        }
        drop(bytes_of);
        drop(all);
        drop(tx);
        if let Some(into) = &into {
            self.know(into, written)?;
        }
        Ok(done)
    }
}

fn stage(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Our paths are the long form that `canonicalize` gives, see `root`, so they may have more than 260 letters.
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// No replace flag, even on rollback. A file that just arrived belongs to somebody else.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    // SAFETY: both names are nul-terminated for the duration of the call.
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) } == 0 {
        let e = io::Error::last_os_error();
        return Err(if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::other("a file appeared here. Review it before trying again")
        } else {
            e
        });
    }
    Ok(())
}

fn not_as_expected() -> io::Error {
    io::Error::other("the file changed during preparation. Review it before trying again")
}

/// What a file is called while another one takes its place. The next undo finds it by that, see `put_back`.
fn aside_name(path: &str) -> String {
    format!("aside-{}", sha256(path.to_lowercase().as_bytes()))
}

/// Move the file that is there aside, if it is the expected one, and put `install` in its place.
fn displace(full: &Path, expected: &str, aside: &Path, install: Option<&Path>) -> io::Result<()> {
    // As long as this is open nobody can write into the file. Whoever has it open for writing now makes this fail.
    let (access, share) = match install {
        Some(_) => (GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE),
        None => (GENERIC_READ | DELETE, FILE_SHARE_READ),
    };
    let mut open = fs::File::options();
    let mut now = open.access_mode(access).share_mode(share).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(full)?;
    let mut bytes = vec![];
    now.read_to_end(&mut bytes)?;
    if sha256(&bytes) != expected {
        return Err(not_as_expected());
    }
    match install {
        Some(from) => {
            swap_at_once(full, expected, aside, from).unwrap_or_else(|| swap_in_two(full, expected, aside, from))
        }
        None => rename_open(&now, aside),
    }
}

/// Both renames or neither, also if this process is killed between them. `None`: it did not work and nothing has happened. ReFS and
/// network drives cannot do this, and Microsoft may take it out of Windows, so there has to be another way.
fn swap_at_once(full: &Path, expected: &str, aside: &Path, from: &Path) -> Option<io::Result<()>> {
    // SAFETY: a transaction with the usual settings.
    let tx = unsafe { CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 0, null()) };
    if tx == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: the handle is ours alone. Closing it before the end undoes what is in it.
    let tx = unsafe { OwnedHandle::from_raw_handle(tx) };
    let rename = |from: &Path, to: &Path| {
        // SAFETY: the transaction is open and both names are nul-terminated for the duration of the call. Nothing is replaced.
        unsafe { MoveFileTransactedW(wide(from).as_ptr(), wide(to).as_ptr(), None, null(), 0, tx.as_raw_handle()) != 0 }
    };
    if !rename(full, aside) {
        return None;
    }
    // From here on nobody else can put a file there. So now is the time to look at what it was.
    let mut bytes = vec![];
    // SAFETY: the name is nul-terminated and the transaction open. The new handle belongs to the file and is closed with it.
    unsafe {
        let (tx, name) = (tx.as_raw_handle(), wide(aside));
        let (how, no) = (FILE_FLAG_OPEN_REPARSE_POINT, null_mut());
        let file = CreateFileTransactedW(
            name.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ,
            null(),
            OPEN_EXISTING,
            how,
            no,
            tx,
            null(),
            null(),
        );
        if file == INVALID_HANDLE_VALUE {
            return None;
        }
        fs::File::from_raw_handle(file).read_to_end(&mut bytes).ok()?;
    }
    if sha256(&bytes) != expected {
        return Some(Err(not_as_expected()));
    }
    // SAFETY: the transaction is open, and the file that was opened in it is closed.
    (rename(from, full) && unsafe { CommitTransaction(tx.as_raw_handle()) } != 0).then_some(Ok(()))
}

/// The same with two renames, so there is a moment in which `full` is missing. If this process is killed just then, the next undo
/// finds the file by its `aside_name`. Some editors save by putting a new file in the place of the old one, and that is possible until
/// the last moment. Such a file goes back to where it was.
fn swap_in_two(full: &Path, expected: &str, aside: &Path, from: &Path) -> io::Result<()> {
    let ours = sha256(&fs::read(from)?);
    replace(full, from, aside)?;
    if sha256(&fs::read(aside)?) == expected {
        return Ok(());
    }
    replace(full, aside, from)?;
    if sha256(&fs::read(from)?) != ours {
        replace(full, from, aside)?; // and once more somebody saved: the newest one stays
    }
    Err(not_as_expected())
}

/// `with` takes the place of `full`, and what was there is `aside` afterwards.
fn replace(full: &Path, with: &Path, aside: &Path) -> io::Result<()> {
    let flags = REPLACEFILE_IGNORE_MERGE_ERRORS | REPLACEFILE_IGNORE_ACL_ERRORS;
    // SAFETY: all names are nul-terminated for the duration of the call.
    let ok =
        unsafe { ReplaceFileW(wide(full).as_ptr(), wide(with).as_ptr(), wide(aside).as_ptr(), flags, null(), null()) };
    if ok != 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    // It can stop half-way, with the old file already aside.
    if !full.exists() && aside.exists() {
        move_new(aside, full)?;
    }
    Err(e)
}

/// Give this very file another name, not whatever has its name by now. Replaces nothing.
fn rename_open(file: &fs::File, to: &Path) -> io::Result<()> {
    let name = wide(to);
    let bytes = (name.len() - 1) * 2;
    let size = std::mem::size_of::<FILE_RENAME_INFO>() + bytes;
    // In u64, because the struct wants to begin at a multiple of 8.
    let mut info = vec![0u64; size.div_ceil(8)];
    let head = info.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: `info` is zeroed, large enough for the struct and the name after it, and lives through the call. Zero in the first
    // field means that nothing is replaced.
    let ok = unsafe {
        (*head).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            std::ptr::addr_of_mut!((*head).FileName).cast::<u16>(),
            name.len(),
        );
        SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfo, info.as_ptr().cast(), size as u32)
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

enum Revert {
    Rename(PathBuf, PathBuf),
    Installed { full: PathBuf, id: String, aside: PathBuf, original: Option<PathBuf> },
    MakeDir(PathBuf),
    RemoveDir(PathBuf),
}

impl Revert {
    fn path(&self) -> &Path {
        match self {
            Self::Rename(_, path)
            | Self::Installed { full: path, .. }
            | Self::MakeDir(path)
            | Self::RemoveDir(path) => path,
        }
    }

    fn run(&self) -> io::Result<()> {
        match self {
            Self::Rename(from, to) => move_new(from, to),
            Self::Installed { full, id, aside, original } => displace(full, id, aside, original.as_deref()),
            Self::MakeDir(path) => fs::create_dir(path),
            Self::RemoveDir(path) => fs::remove_dir(path),
        }
    }
}

fn make_parents(dir: &Path, rollback: &mut Vec<Revert>) -> io::Result<()> {
    let missing: Vec<_> = dir.ancestors().take_while(|d| !d.exists()).collect();
    for d in missing.into_iter().rev() {
        fs::create_dir(d)?;
        rollback.push(Revert::RemoveDir(d.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn testbed(name: &str) -> (PathBuf, Local) {
        let dir = std::env::temp_dir().join(format!("harewire-snap-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("ws")).unwrap();
        let given = Given { dir: &dir, file: None, name: "snapshot.local", env: vec![] };
        let local = Local::open(&serde_json::json!({"path": "files.db"}), &given).unwrap();
        (dir.join("ws"), local)
    }

    fn all(ws: &Path) -> Vec<(String, Vec<u8>)> {
        let ws = root(ws).unwrap();
        let mut out = vec![];
        walk(&ws, &ws, 99, &[""; 0], &mut |w| {
            out.push((w.path, if w.meta.is_dir() { vec![] } else { fs::read(w.full).unwrap() }));
            true
        })
        .unwrap();
        out.sort();
        out
    }

    /// A folder with a long name, three files in it, and what each of them holds.
    fn three(name: &str) -> (PathBuf, impl Fn(&str) -> Option<String>) {
        let dir = std::env::temp_dir().join(format!("harewire-swap-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap().join("l".repeat(120)).join("m".repeat(120));
        fs::create_dir_all(&dir).unwrap();
        for (name, text) in [("full", "now"), ("new", "before")] {
            fs::write(dir.join(name), text).unwrap();
        }
        let at = dir.clone();
        (dir, move |name: &str| fs::read_to_string(at.join(name)).ok())
    }

    #[test]
    fn a_file_is_swapped_or_taken_away_only_if_it_is_the_expected_one() {
        let (dir, has) = three("expected");
        let (full, new, aside) = (dir.join("full"), dir.join("new"), dir.join("aside"));
        let id = sha256(b"now");
        assert!(displace(&full, &sha256(b"other"), &aside, Some(&new)).is_err());
        assert!(displace(&full, &sha256(b"other"), &aside, None).is_err());
        assert_eq!((has("full"), has("new"), has("aside")), (Some("now".into()), Some("before".into()), None));
        displace(&full, &id, &aside, Some(&new)).unwrap();
        assert_eq!((has("full"), has("new"), has("aside")), (Some("before".into()), None, Some("now".into())));
        displace(&full, &sha256(b"before"), &new, None).unwrap();
        assert_eq!((has("full"), has("new")), (None, Some("before".into())));
        // Nothing is replaced on the way: there is a file with that name already.
        fs::write(&full, "again").unwrap();
        assert!(displace(&full, &sha256(b"again"), &aside, None).is_err());
        assert_eq!((has("full"), has("aside")), (Some("again".into()), Some("now".into())));
    }

    #[test]
    fn a_file_that_somebody_is_writing_is_left_alone() {
        let (dir, has) = three("open");
        let id = sha256(b"now");
        let writer = fs::File::options().append(true).open(dir.join("full")).unwrap();
        for install in [Some(dir.join("new")), None] {
            assert!(displace(&dir.join("full"), &id, &dir.join("aside"), install.as_deref()).is_err());
        }
        drop(writer);
        assert_eq!((has("full"), has("new"), has("aside")), (Some("now".into()), Some("before".into()), None));
        // Reading is no reason to stop.
        let _reader = fs::File::open(dir.join("full")).unwrap();
        displace(&dir.join("full"), &id, &dir.join("aside"), Some(&dir.join("new"))).unwrap();
        assert_eq!(has("full"), Some("before".into()));
    }

    /// The last moment: the look was fine, and then an editor put a new file there. Both ways to swap have to stand that.
    #[test]
    fn a_save_in_the_last_moment_goes_back_to_its_place() {
        let at_once = |a: &Path, b: &str, c: &Path, d: &Path| swap_at_once(a, b, c, d).expect("a disk with NTFS");
        for (name, swap) in [("at-once", &at_once as &dyn Fn(&_, &_, &_, &_) -> _), ("in-two", &swap_in_two)] {
            let (dir, has) = three(name);
            let (full, new, aside) = (dir.join("full"), dir.join("new"), dir.join("aside"));
            fs::write(dir.join("saved"), "fresh save").unwrap();
            fs::rename(dir.join("saved"), &full).unwrap();
            let swapped: io::Result<()> = swap(&full, &sha256(b"now"), &aside, &new);
            assert!(swapped.unwrap_err().to_string().contains("changed during preparation"));
            assert_eq!(
                (has("full"), has("new"), has("aside")),
                (Some("fresh save".into()), Some("before".into()), None)
            );
            swap(&full, &sha256(b"fresh save"), &aside, &new).unwrap();
            assert_eq!(
                (has("full"), has("new"), has("aside")),
                (Some("before".into()), None, Some("fresh save".into()))
            );
        }
    }

    #[test]
    fn a_file_put_aside_by_an_undo_that_was_killed_is_found_again() {
        let (ws, mut s) = testbed("killed");
        fs::write(ws.join("Note.txt"), "before").unwrap();
        s.take(&ws, None).unwrap();
        fs::write(ws.join("Note.txt"), "after").unwrap();
        let changes = s.take(&ws, None).unwrap().changes;
        let dir = ws.join(".harewire/undo");
        for (left, back) in [("after", Ok("before")), ("a save of somebody", Err("a save of somebody"))] {
            fs::create_dir_all(&dir).unwrap();
            let _ = fs::remove_file(ws.join("Note.txt"));
            fs::write(dir.join(aside_name("note.txt")), left).unwrap();
            let done = s.put_back(&ws, &changes);
            assert_eq!(done.is_ok(), back.is_ok(), "{done:?}");
            assert_eq!(fs::read_to_string(ws.join("Note.txt")).unwrap(), back.unwrap_or_else(|text| text));
        }
    }

    #[test]
    fn rollback_restores_earlier_replacements_if_a_later_parent_is_blocked() {
        let (ws, mut s) = testbed("rollback");
        fs::create_dir(ws.join("z")).unwrap();
        fs::write(ws.join("a"), "before").unwrap();
        fs::write(ws.join("z/b"), "deleted").unwrap();
        s.take(&ws, None).unwrap();
        fs::write(ws.join("a"), "after").unwrap();
        fs::remove_file(ws.join("z/b")).unwrap();
        let changes = s.take(&ws, None).unwrap().changes;
        fs::remove_dir(ws.join("z")).unwrap();
        fs::write(ws.join("z"), "mine").unwrap();
        let now = all(&ws);
        assert!(s.put_back(&ws, &changes).unwrap_err().contains("z/b"));
        assert_eq!(all(&ws), now);
        drop(s);
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    /// The tries of a comparison share one of these files. The first look at 5,000 new files took one of them 14
    /// seconds, and the others must not fail because of it.
    #[test]
    #[ignore = "takes 14 seconds"]
    fn a_long_look_makes_others_wait_and_not_fail() {
        let (ws, mut s) = testbed("patient");
        fs::write(ws.join("a"), "a").unwrap();
        let mut other = Connection::open(ws.parent().unwrap().join("files.db")).unwrap();
        let (ready, go) = std::sync::mpsc::channel();
        let long = std::thread::spawn(move || {
            let look = other.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
            ready.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(14));
            look.commit().unwrap();
        });
        go.recv().unwrap();
        assert_eq!(s.take(&ws, None).map(|_| ()), Ok(()));
        long.join().unwrap();
        drop(s);
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn full_scans_notice_an_edit_with_a_preserved_write_time() {
        let (ws, mut s) = testbed("preserved");
        let path = ws.join("file");
        fs::write(&path, "old!").unwrap();
        let stamp = path.metadata().unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80));
        s.take(&ws, None).unwrap();
        fs::write(&path, "mine").unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(stamp).unwrap();
        // Long enough ago that only the change time can tell, and not that the file is fresh.
        std::thread::sleep(std::time::Duration::from_millis(80));
        let now = s.take(&ws, None).unwrap();
        assert_eq!(now.changes.len(), 1);
        assert_eq!(now.changes[0].after, Some(sha256(b"mine")));
        drop(s);
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_change_time_is_not_trusted_before_the_clock_has_moved_on() {
        let (ws, s) = testbed("fresh");
        let path = ws.join("file");
        // Slower than 50 ms between these two lines would be a busy machine, not a fault: then try again.
        let fresh = (0..20).any(|_| {
            fs::write(&path, "x").unwrap();
            change_time(&path).is_none()
        });
        assert!(fresh);
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(change_time(&path).is_some());
        drop(s);
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_edit_through_another_name_or_an_open_file_is_noticed() {
        use std::os::windows::fs::OpenOptionsExt;
        let (ws, mut s) = testbed("doors");
        let (linked, open) = (ws.join("linked"), ws.join("open"));
        fs::write(&linked, "old!").unwrap();
        fs::write(&open, "old!").unwrap();
        fs::hard_link(&linked, ws.parent().unwrap().join("outside")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80));
        s.take(&ws, None).unwrap();
        s.take(&ws, None).unwrap();
        // Neither of these tells the folder about it: another name of the same file, and a file that stays open.
        fs::write(ws.parent().unwrap().join("outside"), "mine").unwrap();
        let mut editor = fs::File::options().write(true).share_mode(7).open(&open).unwrap();
        editor.write_all(b"mine").unwrap();
        let seen: Vec<_> = s.take(&ws, None).unwrap().changes.into_iter().map(|c| c.path).collect();
        drop(editor);
        assert_eq!(seen, ["linked", "open"]);
        drop(s);
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn everything_comes_back_exactly_and_nothing_else_is_touched() {
        let (ws, mut s) = testbed("back");
        let binary: Vec<u8> = (0..=255).collect();
        fs::write(ws.join("edit.txt"), "one\r\ntwo\n").unwrap();
        fs::write(ws.join("gone.bin"), &binary).unwrap();
        fs::write(ws.join("empty.txt"), "").unwrap();
        fs::create_dir_all(ws.join("old/deep")).unwrap();
        fs::write(ws.join("old/deep/x.txt"), "x").unwrap();
        let before = all(&ws);
        assert_eq!(s.take(&ws, None).unwrap().changes, [], "a first look has nothing to compare with");

        fs::write(ws.join("edit.txt"), "one\r\nTWO\n").unwrap();
        fs::remove_file(ws.join("gone.bin")).unwrap();
        fs::remove_dir_all(ws.join("old")).unwrap();
        fs::create_dir_all(ws.join("new/a/b")).unwrap();
        fs::write(ws.join("new/a/b/n.txt"), "n").unwrap();
        fs::write(ws.join("empty.txt"), "not now").unwrap();
        let taken = s.take(&ws, None).unwrap();
        assert_eq!(taken.changes.len(), 10, "{:?}", taken.changes);

        s.put_back(&ws, &taken.changes).unwrap();
        assert_eq!(all(&ws), before);
        s.put_back(&ws, &taken.changes).unwrap(); // again, as after a crash half-way: nothing left to do
        assert_eq!(all(&ws), before);
        drop(s); // closes the database, or Windows keeps the folder
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_later_edit_by_somebody_else_stops_all_of_it() {
        let (ws, mut s) = testbed("later");
        fs::write(ws.join("a.txt"), "a").unwrap();
        fs::write(ws.join("b.txt"), "b").unwrap();
        s.take(&ws, None).unwrap();
        fs::write(ws.join("a.txt"), "tool").unwrap();
        fs::write(ws.join("b.txt"), "tool").unwrap();
        let changes = s.take(&ws, None).unwrap().changes;
        fs::write(ws.join("b.txt"), "mine").unwrap();
        let why = s.put_back(&ws, &changes).unwrap_err();
        assert!(why.contains("b.txt was changed since") && !why.contains("a.txt"), "{why}");
        assert_eq!(fs::read_to_string(ws.join("a.txt")).unwrap(), "tool", "all or nothing");
        assert_eq!(fs::read_to_string(ws.join("b.txt")).unwrap(), "mine");
        drop(s); // closes the database, or Windows keeps the folder
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn one_file_can_be_watched_without_looking_at_the_rest() {
        let (ws, mut s) = testbed("one");
        fs::write(ws.join("other.txt"), "x").unwrap();
        s.take(&ws, Some("sub/n.txt")).unwrap();
        fs::create_dir(ws.join("sub")).unwrap();
        fs::write(ws.join("sub/n.txt"), "new").unwrap();
        fs::write(ws.join("other.txt"), "changed too").unwrap();
        let changes = s.take(&ws, Some("sub/n.txt")).unwrap().changes;
        let paths: Vec<_> = changes.iter().map(|c| (c.path.as_str(), c.before.is_none())).collect();
        assert_eq!(paths, [("sub/", true), ("sub/n.txt", true)]);
        s.put_back(&ws, &changes).unwrap();
        assert!(!ws.join("sub").exists() && ws.join("other.txt").exists());
        assert_eq!(s.take(&ws, Some("../outside.txt")).unwrap().changes, []);
        drop(s); // closes the database, or Windows keeps the folder
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_is_too_big_is_named_and_not_pretended() {
        let (ws, mut s) = testbed("big");
        s.config.max_file_mb = 0;
        fs::write(ws.join("big.bin"), "x").unwrap();
        assert_eq!(s.take(&ws, None).unwrap().skipped, ["not remembered: big.bin (0 MB)"]);
        fs::write(ws.join("big.bin"), "xyz").unwrap();
        let taken = s.take(&ws, None).unwrap();
        assert!(s.put_back(&ws, &taken.changes).unwrap_err().contains("big.bin was not remembered"));
        s.config.max_files = 0;
        assert!(s.take(&ws, None).unwrap_err().contains("more than 0 files"));
        drop(s); // closes the database, or Windows keeps the folder
        fs::remove_dir_all(ws.parent().unwrap()).unwrap();
    }
}
