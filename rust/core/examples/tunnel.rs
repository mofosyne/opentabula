//! The USB tunnel's device end on a PC: console lines on standard input, answers on standard
//! output, requests passed to a web server. For `tools/test-tunnel.js`, and to try the helper
//! without a board. `cargo run --example tunnel 127.0.0.1:8080`
use std::io::{BufRead, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use opentabula_core::tunnel::{exchange, refusal, Next, Tunnel};

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(format!("{line}\r\n").as_bytes()).and_then(|()| out.flush());
}

fn main() {
    let server = std::env::args().nth(1).expect("the web server's address");
    let tunnel = Arc::new(Mutex::new(Tunnel::default()));
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some(rest) = line.strip_prefix("web ") else {
            say(&format!("console: {line}"));
            continue;
        };
        let next = tunnel.lock().unwrap().line(rest);
        match next {
            Next::Nothing => {}
            Next::Say(line) => say(&line),
            Next::Send(offsets) => {
                for offset in offsets {
                    say(&tunnel.lock().unwrap().part(offset).unwrap_or_default());
                }
            }
            Next::Run { say: line, id, request } => {
                say(&line);
                let (tunnel, server) = (tunnel.clone(), server.clone());
                std::thread::spawn(move || {
                    let answer = match TcpStream::connect(&server) {
                        Ok(stream) => exchange(stream, &request, ("X-Usb", "example")),
                        Err(e) => refusal(502, &e.to_string()),
                    };
                    let done = tunnel.lock().unwrap().finish(&id, answer);
                    if let Some(line) = done {
                        say(&line);
                    }
                });
            }
        }
    }
}
