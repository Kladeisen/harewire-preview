//! The Windows console: colours, single keys, pasted text, and what Ctrl+C means while nothing is running.

use harewire_core::proc::{Cancel, POLL, cancel_on_ctrl_c};
use std::{
    io::{IsTerminal, Write, stderr, stdin, stdout},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0},
    System::{
        Console::{
            CTRL_BREAK_EVENT, CTRL_C_EVENT, ENABLE_ECHO_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            FlushConsoleInputBuffer, GetConsoleMode, GetNumberOfConsoleInputEvents, GetStdHandle, INPUT_RECORD,
            KEY_EVENT, PeekConsoleInputW, ReadConsoleInputW, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
            SetConsoleCtrlHandler, SetConsoleMode,
        },
        SystemInformation::GetTickCount64,
        Threading::WaitForSingleObject,
    },
};

/// A person is at the keyboard and can see what we write. Found out once, and it does not change: while one thread waits for input
/// from a pipe, Windows lets every other question about that pipe wait, too.
pub fn someone_is_here() -> bool {
    static HERE: OnceLock<bool> = OnceLock::new();
    *HERE.get_or_init(|| stdin().is_terminal() && stderr().is_terminal())
}

/// Input comes from a real console. The terminal of Git Bash can be a pipe that only looks like one.
pub fn has_console() -> bool {
    let mut mode = 0;
    unsafe { GetConsoleMode(input(), &mut mode) != 0 }
}

/// Programs that we start get the input and output that is meant for them, and not ours besides.
pub fn keep_to_ourselves() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // There may be none, and then there is nothing to keep.
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
}

/// Turn colours on where they will be seen. `NO_COLOR` turns them off.
pub fn set_up() -> bool {
    let mut any = false;
    for (which, shown) in [(STD_OUTPUT_HANDLE, stdout().is_terminal()), (STD_ERROR_HANDLE, stderr().is_terminal())] {
        unsafe {
            let handle = GetStdHandle(which);
            let mut mode = 0;
            if shown && GetConsoleMode(handle, &mut mode) != 0 {
                any |= SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0;
            }
        }
    }
    any && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
}

/// Letters nobody can see, that turn text around, or that some programs take for a new line.
fn is_sly(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0e}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// Text from a model, a tool or a server must not be able to move the cursor, hide itself or read backwards.
pub fn safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' | '\t' => out.push(c),
            '\r' if chars.peek() == Some(&'\n') => {}
            c if is_sly(c) => out.extend(c.escape_unicode()),
            c if c.is_control() => out.extend(c.escape_default()),
            c => out.push(c),
        }
    }
    out
}

/// The same in one line, for names and titles.
pub fn one_line(text: &str) -> String {
    safe(text).replace('\n', "\\n")
}

fn input() -> HANDLE {
    unsafe { GetStdHandle(STD_INPUT_HANDLE) }
}

/// Wait for one of `keys`. `None` when cancelled. What was typed before the question does not count as an answer.
pub fn key(keys: &str, cancel: &Cancel) -> Option<char> {
    unsafe {
        FlushConsoleInputBuffer(input());
        loop {
            if cancel.is_cancelled() {
                return None;
            }
            if WaitForSingleObject(input(), POLL.as_millis() as u32) != WAIT_OBJECT_0 {
                continue;
            }
            let (mut record, mut n): (INPUT_RECORD, u32) = (std::mem::zeroed(), 0);
            if ReadConsoleInputW(input(), &mut record, 1, &mut n) == 0 {
                return None; // the console is gone
            }
            if record.EventType as u32 != KEY_EVENT || record.Event.KeyEvent.bKeyDown == 0 {
                continue;
            }
            let c = char::from_u32(record.Event.KeyEvent.uChar.UnicodeChar as u32).unwrap_or('\0').to_ascii_lowercase();
            if c != '\0' && keys.contains(c) {
                return Some(c);
            }
        }
    }
}

/// Is there more typed or pasted text waiting?
fn more_waiting() -> bool {
    unsafe {
        let mut n = 0;
        if GetNumberOfConsoleInputEvents(input(), &mut n) == 0 || n == 0 {
            return false;
        }
        let mut records: Vec<INPUT_RECORD> = vec![std::mem::zeroed(); n.min(64) as usize];
        PeekConsoleInputW(input(), records.as_mut_ptr(), records.len() as u32, &mut n);
        records[..n as usize].iter().any(|r| {
            r.EventType as u32 == KEY_EVENT && r.Event.KeyEvent.bKeyDown != 0 && r.Event.KeyEvent.uChar.UnicodeChar != 0
        })
    }
}

/// One message from the keyboard. `None` at end of input. Several lines pasted at once are one message.
pub fn line(ask: &str) -> Option<String> {
    print!("{ask}");
    let _ = stdout().flush();
    let mut text = String::new();
    loop {
        let before = text.len();
        match stdin().read_line(&mut text) {
            Ok(0) if text.is_empty() => return None,
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if text[before..].starts_with('\u{1a}') {
            // Ctrl+Z
            text.truncate(before);
            if text.is_empty() {
                return None;
            }
            break;
        }
        if !stdin().is_terminal() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        if !more_waiting() {
            break;
        }
    }
    Some(text.replace("\r\n", "\n").trim().to_string())
}

/// Read a line without showing it, for keys.
pub fn hidden(ask: &str) -> Option<String> {
    let mut mode = 0;
    let quiet =
        unsafe { GetConsoleMode(input(), &mut mode) != 0 && SetConsoleMode(input(), mode & !ENABLE_ECHO_INPUT) != 0 };
    let text = line(ask);
    if quiet {
        unsafe { SetConsoleMode(input(), mode) };
        println!();
    }
    text
}

// ---- Ctrl+C while nothing is running -------------------------------------------------------

/// 0: something is running. 1: waiting for the person. Else: when Ctrl+C was pressed while waiting.
static IDLE: AtomicU64 = AtomicU64::new(0);

/// While waiting for a message, the first Ctrl+C explains and a second one leaves.
pub fn idle(waiting: bool) {
    unsafe extern "system" fn handler(event: u32) -> i32 {
        let was = IDLE.load(Ordering::SeqCst);
        if was == 0 || !matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            return 0; // for the handler that stops the work
        }
        let now = unsafe { GetTickCount64() }.max(2);
        if was > 1 && now - was < 3000 {
            println!();
            std::process::exit(0);
        }
        IDLE.store(now, Ordering::SeqCst);
        eprintln!("\n(nothing is running. Ctrl+C again or /exit leaves)");
        1
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        SetConsoleCtrlHandler(Some(handler), 1);
    });
    IDLE.store(waiting as u64, Ordering::SeqCst);
}

/// What Ctrl+C sets, one for the whole process: only the first one that asks for it is ever told.
pub fn cancel() -> Cancel {
    static ONE: std::sync::OnceLock<Cancel> = std::sync::OnceLock::new();
    let cancel = ONE.get_or_init(Cancel::default).clone();
    hear_ctrl_c();
    cancel_on_ctrl_c(&cancel);
    cancel
}

/// Undo a "ignore Ctrl+C" that this process may have inherited, or it would never hear one.
pub fn hear_ctrl_c() {
    unsafe { SetConsoleCtrlHandler(None, 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_from_outside_can_drive_the_terminal() {
        assert_eq!(safe("a\x1b[2Jb\x07\r\nc\td"), "a\\u{1b}[2Jb\\u{7}\nc\td");
        assert_eq!(safe("abc\u{202e}fed"), "abc\\u{202e}fed");
        assert_eq!(safe("blåbær 世界 🐇 ❤\u{fe0f}"), "blåbær 世界 🐇 ❤\u{fe0f}");
        // Python and JavaScript start a new line here, so a comment could hide code.
        assert_eq!(safe("# a\rimport os"), "# a\\rimport os");
        assert_eq!(safe("// a\u{2028}steal()"), "// a\\u{2028}steal()");
        let hidden: String = "x".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
        for sly in [&hidden, "\u{200b}", "\u{2060}", "\u{ad}", "\u{3164}"] {
            assert!(safe(sly).is_ascii() && !safe(sly).is_empty());
        }
        assert_eq!(one_line("a\nb"), "a\\nb");
    }
}
