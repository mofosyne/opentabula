//! Multicast DNS (RFC 6762) and DNS service discovery (RFC 6763), just enough
//! to answer for the device's names, advertise its web page and find other
//! OpenTabula devices. Packets only: the firmware owns the socket.
//!
//! Left out: probing for name conflicts, goodbye packets and known-answer
//! suppression. Names are written without compression, which is allowed.

pub const PORT: u16 = 5353;
pub const GROUP: [u8; 4] = [224, 0, 0, 251];
/// How OpenTabula devices find each other.
pub const OPENTABULA_SERVICE: &str = "_opentabula._tcp.local";
/// "A web page", for generic service browsers.
pub const HTTP_SERVICE: &str = "_http._tcp.local";
const SERVICE_LIST: &str = "_services._dns-sd._udp.local";

const TYPE_A: u16 = 1;
const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;
const TYPE_SRV: u16 = 33;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
/// In a record's class: this record replaces earlier ones of its name and type.
const CACHE_FLUSH: u16 = 0x8000;
/// In a question's class: the asker wants the answer sent to it alone.
const UNICAST_RESPONSE: u16 = 0x8000;
const FLAG_RESPONSE: u16 = 0x8000;
const FLAG_AUTHORITATIVE: u16 = 0x0400;
/// RFC 6762 section 10: records naming a host, and the rest.
const HOST_TTL: u32 = 120;
const OTHER_TTL: u32 = 4500;
/// For askers that are not mDNS responders (section 6.7).
const LEGACY_TTL: u32 = 10;
/// Bounds work on a hostile packet.
const MAX_JUMPS: usize = 32;
const MAX_RECORDS: usize = 64;

/// A domain name as its labels, without the empty root label.
type Name = Vec<String>;

fn name(dotted: &str) -> Name {
    dotted.split('.').filter(|label| !label.is_empty()).map(String::from).collect()
}

fn joined(labels: &[String]) -> String {
    labels.join(".")
}

fn same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.eq_ignore_ascii_case(y))
}

/// What a device says about itself.
#[derive(Clone, Debug, Default)]
pub struct Device {
    /// Host names without ".local". The first is the device's own, and the one
    /// its services point to.
    pub hosts: Vec<String>,
    pub ip: [u8; 4],
    /// The service instance's name, for example "OpenTabula 1a2b".
    pub instance: String,
    pub port: u16,
    /// "key=value" notes.
    pub txt: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Data {
    A([u8; 4]),
    Ptr(Name),
    Srv { port: u16, target: Name },
    Txt(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
struct Record {
    name: Name,
    flush: bool,
    ttl: u32,
    data: Data,
}

impl Record {
    fn kind(&self) -> u16 {
        match self.data {
            Data::A(_) => TYPE_A,
            Data::Ptr(_) => TYPE_PTR,
            Data::Srv { .. } => TYPE_SRV,
            Data::Txt(_) => TYPE_TXT,
        }
    }
}

fn records(device: &Device) -> Vec<Record> {
    let mut out = Vec::new();
    let host = |h: &str| name(&format!("{h}.local"));
    for h in &device.hosts {
        out.push(Record { name: host(h), flush: true, ttl: HOST_TTL, data: Data::A(device.ip) });
    }
    let Some(own) = device.hosts.first() else { return out };
    for service in [OPENTABULA_SERVICE, HTTP_SERVICE] {
        let service = name(service);
        let mut instance = vec![device.instance.clone()];
        instance.extend(service.iter().cloned());
        out.push(Record { name: service.clone(), flush: false, ttl: OTHER_TTL, data: Data::Ptr(instance.clone()) });
        out.push(Record {
            name: instance.clone(),
            flush: true,
            ttl: HOST_TTL,
            data: Data::Srv { port: device.port, target: host(own) },
        });
        out.push(Record { name: instance, flush: true, ttl: OTHER_TTL, data: Data::Txt(device.txt.clone()) });
        out.push(Record { name: name(SERVICE_LIST), flush: false, ttl: OTHER_TTL, data: Data::Ptr(service) });
    }
    out
}

// ---------------------------------------------------------------- writing

struct Writer(Vec<u8>);

impl Writer {
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }

    fn name(&mut self, labels: &[String]) {
        for label in labels {
            let mut end = label.len().min(63);
            while !label.is_char_boundary(end) {
                end -= 1;
            }
            self.0.push(end as u8);
            self.0.extend_from_slice(&label.as_bytes()[..end]);
        }
        self.0.push(0);
    }

    fn header(&mut self, id: u16, flags: u16, counts: [usize; 4]) {
        self.u16(id);
        self.u16(flags);
        for count in counts {
            self.u16(count as u16);
        }
    }

    fn record(&mut self, record: &Record, legacy: bool) {
        self.name(&record.name);
        self.u16(record.kind());
        self.u16(CLASS_IN | if record.flush && !legacy { CACHE_FLUSH } else { 0 });
        self.u32(if legacy { record.ttl.min(LEGACY_TTL) } else { record.ttl });
        let length_at = self.0.len();
        self.u16(0);
        match &record.data {
            Data::A(ip) => self.0.extend_from_slice(ip),
            Data::Ptr(target) => self.name(target),
            Data::Srv { port, target } => {
                self.u16(0); // priority
                self.u16(0); // weight
                self.u16(*port);
                self.name(target);
            }
            Data::Txt(strings) => {
                for s in strings {
                    let s = &s.as_bytes()[..s.len().min(255)];
                    self.0.push(s.len() as u8);
                    self.0.extend_from_slice(s);
                }
                if strings.is_empty() {
                    self.0.push(0); // an empty TXT record holds one empty string
                }
            }
        }
        let length = (self.0.len() - length_at - 2) as u16;
        self.0[length_at..length_at + 2].copy_from_slice(&length.to_be_bytes());
    }
}

// ---------------------------------------------------------------- reading

struct Reader<'a> {
    packet: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let slice = self.packet.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        self.bytes(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.bytes(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        self.bytes(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A name, following compression pointers anywhere in the packet.
    fn name(&mut self) -> Option<Name> {
        let mut labels = Vec::new();
        let mut at = self.at;
        let mut resume = None;
        let mut jumps = 0;
        let mut length = 0;
        loop {
            let len = *self.packet.get(at)? as usize;
            match len {
                0 => {
                    at += 1;
                    break;
                }
                1..=63 => {
                    let label = self.packet.get(at + 1..at + 1 + len)?;
                    length += len + 1;
                    if length > 255 {
                        return None;
                    }
                    labels.push(String::from_utf8_lossy(label).into_owned());
                    at += 1 + len;
                }
                0xC0..=0xFF => {
                    let low = *self.packet.get(at + 1)? as usize;
                    jumps += 1;
                    if jumps > MAX_JUMPS {
                        return None;
                    }
                    resume.get_or_insert(at + 2);
                    at = (len & 0x3F) << 8 | low;
                }
                _ => return None, // reserved label types
            }
        }
        self.at = resume.unwrap_or(at);
        Some(labels)
    }
}

struct Header {
    id: u16,
    flags: u16,
    counts: [usize; 4],
}

fn header(reader: &mut Reader) -> Option<Header> {
    let id = reader.u16()?;
    let flags = reader.u16()?;
    let mut counts = [0; 4];
    for count in &mut counts {
        *count = reader.u16()? as usize;
    }
    Some(Header { id, flags, counts })
}

struct Question {
    name: Name,
    kind: u16,
    class: u16,
}

fn question(reader: &mut Reader) -> Option<Question> {
    Some(Question { name: reader.name()?, kind: reader.u16()?, class: reader.u16()? })
}

/// A record as read, or `None` for its data when the type is not one used here.
fn record(reader: &mut Reader) -> Option<Option<Record>> {
    let name = reader.name()?;
    let kind = reader.u16()?;
    let class = reader.u16()?;
    let ttl = reader.u32()?;
    let length = reader.u16()? as usize;
    let end = reader.at.checked_add(length)?;
    if end > reader.packet.len() {
        return None;
    }
    let data = match kind {
        _ if class & !CACHE_FLUSH != CLASS_IN => None,
        TYPE_A if length == 4 => {
            let b = reader.bytes(4)?;
            Some(Data::A([b[0], b[1], b[2], b[3]]))
        }
        TYPE_PTR => Some(Data::Ptr(reader.name()?)),
        TYPE_SRV => {
            reader.u16()?; // priority
            reader.u16()?; // weight
            let port = reader.u16()?;
            Some(Data::Srv { port, target: reader.name()? })
        }
        TYPE_TXT => {
            let mut strings = Vec::new();
            while reader.at < end {
                let len = reader.u8()? as usize;
                let s = reader.bytes(len)?;
                if !s.is_empty() {
                    strings.push(String::from_utf8_lossy(s).into_owned());
                }
            }
            Some(Data::Txt(strings))
        }
        _ => None,
    };
    if reader.at > end {
        return None;
    }
    reader.at = end;
    Some(data.map(|data| Record { name, flush: class & CACHE_FLUSH != 0, ttl, data }))
}

// ---------------------------------------------------------------- answering

/// A packet to send.
#[derive(Debug, PartialEq)]
pub struct Reply {
    pub packet: Vec<u8>,
    /// To the asker alone; otherwise to the group.
    pub unicast: bool,
}

/// The answer to a query from `source_port`, if it asks about this device.
pub fn answer(query: &[u8], source_port: u16, device: &Device) -> Option<Reply> {
    let mut reader = Reader { packet: query, at: 0 };
    let head = header(&mut reader)?;
    // Only standard queries; responses are for `read_peers`.
    if head.flags & FLAG_RESPONSE != 0 || (head.flags >> 11) & 0xF != 0 {
        return None;
    }
    let all = records(device);
    let mut questions = Vec::new();
    let mut answers: Vec<usize> = Vec::new();
    let mut all_unicast = true;
    for _ in 0..head.counts[0].min(MAX_RECORDS) {
        let q = question(&mut reader)?;
        let class = q.class & !UNICAST_RESPONSE;
        if class != CLASS_IN && class != TYPE_ANY {
            continue;
        }
        let mut matched = false;
        for (i, r) in all.iter().enumerate() {
            if same(&r.name, &q.name) && (q.kind == TYPE_ANY || q.kind == r.kind()) {
                matched = true;
                if !answers.contains(&i) {
                    answers.push(i);
                }
            }
        }
        if matched {
            all_unicast &= q.class & UNICAST_RESPONSE != 0;
            questions.push(q);
        }
    }
    if answers.is_empty() {
        return None;
    }
    // What the asker will need next: a service's instance, then its host.
    let mut additional: Vec<usize> = Vec::new();
    let mut wanted: Vec<Name> = Vec::new();
    for &i in &answers {
        match &all[i].data {
            Data::Ptr(target) if !same(&all[i].name, &name(SERVICE_LIST)) => wanted.push(target.clone()),
            Data::Srv { target, .. } => wanted.push(target.clone()),
            _ => {}
        }
    }
    let mut n = 0;
    while n < wanted.len() {
        for (i, r) in all.iter().enumerate() {
            if same(&r.name, &wanted[n]) && !answers.contains(&i) && !additional.contains(&i) {
                additional.push(i);
                if let Data::Srv { target, .. } = &r.data {
                    wanted.push(target.clone());
                }
            }
        }
        n += 1;
    }

    let legacy = source_port != PORT;
    let mut w = Writer(Vec::new());
    let echoed = if legacy { questions.len() } else { 0 };
    w.header(
        if legacy { head.id } else { 0 },
        FLAG_RESPONSE | FLAG_AUTHORITATIVE,
        [echoed, answers.len(), 0, additional.len()],
    );
    if legacy {
        for q in &questions {
            w.name(&q.name);
            w.u16(q.kind);
            w.u16(q.class & !UNICAST_RESPONSE);
        }
    }
    for &i in answers.iter().chain(&additional) {
        w.record(&all[i], legacy);
    }
    Some(Reply { packet: w.0, unicast: legacy || all_unicast })
}

/// Everything about the device, sent unasked when it joins a network.
pub fn announce(device: &Device) -> Vec<u8> {
    let all = records(device);
    let mut w = Writer(Vec::new());
    w.header(0, FLAG_RESPONSE | FLAG_AUTHORITATIVE, [0, all.len(), 0, 0]);
    for r in &all {
        w.record(r, false);
    }
    w.0
}

/// Asks who offers `service`, for example `OPENTABULA_SERVICE`.
pub fn query(service: &str) -> Vec<u8> {
    let mut w = Writer(Vec::new());
    w.header(0, 0, [1, 0, 0, 0]);
    w.name(&name(service));
    w.u16(TYPE_PTR);
    w.u16(CLASS_IN);
    w.0
}

// ---------------------------------------------------------------- finding

/// Another device offering a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    /// The instance name, for example "OpenTabula 1a2b".
    pub instance: String,
    /// "opentabula-1a2b.local"
    pub host: String,
    /// When the packet gave it.
    pub ip: Option<[u8; 4]>,
    pub port: u16,
    pub txt: Vec<String>,
}

impl Peer {
    /// The value of a "key=value" note.
    pub fn note(&self, key: &str) -> Option<&str> {
        self.txt.iter().find_map(|t| t.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v))
    }
}

/// The instances of `service` that a response describes, with their host,
/// port, notes and address. Instances saying goodbye (TTL 0) are left out.
pub fn read_peers(packet: &[u8], service: &str) -> Vec<Peer> {
    read_records(packet).map(|records| peers_in(&records, &name(service))).unwrap_or_default()
}

fn read_records(packet: &[u8]) -> Option<Vec<Record>> {
    let mut reader = Reader { packet, at: 0 };
    let head = header(&mut reader)?;
    if head.flags & FLAG_RESPONSE == 0 {
        return None;
    }
    for _ in 0..head.counts[0].min(MAX_RECORDS) {
        question(&mut reader)?;
    }
    let total = head.counts[1] + head.counts[2] + head.counts[3];
    let mut out = Vec::new();
    for _ in 0..total.min(MAX_RECORDS) {
        match record(&mut reader) {
            Some(Some(r)) => out.push(r),
            Some(None) => {}
            None => break, // keep what was read before the damage
        }
    }
    Some(out)
}

fn peers_in(records: &[Record], service: &Name) -> Vec<Peer> {
    let mut instances: Vec<Name> = Vec::new();
    for r in records {
        let candidate = match &r.data {
            Data::Ptr(target) if same(&r.name, service) && r.ttl > 0 => Some(target.clone()),
            Data::Srv { .. } if r.name.len() > service.len() && same(&r.name[1..], service) && r.ttl > 0 => {
                Some(r.name.clone())
            }
            _ => None,
        };
        if let Some(instance) = candidate {
            if instance.len() == service.len() + 1 && !instances.iter().any(|i| same(i, &instance)) {
                instances.push(instance);
            }
        }
    }
    let mut peers = Vec::new();
    for instance in instances {
        let Some((port, target)) = records.iter().find_map(|r| match &r.data {
            Data::Srv { port, target } if same(&r.name, &instance) && r.ttl > 0 => Some((*port, target.clone())),
            _ => None,
        }) else {
            continue;
        };
        let txt = records
            .iter()
            .find_map(|r| match &r.data {
                Data::Txt(strings) if same(&r.name, &instance) => Some(strings.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let ip = records.iter().find_map(|r| match r.data {
            Data::A(ip) if same(&r.name, &target) && r.ttl > 0 => Some(ip),
            _ => None,
        });
        peers.push(Peer { instance: instance[0].clone(), host: joined(&target), ip, port, txt });
    }
    peers
}

// ---------------------------------------------------------------- name checks

/// Asks whether anything already answers to `host` ("kitchen.local"), asking
/// for a direct reply (RFC 6762 section 8.1, simplified: no authority section).
pub fn probe(host: &str) -> Vec<u8> {
    let mut w = Writer(Vec::new());
    w.header(0, 0, [1, 0, 0, 0]);
    w.name(&name(host));
    w.u16(TYPE_ANY);
    w.u16(CLASS_IN | UNICAST_RESPONSE);
    w.0
}

/// The IPv4 addresses a response gives for `host`.
pub fn read_addresses(packet: &[u8], host: &str) -> Vec<[u8; 4]> {
    let host = name(host);
    read_records(packet)
        .unwrap_or_default()
        .iter()
        .filter_map(|r| match r.data {
            Data::A(ip) if same(&r.name, &host) && r.ttl > 0 => Some(ip),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- captive DNS

/// The reply to an ordinary DNS query (port 53) on the device's own access
/// point: every name is the device, so a phone's connectivity check reaches it
/// and the phone opens the page. `A` and `ANY` questions get `ip`; others get
/// an empty answer. `None` for anything that is not one standard query.
pub fn answer_all(query: &[u8], ip: [u8; 4]) -> Option<Vec<u8>> {
    let mut reader = Reader { packet: query, at: 0 };
    let head = header(&mut reader)?;
    if head.flags & FLAG_RESPONSE != 0 || (head.flags >> 11) & 0xF != 0 || head.counts[0] != 1 {
        return None;
    }
    let q = question(&mut reader)?;
    let wants_address = (q.kind == TYPE_A || q.kind == TYPE_ANY) && q.class & !UNICAST_RESPONSE == CLASS_IN;
    let mut w = Writer(Vec::new());
    // Response, recursion desired copied, recursion available, no error.
    let flags = FLAG_RESPONSE | FLAG_AUTHORITATIVE | (head.flags & 0x0100) | 0x0080;
    w.header(head.id, flags, [1, usize::from(wants_address), 0, 0]);
    w.name(&q.name);
    w.u16(q.kind);
    w.u16(q.class);
    if wants_address {
        w.record(&Record { name: q.name, flush: false, ttl: LEGACY_TTL, data: Data::A(ip) }, true);
    }
    Some(w.0)
}
