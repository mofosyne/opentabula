//! The device's web pages over its USB console, for the website's helper: requests come as
//! console lines and the answers go back as lines, so no network is needed.
//!
//! The computer sends `web ID COMMAND ...`; the device answers `~web ID ...`. ID is the
//! computer's name for one request, so what is left of an earlier one is never mistaken for it.
//!
//! | Computer | Device |
//! |---|---|
//! | `begin SIZE` | `got 0` |
//! | `data OFFSET CRC BASE64` | `got HAVE`: send on from there, so a lost or damaged line is sent again |
//! | `go` | `busy`, then `done SIZE` once there is an answer (or ask again with `go`) |
//! | `get OFFSET COUNT` | up to COUNT times `part OFFSET CRC BASE64` |
//! | `end` | (nothing: the answer is forgotten) |
//!
//! Anything refused is `bad REASON`. CRC is the CRC-32 of the decoded bytes, in hex: log lines
//! share the cable, and a full buffer loses bytes.
//!
//! A request is `METHOD PATH`, header lines, an empty line and the body; an answer is the status,
//! header lines, an empty line and the body. Lines end with a single line feed.

use std::io::{BufRead, BufReader, Read, Write};

use crate::encoding::{base64, unbase64};
use crate::zip::crc32;

/// Bytes in one `data` or `part` line; the line then fits the console's limit and the USB
/// driver's buffer.
pub const PART: usize = 690;
/// Scenes, packages and backups. Firmware goes over USB with the installer instead.
pub const MAX_REQUEST: usize = 512 * 1024;
const MAX_ANSWER: usize = 2 * 1024 * 1024;
/// Parts sent for one `get`.
const MAX_PARTS: usize = 32;

/// What the caller does after a line.
#[derive(Debug, PartialEq)]
pub enum Next {
    Nothing,
    Say(String),
    /// Say this, then answer the request and give [`Tunnel::finish`] the answer.
    Run {
        say: String,
        id: String,
        request: Vec<u8>,
    },
    /// Send [`Tunnel::part`] for each of these offsets.
    Send(Vec<usize>),
}

#[derive(Default)]
pub struct Tunnel {
    id: String,
    size: usize,
    request: Vec<u8>,
    running: bool,
    answer: Option<Vec<u8>>,
}

impl Tunnel {
    /// What follows `web ` on a line.
    pub fn line(&mut self, line: &str) -> Next {
        let words: Vec<&str> = line.split(' ').collect();
        let [id, command, given @ ..] = &words[..] else { return Next::Nothing };
        if id.is_empty() || id.len() > 16 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Next::Nothing;
        }
        let number = |i: usize| given.get(i).and_then(|w| w.parse::<usize>().ok());
        let say = |what: String| Next::Say(format!("~web {id} {what}"));
        if *command == "begin" {
            return match number(0) {
                Some(size) if size <= MAX_REQUEST => {
                    *self = Tunnel { id: id.to_string(), size, ..Tunnel::default() };
                    say("got 0".into())
                }
                Some(_) => say("bad too large for USB".into()),
                None => say("bad size".into()),
            };
        }
        if *id != self.id {
            return say("bad unknown request".into());
        }
        match *command {
            "data" => {
                if !self.running && self.answer.is_none() && number(0) == Some(self.request.len()) {
                    let sum = given.get(1).and_then(|w| u32::from_str_radix(w, 16).ok());
                    let part = given.get(2).and_then(|w| unbase64(w)).filter(|part| Some(crc32(part)) == sum);
                    if let Some(part) = part.filter(|part| self.request.len() + part.len() <= self.size) {
                        self.request.extend_from_slice(&part);
                    }
                }
                say(format!("got {}", self.request.len()))
            }
            "go" => {
                if let Some(answer) = &self.answer {
                    say(format!("done {}", answer.len()))
                } else if self.running {
                    say("busy".into())
                } else if self.request.len() < self.size {
                    say(format!("got {}", self.request.len()))
                } else {
                    self.running = true;
                    let request = std::mem::take(&mut self.request);
                    Next::Run { say: format!("~web {id} busy"), id: id.to_string(), request }
                }
            }
            "get" => {
                let size = self.answer.as_ref().map_or(0, Vec::len);
                let (Some(from), Some(count)) = (number(0), number(1)) else { return say("bad range".into()) };
                Next::Send((from..size).step_by(PART).take(count.min(MAX_PARTS)).collect())
            }
            "end" => {
                *self = Tunnel::default();
                Next::Nothing
            }
            _ => say("bad command".into()),
        }
    }

    /// Keeps the answer to the request `id`, and says so; `None` if it is no longer wanted.
    pub fn finish(&mut self, id: &str, answer: Vec<u8>) -> Option<String> {
        if id != self.id || !self.running {
            return None;
        }
        self.running = false;
        let line = format!("~web {id} done {}", answer.len());
        self.answer = Some(answer);
        Some(line)
    }

    /// The line with the answer's bytes from `offset`.
    pub fn part(&self, offset: usize) -> Option<String> {
        let rest = self.answer.as_ref()?.get(offset..)?;
        let part = &rest[..rest.len().min(PART)];
        Some(format!("~web {} part {offset} {:08x} {}", self.id, crc32(part), base64(part)))
    }
}

/// An answer the tunnel itself gives.
pub fn refusal(status: u16, why: &str) -> Vec<u8> {
    format!("{status}\nContent-Type: text/plain; charset=utf-8\n\n{why}\n").into_bytes()
}

/// Asks the web server at the other end of `stream` what `request` says, with the header `pass`
/// that shows it came over USB, and returns its answer.
pub fn exchange(mut stream: impl Read + Write, request: &[u8], pass: (&str, &str)) -> Vec<u8> {
    let http = match http_request(request, pass) {
        Ok(http) => http,
        Err((status, why)) => return refusal(status, why),
    };
    let sent = stream.write_all(&http).and_then(|()| stream.flush());
    match sent.and_then(|()| read_answer(BufReader::new(stream))) {
        Ok(answer) => answer,
        Err(e) => refusal(502, &format!("The device's web server did not answer: {e}")),
    }
}

fn http_request(request: &[u8], pass: (&str, &str)) -> Result<Vec<u8>, (u16, &'static str)> {
    const BAD: (u16, &str) = (400, "Not a request.");
    let split = request.windows(2).position(|w| w == b"\n\n").ok_or(BAD)?;
    let head = std::str::from_utf8(&request[..split]).map_err(|_| BAD)?;
    let body = &request[split + 2..];
    let mut lines = head.split('\n');
    let (method, path) = lines.next().and_then(|line| line.split_once(' ')).ok_or(BAD)?;
    if !matches!(method, "GET" | "POST") || !path.starts_with('/') || !path.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(BAD);
    }
    // A package's pages would run on the website's own page, which holds the USB port and could
    // press the approval button through it.
    if path == "/apps" || path.starts_with("/apps/") || path.starts_with("/apps?") {
        return Err((403, "Pages of packages are not shown over USB: open them on the network."));
    }
    let mut http =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{}: {}\r\n", pass.0, pass.1);
    for line in lines {
        let (name, value) = line.split_once(": ").ok_or(BAD)?;
        let known = ["Content-Type", "X-Code", "X-Approve"].iter().find(|known| known.eq_ignore_ascii_case(name));
        if let Some(name) = known.filter(|_| value.bytes().all(|b| (0x20..0x7F).contains(&b))) {
            http.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if method == "POST" {
        http.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    http.push_str("\r\n");
    let mut http = http.into_bytes();
    if method == "POST" {
        http.extend_from_slice(body);
    }
    Ok(http)
}

fn odd(what: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, what)
}

/// A line without its end.
fn read_line(from: &mut impl BufRead) -> std::io::Result<String> {
    let mut text = Vec::new();
    from.take(4096).read_until(b'\n', &mut text)?;
    if text.last() != Some(&b'\n') {
        return Err(odd("it was cut short"));
    }
    Ok(String::from_utf8_lossy(&text).trim_end().to_string())
}

fn read_answer(mut from: impl BufRead) -> std::io::Result<Vec<u8>> {
    let status: u16 = read_line(&mut from)?
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| odd("it is not HTTP"))?;
    let (mut length, mut chunked, mut kind) = (None, false, String::new());
    loop {
        let header = read_line(&mut from)?;
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else { continue };
        match (name.to_ascii_lowercase().as_str(), value.trim()) {
            ("content-length", value) => length = value.parse::<usize>().ok(),
            ("transfer-encoding", value) => chunked = value.eq_ignore_ascii_case("chunked"),
            ("content-type", value) => kind = value.to_string(),
            _ => {}
        }
    }
    let mut answer = format!("{status}\nContent-Type: {kind}\n\n").into_bytes();
    if chunked {
        loop {
            let size = read_line(&mut from)?;
            let size = size.split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size, 16).map_err(|_| odd("a wrong chunk"))?;
            if size > MAX_ANSWER - answer.len().min(MAX_ANSWER) {
                return Err(odd("it is too large"));
            }
            let start = answer.len();
            answer.resize(start + size, 0);
            from.read_exact(&mut answer[start..])?;
            let mut end = [0u8; 2];
            from.read_exact(&mut end)?;
            if size == 0 {
                return Ok(answer);
            }
        }
    }
    let limit = length.unwrap_or(MAX_ANSWER);
    if limit > MAX_ANSWER {
        return Err(odd("it is too large"));
    }
    let before = answer.len();
    from.take(limit as u64).read_to_end(&mut answer)?;
    match length {
        Some(length) if answer.len() - before < length => Err(odd("it was cut short")),
        _ => Ok(answer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(next: Next) -> String {
        match next {
            Next::Say(line) => line,
            other => panic!("{other:?}"),
        }
    }

    fn data(id: &str, offset: usize, bytes: &[u8]) -> String {
        format!("{id} data {offset} {:x} {}", crc32(bytes), base64(bytes))
    }

    #[test]
    fn a_request_goes_and_its_answer_comes_in_parts() {
        let mut tunnel = Tunnel::default();
        assert_eq!(said(tunnel.line("a1 begin 8")), "~web a1 got 0");
        assert_eq!(said(tunnel.line(&data("a1", 0, b"abcde"))), "~web a1 got 5");
        // Sent again, damaged, out of order or too long: it says where to go on.
        for line in
            [data("a1", 0, b"abcde"), "a1 data 5 0 ZmdoaQ==".into(), data("a1", 6, b"gh"), data("a1", 5, b"fghi")]
        {
            assert_eq!(said(tunnel.line(&line)), "~web a1 got 5", "{line}");
        }
        assert_eq!(said(tunnel.line("a1 go")), "~web a1 got 5", "not all there yet");
        tunnel.line(&data("a1", 5, b"fgh"));
        let Next::Run { say, id, request } = tunnel.line("a1 go") else { panic!() };
        assert_eq!((say.as_str(), id.as_str(), &request[..]), ("~web a1 busy", "a1", &b"abcdefgh"[..]));
        assert_eq!(said(tunnel.line("a1 go")), "~web a1 busy", "not run twice");

        let answer: Vec<u8> = (0..2 * PART + 10).map(|i| i as u8).collect();
        assert_eq!(tunnel.finish("zz", Vec::new()), None);
        assert_eq!(tunnel.finish("a1", answer.clone()), Some(format!("~web a1 done {}", answer.len())));
        assert_eq!(said(tunnel.line("a1 go")), format!("~web a1 done {}", answer.len()));
        assert_eq!(tunnel.line("a1 get 0 9"), Next::Send(vec![0, PART, 2 * PART]));
        assert_eq!(tunnel.line(&format!("a1 get {PART} 1")), Next::Send(vec![PART]));
        let mut back = Vec::new();
        for offset in [0, PART, 2 * PART] {
            let line = tunnel.part(offset).unwrap();
            assert!(line.len() < 1024, "fits the USB driver's buffer");
            let words: Vec<&str> = line.split(' ').collect();
            let part = unbase64(words[5]).unwrap();
            assert_eq!((words[2], words[3]), ("part", offset.to_string().as_str()));
            assert_eq!(u32::from_str_radix(words[4], 16), Ok(crc32(&part)));
            back.extend(part);
        }
        assert_eq!(back, answer);
        assert_eq!(tunnel.line("a1 end"), Next::Nothing);
        assert_eq!(tunnel.part(0), None);
    }

    #[test]
    fn a_new_request_replaces_one_given_up() {
        let mut tunnel = Tunnel::default();
        tunnel.line("a1 begin 0");
        assert!(matches!(tunnel.line("a1 go"), Next::Run { .. }));
        tunnel.line("b2 begin 0");
        assert_eq!(tunnel.finish("a1", vec![1]), None, "the late answer is dropped");
        assert_eq!(said(tunnel.line("a1 go")), "~web a1 bad unknown request");
        assert!(matches!(tunnel.line("b2 go"), Next::Run { .. }));
        for line in ["", "x", "b2 ", "b2 get", "b2 begin", "b2 begin 99999999", "b2 begin -1", "b2 fly"] {
            assert!(!matches!(tunnel.line(line), Next::Run { .. } | Next::Send(_)), "{line}");
        }
    }

    #[test]
    fn only_requests_for_the_devices_own_pages() {
        let text = |request: &str| {
            http_request(request.as_bytes(), ("X-Usb", "pass")).map(|http| String::from_utf8(http).unwrap())
        };
        assert_eq!(
            text("GET /status.json\nx-usb: other\nCookie: a\nx-code: setup\n\n").unwrap(),
            "GET /status.json HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nX-Usb: pass\r\nX-Code: setup\r\n\r\n"
        );
        assert!(text("POST /preview\n\n{}\n\n").unwrap().ends_with("Content-Length: 4\r\n\r\n{}\n\n"));
        for bad in ["", "GET /", "PUT /\n\n", "GET http://x/\n\n", "GET / HTTP/1.1\r\nX-Usb: a\n\n", "GET /\r\n\n"] {
            assert_eq!(text(bad).unwrap_err().0, 400, "{bad:?}");
        }
        for app in ["/apps", "/apps/board", "/apps?x"] {
            assert_eq!(text(&format!("GET {app}\n\n")).unwrap_err().0, 403, "{app}");
        }
        // A header cannot bring another with it.
        assert!(!text("GET /\nX-Code: a\rX-Usb: b\n\n").unwrap().contains("X-Code"));
    }

    #[test]
    fn answers_are_read_as_the_server_sends_them() {
        let read =
            |http: &str| read_answer(http.as_bytes()).map(|a| String::from_utf8(a).unwrap()).map_err(|e| e.to_string());
        let whole = Ok("200\nContent-Type: text/html\n\nhello world".to_string());
        let head = "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\n";
        assert_eq!(
            read(&format!("{head}Transfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\nmore")),
            whole
        );
        assert_eq!(read(&format!("{head}Content-Length: 11\r\n\r\nhello worldmore")), whole);
        assert_eq!(read(&format!("{head}\r\nhello world")), whole);
        for cut in ["Transfer-Encoding: chunked\r\n\r\n5\r\nhel", "Content-Length: 11\r\n\r\nhello", "Content-Le"] {
            assert!(read(&format!("{head}{cut}")).is_err(), "{cut}");
        }
        assert!(read(&format!("{head}Transfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n")).is_err());
        assert!(read(&format!("{head}Content-Length: 999999999\r\n\r\n")).is_err());
        assert!(read("nonsense\r\n\r\n").is_err());
    }
}
