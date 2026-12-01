//! The mDNS responder and browser: answers for the device's names, advertises
//! its web page, and keeps the list of other OpenTabula devices that the web
//! page shows. The packets are built and read in `opentabula_core::mdns`.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::info;
use opentabula_core::mdns::{
    announce, answer, probe, query, read_addresses, read_peers, Device, GROUP, OPENTABULA_SERVICE, PORT,
};

use crate::Shared;

const BROWSE_EVERY: Duration = Duration::from_secs(60);
/// A device not heard from for this long drops off the list.
pub const FORGET_AFTER: Duration = Duration::from_secs(3 * 60);

/// Names without ".local". The chosen name, if any, comes from `Shared`.
pub struct Names {
    /// `opentabula-XXXX`, always answered.
    pub own: String,
    /// `opentabula`, answered by every device.
    pub shared: String,
    pub instance: String,
}

/// RFC 6762 section 8.1: three probes, 250 ms apart.
const PROBES: usize = 3;
const PROBE_GAP: Duration = Duration::from_millis(250);

/// Whether anything else answers to `host.local`: probes and listens, ignoring
/// this device's own address. Other packets meanwhile are dropped; they are
/// asked again.
fn name_in_use(socket: &UdpSocket, host: &str, own: Ipv4Addr) -> bool {
    let name = format!("{host}.local");
    let mut buffer = [0u8; 1500];
    let _ = socket.set_read_timeout(Some(Duration::from_millis(50)));
    let mut in_use = false;
    'probing: for _ in 0..PROBES {
        let _ = socket.send_to(&probe(&name), group());
        let until = Instant::now() + PROBE_GAP;
        while Instant::now() < until {
            if let Ok((n, _)) = socket.recv_from(&mut buffer) {
                if read_addresses(&buffer[..n], &name).iter().any(|ip| *ip != own.octets()) {
                    in_use = true;
                    break 'probing;
                }
            }
        }
    }
    let _ = socket.set_read_timeout(Some(Duration::from_secs(1)));
    in_use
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
    // The chosen name once checked, and one found in use elsewhere.
    let mut accepted: Option<String> = None;
    let mut refused: Option<String> = None;
    loop {
        let (ip, place, chosen) = {
            let s = shared.lock().unwrap();
            (s.ip.parse::<Ipv4Addr>().ok(), s.place.clone(), s.chosen_name.clone())
        };
        let Some(ip) = ip else {
            socket = None;
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        if chosen.is_none() && (accepted.is_some() || refused.is_some()) {
            accepted = None;
            refused = None;
            shared.lock().unwrap().name_state = "not set".into();
        }
        let mut hosts = vec![names.own.clone()];
        hosts.extend(accepted.iter().cloned());
        hosts.push(names.shared.clone());
        let device = Device {
            hosts,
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
                    info!("mdns: answering for {}.local on {ip}", device.hosts.join(".local, "));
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
        if let Some(name) = chosen.filter(|c| Some(c) != accepted.as_ref() && Some(c) != refused.as_ref()) {
            shared.lock().unwrap().name_state = "checking".into();
            if name_in_use(s, &name, ip) {
                info!("mdns: {name}.local is in use on the network; not answering for it");
                shared.lock().unwrap().name_state = "in use by another device".into();
                refused = Some(name);
                accepted = None;
            } else {
                info!("mdns: answering for {name}.local too");
                shared.lock().unwrap().name_state = "ok".into();
                accepted = Some(name);
                refused = None;
                announce_again = Some(Instant::now()); // with the new name
            }
            continue;
        }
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
