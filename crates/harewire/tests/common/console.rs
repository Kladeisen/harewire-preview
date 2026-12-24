use super::common::{EXE, OF_THE_PERSON, Testbed};
use std::{
    fs::File,
    io::{Read, Write},
    os::windows::io::FromRawHandle,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::{
        Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON},
        Pipes::CreatePipe,
        Threading::*,
    },
};

pub(super) struct Console {
    pty: HPCON,
    pub(super) process: PROCESS_INFORMATION,
    keys: File,
    /// Everything written so far, colours and cursor moves taken out.
    screen: Arc<Mutex<String>>,
    /// Up to where `sees` has looked.
    at: usize,
    pub(super) patience: Duration,
}

/// Leave only the text. Cursor moves become a space, so words do not run together.
fn plain(raw: &str) -> String {
    let (mut out, mut chars) = (String::new(), raw.chars().peekable());
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\x1b', Some('[')) => {
                let end = chars.by_ref().skip(1).find(|c| ('@'..='~').contains(c));
                if matches!(end, Some('C' | 'H')) {
                    out.push(' ');
                }
            }
            ('\x1b', Some(']')) => drop(chars.by_ref().find(|c| *c == '\x07')),
            ('\x1b', _) => drop(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

impl Console {
    pub(super) fn open(testbed: &Testbed, args: &[&str]) -> Console {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe {
            let (mut in_read, mut in_write, mut out_read, mut out_write): (HANDLE, HANDLE, HANDLE, HANDLE) =
                std::mem::zeroed();
            assert_ne!(CreatePipe(&mut in_read, &mut in_write, null(), 0), 0);
            assert_ne!(CreatePipe(&mut out_read, &mut out_write, null(), 0), 0);
            let mut pty: HPCON = std::mem::zeroed();
            assert_eq!(CreatePseudoConsole(COORD { X: 200, Y: 60 }, in_read, out_write, 0, &mut pty), 0);
            CloseHandle(in_read);
            CloseHandle(out_write);

            let mut size = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            let mut list = vec![0u64; size.div_ceil(8)];
            let mut start: STARTUPINFOEXW = std::mem::zeroed();
            start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            // Without this the child would get the handles of the test itself.
            start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            start.lpAttributeList = list.as_mut_ptr().cast();
            assert_ne!(InitializeProcThreadAttributeList(start.lpAttributeList, 1, 0, &mut size), 0);
            let attribute = PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize;
            let set = UpdateProcThreadAttribute(
                start.lpAttributeList,
                0,
                attribute,
                pty as *const _,
                size_of::<HPCON>(),
                null_mut(),
                null(),
            );
            assert_ne!(set, 0);
            let mut line = wide(&args.iter().fold(format!("\"{EXE}\""), |l, a| format!("{l} \"{a}\"")));
            let mut process: PROCESS_INFORMATION = std::mem::zeroed();
            // Taken out first: of two with one name the first would count.
            let others = std::env::vars().filter(|(k, _)| !OF_THE_PERSON.iter().any(|o| k.eq_ignore_ascii_case(o)));
            let ours = others.chain([
                ("HAREWIRE_HOME".to_string(), testbed.home().display().to_string()),
                ("HAREWIRE_OFFLINE".to_string(), "1".to_string()),
            ]);
            let env = wide(&ours.map(|(k, v)| format!("{k}={v}\0")).collect::<String>());
            let made = CreateProcessW(
                null(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                wide(&testbed.dir.display().to_string()).as_ptr(),
                &start.StartupInfo,
                &mut process,
            );
            assert_ne!(made, 0, "{}", std::io::Error::last_os_error());

            let screen = Arc::new(Mutex::new(String::new()));
            let (sink, mut out) = (screen.clone(), File::from_raw_handle(out_read));
            thread::spawn(move || {
                let (mut raw, mut buffer) = (vec![], [0u8; 4096]);
                while let Ok(n @ 1..) = out.read(&mut buffer) {
                    raw.extend(&buffer[..n]);
                    *sink.lock().unwrap() = plain(&String::from_utf8_lossy(&raw));
                }
            });
            Console {
                pty,
                process,
                keys: File::from_raw_handle(in_write),
                screen,
                at: 0,
                patience: Duration::from_secs(20),
            }
        }
    }

    pub(super) fn keys(&mut self, text: &str) {
        self.keys.write_all(text.as_bytes()).unwrap();
        self.keys.flush().unwrap();
    }

    /// Wait until `text` shows up after what was seen before, and return everything up to it.
    pub(super) fn sees(&mut self, text: &str) -> String {
        self.sees_one_of(&[text]).1
    }

    /// The same for whichever comes first. Says which one it was.
    pub(super) fn sees_one_of(&mut self, texts: &[&str]) -> (usize, String) {
        let end = std::time::Instant::now() + self.patience;
        loop {
            let screen = self.screen.lock().unwrap().clone();
            let new = screen.get(self.at..).unwrap_or_default();
            let found = texts.iter().enumerate().filter_map(|(n, t)| Some((new.find(t)?, n))).min();
            if let Some((i, n)) = found {
                let from = self.at;
                self.at += i + texts[n].len();
                return (n, screen[from..self.at].to_string());
            }
            assert!(std::time::Instant::now() < end, "none of {texts:?} in:\n{new}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for the prompt, and a moment more: it is drawn just before it listens.
    pub(super) fn prompt(&mut self) {
        self.sees("> ");
        thread::sleep(Duration::from_millis(150));
    }

    pub(super) fn ends(&mut self) -> u32 {
        unsafe {
            assert_eq!(WaitForSingleObject(self.process.hProcess, 10_000), WAIT_OBJECT_0, "it is still running");
            let mut code = 0;
            GetExitCodeProcess(self.process.hProcess, &mut code);
            code
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        unsafe {
            TerminateProcess(self.process.hProcess, 1); // ours, and usually over already
            CloseHandle(self.process.hProcess);
            CloseHandle(self.process.hThread);
            ClosePseudoConsole(self.pty);
        }
    }
}
