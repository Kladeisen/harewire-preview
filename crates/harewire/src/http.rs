//! A small HTTP client on WinHTTP: the system's own TLS, certificates and proxy settings, no extra crates.
//!
//! One request, one thread. The caller polls for pieces and can walk away at any time: dropping the
//! `Call` closes the request and with it the connection, which is what Ctrl+C needs.
//! Redirects, cookies and automatic log-ins are off, so a key only ever goes to the address in the config.

use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

pub const AGENT: &str = concat!("harewire/", env!("CARGO_PKG_VERSION"));

pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Give up when not a single byte has come for this long.
    pub patience: Duration,
    /// Use a new connection. A pooled one can make the system send a request twice, which must not happen to
    /// a request that does something.
    pub fresh: bool,
}

pub enum Piece {
    Head(Head),
    Data(Vec<u8>),
    End,
    Fault(Fault),
}

#[derive(Clone, Debug, Default)]
pub struct Head {
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct Fault {
    pub why: String,
    /// The request may have reached the server.
    pub sent: bool,
}

/// A handle that is closed once, by whoever comes first.
struct Handle(Mutex<usize>);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Handle, u32> {
        if raw.is_null() { Err(unsafe { GetLastError() }) } else { Ok(Handle(Mutex::new(raw as usize))) }
    }
    fn raw(&self) -> *mut c_void {
        *self.0.lock().unwrap() as *mut c_void
    }
    fn close(&self) {
        let raw = std::mem::take(&mut *self.0.lock().unwrap());
        if raw != 0 {
            unsafe { WinHttpCloseHandle(raw as *mut c_void) };
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Call {
    pieces: Receiver<Piece>,
    request: Arc<Handle>,
}

impl Call {
    /// The next piece, or `None` if there is nothing yet.
    pub fn next(&self, wait: Duration) -> Option<Piece> {
        match self.pieces.recv_timeout(wait) {
            Ok(piece) => Some(piece),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Piece::End),
        }
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        self.request.close(); // a read that is waiting returns at once
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub fn parse(url: &str) -> Result<Url, String> {
        let bad = |why: &str| format!("`{url}` is not an address I can use: {why}");
        let (https, rest) = match url.split_once("://") {
            Some((s, rest)) if s.eq_ignore_ascii_case("https") => (true, rest),
            Some((s, rest)) if s.eq_ignore_ascii_case("http") => (false, rest),
            _ => return Err(bad("it must start with https:// or http://")),
        };
        if rest.contains(|c: char| c.is_whitespace() || c.is_control() || !c.is_ascii()) {
            return Err(bad("it contains spaces or special characters"));
        }
        let at = rest.find(['/', '?']).unwrap_or(rest.len());
        let (place, path) = rest.split_at(at);
        if place.contains('@') {
            return Err(bad("put keys in `key_env` or `headers`, not in the address"));
        }
        let (host, port) = match place.rsplit_once(':') {
            Some((host, port)) if !port.contains(']') => {
                (host, port.parse().map_err(|_| bad("the port is not a number"))?)
            }
            _ => (place, if https { 443 } else { 80 }),
        };
        if host.is_empty() {
            return Err(bad("there is no host in it"));
        }
        let path = path.split('#').next().unwrap_or_default();
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        Ok(Url { https, host: host.to_string(), port, path })
    }

    pub fn is_this_pc(&self) -> bool {
        let host = self.host.trim_matches(['[', ']']);
        host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn open_session(local: bool) -> Result<Handle, u32> {
    // Looking for a proxy takes time and makes no sense for this PC.
    let access = if local { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
    Handle::new(unsafe { WinHttpOpen(wide(AGENT).as_ptr(), access, null(), null(), 0) })
}

/// Start a request. `Err` means nothing was sent.
pub fn send(request: Request) -> Result<Call, String> {
    let url = Url::parse(request.url)?;
    let mut lines = String::new();
    for (name, value) in &request.headers {
        let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
        if name.is_empty() || !name.chars().all(token) || !value.chars().all(|c| (' '..='~').contains(&c)) {
            return Err(format!("the header `{name}` has characters a header cannot have"));
        }
        lines += &format!("{name}: {value}\r\n");
    }
    static SHARED: [OnceLock<Option<Handle>>; 2] = [OnceLock::new(), OnceLock::new()];
    let local = url.is_this_pc();
    let failed = |code: u32| format!("cannot start an HTTP request (Windows error {code})");
    let own = if request.fresh { Some(open_session(local).map_err(failed)?) } else { None };
    let session = match &own {
        Some(own) => own.raw(),
        None => {
            let shared = SHARED[local as usize].get_or_init(|| open_session(local).ok()).as_ref();
            shared.ok_or("cannot start an HTTP session")?.raw()
        }
    };
    let last = || unsafe { GetLastError() };
    let connection =
        Handle::new(unsafe { WinHttpConnect(session, wide(&url.host).as_ptr(), url.port, 0) }).map_err(failed)?;
    let flags = if url.https { WINHTTP_FLAG_SECURE } else { 0 };
    let (method, path) = (wide(request.method), wide(&url.path));
    let handle = Handle::new(unsafe {
        WinHttpOpenRequest(connection.raw(), method.as_ptr(), path.as_ptr(), null(), null(), null(), flags)
    })
    .map_err(failed)?;
    let patience = request.patience.as_millis().min(i32::MAX as u128) as i32;
    let set = |option: u32, value: u32| unsafe {
        WinHttpSetOption(handle.raw(), option, (&raw const value).cast(), size_of::<u32>() as u32)
    };
    let off = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
    let ready = set(WINHTTP_OPTION_DISABLE_FEATURE, off) != 0
        && set(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, patience as u32) != 0
        && unsafe { WinHttpSetTimeouts(handle.raw(), 15_000, 15_000, 60_000, patience) } != 0;
    if !ready {
        return Err(failed(last()));
    }

    let handle = Arc::new(handle);
    let (to, pieces) = sync_channel(64);
    let (mine, body, waits) = (handle.clone(), request.body, request.patience);
    thread::spawn(move || {
        let end = match exchange(&mine, &lines, &body, &to) {
            Ok(()) => Piece::End,
            Err((code, sent)) => Piece::Fault(Fault { why: explain(code, &url, waits), sent }),
        };
        let _ = to.send(end);
        // In this order: request, connection, session.
        mine.close();
        drop(connection);
        drop(own);
    });
    Ok(Call { pieces, request: handle })
}

/// Send and read to the end. The error says whether the server may have seen the request.
fn exchange(handle: &Handle, headers: &str, body: &[u8], to: &SyncSender<Piece>) -> Result<(), (u32, bool)> {
    let failed = |sent: bool| (unsafe { GetLastError() }, sent);
    let headers = wide(headers);
    let length = body.len() as u32;
    let sent = unsafe {
        let text = if headers.len() > 1 { headers.as_ptr() } else { null() };
        WinHttpSendRequest(handle.raw(), text, (headers.len() - 1) as u32, body.as_ptr().cast(), length, length, 0)
    };
    if sent == 0 {
        let (code, _) = failed(false);
        // These come before a connection stands. Anything else may have happened half-way.
        let before = [ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_SECURE_FAILURE];
        return Err((code, !before.contains(&code)));
    }
    if unsafe { WinHttpReceiveResponse(handle.raw(), null_mut()) } == 0 {
        return Err(failed(true));
    }
    let mut status = 0u32;
    let mut size = size_of::<u32>() as u32;
    let number = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    if unsafe { WinHttpQueryHeaders(handle.raw(), number, null(), (&raw mut status).cast(), &mut size, null_mut()) }
        == 0
    {
        return Err(failed(true));
    }
    let mut size = 0u32;
    unsafe {
        WinHttpQueryHeaders(handle.raw(), WINHTTP_QUERY_RAW_HEADERS_CRLF, null(), null_mut(), &mut size, null_mut())
    };
    let mut raw = vec![0u16; size as usize / 2 + 1];
    let got = unsafe {
        let to = raw.as_mut_ptr().cast();
        WinHttpQueryHeaders(handle.raw(), WINHTTP_QUERY_RAW_HEADERS_CRLF, null(), to, &mut size, null_mut())
    };
    let text = if got == 0 { String::new() } else { String::from_utf16_lossy(&raw[..size as usize / 2]) };
    let split = |line: &str| line.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()));
    let head = Head { status: status as u16, headers: text.split("\r\n").skip(1).filter_map(split).collect() };
    if to.send(Piece::Head(head)).is_err() {
        return Ok(());
    }
    let mut buffer = vec![0u8; 16 * 1024];
    loop {
        // Asked for a full buffer, it would wait until there is one. So ask what is there first.
        let (mut ready, mut n) = (0u32, 0u32);
        if unsafe { WinHttpQueryDataAvailable(handle.raw(), &mut ready) } == 0 {
            return Err(failed(true));
        }
        if ready == 0 {
            return Ok(());
        }
        let most = ready.min(buffer.len() as u32);
        if unsafe { WinHttpReadData(handle.raw(), buffer.as_mut_ptr().cast(), most, &mut n) } == 0 {
            return Err(failed(true));
        }
        if n == 0 || to.send(Piece::Data(buffer[..n as usize].to_vec())).is_err() {
            return Ok(());
        }
    }
}

fn explain(code: u32, url: &Url, patience: Duration) -> String {
    let place = format!("{}:{}", url.host, url.port);
    match code {
        ERROR_WINHTTP_TIMEOUT => format!("{place} did not answer in time ({} s)", patience.as_secs()),
        ERROR_WINHTTP_CANNOT_CONNECT if url.is_this_pc() => {
            format!("nothing is listening on {place}. Is the server started?")
        }
        ERROR_WINHTTP_CANNOT_CONNECT => format!("cannot connect to {place}"),
        ERROR_WINHTTP_NAME_NOT_RESOLVED => format!("cannot find {}. Is this PC online?", url.host),
        ERROR_WINHTTP_CONNECTION_ERROR => format!("the connection to {place} broke off"),
        ERROR_WINHTTP_SECURE_FAILURE => format!("{place} does not have a valid certificate"),
        ERROR_WINHTTP_INVALID_SERVER_RESPONSE => format!("{place} did not answer in HTTP, or broke off half-way"),
        ERROR_WINHTTP_OPERATION_CANCELLED => "stopped".into(),
        other => format!("talking to {place} failed (Windows error {other})"),
    }
}

// ---- server-sent events --------------------------------------------------------------------

/// Turns bytes into server-sent events. Takes any line ending and any split between reads.
#[derive(Default)]
pub struct Events {
    line: Vec<u8>,
    data: Option<String>,
    kind: String,
    /// The last byte was `\r`, so a `\n` now belongs to it.
    cr: bool,
    size: usize,
}

const MAX_EVENT: usize = 16 * 1024 * 1024;

impl Events {
    /// (event type, data) for each event that is complete. Events without data are skipped.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
        let mut out = vec![];
        for &b in bytes {
            if std::mem::take(&mut self.cr) && b == b'\n' {
                continue;
            }
            if b != b'\n' && b != b'\r' {
                self.line.push(b);
                self.size += 1;
                if self.size > MAX_EVENT {
                    return Err("one message was over 16 MiB".into());
                }
                continue;
            }
            self.cr = b == b'\r';
            let line = std::mem::take(&mut self.line);
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_start_matches('\u{feff}');
            if line.is_empty() {
                let kind = std::mem::take(&mut self.kind);
                self.size = 0;
                if let Some(data) = self.data.take().filter(|d| !d.is_empty()) {
                    out.push((kind, data));
                }
                continue;
            }
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "data" => match &mut self.data {
                    Some(data) => {
                        data.push('\n');
                        data.push_str(value);
                    }
                    None => self.data = Some(value.to_string()),
                },
                "event" => self.kind = value.to_string(),
                _ => {} // comments, ids and retry times
            }
        }
        Ok(out)
    }
}

/// Standard base64, for header values that are not plain ASCII.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let n = (part[0] as u32) << 16 | (*part.get(1).unwrap_or(&0) as u32) << 8 | *part.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            match i <= part.len() {
                true => out.push(ABC[(n >> (18 - 6 * i)) as usize & 63] as char),
                false => out.push('='),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let url = |s: &str| Url::parse(s).map(|u| (u.https, u.host, u.port, u.path));
        assert_eq!(url("https://a.b/v1/x?y=1#z"), Ok((true, "a.b".into(), 443, "/v1/x?y=1".into())));
        assert_eq!(url("http://127.0.0.1:8080"), Ok((false, "127.0.0.1".into(), 8080, "/".into())));
        assert_eq!(url("HTTP://[::1]:9/m"), Ok((false, "[::1]".into(), 9, "/m".into())));
        for bad in ["", "a.b", "ftp://a", "https://", "https://u:p@a/", "https://a b/", "http://a:x/", "http://a\r\nb/"]
        {
            assert!(url(bad).is_err(), "{bad:?}");
        }
        for (u, local) in [
            ("http://localhost:1/", true),
            ("http://127.9.9.9/", true),
            ("http://[::1]/", true),
            ("http://192.168.1.2/", false),
            ("http://localhost.evil.com/", false),
        ] {
            assert_eq!(Url::parse(u).unwrap().is_this_pc(), local, "{u}");
        }
    }

    #[test]
    fn events_survive_any_split_and_line_ending() {
        let text =
            "\u{feff}: hi\r\ndata: {\"a\":\r\ndata:  1}\r\n\r\nevent: x\ndata:blåbær\n\nid: 7\ndata:\n\ndata: cut off";
        let want = [("".to_string(), "{\"a\":\n 1}".to_string()), ("x".into(), "blåbær".into())];
        for text in [text.to_string(), text.replace("\r\n", "\n"), text.replace("\r\n", "\n").replace('\n', "\r")] {
            for size in 1..text.len() {
                let mut events = Events::default();
                let got: Vec<_> = text.as_bytes().chunks(size).flat_map(|c| events.feed(c).unwrap()).collect();
                assert_eq!(got, want, "in pieces of {size}");
            }
        }
    }

    #[test]
    fn what_has_arrived_is_there_before_the_rest_comes() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let answers = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let _ = socket.read(&mut [0; 4096]).unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK
Transfer-Encoding: chunked

5
first
",
                )
                .unwrap();
            wait.recv().unwrap(); // the client says so only once it has read the first part
            socket
                .write_all(
                    b"6
second
0

",
                )
                .unwrap();
        });
        let patience = Duration::from_secs(5);
        let call =
            send(Request { method: "GET", url: &url, headers: vec![], body: vec![], patience, fresh: true }).unwrap();
        let next = || match call.next(patience) {
            Some(Piece::Data(bytes)) => String::from_utf8(bytes).unwrap(),
            Some(Piece::Head(h)) => h.status.to_string(),
            Some(Piece::End) => "end".into(),
            Some(Piece::Fault(f)) => f.why,
            None => "nothing came".into(),
        };
        assert_eq!([next(), next()], ["200", "first"]);
        go_on.send(()).unwrap();
        assert_eq!([next(), next()], ["second", "end"]);
        answers.join().unwrap();
    }

    #[test]
    fn base64_is_the_standard_one() {
        for (plain, coded) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("Hello, 世界", "SGVsbG8sIOS4lueVjA==")]
        {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }
}
