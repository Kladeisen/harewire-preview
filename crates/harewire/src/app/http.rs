//! As much of an HTTP/1.1 server as one page on this PC needs: one request on each connection, read strictly, and one answer.
//! Whatever could be read in two ways is refused, and nobody can keep a place for long by saying nothing.

use super::lock;
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MOST_HEAD: usize = 16 * 1024;
const MOST_BODY: usize = 1024 * 1024;
const MOST_CONNECTIONS: usize = 64;
/// To send all of a request.
const PATIENCE: Duration = Duration::from_secs(10);
/// To take all of an answer that is not the news.
const TAKING: Duration = Duration::from_secs(30);
/// The status of somebody who is gone, or never said a word. There is nobody to answer.
const GONE: u16 = 0;

/// Not like that: a status, and why in words for a person.
#[derive(Clone, Debug, PartialEq)]
pub struct No {
    pub status: u16,
    pub why: String,
}

impl No {
    pub fn new(status: u16, why: impl Into<String>) -> No {
        No { status, why: why.into() }
    }
}

/// The first line of a request and its headers.
#[derive(Debug, PartialEq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub query: Option<String>,
    /// Names in small letters.
    headers: Vec<(String, String)>,
    length: usize,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// Of these there may be one. With two of them, two programs could each believe another one.
const ONCE: [&str; 6] = ["host", "origin", "authorization", "content-type", "content-length", "transfer-encoding"];

/// Read everything before the empty line.
fn parse(bytes: &[u8]) -> Result<Head, No> {
    let bad = |why: &str| No::new(400, format!("that request cannot be read: {why}"));
    let text = std::str::from_utf8(bytes).map_err(|_| bad("letters that do not belong there"))?;
    let mut lines = text.split("\r\n");
    // A lone CR or LF is still in here, and is a control character like any other.
    if text.split("\r\n").any(|l| l.contains(|c: char| c != '\t' && !(' '..='~').contains(&c))) {
        return Err(bad("letters that do not belong there"));
    }
    let first: Vec<&str> = lines.next().unwrap_or_default().split(' ').collect();
    let [method, target, version] = first[..] else { return Err(bad("the first line")) };
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(bad("the method"));
    }
    if version != "HTTP/1.1" {
        return Err(No::new(505, "only HTTP/1.1 is spoken here"));
    }
    let (path, query) = target.split_once('?').map_or((target, None), |(path, query)| (path, Some(query)));
    let odd = |c: char| !c.is_ascii_alphanumeric() && !"/-_.=&".contains(c);
    if !path.starts_with('/') || path.contains("..") || path.contains("//") || target.replacen('?', "", 1).contains(odd)
    {
        return Err(bad("the address"));
    }
    let mut headers: Vec<(String, String)> = vec![];
    for line in lines {
        if line.starts_with([' ', '\t']) {
            return Err(bad("a header in several lines"));
        }
        let (name, value) = line.split_once(':').ok_or_else(|| bad("a header without a colon"))?;
        let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
        if name.is_empty() || !name.bytes().all(token) {
            return Err(bad("the name of a header"));
        }
        let name = name.to_ascii_lowercase();
        if ONCE.contains(&&*name) && headers.iter().any(|(k, _)| *k == name) {
            return Err(bad(&format!("two headers called {name}")));
        }
        headers.push((name, value.trim_matches([' ', '\t']).into()));
    }
    let mut head =
        Head { method: method.into(), path: path.into(), query: query.map(str::to_string), headers, length: 0 };
    match (head.header("transfer-encoding"), head.header("content-length")) {
        (Some(_), Some(_)) => return Err(bad("it says in two ways how long it is")),
        (Some(_), None) => return Err(No::new(501, "say how long the request is with Content-Length")),
        (None, Some(n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            // Too many digits for a number is too long, too.
            head.length = n.parse().unwrap_or(usize::MAX);
        }
        (None, Some(_)) => return Err(bad("its length")),
        (None, None) => {}
    }
    if head.length > MOST_BODY {
        return Err(No::new(413, "that is too much for one request: at most 1 MB"));
    }
    Ok(head)
}

/// Is there a CR without its LF, or an LF without its CR? The last letter may still be waiting for the next one.
fn lone_line_end(bytes: &[u8]) -> bool {
    let last = bytes.len().saturating_sub(1);
    bytes.iter().enumerate().any(|(i, b)| match b {
        b'\r' => i < last && bytes[i + 1] != b'\n',
        b'\n' => i == 0 || bytes[i - 1] != b'\r',
        _ => false,
    })
}

pub struct Answer {
    pub status: u16,
    pub kind: &'static str,
    /// Whole header lines, for this answer only.
    pub more: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json(value: &Value) -> Answer {
        Answer { status: 200, kind: "application/json", more: String::new(), body: value.to_string().into_bytes() }
    }
}

impl From<No> for Answer {
    fn from(no: No) -> Answer {
        Answer { status: no.status, ..Answer::json(&json!({"error": no.why})) }
    }
}

/// `length`: none for a stream that ends when the connection does.
fn head_of(status: u16, kind: &str, more: &str, length: Option<usize>) -> String {
    let word = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Internal Server Error",
    };
    let length = length.map_or(String::new(), |n| format!("Content-Length: {n}\r\n"));
    format!(
        "HTTP/1.1 {status} {word}\r\nContent-Type: {kind}\r\n{length}Connection: close\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Opener-Policy: same-origin\r\n{more}\r\n"
    )
}

// ---- who is connected ----------------------------------------------------------------------

struct Seat {
    id: u64,
    stream: Arc<TcpStream>,
    /// It has not shown the key yet.
    stranger: bool,
}

#[derive(Default)]
struct Seats {
    list: Mutex<Vec<Seat>>,
    next: AtomicU64,
}

impl Seats {
    /// A place for this one. If all are taken, the stranger who is here for the longest time has to go.
    fn take(&self, stream: &Arc<TcpStream>) -> Option<u64> {
        let mut list = lock(&self.list);
        if list.len() >= MOST_CONNECTIONS {
            let stranger = list.iter().position(|s| s.stranger)?;
            let _ = list.remove(stranger).stream.shutdown(Shutdown::Both);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        list.push(Seat { id, stream: stream.clone(), stranger: true });
        Some(id)
    }
}

/// One connection, for one request. The stream is shared and never cloned: other programs that we start would inherit a clone.
pub struct Connection {
    pub stream: Arc<TcpStream>,
    seats: Arc<Seats>,
    seat: u64,
    until: Instant,
    came: Vec<u8>,
    answered: bool,
}

impl Drop for Connection {
    fn drop(&mut self) {
        lock(&self.seats.list).retain(|s| s.id != self.seat);
    }
}

impl Connection {
    fn more(&mut self) -> Result<(), No> {
        let left = self.until.saturating_duration_since(Instant::now());
        let slow = |came: &[u8]| No::new(if came.is_empty() { GONE } else { 408 }, "the request took too long to come");
        if left.is_zero() {
            return Err(slow(&self.came));
        }
        let mut part = [0; 16 * 1024];
        // Never zero, which would mean for ever.
        let _ = self.stream.set_read_timeout(Some(left.max(Duration::from_millis(1))));
        match (&*self.stream).read(&mut part) {
            Ok(0) => Err(No::new(GONE, "")),
            Ok(n) => {
                self.came.extend(&part[..n]);
                Ok(())
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Err(slow(&self.came)),
            Err(e) if e.kind() == ErrorKind::Interrupted => Ok(()),
            Err(_) => Err(No::new(GONE, "")),
        }
    }

    pub fn head(&mut self) -> Result<Head, No> {
        let mut looked = 0;
        loop {
            let end = self.came[looked..].windows(4).position(|w| w == b"\r\n\r\n").map(|at| looked + at);
            if end.unwrap_or(self.came.len()) > MOST_HEAD {
                return Err(No::new(431, "the headers of that request are too long: at most 16 KB"));
            }
            if let Some(end) = end {
                let head = parse(&self.came[..end])?;
                self.came.drain(..end + 4);
                return Ok(head);
            }
            if lone_line_end(&self.came) {
                return Err(No::new(400, "that request cannot be read: a line that does not end in CR LF"));
            }
            looked = self.came.len().saturating_sub(3); // the end can lie across two pieces
            self.more()?;
        }
    }

    pub fn body(&mut self, head: &Head) -> Result<Vec<u8>, No> {
        while self.came.len() < head.length {
            self.more()?;
        }
        if self.came.len() > head.length {
            return Err(No::new(400, "more came than the request says"));
        }
        Ok(std::mem::take(&mut self.came))
    }

    /// This one has the key, so it does not have to make room for others any more. Anybody can send a whole request.
    pub fn known(&self) {
        lock(&self.seats.list).iter_mut().filter(|s| s.id == self.seat).for_each(|s| s.stranger = false);
    }

    fn send(&mut self, bytes: &[u8]) -> bool {
        let until = Instant::now() + TAKING;
        self.answered = true;
        bytes.chunks(64 * 1024).all(|part| {
            let left = until.saturating_duration_since(Instant::now());
            !left.is_zero()
                && self.stream.set_write_timeout(Some(left)).is_ok()
                && (&*self.stream).write_all(part).is_ok()
        })
    }

    pub fn answer(&mut self, answer: impl Into<Answer>) {
        let Answer { status, kind, more, body } = answer.into();
        if status == GONE || self.answered {
            return;
        }
        let mut all = head_of(status, kind, &more, Some(body.len())).into_bytes();
        all.extend(body);
        if !self.send(&all) || self.stream.shutdown(Shutdown::Write).is_err() || status == 200 {
            return;
        }
        // Whoever is refused may still be sending. To close now would take the answer away from them as well.
        let until = Instant::now() + Duration::from_secs(1);
        let mut part = [0; 16 * 1024];
        while Instant::now() < until {
            let _ = self.stream.set_read_timeout(Some(Duration::from_millis(200)));
            if !matches!((&*self.stream).read(&mut part), Ok(1..)) {
                break;
            }
        }
    }

    /// Begin an answer without an end. From here on the stream may take as long as it likes: whoever fills it has a limit.
    pub fn stream(&mut self) -> bool {
        let begun = self.send(head_of(200, "application/x-ndjson", "", None).as_bytes());
        begun && self.stream.set_write_timeout(None).is_ok()
    }
}

/// Take whoever comes, each in a thread of its own. Never returns.
pub fn serve(listener: TcpListener, take: impl Fn(&mut Connection) + Send + Sync + 'static) {
    let (seats, take) = (Arc::new(Seats::default()), Arc::new(take));
    loop {
        let Ok((stream, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        let _ = stream.set_nodelay(true);
        let stream = Arc::new(stream);
        let (seats, take) = (seats.clone(), take.clone());
        let Some(seat) = seats.take(&stream) else {
            let no = Answer::from(No::new(503, "too many connections at once"));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
            let _ = (&*stream).write_all(head_of(no.status, no.kind, "", Some(no.body.len())).as_bytes());
            let _ = (&*stream).write_all(&no.body).and_then(|()| stream.shutdown(Shutdown::Write));
            let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
            let _ = (&*stream).read(&mut [0; 16 * 1024]);
            continue;
        };
        let until = Instant::now() + PATIENCE;
        let mut connection = Connection { stream, seats, seat, until, came: vec![], answered: false };
        // If there is no thread to be had, dropping the connection closes it.
        let _ = thread::Builder::new().name("request".into()).spawn(move || {
            if catch_unwind(AssertUnwindSafe(|| take(&mut connection))).is_err() {
                connection.answer(No::new(500, "Harewire itself made a mistake here. The terminal says more"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_request_is_read() {
        let head =
            parse(b"GET /api/session?id=r1-2 HTTP/1.1\r\nHost: 127.0.0.1:9\r\nX-Odd:\t a b \r\nACCEPT: */*").unwrap();
        assert_eq!((&*head.method, &*head.path, head.query.as_deref()), ("GET", "/api/session", Some("id=r1-2")));
        assert_eq!((head.header("host"), head.header("x-odd")), (Some("127.0.0.1:9"), Some("a b")));
        assert_eq!((head.header("accept"), head.header("nothing"), head.length), (Some("*/*"), None, 0));
    }

    #[test]
    fn what_can_be_read_in_two_ways_is_refused() {
        let with = |more: &str| parse(format!("POST /api/say HTTP/1.1\r\nHost: h\r\n{more}").as_bytes());
        for (more, status) in [
            ("Content-Length: 2\r\nTransfer-Encoding: chunked", 400),
            ("Transfer-Encoding: chunked", 501),
            ("Content-Length: 2\r\nContent-Length: 2", 400),
            ("Content-Length: 2\r\ncontent-length: 3", 400),
            ("Content-Length: +2", 400),
            ("Content-Length: 2, 2", 400),
            ("Content-Length: 0x2", 400),
            ("Content-Length:", 400),
            ("Content-Length: 1048577", 413),
            ("Content-Length: 99999999999999999999999999", 413),
            ("host: other", 400),
            ("Origin: a\r\nOrigin: b", 400),
            ("Authorization: a\r\nAuthorization: b", 400),
            ("Content-Type: a\r\nContent-Type: b", 400),
            ("X: a\r\n b", 400),
            ("X: a\r\n\tb", 400),
            ("X : a", 400),
            (": a", 400),
            ("X", 400),
            ("X: a\nY: b", 400),
            ("X: a\rY: b", 400),
            ("X: a\0", 400),
            ("X: \u{e6}", 400),
        ] {
            assert_eq!(with(more).unwrap_err().status, status, "{more:?}");
        }
        assert_eq!(with("Content-Length: 1048576").unwrap().length, MOST_BODY);
        for (first, status) in [
            ("GET / HTTP/1.0", 505),
            ("GET / HTTP/2", 505),
            ("GET /", 400),
            ("GET  / HTTP/1.1", 400),
            ("GET / HTTP/1.1 ", 400),
            (" GET / HTTP/1.1", 400),
            ("get / HTTP/1.1", 400),
            ("GET http://127.0.0.1/ HTTP/1.1", 400),
            ("GET * HTTP/1.1", 400),
            ("GET /../x HTTP/1.1", 400),
            ("GET /a/..%2f HTTP/1.1", 400),
            ("GET /%2e%2e/ HTTP/1.1", 400),
            ("GET //x HTTP/1.1", 400),
            ("GET /\\x HTTP/1.1", 400),
            ("GET /#x HTTP/1.1", 400),
            ("GET /a?b?c HTTP/1.1", 400),
            ("", 400),
        ] {
            assert_eq!(parse(first.as_bytes()).unwrap_err().status, status, "{first:?}");
        }
    }

    #[test]
    fn a_lone_line_end_is_noticed_and_half_of_one_is_waited_for() {
        for (bytes, lone) in [
            ("GET", false),
            ("a\r\nb\r\n", false),
            ("a\r", false),
            ("a\r\r", true),
            ("a\nb", true),
            ("\n", true),
            ("a\rb", true),
        ] {
            assert_eq!(lone_line_end(bytes.as_bytes()), lone, "{bytes:?}");
        }
    }
}
