//! A small streaming XML reader for feeds (the `xml/1` module). It hands out one
//! event at a time (a tag opening, a tag closing, text) and keeps no tree, so a
//! large feed costs no more memory than its biggest piece of text.
//!
//! It is deliberately strict about what could hurt and loose about the rest:
//! - **No DTDs.** `<!DOCTYPE` is an error, and there are no custom entities, so
//!   there is nothing to expand: no external entities, no entity bombs.
//! - Only `&lt; &gt; &amp; &quot; &apos;` and numeric references are decoded;
//!   anything else (`&nbsp;`) stays as written.
//! - Comments and processing instructions (`<?xml ...?>`) are skipped; CDATA
//!   sections come out as text.
//! - Names are taken as written, prefix and all (`dc:creator`): no namespaces.
//! - Limits: depth, name length, attributes per tag, the size of a piece of text
//!   or an attribute value. A document that ends with tags open is an error.
//!
//! No dependencies and no `unsafe`, like the rest of this crate.

pub const MAX_DEPTH: usize = 32;
pub const MAX_NAME: usize = 64;
pub const MAX_ATTRIBUTES: usize = 16;
pub const MAX_TEXT: usize = 64 * 1024;
pub const MAX_ATTRIBUTE: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A tag opens; `<a b="c"/>` gives this and then an `End` of the same name.
    Start {
        name: String,
        attributes: Vec<(String, String)>,
    },
    End {
        name: String,
    },
    /// Text between tags, or the contents of a CDATA section, entities decoded.
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    pub message: &'static str,
    /// Byte offset in the text.
    pub at: usize,
}

/// Where a reader is. `State::default()` is the start of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub pos: usize,
    /// Tags open now.
    pub depth: usize,
    /// The `End` still to give for a tag that closed itself.
    pub pending_end: Option<String>,
}

fn err<T>(message: &'static str, at: usize) -> Result<T, XmlError> {
    Err(XmlError { message, at })
}

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') || b >= 0x80
}

fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Decodes the entities in `raw`; `at` is where it starts, for errors.
fn decode(raw: &str, limit: usize, at: usize) -> Result<String, XmlError> {
    if !raw.contains('&') {
        return if raw.len() > limit { err("text too long", at) } else { Ok(raw.to_string()) };
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // An entity is `&` up to `;` within a few characters; otherwise a lone `&`.
        let end = rest.bytes().take(12).position(|b| b == b';');
        let decoded = end.and_then(|e| {
            let body = &rest[1..e];
            let c = match body {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = body.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code).filter(|c| *c != '\0')?
                }
            };
            Some((c, e + 1))
        });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
        if out.len() > limit {
            return err("text too long", at);
        }
    }
    out.push_str(rest);
    if out.len() > limit {
        return err("text too long", at);
    }
    Ok(out)
}

/// The tag starting at `pos` (which is a `<`): returns the event and the position
/// after it, or `None` for a comment or processing instruction to skip.
fn tag(text: &str, pos: usize, state: &mut State) -> Result<Option<Event>, XmlError> {
    let bytes = text.as_bytes();
    let rest = &text[pos..];
    if let Some(after) = rest.strip_prefix("<!--") {
        let end = after.find("-->").ok_or(XmlError { message: "unterminated comment", at: pos })?;
        state.pos = pos + 4 + end + 3;
        return Ok(None);
    }
    if let Some(after) = rest.strip_prefix("<?") {
        let end = after.find("?>").ok_or(XmlError { message: "unterminated processing instruction", at: pos })?;
        state.pos = pos + 2 + end + 2;
        return Ok(None);
    }
    if let Some(after) = rest.strip_prefix("<![CDATA[") {
        let end = after.find("]]>").ok_or(XmlError { message: "unterminated CDATA", at: pos })?;
        if end > MAX_TEXT {
            return err("text too long", pos);
        }
        state.pos = pos + 9 + end + 3;
        return Ok(Some(Event::Text(after[..end].to_string())));
    }
    if let Some(after) = rest.strip_prefix("<!") {
        return err(if after.starts_with("DOCTYPE") { "DTDs are not allowed" } else { "unsupported markup" }, pos);
    }
    let mut i = pos + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && name_byte(bytes[i]) {
        i += 1;
    }
    if i == start {
        return err("a tag needs a name", pos);
    }
    if i - start > MAX_NAME {
        return err("tag name too long", pos);
    }
    let name = text[start..i].to_string();
    if closing {
        while i < bytes.len() && space(bytes[i]) {
            i += 1;
        }
        if bytes.get(i) != Some(&b'>') {
            return err("an end tag is </name>", pos);
        }
        if state.depth == 0 {
            return err("an end tag with nothing open", pos);
        }
        state.depth -= 1;
        state.pos = i + 1;
        return Ok(Some(Event::End { name }));
    }
    let mut attributes: Vec<(String, String)> = Vec::new();
    loop {
        while i < bytes.len() && space(bytes[i]) {
            i += 1;
        }
        match bytes.get(i) {
            None => return err("unterminated tag", pos),
            Some(b'>') => {
                i += 1;
                break;
            }
            Some(b'/') => {
                if bytes.get(i + 1) != Some(&b'>') {
                    return err("a self-closing tag ends with />", i);
                }
                i += 2;
                state.pending_end = Some(name.clone());
                break;
            }
            Some(_) => {}
        }
        let key_start = i;
        while i < bytes.len() && name_byte(bytes[i]) {
            i += 1;
        }
        if i == key_start {
            return err("bad attribute", i);
        }
        if i - key_start > MAX_NAME {
            return err("attribute name too long", i);
        }
        let key = text[key_start..i].to_string();
        while i < bytes.len() && space(bytes[i]) {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') {
            return err("an attribute is name=\"value\"", i);
        }
        i += 1;
        while i < bytes.len() && space(bytes[i]) {
            i += 1;
        }
        let quote = match bytes.get(i) {
            Some(q @ (b'"' | b'\'')) => *q,
            _ => return err("an attribute value is quoted", i),
        };
        let value_start = i + 1;
        let close = text[value_start..]
            .bytes()
            .position(|b| b == quote)
            .ok_or(XmlError { message: "unterminated attribute", at: i })?;
        let value = decode(&text[value_start..value_start + close], MAX_ATTRIBUTE, value_start)?;
        i = value_start + close + 1;
        if attributes.len() >= MAX_ATTRIBUTES {
            return err("too many attributes", pos);
        }
        attributes.push((key, value));
    }
    if state.depth >= MAX_DEPTH {
        return err("tags nested too deeply", pos);
    }
    state.depth += 1;
    state.pos = i;
    Ok(Some(Event::Start { name, attributes }))
}

/// The next event of `text`, moving `state` on; `None` at the end of the
/// document. Every call that gives an event moves `pos` forward or hands out the
/// pending `End`, so a loop over it ends. After an error, stop.
pub fn next(text: &str, state: &mut State) -> Result<Option<Event>, XmlError> {
    if let Some(name) = state.pending_end.take() {
        state.depth -= 1;
        return Ok(Some(Event::End { name }));
    }
    loop {
        let pos = state.pos;
        if pos >= text.len() {
            return if state.depth > 0 { err("the document ends with tags open", pos) } else { Ok(None) };
        }
        if text.as_bytes()[pos] == b'<' {
            match tag(text, pos, state)? {
                Some(event) => return Ok(Some(event)),
                None => continue,
            }
        }
        let end = text[pos..].find('<').map_or(text.len(), |i| pos + i);
        state.pos = end;
        let raw = &text[pos..end];
        // Text outside the root element is only whitespace in a valid document; skip it.
        if state.depth == 0 && raw.trim().is_empty() {
            continue;
        }
        return Ok(Some(Event::Text(decode(raw, MAX_TEXT, pos)?)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(text: &str) -> Result<Vec<Event>, XmlError> {
        let mut state = State::default();
        let mut out = Vec::new();
        let mut last = (usize::MAX, usize::MAX);
        while let Some(event) = next(text, &mut state)? {
            // Progress: either the position moved or a pending End was handed out.
            assert!(last != (state.pos, state.depth) || matches!(event, Event::End { .. }), "stuck at {state:?}");
            last = (state.pos, state.depth);
            out.push(event);
            assert!(out.len() < 100_000, "runaway");
        }
        Ok(out)
    }

    fn start(name: &str, attributes: &[(&str, &str)]) -> Event {
        Event::Start {
            name: name.into(),
            attributes: attributes.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }

    fn end(name: &str) -> Event {
        Event::End { name: name.into() }
    }

    fn text(t: &str) -> Event {
        Event::Text(t.into())
    }

    #[test]
    fn reads_elements_text_and_attributes() {
        let got = events(r#"<?xml version="1.0"?><!-- hi --><a x="1" y='two'><b>text &amp; more</b><c/></a>"#).unwrap();
        assert_eq!(
            got,
            [
                start("a", &[("x", "1"), ("y", "two")]),
                start("b", &[]),
                text("text & more"),
                end("b"),
                start("c", &[]),
                end("c"),
                end("a")
            ]
        );
    }

    #[test]
    fn decodes_entities_and_cdata() {
        let got =
            events("<t>&lt;b&gt; &quot;q&quot; &apos;a&apos; &#65;&#x42; &#x1F600; &nbsp; &bogus; &#0; &</t>").unwrap();
        assert_eq!(got[1], text("<b> \"q\" 'a' AB \u{1F600} &nbsp; &bogus; &#0; &"));
        let got = events("<t>a<![CDATA[<b>&amp;</b>]]>c</t>").unwrap();
        assert_eq!(got, [start("t", &[]), text("a"), text("<b>&amp;</b>"), text("c"), end("t")]);
        // An attribute value too.
        let got = events(r#"<a href="x?a=1&amp;b=2" n='&#39;'/>"#).unwrap();
        assert_eq!(got[0], start("a", &[("href", "x?a=1&b=2"), ("n", "'")]));
    }

    #[test]
    fn keeps_names_as_written_and_handles_spacing() {
        let got = events("<dc:creator  a:b = \"1\" >x</dc:creator >\n").unwrap();
        assert_eq!(got, [start("dc:creator", &[("a:b", "1")]), text("x"), end("dc:creator")]);
        // Whitespace around the root is ignored; inside it is text.
        let got = events("\n  <a> <b/> </a>\n").unwrap();
        assert_eq!(got, [start("a", &[]), text(" "), start("b", &[]), end("b"), text(" "), end("a")]);
        assert_eq!(events("").unwrap(), []);
        assert_eq!(events("  \n ").unwrap(), []);
    }

    #[test]
    fn refuses_dtds_and_bad_markup() {
        for (bad, why) in [
            ("<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><a>&x;</a>", "DTDs are not allowed"),
            ("<!DOCTYPE html><html/>", "DTDs are not allowed"),
            ("<!ELEMENT a>", "unsupported markup"),
            ("<a", "unterminated tag"),
            ("<a b>", "name=\"value\""),
            ("<a b=1>", "quoted"),
            ("<a b=\"1>", "unterminated attribute"),
            ("<a/ >", "ends with />"),
            ("<>", "needs a name"),
            ("< a>", "needs a name"),
            ("</a>", "nothing open"),
            ("<a></a></a>", "nothing open"),
            ("<a></a x>", "</name>"),
            ("<a><!-- no end", "unterminated comment"),
            ("<a><?pi no end", "unterminated processing"),
            ("<a><![CDATA[ no end", "unterminated CDATA"),
            ("<a>", "ends with tags open"),
            ("<a><b></b>", "ends with tags open"),
        ] {
            let e = events(bad).unwrap_err();
            assert!(e.message.contains(why), "{bad}: {e:?}");
        }
        // An error reports where.
        assert_eq!(events("<a>\n<b c=1/></a>").unwrap_err().at, 9);
    }

    #[test]
    fn enforces_limits() {
        let deep = "<a>".repeat(MAX_DEPTH + 1);
        assert_eq!(events(&deep).unwrap_err().message, "tags nested too deeply");
        assert!(events(&format!("{}x{}", "<a>".repeat(MAX_DEPTH), "</a>".repeat(MAX_DEPTH))).is_ok());
        assert_eq!(events(&format!("<{}/>", "n".repeat(MAX_NAME + 1))).unwrap_err().message, "tag name too long");
        let many: String = (0..=MAX_ATTRIBUTES).map(|i| format!(" a{i}=\"1\"")).collect();
        assert_eq!(events(&format!("<a{many}/>")).unwrap_err().message, "too many attributes");
        assert_eq!(events(&format!("<a>{}</a>", "x".repeat(MAX_TEXT + 1))).unwrap_err().message, "text too long");
        assert!(events(&format!("<a>{}</a>", "x".repeat(MAX_TEXT))).is_ok());
        assert_eq!(
            events(&format!("<a b=\"{}\"/>", "x".repeat(MAX_ATTRIBUTE + 1))).unwrap_err().message,
            "text too long"
        );
        assert_eq!(
            events(&format!("<a><![CDATA[{}]]></a>", "x".repeat(MAX_TEXT + 1))).unwrap_err().message,
            "text too long"
        );
        // Entities cannot grow text past the limit either: each &amp; is one character.
        assert!(events(&format!("<a>{}</a>", "&amp;".repeat(MAX_TEXT))).is_ok());
        assert!(events(&format!("<a>{}</a>", "&amp;".repeat(MAX_TEXT + 1))).is_err());
    }

    #[test]
    fn never_panics_on_damaged_input() {
        let doc = "<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>T &amp; <![CDATA[x]]></title>\
                   <item a='1'><title>é€😀</title><br/></item><!-- c --></channel></rss>";
        for cut in 0..=doc.len() {
            if doc.is_char_boundary(cut) {
                let _ = events(&doc[..cut]);
            }
        }
        // Single bytes replaced by markup characters.
        for at in (0..doc.len()).filter(|i| doc.is_char_boundary(*i) && doc.is_char_boundary(i + 1)) {
            for with in ["<", ">", "&", "\"", "/", "!", "]"] {
                let mut damaged = doc.to_string();
                damaged.replace_range(at..at + 1, with);
                let _ = events(&damaged);
            }
        }
    }
}
