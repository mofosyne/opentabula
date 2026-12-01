//! While the device's own access point is up, a DNS server that answers every
//! name with the device's address. Phones check for internet by fetching a
//! known page; it then reaches the device, which redirects it to its own page
//! (see web.rs), and the phone offers to open it ("Sign in to network").
//! Without this, many phones send requests over mobile data instead, and the
//! page does not load.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use log::info;
use opentabula_core::mdns::answer_all;

use crate::Shared;

pub fn start(shared: Arc<Mutex<Shared>>) -> std::io::Result<()> {
    std::thread::Builder::new().name("captive".into()).stack_size(8 * 1024).spawn(move || run(&shared))?;
    Ok(())
}

fn run(shared: &Mutex<Shared>) {
    let mut socket: Option<UdpSocket> = None;
    let mut buffer = [0u8; 512];
    loop {
        let ip = {
            let s = shared.lock().unwrap();
            s.access_point.then(|| s.ip.parse::<Ipv4Addr>().ok()).flatten()
        };
        let Some(ip) = ip else {
            if socket.take().is_some() {
                info!("captive: DNS stopped");
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        if socket.is_none() {
            match UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 53)) {
                Ok(s) => {
                    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
                    info!("captive: answering DNS with {ip}");
                    socket = Some(s);
                }
                Err(e) => {
                    info!("captive: cannot listen: {e}");
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            }
        }
        let Some(s) = &socket else { continue };
        if let Ok((n, from)) = s.recv_from(&mut buffer) {
            if let Some(reply) = answer_all(&buffer[..n], ip.octets()) {
                let _ = s.send_to(&reply, from);
            }
        }
    }
}
