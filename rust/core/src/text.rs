//! Text fitting for the `text` module: wrapping into lines, shortening with an
//! ellipsis, and choosing the largest font that fits.

use crate::canvas::text_width;
use crate::font::Font;

const ELLIPSIS: char = '\u{2026}';

/// `text` cut to fit `max_width`, ending in "…" when cut.
pub fn shorten(font: &Font, text: &str, max_width: i32) -> String {
    if text_width(font, text) <= max_width {
        return text.to_string();
    }
    let room = max_width - text_width(font, "\u{2026}");
    let mut out = String::new();
    let mut width = 0;
    for c in text.chars() {
        let advance = text_width(font, c.encode_utf8(&mut [0; 4]));
        if width + advance > room {
            break;
        }
        width += advance;
        out.push(c);
    }
    out.truncate(out.trim_end().len());
    out.push(ELLIPSIS);
    out
}

/// Splits `text` into lines no wider than `max_width`, breaking at spaces, at
/// "\n", and inside words too long for a line. With `max_lines` above 0, the
/// last line kept ends in "…" if text was left over.
pub fn wrap(font: &Font, text: &str, max_width: i32, max_lines: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if text_width(font, &candidate) <= max_width {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(core::mem::take(&mut line));
            }
            // A word wider than a line is broken where it must be.
            for c in word.chars() {
                let mut longer = line.clone();
                longer.push(c);
                if !line.is_empty() && text_width(font, &longer) > max_width {
                    lines.push(core::mem::take(&mut line));
                    line.push(c);
                } else {
                    line = longer;
                }
            }
        }
        lines.push(line);
    }
    while lines.len() > 1 && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if max_lines > 0 && lines.len() > max_lines {
        lines.truncate(max_lines);
        let last = lines.pop().unwrap_or_default();
        // Force the ellipsis: text was left over even if this line fits.
        lines.push(shorten(font, &format!("{last}{ELLIPSIS}"), max_width));
    }
    lines
}

/// The first of `fonts` (largest first) in which `text` fits `max_width`, or
/// `None` if it fits in none.
pub fn fit<'a>(fonts: &[&'a Font], text: &str, max_width: i32) -> Option<&'a Font> {
    fonts.iter().copied().find(|font| text_width(font, text) <= max_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{bold48, sans18, sans24};

    #[test]
    fn wraps_and_shortens() {
        let font = sans18();
        let lines = wrap(font, "The quick brown fox jumps over the lazy dog", 120, 0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| text_width(font, l) <= 120), "{lines:?}");
        assert_eq!(lines.join(" "), "The quick brown fox jumps over the lazy dog");

        let cut = wrap(font, "The quick brown fox jumps over the lazy dog", 120, 2);
        assert_eq!(cut.len(), 2);
        assert!(cut[1].ends_with(ELLIPSIS) && text_width(font, &cut[1]) <= 120, "{cut:?}");

        assert_eq!(wrap(font, "one two three", text_width(font, "one two") - 1, 1), ["one\u{2026}"]);

        let long = wrap(font, "Supercalifragilisticexpialidocious", 60, 0);
        assert!(long.len() > 1 && long.iter().all(|l| text_width(font, l) <= 60), "{long:?}");

        assert_eq!(wrap(font, "one\ntwo", 400, 0), ["one", "two"]);
        assert_eq!(wrap(font, "", 400, 0), [""]);
        assert_eq!(shorten(font, "fits", 400), "fits");
        let short = shorten(font, "this will not fit at all", 60);
        assert!(short.ends_with(ELLIPSIS) && text_width(font, &short) <= 60, "{short}");
    }

    #[test]
    fn fits_the_largest() {
        let fonts = [bold48(), sans24(), sans18()];
        assert_eq!(fit(&fonts, "Hi", 800).map(|f| f.name), Some("bold48"));
        assert_eq!(fit(&fonts, "A rather long heading", 300).map(|f| f.name), Some("sans24"));
        assert!(fit(&fonts, "A rather long heading that is longer still", 50).is_none());
    }
}
