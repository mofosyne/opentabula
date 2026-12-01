use opentabula_core::mdns::{
    announce, answer, query, read_peers, Device, Peer, HTTP_SERVICE, OPENTABULA_SERVICE, PORT,
};

fn device() -> Device {
    Device {
        hosts: vec!["opentabula-1a2b".into(), "opentabula".into()],
        ip: [192, 168, 1, 50],
        instance: "OpenTabula 1a2b".into(),
        port: 80,
        txt: vec!["version=1".into(), "place=Kitchen".into()],
    }
}

/// A query for one name and type; `class` may carry the unicast-response bit.
fn ask(id: u16, name: &str, kind: u16, class: u16) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&id.to_be_bytes());
    p.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.split('.') {
        p.push(label.len() as u8);
        p.extend_from_slice(label.as_bytes());
    }
    p.push(0);
    p.extend_from_slice(&kind.to_be_bytes());
    p.extend_from_slice(&class.to_be_bytes());
    p
}

fn counts(p: &[u8]) -> [u16; 4] {
    [4, 6, 8, 10].map(|i| u16::from_be_bytes([p[i], p[i + 1]]))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn answers_for_both_host_names_in_any_case() {
    for host in ["opentabula.local", "OpenTabula-1A2B.LOCAL"] {
        let reply = answer(&ask(0, host, 1, 1), PORT, &device()).expect("an answer");
        assert!(!reply.unicast);
        let p = &reply.packet;
        assert_eq!(&p[..4], &[0, 0, 0x84, 0x00], "id 0, response, authoritative");
        assert_eq!(counts(p), [0, 1, 0, 0]);
        // A record, cache flush, TTL 120, the address.
        assert!(contains(p, &[0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 192, 168, 1, 50]));
    }
}

#[test]
fn stays_quiet_about_other_names_and_types() {
    assert_eq!(answer(&ask(0, "printer.local", 1, 1), PORT, &device()), None);
    assert_eq!(answer(&ask(0, "opentabula.local", 28, 1), PORT, &device()), None, "no IPv6 address");
    assert_eq!(answer(&ask(0, "opentabula.local", 1, 3), PORT, &device()), None, "wrong class");
}

#[test]
fn any_type_gets_the_address() {
    assert!(answer(&ask(0, "opentabula.local", 255, 1), PORT, &device()).is_some());
}

#[test]
fn ignores_responses() {
    let mut p = ask(0, "opentabula.local", 1, 1);
    p[2] = 0x84;
    assert_eq!(answer(&p, PORT, &device()), None);
}

#[test]
fn unicast_bit_asks_for_a_direct_answer() {
    let reply = answer(&ask(0, "opentabula.local", 1, 0x8001), PORT, &device()).unwrap();
    assert!(reply.unicast);
}

#[test]
fn legacy_askers_get_their_id_question_and_short_ttls() {
    let reply = answer(&ask(0x1234, "opentabula.local", 1, 1), 40000, &device()).unwrap();
    assert!(reply.unicast);
    let p = &reply.packet;
    assert_eq!(&p[..2], &[0x12, 0x34]);
    assert_eq!(counts(p), [1, 1, 0, 0]);
    // No cache flush bit, TTL 10.
    assert!(contains(p, &[0, 1, 0, 1, 0, 0, 0, 10, 0, 4, 192, 168, 1, 50]));
}

#[test]
fn browsing_finds_the_service_with_everything_needed() {
    for service in [OPENTABULA_SERVICE, HTTP_SERVICE] {
        let reply = answer(&query(service), PORT, &device()).expect("an answer");
        assert_eq!(counts(&reply.packet), [0, 1, 0, 3], "PTR, then SRV, TXT and A");
        let peers = read_peers(&reply.packet, service);
        assert_eq!(
            peers,
            vec![Peer {
                instance: "OpenTabula 1a2b".into(),
                host: "opentabula-1a2b.local".into(),
                ip: Some([192, 168, 1, 50]),
                port: 80,
                txt: vec!["version=1".into(), "place=Kitchen".into()],
            }]
        );
        assert_eq!(peers[0].note("place"), Some("Kitchen"));
        assert_eq!(peers[0].note("missing"), None);
    }
}

#[test]
fn lists_its_service_types() {
    let reply = answer(&ask(0, "_services._dns-sd._udp.local", 12, 1), PORT, &device()).unwrap();
    assert_eq!(counts(&reply.packet), [0, 2, 0, 0], "both types, nothing more");
}

#[test]
fn asking_for_the_instance_gets_its_host_too() {
    let reply = answer(&ask(0, "OpenTabula 1a2b._opentabula._tcp.local", 33, 1), PORT, &device()).unwrap();
    assert_eq!(counts(&reply.packet), [0, 1, 0, 1], "SRV, then the A record");
}

#[test]
fn the_announcement_describes_the_device() {
    let p = announce(&device());
    assert_eq!(counts(&p), [0, 10, 0, 0]);
    assert_eq!(read_peers(&p, OPENTABULA_SERVICE).len(), 1);
    assert_eq!(read_peers(&p, "_ipp._tcp.local"), vec![]);
}

#[test]
fn the_query_is_a_plain_ptr_question() {
    let mut expected = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    expected.extend_from_slice(b"\x0b_opentabula\x04_tcp\x05local\x00\x00\x0c\x00\x01");
    assert_eq!(query(OPENTABULA_SERVICE), expected);
}

/// A response written the way other responders write them: compressed names,
/// records in the additional section, an unrelated record in between.
fn compressed_response() -> Vec<u8> {
    let mut p = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
    // 12: PTR _opentabula._tcp.local -> Hall._opentabula._tcp.local
    p.extend_from_slice(b"\x0b_opentabula\x04_tcp\x05local\x00");
    p.extend_from_slice(&[0, 12, 0, 1, 0, 0, 0x11, 0x94, 0, 7]);
    // The instance name starts at 46.
    p.extend_from_slice(b"\x04Hall\xc0\x0c");
    // SRV, the instance by pointer, target "hall.local" with "local" by pointer
    p.extend_from_slice(&[0xc0, 46, 0, 33, 0x80, 1, 0, 0, 0, 120, 0, 13, 0, 0, 0, 0, 0x1f, 0x90]);
    // "local" starts at 29.
    p.extend_from_slice(b"\x04hall\xc0\x1d");
    let host = p.len() - 7;
    // An AAAA record, which is skipped.
    p.extend_from_slice(&[0xc0, host as u8, 0, 28, 0x80, 1, 0, 0, 0, 120, 0, 16]);
    p.extend_from_slice(&[0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    // A hall.local
    p.extend_from_slice(&[0xc0, host as u8, 0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 10, 0, 0, 7]);
    p
}

#[test]
fn reads_compressed_names_from_other_responders() {
    let p = compressed_response();
    assert_eq!(
        read_peers(&p, OPENTABULA_SERVICE),
        vec![Peer {
            instance: "Hall".into(),
            host: "hall.local".into(),
            ip: Some([10, 0, 0, 7]),
            port: 8080,
            txt: vec![],
        }]
    );
}

#[test]
fn goodbyes_are_not_peers() {
    let mut p = compressed_response();
    let ptr_ttl = 12 + 24 + 4;
    p[ptr_ttl..ptr_ttl + 4].copy_from_slice(&[0, 0, 0, 0]);
    let srv_ttl = 53 + 6;
    p[srv_ttl..srv_ttl + 4].copy_from_slice(&[0, 0, 0, 0]);
    assert_eq!(read_peers(&p, OPENTABULA_SERVICE), vec![]);
}

#[test]
fn pointer_loops_and_damage_do_not_hang_or_panic() {
    // A name that points at itself.
    let mut p = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xc0, 12, 0, 1, 0, 1];
    assert_eq!(answer(&p, PORT, &device()), None);
    p[2] = 0x84;
    assert_eq!(read_peers(&p, OPENTABULA_SERVICE), vec![]);

    // Every truncation and many single-byte changes of real packets.
    let packets = [compressed_response(), announce(&device()), query(OPENTABULA_SERVICE)];
    let mut seed = 0x2545_f491_u32;
    for packet in &packets {
        for len in 0..packet.len() {
            let _ = read_peers(&packet[..len], OPENTABULA_SERVICE);
            let _ = answer(&packet[..len], PORT, &device());
        }
        for _ in 0..5000 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let mut damaged = packet.clone();
            let at = seed as usize % damaged.len();
            damaged[at] = (seed >> 8) as u8;
            let _ = read_peers(&damaged, OPENTABULA_SERVICE);
            let _ = answer(&damaged, PORT, &device());
        }
    }
}

#[test]
fn long_labels_are_cut_to_fit() {
    let mut d = device();
    d.instance = "é".repeat(40); // 80 bytes
    let p = announce(&d);
    let peers = read_peers(&p, OPENTABULA_SERVICE);
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].instance, "é".repeat(31), "63 bytes at most, on a character boundary");
}

#[test]
fn probing_finds_who_answers_to_a_name() {
    use opentabula_core::mdns::{probe, read_addresses};
    let question = probe("OpenTabula.local");
    let reply = answer(&question, PORT, &device()).expect("the device answers a probe for its name");
    assert!(reply.unicast, "a probe asks for a direct answer");
    assert_eq!(read_addresses(&reply.packet, "opentabula.local"), vec![[192, 168, 1, 50]]);
    assert!(read_addresses(&reply.packet, "kitchen.local").is_empty());
    assert_eq!(answer(&probe("kitchen.local"), PORT, &device()), None);
    assert!(read_addresses(&question, "opentabula.local").is_empty(), "a query is not an answer");
}

#[test]
fn captive_dns_points_every_name_at_the_device() {
    use opentabula_core::mdns::answer_all;
    let ip = [192, 168, 71, 1];
    let mut q = ask(0x4242, "connectivitycheck.gstatic.com", 1, 1);
    q[2] = 0x01; // recursion desired, as phones ask
    let reply = answer_all(&q, ip).expect("an answer");
    assert_eq!(&reply[..4], &[0x42, 0x42, 0x85, 0x80], "same id, response, authoritative, no error");
    assert_eq!(counts(&reply), [1, 1, 0, 0]);
    assert!(contains(&reply, &[0, 1, 0, 1, 0, 0, 0, 10, 0, 4, 192, 168, 71, 1]));

    let aaaa = answer_all(&ask(1, "example.org", 28, 1), ip).unwrap();
    assert_eq!(counts(&aaaa), [1, 0, 0, 0], "no IPv6 address, no error");

    let mut response = q.clone();
    response[2] |= 0x80;
    assert_eq!(answer_all(&response, ip), None);
    assert_eq!(answer_all(&q[..10], ip), None);
}
