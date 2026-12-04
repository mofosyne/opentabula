//! Which addresses a source may be given, and the name each is approved under.
//!
//! On the internet: `https://` on a public host name, with no port. On the local
//! network ([`is_local`]): `http://` or `https://`, with any port. Plain `http://`
//! is not encrypted; the device says so when it asks the owner to allow it.
//!
//! The name approved (the *origin*) is the bare host for `https://` on the usual
//! port, and else carries the scheme and port (`http://192.168.1.5:8123`), so
//! allowing one never allows another.

/// A host name's characters: letters, digits, dots and hyphens in lower case.
fn name(host: &str) -> bool {
    !host.is_empty()
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && host.split('.').all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-'))
}

/// A dotted IPv4 address written plainly: four decimal numbers without leading
/// zeros (which some resolvers read as octal).
fn ipv4(host: &str) -> Option<[u8; 4]> {
    let mut out = [0; 4];
    let mut parts = host.split('.');
    for slot in &mut out {
        let part = parts.next()?;
        let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !plain || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Something a resolver could take for a number: its last label is digits or hex.
fn numeric(host: &str) -> bool {
    let last = host.rsplit('.').next().unwrap_or("");
    last.bytes().all(|b| b.is_ascii_digit()) || last.starts_with("0x")
}

/// On the local network: a private IPv4 address (10/8, 172.16/12, 192.168/16), or
/// a name under `.local`, `.lan`, `.internal` or `.home.arpa`. Not this device
/// (127/8) and not link-local addresses.
pub fn is_local(host: &str) -> bool {
    if let Some([a, b, ..]) = ipv4(host) {
        return a == 10 || (a == 172 && (16..32).contains(&b)) || (a == 192 && b == 168);
    }
    name(host) && !numeric(host) && [".local", ".lan", ".internal", ".home.arpa"].iter().any(|s| host.ends_with(s))
}

/// A host on the internet: a name with a dot that is neither a number nor local.
pub fn is_public(host: &str) -> bool {
    let reserved = host == "localhost" || host.ends_with(".localhost");
    name(host) && host.contains('.') && !numeric(host) && !reserved && !is_local(host)
}

/// The name `url` is approved under, or why a source may not be given it.
pub fn origin(url: &str) -> Result<String, String> {
    if url.bytes().any(|b| b <= b' ' || b == 0x7F) {
        return Err("not a usable URL".into());
    }
    let (secure, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(rest), _) => (true, rest),
        (_, Some(rest)) => (false, rest),
        _ => return Err("an address starting with https:// (or http:// on your local network)".into()),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    if authority.contains('@') {
        return Err("an address with a login or a port cannot be used".into());
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority.as_str(), None),
    };
    if is_local(host) {
        let port = match port {
            None => None,
            Some(p) => {
                let plain = !p.is_empty() && !p.starts_with('0') && p.bytes().all(|b| b.is_ascii_digit());
                match p.parse::<u16>() {
                    Ok(n) if plain => Some(n).filter(|n| *n != if secure { 443 } else { 80 }),
                    _ => return Err("not a usable port".into()),
                }
            }
        };
        let scheme = if secure { "https://" } else { "http://" };
        return Ok(match port {
            Some(port) => format!("{scheme}{host}:{port}"),
            None if secure => host.to_string(),
            None => format!("{scheme}{host}"),
        });
    }
    if !secure {
        return Err("only https:// addresses can be used, except on your local network".into());
    }
    if port.is_some() {
        return Err("an address with a login or a port cannot be used, except on your local network".into());
    }
    if !is_public(host) {
        return Err("not a usable host name".into());
    }
    Ok(host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_internet_needs_https_without_a_port() {
        assert_eq!(origin("https://A.b.example/x?y=1").unwrap(), "a.b.example");
        for bad in [
            "http://example.com/",
            "https://example.com:8443/",
            "https://example.com:443/",
            "https://user@example.com/",
            "https://nodot/",
            "https://localhost/",
            "https://8.8.8.8/",
            "http://8.8.8.8/",
            "ftp://example.com/",
            "https://",
        ] {
            assert!(origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_local_network_may_use_http_and_ports_each_approved_apart() {
        for (url, want) in [
            ("http://192.168.1.5:8123/api", "http://192.168.1.5:8123"),
            ("http://10.0.0.2/", "http://10.0.0.2"),
            ("http://172.31.0.1:80", "http://172.31.0.1"),
            ("http://HomeAssistant.local:8123", "http://homeassistant.local:8123"),
            ("https://homeassistant.local/", "homeassistant.local"),
            ("https://nas.home.arpa:443/", "nas.home.arpa"),
            ("https://nas.lan:8443/", "https://nas.lan:8443"),
        ] {
            assert_eq!(origin(url).unwrap(), want, "{url}");
        }
    }

    #[test]
    fn nothing_passes_for_local_that_is_not() {
        for bad in [
            "http://127.0.0.1/",
            "http://0.0.0.0/",
            "http://169.254.1.1/",
            "http://172.32.0.1/",
            "http://192.169.0.1/",
            "http://010.0.0.1/",
            "http://192.168.1/",
            "http://192.168.1.256/",
            "http://0xc0.168.1.1/",
            "http://3232235777/",
            "http://192.168.1.5.example.com/",
            "http://local/",
            "http://evil.com/.local",
            "http://evil.com?x=.local",
            "http://a.local@evil.com/",
            "http://evil.com:80@a.local/",
            "http://a.local:0/",
            "http://a.local:65536/",
            "http://a.local:08/",
            "http://a.local:/",
            "http://a.local:1:2/",
            "http://[fe80::1]/",
            "http://a..local/",
        ] {
            assert!(origin(bad).is_err(), "{bad}");
        }
    }
}
