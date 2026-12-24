//! The window: Edge without its bars and with a folder of its own, so it does not mix with the person's browser. Where there is no
//! Edge, the browser that the person uses.

use crate::trust;
use harewire_core::proc::{Contained, POLL, clean_env, spawn};
use std::{
    fs::{File, TryLockError},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE},
};

fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].iter().find_map(|place| {
        let file = PathBuf::from(std::env::var_os(place)?).join("Microsoft/Edge/Application/msedge.exe");
        file.is_file().then_some(file)
    })
}

/// A folder for the browser that no other Harewire uses now. In the same one all windows belong to the browser that was first there,
/// and would close with the app that started it. Whoever ends or is killed lets go of the file.
fn folder(home: &Path) -> Result<(PathBuf, File), String> {
    let mut n = 1;
    loop {
        let own = home.join(if n == 1 { "window".into() } else { format!("window-{n}") });
        let failed = |e| format!("cannot make {}: {e}", own.display());
        std::fs::create_dir_all(&own).map_err(failed)?;
        let file = File::create(own.join("harewire.lock")).map_err(failed)?;
        match file.try_lock() {
            Ok(()) => return Ok((own, file)),
            Err(TryLockError::WouldBlock) => n += 1,
            Err(TryLockError::Error(e)) => return Err(failed(e)),
        }
    }
}

/// The windows that were opened. They close when this is dropped.
#[derive(Default)]
pub struct Windows {
    open: Vec<Contained>,
    /// Where the browser keeps its things, ours as long as the file is open.
    folder: Option<(PathBuf, File)>,
}

impl Windows {
    /// Show `url`. It is handed to the program as it is: no shell reads it.
    pub fn open(&mut self, url: &str) -> Result<(), String> {
        // A second one hands its address to the first and ends.
        self.open.retain_mut(|w| matches!(w.child.try_wait(), Ok(None)));
        let mut cmd = match edge() {
            Some(edge) => {
                if self.folder.is_none() {
                    self.folder = Some(folder(&trust::home()?)?);
                }
                let (own, _) = self.folder.as_ref().expect("made above");
                let mut cmd = Command::new(edge);
                cmd.arg(format!("--app={url}")).arg(format!("--user-data-dir={}", own.display()));
                // It is one page of ours. No welcome, no question to restore a page that needs a new ticket, no work in the background.
                cmd.args([
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--hide-crash-restore-bubble",
                    "--disable-sync",
                ]);
                cmd.args(["--disable-extensions", "--disable-background-mode", "--window-size=1360,900"]);
                cmd
            }
            None => {
                // Explorer passes it on to the desktop, which starts the browser. So that one is no child of ours and stays open.
                let mut cmd =
                    Command::new(std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()) + r"\explorer.exe");
                cmd.arg(url);
                cmd
            }
        };
        // Our own environment can have keys in it.
        clean_env(&mut cmd).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        self.open.push(spawn(&mut cmd).map_err(|e| format!("cannot open a window: {e}"))?);
        Ok(())
    }
}

impl Drop for Windows {
    /// Ask them to close, as the cross in the corner does. Killed, the browser would think that it crashed.
    fn drop(&mut self) {
        unsafe extern "system" fn close(window: HWND, pids: LPARAM) -> i32 {
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(window, &mut pid);
                if (*(pids as *const Vec<u32>)).contains(&pid) {
                    PostMessageW(window, WM_CLOSE, 0, 0);
                }
            }
            1
        }
        self.open.retain_mut(|w| matches!(w.child.try_wait(), Ok(None)));
        let pids: Vec<u32> = self.open.iter().map(|w| w.child.id()).collect();
        if pids.is_empty() {
            return;
        }
        unsafe { EnumWindows(Some(close), &raw const pids as LPARAM) };
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && self.open.iter_mut().any(|w| matches!(w.child.try_wait(), Ok(None))) {
            sleep(POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_apps_at_once_have_a_browser_each_and_the_folder_is_used_again() {
        let home = std::env::temp_dir().join(format!("harewire-window-{}", std::process::id()));
        let (first, held) = folder(&home).unwrap();
        let (second, _also) = folder(&home).unwrap();
        assert_ne!(first, second, "the end of one app would close the windows of the other");
        drop(held);
        let (again, _held) = folder(&home).unwrap();
        assert_eq!(first, again);
        drop((_also, _held));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
