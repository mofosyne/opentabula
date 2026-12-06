//! What fits on the panel's "Add this package?" question. What a package may send, and what it
//! is handed, is shown whole or the package is not offered; lesser lines may be counted instead.

use crate::font::Font;
use crate::text::wrap;

/// The lines of the list, ready to draw: each item starts with "- ", further lines of it are
/// indented. Every item of `must` is whole; items of `may` follow while they fit, and any left
/// out are counted in a last line. `None` if `must` alone takes more than `rows` lines, or
/// would leave no line to say that something was left out.
pub fn list(font: &Font, must: &[String], may: &[String], width: i32, rows: usize) -> Option<Vec<String>> {
    const INDENT: &str = "  ";
    let item = |text: &str| -> Vec<String> {
        let room = width - crate::canvas::text_width(font, "- ");
        let lines = wrap(font, text, room, 0).into_iter().enumerate();
        lines.map(|(i, line)| format!("{}{line}", if i == 0 { "- " } else { INDENT })).collect()
    };
    let mut out: Vec<String> = must.iter().flat_map(|text| item(text)).collect();
    if out.len() > rows {
        return None;
    }
    for (i, text) in may.iter().enumerate() {
        let lines = item(text);
        // Room is kept for the count unless this is the last one.
        let spare = usize::from(i + 1 < may.len());
        if out.len() + lines.len() + spare > rows {
            if out.len() >= rows {
                return None;
            }
            out.push(format!("{INDENT}and {} more", may.len() - i));
            break;
        }
        out.extend(lines);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::text_width;
    use crate::font::sans18;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn everything_that_must_show_is_whole() {
        let font = sans18();
        let hosts: Vec<String> = (0..8).map(|i| format!("service-number-{i}.example.com")).collect();
        let sends = vec![format!("Sends requests to {}", hosts.join(", "))];
        let lines = list(font, &sends, &[], 724, 8).unwrap();
        assert!(lines.len() > 1 && lines.iter().all(|l| text_width(font, l) <= 724), "{lines:?}");
        let joined: String = lines.iter().map(|l| l[2..].to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(joined, sends[0]);
        assert!(!lines.iter().any(|l| l.contains('\u{2026}')));
        // Too much to show: not offered at all, rather than cut.
        assert!(list(font, &sends, &[], 724, 1).is_none());
        assert!(list(font, &sends, &[], 200, 8).is_none());
    }

    #[test]
    fn lesser_lines_are_counted_when_they_do_not_fit() {
        let font = sans18();
        let must = strings(&["a", "b"]);
        let may = strings(&["c", "d", "e"]);
        assert_eq!(list(font, &must, &may, 724, 5).unwrap(), ["- a", "- b", "- c", "- d", "- e"]);
        assert_eq!(list(font, &must, &may, 724, 4).unwrap(), ["- a", "- b", "- c", "  and 2 more"]);
        assert_eq!(list(font, &must, &may, 724, 3).unwrap(), ["- a", "- b", "  and 3 more"]);
        // No line left to say that something is missing.
        assert!(list(font, &must, &may, 724, 2).is_none());
        assert_eq!(list(font, &must, &[], 724, 2).unwrap().len(), 2);
    }
}
