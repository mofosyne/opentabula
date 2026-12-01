//! The mDNS responder and browser: answers for the device's names, advertises
//! its web page, and keeps the list of other OpenTabula devices that the web
//! page shows. The packets are built and read in `opentabula_core::mdns`.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::info;
use opentabula_core::mdns::{announce, answer, query, read_peers, Device, GROUP, OPENTABULA_SERVICE, PORT};

use crate::Shared;

const BROWSE_EVERY: Duration = Duration::from_secs(60);
/// A device not heard from for this long drops off the list.
pub const FORGET_AFTER: Duration = Duration::from_secs(3 * 60);

/// Names without ".local": the device's own first, then the shared one.
pub struct Names {
    pub hosts: Vec<String>,
    pub instance: String,
}

pub fn start(shared: Arc<Mutex<Shared>>, names: Names) -> io::Result<()> {
    std::thread::Builder::new().name("mdns".into()).stack_size(12 * 1024).spawn(move || run(&shared, &names))?;
    Ok(())
}

fn open(ip: Ipv4Addr) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT))?;
    socket.join_multicast_v4(&GROUP.into(), &ip)?;
    // RFC 6762 section 11: packets carry IP TTL 255.
    let _ = socket.set_multicast_ttl_v4(255);
    let _ = socket.set_multicast_loop_v4(false);
    socket.set_read_timeout(Some(Duration::from_secs(1)))?;
    Ok(socket)
}

fn group() -> SocketAddr {
    SocketAddrV4::new(GROUP.into(), PORT).into()
}

fn run(shared: &Mutex<Shared>, names: &Names) {
    let mut socket: Option<(UdpSocket, Ipv4Addr)> = None;
    let mut next_browse = Instant::now();
    let mut announce_again: Option<Instant> = None;
    let mut buffer = [0u8; 1500];
    loop {
        let (ip, place) = {
            let s = shared.lock().unwrap();
            (s.ip.parse::<Ipv4Addr>().ok(), s.place.clone())
        };
        let Some(ip) = ip else {
            socket = None;
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let device = Device {
            hosts: names.hosts.clone(),
            ip: ip.octets(),
            instance: names.instance.clone(),
            port: 80,
            txt: vec![format!("version={}", env!("CARGO_PKG_VERSION")), format!("place={place}")],
        };
        if socket.as_ref().is_none_or(|(_, bound)| *bound != ip) {
            // A new address, or a new network: start over there.
            socket = None;
            match open(ip) {
                Ok(s) => {
                    info!("mdns: answering for {}.local on {ip}", names.hosts.join(".local, "));
                    let _ = s.send_to(&announce(&device), group());
                    // Section 8.3: announce twice, a second apart.
                    announce_again = Some(Instant::now() + Duration::from_secs(1));
                    next_browse = Instant::now();
                    socket = Some((s, ip));
                }
                Err(e) => {
                    info!("mdns: cannot listen: {e}");
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            }
        }
        let Some((s, _)) = &socket else { continue };
        if announce_again.is_some_and(|at| Instant::now() >= at) {
            announce_again = None;
            let _ = s.send_to(&announce(&device), group());
        }
        if Instant::now() >= next_browse {
            next_browse = Instant::now() + BROWSE_EVERY;
            let _ = s.send_to(&query(OPENTABULA_SERVICE), group());
            shared.lock().unwrap().peers.retain(|(_, seen)| seen.elapsed() < FORGET_AFTER);
        }
        let (n, from) = match s.recv_from(&mut buffer) {
            Ok(got) => got,
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => continue,
            Err(e) => {
                info!("mdns: {e}");
                socket = None;
                continue;
            }
        };
        let packet = &buffer[..n];
        if let Some(reply) = answer(packet, from.port(), &device) {
            let to = if reply.unicast { from } else { group() };
            let _ = s.send_to(&reply.packet, to);
            continue;
        }
        let peers = read_peers(packet, OPENTABULA_SERVICE);
        if peers.is_empty() {
            continue;
        }
        let from_ip = match from {
            SocketAddr::V4(v4) => Some(v4.ip().octets()),
            SocketAddr::V6(_) => None,
        };
        let mut s = shared.lock().unwrap();
        for mut peer in peers {
            peer.ip = peer.ip.or(from_ip);
            if peer.instance == names.instance || peer.ip == Some(ip.octets()) {
                continue; // this device
            }
            s.peers.retain(|(known, _)| known.instance != peer.instance);
            s.peers.push((peer, Instant::now()));
        }
        // Bounded, whatever the network sends.
        if s.peers.len() > 32 {
            s.peers.sort_by_key(|(_, seen)| std::cmp::Reverse(*seen));
            s.peers.truncate(32);
        }
    }
}
