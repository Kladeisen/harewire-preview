//! Starting a program that can use the folders it is given and nothing else.
//!
//! Windows does the fencing (`CreateProcessSecurityEnvironment` in `processmodel.dll`, Windows 11 since August 2026). It
//! needs no administrator, and it changes no rights on any folder. Here is only what it is told, and how a program is
//! started with it.
//!
//! **It never fails open.** Whatever goes wrong here is an error, and then the program was not started.

use crate::proc::{Handle, SPAWN, Tree, check, kill_on_close_job};
use std::{
    ffi::{OsStr, OsString, c_void},
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, GENERIC_ALL, HANDLE, LocalFree},
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
    Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    },
    System::{
        LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        StationsAndDesktops::{
            CreateDesktopW, CreateWindowStationW, GetProcessWindowStation, GetUserObjectInformationW,
            SetProcessWindowStation, UOI_NAME,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
            InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
            STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute,
        },
    },
};

/// What a program in the fence may touch. Whatever is not named is closed, apart from what Windows shows to every
/// program, which is itself and the most of what is installed for everybody.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fence {
    /// Folders and files it may read, change and delete, with everything in them.
    pub work: Vec<PathBuf>,
    /// May be read, and nothing else. Also inside one of `work`, and then also if there is nothing there yet: it cannot be made.
    pub read: Vec<PathBuf>,
    /// Closed, also inside one of the others. A path of `work` or `read` inside a closed one is open all the same.
    /// This goes by names. A hard link that somebody made before is another name, and not closed.
    pub closed: Vec<PathBuf>,
    pub network: Network,
}

/// Off by default. A program can always talk to the ones it started itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub internet: bool,
    /// Every program on this PC that listens. Windows takes a list of ports too, and then opens all of them.
    pub this_pc: bool,
}

// ---- what Windows is told ------------------------------------------------------------------

/// A field of a FlatBuffer.
enum Field {
    Byte(u8),
    /// The struct with two numbers that the version is.
    Pair(u16, u16),
    Long(u64),
    Text(String),
    Texts(Vec<String>),
    Table(Table),
}
/// Fields by their place in the table.
type Table = Vec<(usize, Field)>;

impl Field {
    /// Bytes it takes in the table itself. The bigger ones point to what is written behind.
    fn size(&self) -> usize {
        match self {
            Field::Byte(_) => 1,
            Field::Long(_) => 8,
            _ => 4,
        }
    }
}

fn pad(out: &mut Vec<u8>, to: usize) {
    while !out.len().is_multiple_of(to) {
        out.push(0);
    }
}

fn point(out: &mut [u8], from: usize, to: usize) {
    out[from..from + 4].copy_from_slice(&((to - from) as u32).to_le_bytes());
}

/// Write a table and all it points to, front to back. Returns where it is.
fn put_table(out: &mut Vec<u8>, mut fields: Table) -> usize {
    // The biggest first, so there are no holes in between.
    fields.sort_by_key(|(place, f)| (std::cmp::Reverse(f.size()), *place));
    let places = fields.iter().map(|(place, _)| place + 1).max().unwrap_or(0);
    let size: usize = 4 + fields.iter().map(|(_, f)| f.size()).sum::<usize>();
    pad(out, 2);
    let index = out.len();
    out.extend(((4 + 2 * places) as u16).to_le_bytes());
    out.extend((size as u16).to_le_bytes());
    out.resize(index + 4 + 2 * places, 0);
    // Behind the first four bytes of a table everything lies at a multiple of eight.
    while out.len() % 8 != 4 {
        out.push(0);
    }
    let table = out.len();
    out.extend(((table - index) as i32).to_le_bytes());
    let mut later = vec![];
    for (place, field) in fields {
        let at = out.len();
        out[index + 4 + 2 * place..][..2].copy_from_slice(&((at - table) as u16).to_le_bytes());
        match field {
            Field::Byte(n) => out.push(n),
            Field::Pair(a, b) => out.extend([a.to_le_bytes(), b.to_le_bytes()].concat()),
            Field::Long(n) => out.extend(n.to_le_bytes()),
            pointer => {
                out.extend([0; 4]);
                later.push((at, pointer));
            }
        }
    }
    for (from, field) in later {
        let to = match field {
            Field::Text(text) => put_text(out, &text),
            Field::Texts(all) => put_texts(out, &all),
            Field::Table(table) => put_table(out, table),
            _ => unreachable!("written above"),
        };
        point(out, from, to);
    }
    table
}

fn put_text(out: &mut Vec<u8>, text: &str) -> usize {
    pad(out, 4);
    let at = out.len();
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(text.as_bytes());
    out.push(0);
    at
}

fn put_texts(out: &mut Vec<u8>, all: &[String]) -> usize {
    pad(out, 4);
    let at = out.len();
    out.extend((all.len() as u32).to_le_bytes());
    out.resize(at + 4 + 4 * all.len(), 0);
    for (i, one) in all.iter().enumerate() {
        let to = put_text(out, one);
        point(out, at + 4 + 4 * i, to);
    }
    at
}

/// Everything about windows and the clipboard that a job object can forbid (`JOB_OBJECT_UILIMIT_…`), except input methods:
/// the clipboard, other programs' windows, typing and clicking in them, the settings of the screen, logging off.
const NO_WINDOWS_OF_OTHERS: u64 = 0x2ff;

/// The policy as Windows wants it. The layout is Microsoft's: `external/windows-sdk/ProcessSecurityEnvironment.fbs` in
/// github.com/microsoft/mxc at 3b77a6e (MIT), schema 1.0. The numbers are the places of the fields there.
fn policy(fence: &Fence) -> Vec<u8> {
    let texts = |all: &[PathBuf]| Field::Texts(all.iter().map(|p| plain(p)).collect());
    let mut capabilities = vec![];
    if fence.network.internet {
        capabilities.push("internetClient");
    }
    if fence.network.this_pc {
        capabilities.push("networkLoopback");
    }
    // The default for outgoing calls: 1 allows them. It takes both, this and the capability.
    let out = vec![(0, Field::Byte(fence.network.internet as u8))];
    let network = vec![(1, Field::Table(out))];
    let mut all: Table =
        vec![(0, Field::Pair(1, 0)), (3, Field::Long(NO_WINDOWS_OF_OTHERS)), (7, Field::Table(network))];
    if !capabilities.is_empty() {
        all.push((1, Field::Text(capabilities.join(","))));
    }
    for (place, paths) in [(4, &fence.work), (5, &fence.read), (6, &fence.closed)] {
        if !paths.is_empty() {
            all.push((place, texts(paths)));
        }
    }
    let mut out = [[0; 4], *b"PSEC"].concat();
    let table = put_table(&mut out, all);
    point(&mut out, 0, table);
    pad(&mut out, 8);
    out
}

/// Without `\\?\`, which the call does not take.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => text.trim_start_matches(r"\\?\").to_string(),
    }
}

// ---- the calls -----------------------------------------------------------------------------

type Create = unsafe extern "system" fn(*const c_void, u32, u32, *mut HANDLE) -> i32;
type Close = unsafe extern "system" fn(HANDLE);

struct Calls {
    create: Create,
    close: Close,
}

/// Looked up when they are needed: a Windows that does not have them still starts Harewire.
fn calls() -> Result<&'static Calls, String> {
    static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
    let find = || unsafe {
        let library = LoadLibraryExW(wide("processmodel.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if library.is_null() {
            return None;
        }
        let create = GetProcAddress(library, c"CreateProcessSecurityEnvironment".as_ptr().cast())?;
        let close = GetProcAddress(library, c"CloseProcessSecurityEnvironment".as_ptr().cast())?;
        // As declared in `src/backends/process_container/common/secenv.rs` of the same repository.
        Some(Calls {
            create: std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(create),
            close: std::mem::transmute::<unsafe extern "system" fn() -> isize, Close>(close),
        })
    };
    CALLS.get_or_init(find).as_ref().ok_or_else(|| NOT_HERE.into())
}

const NOT_HERE: &str = "this Windows has no fence for programs. Windows 11 has it since the update of August 2026";

/// Does this Windows have it?
pub fn is_here() -> Result<(), String> {
    calls().map(|_| ())
}

/// The longest path that the call takes. With a longer one it fails, and leaves an empty folder behind.
const LONGEST: usize = 259;

impl Fence {
    /// The same, so that Windows can keep it: rules go by names, so nothing on the way to a protected one may be renamed
    /// as long as a program runs. What is open cannot be, and neither can what it lies in.
    fn firm(&self) -> io::Result<(Fence, Vec<File>)> {
        let (mut fence, mut held) = (self.clone(), vec![]);
        let inside = |path: &Path| self.work.iter().any(|w| path != w && path.starts_with(w));
        for path in fence.read.iter_mut().filter(|p| inside(p)) {
            // A rule for something in a folder that is not there is lost. So the first part that is missing gets it.
            while let Some(folder) = path.parent().filter(|f| inside(f) && f.symlink_metadata().is_err()) {
                *path = folder.to_path_buf();
            }
        }
        // Nothing there, and nothing to hide.
        fence.closed.retain(|p| !inside(p) || p.parent().is_some_and(|f| f.symlink_metadata().is_ok()));
        for path in fence.read.iter().chain(&fence.closed).filter(|p| inside(p)) {
            let open = |path: &Path, access, share| {
                let as_it_is = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
                OpenOptions::new().access_mode(access).share_mode(share).custom_flags(as_it_is).open(path)
            };
            let all = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            match open(path, FILE_READ_ATTRIBUTES, all) {
                Ok(file) => held.push(file),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if let Some(folder) = path.parent().filter(|f| inside(f)) {
                        held.push(open(folder, FILE_LIST_DIRECTORY, all & !FILE_SHARE_DELETE)?);
                    }
                }
                Err(e) => return Err(io::Error::new(e.kind(), format!("cannot protect {}: {e}", path.display()))),
            }
        }
        for path in fence.work.iter().chain(&fence.read).chain(&fence.closed) {
            if plain(path).encode_utf16().count() > LONGEST {
                let why = format!("Windows takes no path this long for a fence: {}", plain(path));
                return Err(io::Error::other(why));
            }
        }
        Ok((fence, held))
    }
}

/// One fence as Windows holds it. It has to live as long as something runs in it. With it goes the folder for temporary
/// files that Windows made for it, however we end.
pub(crate) struct Environment(HANDLE, #[expect(dead_code, reason = "open is all they have to be")] Vec<File>);
unsafe impl Send for Environment {}

impl Environment {
    fn new(fence: &Fence) -> io::Result<Environment> {
        let calls = calls().map_err(io::Error::other)?;
        let (fence, held) = fence.firm()?;
        let policy = policy(&fence);
        let mut handle = null_mut();
        let result = unsafe { (calls.create)(policy.as_ptr().cast(), policy.len() as u32, 0, &mut handle) };
        let environment = Environment(handle, held);
        match result {
            0 if !handle.is_null() => Ok(environment),
            // HRESULT_FROM_WIN32 the other way round, so that Windows has words for it.
            e if e as u32 >> 16 == 0x8007 => Err(io::Error::from_raw_os_error(e & 0xffff)),
            e => Err(io::Error::other(format!("Windows says 0x{e:08X}"))),
        }
    }
}

impl Drop for Environment {
    fn drop(&mut self) {
        if let Ok(calls) = calls()
            && !self.0.is_null()
        {
            unsafe { (calls.close)(self.0) };
        }
    }
}

/// A place for windows that nobody sees, for everything in a fence that we start. Where the person's windows are, a program can
/// copy the screen, and no switch of the policy forbids that. A desktop of its own is not enough: from there it can open the
/// person's by name. From another window station it cannot. It is gone when we are.
fn windows() -> io::Result<&'static [u16]> {
    static ONE: OnceLock<Result<Vec<u16>, i32>> = OnceLock::new();
    let make = || unsafe {
        // For the person and for programs in a fence, and also for those that Windows trusts least.
        let rights = wide("D:(A;;GA;;;OW)(A;;GA;;;AC)S:(ML;;NW;;;LW)");
        let mut descriptor = null_mut();
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(rights.as_ptr(), 1, &mut descriptor, null_mut()))?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        // Windows gives it the name, the same for every harewire of this person. The desktop has our number in it.
        let station = CreateWindowStationW(null(), 0, GENERIC_ALL, &attributes);
        check(!station.is_null() as i32)?;
        let mut name = vec![0u16; 256];
        let mut length = 0;
        let bytes = size_of_val(&name[..]) as u32;
        check(GetUserObjectInformationW(station, UOI_NAME, name.as_mut_ptr().cast(), bytes, &mut length))?;
        let mut name = OsString::from_wide(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]);
        let own = format!("harewire-{}", std::process::id());
        // A desktop is made in the station that we are in, so we go there for a moment. Nothing else here has windows.
        let before = GetProcessWindowStation();
        check(SetProcessWindowStation(station))?;
        let desktop = CreateDesktopW(wide(&own).as_ptr(), null(), null(), 0, GENERIC_ALL, &attributes);
        let made = check(!desktop.is_null() as i32);
        check(SetProcessWindowStation(before))?;
        LocalFree(descriptor);
        made?;
        // Both stay open as long as we live, by not being closed.
        name.push(format!("\\{own}"));
        Ok(wide(name))
    };
    let one = ONE.get_or_init(|| make().map_err(|e: io::Error| e.raw_os_error().unwrap_or_default()));
    one.as_deref().map_err(|e| {
        let e = io::Error::from_raw_os_error(*e);
        io::Error::new(e.kind(), format!("cannot make a place for its windows: {e}"))
    })
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// `PROC_THREAD_ATTRIBUTE_SECURITY_ENVIRONMENT`, 35 with the mark of an input.
const SECURITY_ENVIRONMENT: usize = 35 | 0x20000;

/// Start `cmd` in the fence, suspended, put it in its own job and let it run, as `proc::spawn` does. Its input is empty, and
/// everything it says goes to `output`. Nothing else that is open here is handed over.
///
/// `cmd` needs the full path of its program, a folder to start in, and every variable the program is to have. What was
/// added to it goes on the command line as it is, so it has to be quoted already (`quoted`).
pub fn spawn(cmd: &Command, fence: &Fence, output: &impl AsRawHandle) -> io::Result<Tree> {
    let dir = cmd.get_current_dir().ok_or_else(|| io::Error::other("no folder to start in"))?;
    let environment = Environment::new(fence)?;
    let job = kill_on_close_job()?;
    let nothing = File::open("NUL")?;

    let mut line = OsString::from(format!("\"{}\"", cmd.get_program().to_string_lossy()));
    for arg in cmd.get_args() {
        line.push(" ");
        line.push(arg);
    }
    let mut line = wide(line);
    let mut names: Vec<_> = cmd.get_envs().filter_map(|(name, value)| Some((name, value?))).collect();
    names.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    let mut variables: Vec<u16> = vec![];
    for (name, value) in names {
        variables.extend(name.encode_wide().chain([b'=' as u16]).chain(value.encode_wide()).chain([0]));
    }
    variables.extend([0, 0]);

    // While these can be handed on, nobody else here may start a program: it would get them too.
    let _alone = SPAWN.lock().unwrap_or_else(|e| e.into_inner());
    let place = windows()?;
    let hand_over = |from: HANDLE| unsafe {
        let (me, mut to) = (GetCurrentProcess(), null_mut());
        check(DuplicateHandle(me, from, me, &mut to, 0, 1, DUPLICATE_SAME_ACCESS))?;
        Ok::<_, io::Error>(Handle(to))
    };
    let (input, output) = (hand_over(nothing.as_raw_handle().cast())?, hand_over(output.as_raw_handle().cast())?);
    let handles = [input.0, output.0];

    unsafe {
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
        let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = room.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(list, 2, 0, &mut size))?;
        let set = |what: usize, value: *const c_void, size: usize| {
            check(UpdateProcThreadAttribute(list, 0, what, value, size, null_mut(), null()))
        };
        let fenced = set(SECURITY_ENVIRONMENT, (&raw const environment.0).cast(), size_of::<HANDLE>());
        let ready = fenced.and_then(|()| {
            set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, handles.as_ptr().cast(), size_of_val(&handles))
        });
        let mut start: STARTUPINFOEXW = std::mem::zeroed();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        start.StartupInfo.lpDesktop = place.as_ptr().cast_mut();
        (start.StartupInfo.hStdInput, start.StartupInfo.hStdOutput) = (input.0, output.0);
        start.StartupInfo.hStdError = output.0;
        start.lpAttributeList = list;
        let mut made: PROCESS_INFORMATION = std::mem::zeroed();
        let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED | CREATE_NO_WINDOW;
        let started = ready.and_then(|()| {
            check(CreateProcessW(
                wide(cmd.get_program()).as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                1,
                flags,
                variables.as_ptr().cast(),
                wide(plain(dir)).as_ptr(),
                (&raw const start).cast(),
                &mut made,
            ))
        });
        DeleteProcThreadAttributeList(list);
        started?;
        Tree::begin(Handle(made.hProcess), Handle(made.hThread), job, Some(environment))
    }
}

/// One argument as it has to stand on a command line, so that a program reads it back as it is.
pub fn quoted(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.into();
    }
    let (mut out, mut slashes) = (String::from("\""), 0);
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            // Backslashes count double only in front of a quote.
            '"' => {
                out += &"\\".repeat(slashes + 1);
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out + &"\\".repeat(slashes) + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    const FULL: &str = "1c00000050534543140024000c00100000000400140018001c00200014000000ff02000000000000010000001400000024000000480000005c000000780000000e000000696e7465726e6574436c69656e74000002000000080000001000000004000000433a5c70000000000a000000433a5c74656d7020c3a60000010000000400000008000000433a5c746f6f6c7300000000010000000400000009000000433a5c705c2e656e7600080008000000040000000a0000000c0000000600050004000000080000000100000000000000";
    const EMPTY: &str = "1c00000050534543140014000c00000000000400000000000000100014000000ff0200000000000001000000100000000800080000000400000000000c0000000c0000000600050004000000080000000000000000000000";

    #[test]
    fn the_policy_is_what_windows_was_seen_to_take() {
        let fence = Fence {
            work: vec![r"C:\p".into(), r"\\?\C:\temp æ".into()],
            read: vec!["C:/tools".into()],
            closed: vec![r"C:\p\.env".into()],
            network: Network { internet: true, this_pc: false },
        };
        assert_eq!(hex(&policy(&fence)), FULL);
        assert_eq!(hex(&policy(&Fence::default())), EMPTY);
    }

    #[test]
    fn an_argument_is_read_back_as_it_was() {
        for (arg, line) in [
            ("a", "a"),
            ("", "\"\""),
            ("a b", "\"a b\""),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r"C:\a\", r"C:\a\"),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\" b"#, r#""a\\\" b""#),
        ] {
            assert_eq!(quoted(arg), line);
        }
    }
}
