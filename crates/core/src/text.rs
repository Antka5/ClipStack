//! Text helpers shared by titles, search and the UI.

use std::ops::Range;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Longest title kept for the list. Longer text is still stored in full.
pub const TITLE_CHARS: usize = 200;
/// Longest text indexed for search, per clip.
pub const SEARCH_CHARS: usize = 20_000;

/// Lowercase and strip accents, so "perché" matches "PERCHE".
pub fn fold(s: &str) -> String {
    s.chars().flat_map(fold_char).collect()
}

/// Nothing for an accent on its own, and more than one character for some others.
fn fold_char(c: char) -> impl Iterator<Item = char> {
    c.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase)
}

/// Where the folded `words` are in a text, every time they appear. The ranges are in
/// order, never touch, and count UTF-16 units like AppKit. They hold whole
/// characters: the accents that follow a letter, and the skin tone of an emoji.
pub fn find(s: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut folded = String::new();
    // Where each character begins, in the folded text and in the original.
    let mut starts: Vec<(usize, usize)> = Vec::new();
    let mut end = 0;
    for c in s.chars() {
        let begin = folded.len();
        folded.extend(fold_char(c));
        let joins = folded.len() == begin || matches!(c, '\u{1F3FB}'..='\u{1F3FF}');
        if !joins || starts.is_empty() {
            starts.push((begin, end));
        }
        end += c.len_utf16();
    }
    let mut found: Vec<Range<usize>> = Vec::new();
    for word in words.iter().filter(|w| !w.is_empty()) {
        for (at, _) in folded.match_indices(word.as_str()) {
            // It may begin or end inside a character, such as a Korean syllable.
            let first = starts.partition_point(|(f, _)| *f <= at) - 1;
            let after = starts.partition_point(|(f, _)| *f < at + word.len());
            found.push(starts[first].1..starts.get(after).map_or(end, |(_, o)| *o));
        }
    }
    found.sort_by_key(|r| r.start);
    found.dedup_by(|next, last| {
        let touch = next.start <= last.end;
        if touch {
            last.end = last.end.max(next.end);
        }
        touch
    });
    // The rows of the list keep them.
    found.shrink_to_fit();
    found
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

pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{FFFC}' | '\u{FEFF}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}')
}

/// Cut at a character boundary.
pub fn prefix(s: &str, chars: usize) -> &str {
    match s.char_indices().nth(chars) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Release notes as plain text: the little Markdown we use, without its marks. What
/// comes after a line `### Details` is only for the page on GitHub.
pub fn plain_notes(markdown: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in markdown.trim().lines() {
        let line = line.trim_end();
        if line == "### Details" {
            break;
        }
        let line = match line.trim_start_matches('#') {
            heading if heading.len() < line.len() => heading.trim_start().to_string(),
            _ => line.to_string(),
        };
        let line = match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(item) => format!("• {item}"),
            None => line,
        };
        out.push(unlink(&line.replace("**", "").replace('`', "")));
    }
    out.join("\n").trim_end().to_string()
}

/// "[text](address)" becomes "text".
fn unlink(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let link = rest[open + 1..].split_once("](").and_then(|(text, tail)| Some((text, tail.split_once(')')?.1)));
        let Some((text, tail)) = link.filter(|(text, _)| !text.contains('[')) else {
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        out.push_str(&rest[..open]);
        out.push_str(text);
        rest = tail;
    }
    out + rest
}

/// True when the whole text is a single web or mail address.
pub fn is_link(s: &str) -> bool {
    let s = s.trim();
    if s.len() > 4096 || s.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = prefix(s, 8).to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|p| lower.starts_with(p) && s.len() > p.len())
}

/// The color when the whole text is a code like #F80, #FF8800 or #FF8800CC: red,
/// green, blue and how opaque it is, in sRGB. Without the # it could be a number or
/// a word, and with four digits it is more often the number of an issue.
pub fn color(s: &str) -> Option<[u8; 4]> {
    let digits = s.trim().strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let code = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        // Each digit counts twice: #F80 is #FF8800.
        3 => Some([code >> 8, code >> 4, code, 0xF].map(|c| (c & 0xF) as u8 * 0x11)),
        6 => Some((code << 8 | 0xFF).to_be_bytes()),
        8 => Some(code.to_be_bytes()),
        _ => None,
    }
}

/// Host of an address, without "www.".
pub fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

/// Human size, with decimal units like Finder. `byte` is the letter of the unit:
/// French counts in octets.
pub fn bytes(n: u64, decimal_comma: bool, byte: char) -> String {
    let (value, unit) = match n {
        0..1_000 => return format!("{n} {byte}"),
        1_000..1_000_000 => (n as f64 / 1e3, 'K'),
        1_000_000..1_000_000_000 => (n as f64 / 1e6, 'M'),
        _ => (n as f64 / 1e9, 'G'),
    };
    let s = if value < 10.0 { format!("{value:.1}") } else { format!("{value:.0}") };
    let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
    let s = if decimal_comma { s.replace('.', ",") } else { s };
    format!("{s} {unit}{byte}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_lose_their_marks() {
        let md = "## What is new\n\n- The **Allow…** button works, see [#1](https://x.y/1).\n* `code`\n";
        assert_eq!(plain_notes(md), "What is new\n\n• The Allow… button works, see #1.\n• code");
        assert_eq!(plain_notes("a [b] c [d](e"), "a [b] c [d](e");
        assert_eq!(plain_notes(""), "");
    }

    #[test]
    fn notes_stop_at_the_details() {
        assert_eq!(plain_notes("- One.\r\n- Two.\r\n\r\n### Details\r\n\r\n- Three.\r\n"), "• One.\n• Two.");
        assert_eq!(
            plain_notes("### Details of a clip\n- One, see ### Details"),
            "Details of a clip\n• One, see ### Details"
        );
        assert_eq!(plain_notes("### Details\n- One."), "");
    }

    #[test]
    fn fold_ignores_case_and_accents() {
        assert_eq!(fold("PERCHÉ Così"), "perche cosi");
        assert_eq!(fold("Ångström"), "angstrom");
    }

    /// The parts of a text that a search marks.
    fn marked(s: &str, search: &str) -> Vec<String> {
        let units: Vec<u16> = s.encode_utf16().collect();
        let found = find(s, &crate::Query::parse(search).terms);
        found.into_iter().map(|r| String::from_utf16(&units[r]).expect("whole characters")).collect()
    }

    #[test]
    fn words_are_found_every_time() {
        assert_eq!(marked("Perché no? PERCHE sì, perche\u{301}.", "perche"), ["Perché", "PERCHE", "perche\u{301}"]);
        assert_eq!(marked("Fattura di marzo, fatture", "FATTÙR marzo"), ["Fattur", "marzo", "fattur"]);
        assert_eq!(marked("due parole, due", "\"due parole\""), ["due parole"]);
        assert_eq!(marked("Prima nota", "mail"), [""; 0]);
        assert_eq!(marked("Prima nota", ""), [""; 0]);
        assert_eq!(marked("", "nota"), [""; 0]);
    }

    #[test]
    fn a_pasted_page_does_not_fill_the_memory_of_a_row() {
        let title = "a".repeat(200);
        let room = |search: &str| {
            let found = find(&title, &crate::Query::parse(search).terms);
            assert!(found.len() == 1 && found[0] == (0..200));
            found.capacity()
        };
        assert!(room(&"a ".repeat(5_000)) <= 4);
        // Words that are all different, and are in the title many times.
        let words: Vec<String> = (1..=200).map(|n| "a".repeat(n)).collect();
        assert!(room(&words.join(" ")) <= 4);
    }

    #[test]
    fn filters_are_not_words() {
        assert_eq!(marked("Notes on the type of app", "app:notes type:text on"), ["on"]);
        assert_eq!(marked("type:boh", "type:boh"), ["type:boh"]);
    }

    #[test]
    fn words_that_touch_are_marked_once() {
        assert_eq!(marked("fotografia", "foto grafia"), ["fotografia"]);
        assert_eq!(marked("fotografia", "graf fotogr"), ["fotograf"]);
        assert_eq!(marked("fotografia", "fotografia gra"), ["fotografia"]);
    }

    #[test]
    fn marks_hold_whole_characters() {
        // Folded, these are shorter or longer than they were.
        assert_eq!(marked("İstanbul İi", "i"), ["İ", "İi"]);
        assert_eq!(marked("Straße, STRAẞE", "straß"), ["Straß", "STRAẞ"]);
        assert_eq!(marked("Straße", "strasse"), [""; 0]);
        assert_eq!(marked("e\u{301}\u{323}a", "e"), ["e\u{301}\u{323}"]);
        assert_eq!(marked("e\u{301}a", "a"), ["a"]);
        assert_eq!(marked("\u{301}a", "a"), ["a"]);
        assert_eq!(marked("カが、か\u{3099}", "か"), ["が", "か\u{3099}"]);
        assert_eq!(marked("東京の写真、東京", "東京"), ["東京", "東京"]);
        // The end of this syllable is a letter of its own once folded.
        assert_eq!(marked("한국어", "하"), ["한"]);
        assert_eq!(marked("👍🏽 ok 👍", "👍"), ["👍🏽", "👍"]);
        assert_eq!(marked("🏽a", "🏽"), ["🏽"]);
        assert_eq!(marked("I ❤\u{FE0F} it", "❤"), ["❤\u{FE0F}"]);
    }

    #[test]
    fn marks_count_like_appkit() {
        assert_eq!(find("👋 Ciao, ciao", &["ciao".into()]), [3..7, 9..13]);
        assert_eq!(find("Così è", &["cosi".into(), "e".into()]), [0..4, 5..6]);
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
    fn colors() {
        assert_eq!(color("#F80"), Some([0xFF, 0x88, 0x00, 0xFF]));
        assert_eq!(color("#FF8800"), Some([0xFF, 0x88, 0x00, 0xFF]));
        assert_eq!(color("#ff8800cc"), Some([0xFF, 0x88, 0x00, 0xCC]));
        assert_eq!(color(" \t#FFFFFF\n"), Some([0xFF; 4]));
        assert_eq!(color("#00000000"), Some([0; 4]));
        for s in ["", "#", "123456", "facade", "FF8800", "#F8", "#1234", "#FF880", "#FF8800C", "#FF8800CC0"] {
            assert_eq!(color(s), None, "{s}");
        }
        for s in ["##F80", "# F80", "#+80", "#FG8800", "#F80;", "color: #F80", "#F80 #08F", "#è0", "#１２３"] {
            assert_eq!(color(s), None, "{s}");
        }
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
        assert_eq!(bytes(999, false, 'B'), "999 B");
        assert_eq!(bytes(1_000, false, 'B'), "1 KB");
        assert_eq!(bytes(1_800_000, true, 'B'), "1,8 MB");
        assert_eq!(bytes(25_000_000, true, 'o'), "25 Mo");
        assert_eq!(bytes(5_000_000_000, false, 'B'), "5 GB");
    }
}
