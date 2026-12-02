//! Fetch runs: a source's `fetch(ctx)`, which fills the source's own data set
//! (docs/app-contract.md, "Sources, widgets and data"). It has no drawing and no
//! slots; it has `data` (its own data set) and `http` (GET to approved hosts).
//! A run that fails changes nothing. The network itself is the embedder's: the
//! emulator answers from files, the firmware will use its HTTPS client.

use opentabula_core::json::to_json;
use opentabula_core::slots::Value;

use crate::Outcome;

/// Requests one fetch run may make.
pub const MAX_REQUESTS: u32 = 4;
/// The largest response body a script is given.
pub const MAX_BODY: usize = 512 * 1024;
/// The largest data set, as JSON.
pub const MAX_DATA_BYTES: usize = 256 * 1024;
const MAX_URL: usize = 2048;
const MAX_HEADERS: usize = 8;
const MAX_HEADER_VALUE: usize = 256;

/// What an HTTP GET came back with. `headers` are the response headers as the server
/// sent them; a script is given only a few of them (see [`public_headers`]).
pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

/// The response headers a script may see: the ones that let a source ask for less next
/// time (`etag`, `last-modified`), and `content-type` and `retry-after`. Names in lower
/// case, the first of each, values up to 256 bytes of plain text. Nothing else (cookies,
/// say) reaches a script.
pub fn public_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    const ALLOWED: [&str; 4] = ["etag", "last-modified", "content-type", "retry-after"];
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        let plain = value.len() <= MAX_HEADER_VALUE && !value.bytes().any(|b| b < b' ' || b == 0x7F);
        if ALLOWED.contains(&name.as_str()) && plain && !out.iter().any(|(n, _)| *n == name) {
            out.push((name, value.trim().to_string()));
        }
    }
    out
}

/// Does the GET: the URL has already been checked against the approved hosts and the
/// headers are valid. An `Err` is a failed request (no network, a timeout, a
/// reply that is too large); the script gets `nil` and the message. Must not panic.
pub type Http<'a> = &'a dyn Fn(&str, &[(String, String)]) -> Result<HttpReply, String>;

/// What a fetch run may reach.
pub struct FetchEnv<'a> {
    /// Exact, lower case host names the run may contact.
    pub hosts: &'a [String],
    pub http: Http<'a>,
}

/// What a fetch run did.
#[derive(Debug)]
pub struct FetchOutcome {
    pub outcome: Outcome,
    /// The source's data set after the run: the new one if the run succeeded, else
    /// the one it started with.
    pub data: Value,
    pub requests: u32,
}

/// What a fetch run changed, handed back by the host.
pub(crate) struct FetchResult {
    pub data: Value,
    pub requests: u32,
    /// For a request run: the answer the script returned, as JSON text.
    pub response: Option<String>,
}

/// One fetch run's state, reached from the callbacks.
pub(crate) struct FetchState<'a> {
    pub data: Value,
    pub hosts: &'a [String],
    pub http: Http<'a>,
    pub requests: u32,
    /// The last response, kept until the next call: Lua copies it straight away.
    pub body: Vec<u8>,
}

fn host_char(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'
}

/// Checks that `url` is `https://HOST/...` with HOST one of `hosts`: no login, no
/// port, no spaces or control characters.
pub fn check_url(url: &str, hosts: &[String]) -> Result<(), String> {
    if url.len() > MAX_URL || url.bytes().any(|b| b <= b' ' || b == 0x7F) {
        return Err("not a usable URL".into());
    }
    let rest = url.strip_prefix("https://").ok_or("only https:// addresses can be fetched")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') || authority.contains(':') {
        return Err("an address with a login or a port cannot be fetched".into());
    }
    let host = authority.to_ascii_lowercase();
    if host.is_empty() || !host.bytes().all(host_char) {
        return Err("not a usable host name".into());
    }
    if !hosts.contains(&host) {
        return Err(format!("{host} is not an approved host for this source"));
    }
    Ok(())
}

/// Headers as a script gave them (a JSON object of strings), checked.
pub fn read_headers(json: &str) -> Result<Vec<(String, String)>, String> {
    let value = opentabula_core::json::from_json(json).ok_or("headers are not a table of strings")?;
    let Value::Map(entries) = value else { return Err("headers are not a table of strings".into()) };
    if entries.len() > MAX_HEADERS {
        return Err(format!("at most {MAX_HEADERS} headers"));
    }
    let mut out = Vec::new();
    for (name, value) in entries {
        let Value::Str(value) = value else { return Err(format!("header {name}: the value must be a string")) };
        let token =
            !name.is_empty() && name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let own = ["host", "content-length", "connection", "transfer-encoding", "upgrade"];
        if !token || own.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(format!("header {name} cannot be set"));
        }
        if value.len() > MAX_HEADER_VALUE || value.bytes().any(|b| b < b' ' || b == 0x7F) {
            return Err(format!("header {name}: a plain value up to {MAX_HEADER_VALUE} bytes"));
        }
        out.push((name, value));
    }
    Ok(out)
}

/// Sets `name` in the data set, or removes it for `nil`; refused if the data set
/// would be over [`MAX_DATA_BYTES`] as JSON.
pub(crate) fn set_value(data: &mut Value, name: &str, value: Value) -> Result<(), String> {
    let Value::Map(entries) = data else { return Err("the data set is not a map".into()) };
    if value == Value::Nil {
        entries.retain(|(k, _)| k != name);
        return Ok(());
    }
    let old = entries.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    data.set(name, value);
    if to_json(data).len() > MAX_DATA_BYTES {
        match old {
            Some(old) => {
                data.set(name, old);
            }
            None => {
                if let Value::Map(entries) = data {
                    entries.retain(|(k, _)| k != name);
                }
            }
        }
        return Err(format!("the data set would be over {} KB", MAX_DATA_BYTES / 1024));
    }
    Ok(())
}

/// The names in a data set, sorted.
pub(crate) fn keys(data: &Value) -> Value {
    let mut names: Vec<&str> = match data {
        Value::Map(entries) => entries.iter().map(|(k, _)| k.as_str()).collect(),
        _ => Vec::new(),
    };
    names.sort_unstable();
    Value::List(names.into_iter().map(Value::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentabula_core::json::from_json;

    fn hosts() -> Vec<String> {
        vec!["api.example.com".to_string(), "feeds.example.org".to_string()]
    }

    #[test]
    fn approves_only_listed_https_hosts() {
        let h = hosts();
        for ok in [
            "https://api.example.com/v1/items?x=1#top",
            "https://API.example.com",
            "https://feeds.example.org/rss.xml",
            "https://api.example.com?q=1",
        ] {
            assert!(check_url(ok, &h).is_ok(), "{ok}");
        }
        for (bad, why) in [
            ("http://api.example.com/", "https://"),
            ("ftp://api.example.com/", "https://"),
            ("https://evil.com/", "not an approved host"),
            ("https://api.example.com.evil.com/", "not an approved host"),
            ("https://evil.com/api.example.com", "not an approved host"),
            ("https://api.example.com@evil.com/", "login or a port"),
            ("https://user:pw@api.example.com/", "login or a port"),
            ("https://api.example.com:8443/", "login or a port"),
            ("https://api.example.com /x", "usable URL"),
            ("https://api.example.com/\n", "usable URL"),
            ("https:///x", "usable host"),
            ("https://[::1]/", "login or a port"),
            ("https://127.0.0.1/", "not an approved host"),
            ("", "https://"),
        ] {
            let err = check_url(bad, &h).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        assert!(check_url(&format!("https://api.example.com/{}", "a".repeat(3000)), &h).is_err());
        assert!(check_url("https://api.example.com/", &[]).is_err());
    }

    #[test]
    fn scripts_see_only_a_few_response_headers() {
        let sent = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
        };
        let got = public_headers(&sent(&[
            ("ETag", "\"abc\""),
            ("Set-Cookie", "session=secret"),
            ("Last-Modified", "Fri, 27 Nov 2026 08:30:00 GMT"),
            ("Server", "nginx"),
            ("CONTENT-TYPE", "application/rss+xml"),
            ("etag", "\"second one is dropped\""),
            ("Retry-After", " 120 "),
        ]));
        assert_eq!(
            got,
            sent(&[
                ("etag", "\"abc\""),
                ("last-modified", "Fri, 27 Nov 2026 08:30:00 GMT"),
                ("content-type", "application/rss+xml"),
                ("retry-after", "120"),
            ])
        );
        // A value that is too long or has control characters is dropped, and none is fine.
        assert!(public_headers(&sent(&[("etag", &"x".repeat(300))])).is_empty());
        assert!(public_headers(&sent(&[("etag", "a\r\nSet-Cookie: x")])).is_empty());
        assert!(public_headers(&[]).is_empty());
    }

    #[test]
    fn reads_headers() {
        let ok = read_headers(r#"{"Accept":"application/json","X-Api-Key":"abc"}"#).unwrap();
        assert_eq!(ok, [("Accept".into(), "application/json".into()), ("X-Api-Key".into(), "abc".into())]);
        assert_eq!(read_headers("{}").unwrap(), []);
        for (bad, why) in [
            ("[]", "table of strings"),
            ("nope", "table of strings"),
            (r#"{"Accept":1}"#, "must be a string"),
            (r#"{"Host":"evil.com"}"#, "cannot be set"),
            (r#"{"content-LENGTH":"1"}"#, "cannot be set"),
            (r#"{"Bad Name":"x"}"#, "cannot be set"),
            (r#"{"X":"a\nb"}"#, "plain value"),
        ] {
            let err = read_headers(bad).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        let many: Vec<String> = (0..9).map(|i| format!(r#""H{i}":"v""#)).collect();
        assert!(read_headers(&format!("{{{}}}", many.join(","))).is_err());
    }

    #[test]
    fn sets_and_removes_values() {
        let mut data = Value::map();
        set_value(&mut data, "items", from_json(r#"[1,2]"#).unwrap()).unwrap();
        set_value(&mut data, "_etag", Value::from("abc")).unwrap();
        assert_eq!(to_json(&data), r#"{"items":[1,2],"_etag":"abc"}"#);
        assert_eq!(to_json(&keys(&data)), r#"["_etag","items"]"#);
        set_value(&mut data, "items", Value::from(3)).unwrap();
        set_value(&mut data, "_etag", Value::Nil).unwrap();
        set_value(&mut data, "missing", Value::Nil).unwrap();
        assert_eq!(to_json(&data), r#"{"items":3}"#);
        // Too big: refused, and the data set is as it was.
        let big = Value::from("x".repeat(MAX_DATA_BYTES));
        assert!(set_value(&mut data, "huge", big.clone()).unwrap_err().contains("over 256 KB"));
        assert_eq!(to_json(&data), r#"{"items":3}"#);
        assert!(set_value(&mut data, "items", big).is_err());
        assert_eq!(to_json(&data), r#"{"items":3}"#);
    }
}
