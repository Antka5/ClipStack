//! Text helpers shared by titles, search and the UI.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Longest title kept for the list. Longer text is still stored in full.
pub const TITLE_CHARS: usize = 200;
/// Longest text indexed for search, per clip.
pub const SEARCH_CHARS: usize = 20_000;

/// Lowercase and strip accents, so "perché" matches "PERCHE".
pub fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// One clean line for the list: whitespace collapsed, invisible characters
/// removed. Some of them (U+FFFC, U+200C) are known to hang CoreText.
pub fn title(s: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in s.chars() {
        if c.is_whitespace() {
            gap = !out.is_empty();
            continue;
        }
        if c.is_control() || is_invisible(c) {
            continue;
        }
        if count >= TITLE_CHARS {
            out.push('…');
            break;
        }
        if gap {
            out.push(' ');
            gap = false;
        }
        out.push(c);
        count += 1;
    }
    out
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{FFFC}' | '\u{FEFF}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}')
}

/// Cut at a character boundary.
pub fn prefix(s: &str, chars: usize) -> &str {
    match s.char_indices().nth(chars) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// True when the whole text is a single web or mail address.
pub fn is_link(s: &str) -> bool {
    let s = s.trim();
    if s.len() > 4096 || s.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = prefix(s, 8).to_ascii_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p) && s.len() > p.len())
}

/// Host of an address, without "www.".
pub fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

/// Human size, with decimal units like Finder.
pub fn bytes(n: u64, decimal_comma: bool) -> String {
    let (value, unit) = match n {
        0..1_000 => return format!("{n} B"),
        1_000..1_000_000 => (n as f64 / 1e3, "KB"),
        1_000_000..1_000_000_000 => (n as f64 / 1e6, "MB"),
        _ => (n as f64 / 1e9, "GB"),
    };
    let s = if value < 10.0 { format!("{value:.1}") } else { format!("{value:.0}") };
    let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
    let s = if decimal_comma { s.replace('.', ",") } else { s };
    format!("{s} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_ignores_case_and_accents() {
        assert_eq!(fold("PERCHÉ Così"), "perche cosi");
        assert_eq!(fold("Ångström"), "angstrom");
    }

    #[test]
    fn title_is_one_clean_line() {
        assert_eq!(title("  ciao\n\n  mondo\t!  "), "ciao mondo !");
        assert_eq!(title("a\u{FFFC}b\u{200C}c\u{0}"), "abc");
        assert_eq!(title(" \n\t "), "");
    }

    #[test]
    fn title_is_cut_without_splitting_characters() {
        let t = title(&"è".repeat(500));
        assert_eq!(t.chars().count(), TITLE_CHARS + 1);
        assert!(t.ends_with('…'));
        assert!(!title(&"è".repeat(TITLE_CHARS)).ends_with('…'));
    }

    #[test]
    fn links() {
        assert!(is_link(" https://example.com/a?b=c \n"));
        assert!(is_link("HTTP://example.com"));
        assert!(is_link("mailto:a@example.com"));
        assert!(!is_link("https://"));
        assert!(!is_link("see https://example.com"));
        assert!(!is_link("https://a.com https://b.com"));
        assert!(!is_link("èèèèèèèèèè"));
    }

    #[test]
    fn hosts() {
        assert_eq!(host("https://www.example.com:8080/x"), Some("example.com"));
        assert_eq!(host("https://user:pw@example.com?x"), Some("example.com"));
        assert_eq!(host("nothing"), None);
        assert_eq!(host("file:///tmp/a"), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(bytes(999, false), "999 B");
        assert_eq!(bytes(1_000, false), "1 KB");
        assert_eq!(bytes(1_800_000, true), "1,8 MB");
        assert_eq!(bytes(25_000_000, true), "25 MB");
        assert_eq!(bytes(5_000_000_000, false), "5 GB");
    }
}
