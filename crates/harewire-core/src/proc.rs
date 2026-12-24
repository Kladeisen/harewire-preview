//! Processes that cannot outlive us, the stop signal, and the one-owner-per-run lock.
//! The only platform-specific file in the core. Windows only for now.

#[cfg(not(windows))]
compile_error!("Harewire is Windows-only for now: proc.rs needs a cgroup or process-group version");

use crate::contract::Halt;
use std::{
    io,
    os::windows::{
        io::{AsHandle, IntoRawHandle},
        process::{ChildExt, CommandExt},
    },
    process::{Child, Command},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    System::{
        Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler},
        JobObjects::*,
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateMutexW, GetCurrentProcess, GetExitCodeProcess, INFINITE,
            OpenMutexW, ReleaseMutex, ResumeThread, SYNCHRONIZATION_SYNCHRONIZE, TerminateProcess, WaitForSingleObject,
        },
    },
};

pub const POLL: Duration = Duration::from_millis(15);

// ---- stop signal ---------------------------------------------------------------------------

/// Set from Ctrl+C or another thread. Cloning shares the flag.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    /// Ready for the next request.
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

static CTRL_C: OnceLock<Cancel> = OnceLock::new();

/// Make Ctrl+C and Ctrl+Break cancel instead of kill. Closing the window still kills, which is safe:
/// it is the same as a hard kill, and `resume` handles that.
pub fn cancel_on_ctrl_c(cancel: &Cancel) {
    unsafe extern "system" fn handler(event: u32) -> i32 {
        match (event, CTRL_C.get()) {
            (CTRL_C_EVENT | CTRL_BREAK_EVENT, Some(cancel)) => {
                cancel.cancel();
                1
            }
            _ => 0,
        }
    }
    if CTRL_C.set(cancel.clone()).is_ok() {
        unsafe { SetConsoleCtrlHandler(Some(handler), 1) };
    }
}

/// Cancel and wall-time deadline in one. Anything that waits must poll it.
pub struct Stop {
    pub cancel: Cancel,
    pub deadline: Instant,
    pub max_seconds: u64,
}

impl Stop {
    pub fn why(&self) -> Option<Halt> {
        if self.cancel.is_cancelled() {
            Some(Halt::Cancelled)
        } else if Instant::now() >= self.deadline {
            Some(Halt::OutOfTime(self.max_seconds))
        } else {
            None
        }
    }
}

// ---- job objects ---------------------------------------------------------------------------

pub(crate) struct Handle(pub HANDLE);
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn check(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// A job whose processes die when its last handle closes, including when we are hard-killed.
pub(crate) fn kill_on_close_job() -> io::Result<Handle> {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Handle(job);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        check(SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        ))?;
        Ok(job)
    }
}

/// Put this whole process in a kill-on-close job. Covers the instant between creating a child and
/// giving it its own job. Call once from `main`; the handle is leaked on purpose.
pub fn contain_self() -> io::Result<()> {
    let job = kill_on_close_job()?;
    check(unsafe { AssignProcessToJobObject(job.0, GetCurrentProcess()) })?;
    std::mem::forget(job);
    Ok(())
}

/// A program and everything it starts. Dropping it kills them all.
pub struct Tree {
    process: Handle,
    job: Handle,
    /// The fence they are in, if they are in one. Dropped after everything in it is dead.
    _fence: Option<crate::fence::Environment>,
}

/// A tree that we talk to through pipes.
pub struct Contained {
    pub child: Child,
    tree: Tree,
}

/// One program at a time is started here: while its handles are ready to be handed on, another one would get them too.
pub(crate) static SPAWN: Mutex<()> = Mutex::new(());

/// Start `cmd` suspended, put it in its own job, then let it run: it never executes outside the job.
/// It gets its own hidden console, so our Ctrl+C does not reach it: we decide when it stops.
pub fn spawn(cmd: &mut Command) -> io::Result<Contained> {
    let job = kill_on_close_job()?;
    let mut child = {
        let _alone = SPAWN.lock().unwrap_or_else(|e| e.into_inner());
        cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn()?
    };
    let (process, thread) = (child.as_handle().try_clone_to_owned(), child.main_thread_handle().try_clone_to_owned());
    let tree = process.and_then(|process| {
        let (process, thread) = (process.into_raw_handle(), thread?.into_raw_handle());
        unsafe { Tree::begin(Handle(process.cast()), Handle(thread.cast()), job, None) }
    });
    match tree {
        Ok(tree) => Ok(Contained { child, tree }),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

impl Tree {
    /// Put a program that was started suspended into `job` and let it run. If that fails it is dead.
    ///
    /// # Safety
    /// The first two are a process and its only thread, which has not run yet.
    pub(crate) unsafe fn begin(
        process: Handle,
        thread: Handle,
        job: Handle,
        fence: Option<crate::fence::Environment>,
    ) -> io::Result<Tree> {
        unsafe {
            let running =
                check(AssignProcessToJobObject(job.0, process.0)).and_then(|()| match ResumeThread(thread.0) {
                    u32::MAX => Err(io::Error::last_os_error()),
                    _ => Ok(()),
                });
            if let Err(e) = running {
                TerminateProcess(process.0, 1);
                return Err(e);
            }
        }
        Ok(Tree { process, job, _fence: fence })
    }

    /// The exit code of the program itself, once it has ended.
    pub fn ended(&self) -> io::Result<Option<i32>> {
        unsafe {
            match WaitForSingleObject(self.process.0, 0) {
                WAIT_TIMEOUT => return Ok(None),
                WAIT_OBJECT_0 => {}
                _ => return Err(io::Error::last_os_error()),
            }
            let mut code = 0;
            check(GetExitCodeProcess(self.process.0, &mut code))?;
            Ok(Some(code as i32))
        }
    }

    fn active(&self) -> u32 {
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            let ok = QueryInformationJobObject(
                self.job.0,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                null_mut(),
            );
            if ok == 0 { 0 } else { info.ActiveProcesses }
        }
    }

    /// Kill all of it and wait until it is gone.
    pub fn kill(&mut self) {
        unsafe {
            TerminateJobObject(self.job.0, 1);
            WaitForSingleObject(self.process.0, INFINITE);
        }
        let give_up = Instant::now() + Duration::from_secs(5);
        while self.active() > 0 && Instant::now() < give_up {
            sleep(POLL);
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        self.kill();
    }
}

impl Contained {
    pub fn kill(&mut self) {
        self.tree.kill();
        let _ = self.child.wait();
    }
    /// Without its pipes, for who only waits for its end.
    pub fn into_tree(self) -> Tree {
        self.tree
    }
}

/// The only environment a plugin process or a tool gets, before anything config names for it.
/// An allow-list, so a key in our own environment never reaches them by default.
pub fn clean_env(cmd: &mut Command) -> &mut Command {
    const KEEP: &[&str] = &[
        "SystemRoot",
        "SystemDrive",
        "windir",
        "ComSpec",
        "PATH",
        "PATHEXT",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "CommonProgramFiles",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "OS",
        "LANG",
    ];
    cmd.env_clear();
    for name in KEEP {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd
}

/// SHA-256 as Windows does it, in hex. Here because this is where the system is asked for things.
pub fn sha256(bytes: &[u8]) -> String {
    let mut out = [0u8; 32];
    let (algorithm, length) = (BCRYPT_SHA256_ALG_HANDLE, bytes.len() as u32);
    let status =
        unsafe { BCryptHash(algorithm, null(), 0, bytes.as_ptr(), length, out.as_mut_ptr(), out.len() as u32) };
    assert_eq!(status, 0, "SHA-256 is part of Windows");
    out.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- one owner per run ---------------------------------------------------------------------

/// Held while a run is active. Windows releases it when the owner dies, however it dies.
pub struct RunLock(Handle);

fn lock_name(run: &str) -> Vec<u16> {
    format!("Global\\harewire-run-{run}\0").encode_utf16().collect()
}

/// Is somebody at work on this run right now, here or in another program? A name nobody holds does not exist, so
/// looking takes nothing away from anybody.
pub fn working(run: &str) -> bool {
    unsafe {
        let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, lock_name(run).as_ptr());
        !mutex.is_null() && CloseHandle(mutex) != 0
    }
}

impl RunLock {
    pub fn take(run: &str) -> Result<RunLock, String> {
        Self::try_take(run)?.ok_or_else(|| format!("session {run} is still active in another process"))
    }

    /// The same name for every run that can write in this folder, even with a different store.
    pub(crate) fn workspace_key(workspace: &std::path::Path) -> Result<String, String> {
        let root = workspace.canonicalize().map_err(|e| format!("cannot find {}: {e}", workspace.display()))?;
        Ok(format!("workspace-{}", sha256(root.to_string_lossy().to_lowercase().as_bytes())))
    }

    /// Restoring files is a separate command. Refuse a collision so the person can retry.
    pub fn workspace(workspace: &std::path::Path) -> Result<RunLock, String> {
        Self::try_take(&Self::workspace_key(workspace)?)?
            .ok_or_else(|| "another session is changing files here. Try again when it finishes".into())
    }

    pub(crate) fn try_take(run: &str) -> Result<Option<RunLock>, String> {
        let name = lock_name(run);
        unsafe {
            let mutex = CreateMutexW(null(), 0, name.as_ptr());
            if mutex.is_null() {
                return Err(format!("cannot lock session {run}: {}", io::Error::last_os_error()));
            }
            let mutex = Handle(mutex);
            match WaitForSingleObject(mutex.0, 0) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(RunLock(mutex))),
                WAIT_TIMEOUT => Ok(None),
                _ => Err(format!("cannot lock session {run}: {}", io::Error::last_os_error())),
            }
        }
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.0.0) };
    }
}
