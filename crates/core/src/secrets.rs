//! Recognizes keys, tokens and card numbers in a copied text.
//!
//! Only by forms that nothing else has: a wrong guess hides an ordinary text, and then
//! deletes it. The lengths come from the rules of Gitleaks.

/// A text longer than this is not looked at: it is a document, not a key.
pub const MOST: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// Also a password inside an address.
    Key,
    Card,
}

/// What was recognized, without the secret itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secret {
    pub sort: Sort,
    /// The last characters, to tell one from another. Only of a long key or of a card.
    pub tail: Option<String>,
    /// How many lines there are, when the key is only a part of the text.
    pub lines: Option<u32>,
}

type Set = fn(u8) -> bool;

fn alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn word(b: u8) -> bool {
    alnum(b) || b == b'_' || b == b'-'
}

fn dotted(b: u8) -> bool {
    word(b) || b == b'.'
}

fn hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

fn base32(b: u8) -> bool {
    matches!(b, b'A'..=b'Z' | b'2'..=b'7')
}

fn base64(b: u8) -> bool {
    alnum(b) || b"+/=".contains(&b)
}

fn capital(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}

/// How a key begins, what may follow, and how much of it at least and at most.
const KEYS: &[(&str, Set, usize, usize)] = &[
    // AWS
    ("AKIA", base32, 16, 16),
    ("ASIA", base32, 16, 16),
    // GitHub and GitLab
    ("ghp_", alnum, 36, 255),
    ("gho_", alnum, 36, 255),
    ("ghu_", alnum, 36, 255),
    ("ghs_", dotted, 36, 1000),
    ("ghr_", alnum, 36, 255),
    ("github_pat_", word, 82, 255),
    ("glpat-", dotted, 20, 310),
    // Slack
    ("xoxb-", word, 20, 250),
    ("xoxp-", word, 20, 250),
    ("xoxe-", word, 20, 250),
    ("xapp-", word, 20, 250),
    // Stripe
    ("sk_live_", alnum, 10, 250),
    ("sk_test_", alnum, 10, 250),
    ("rk_live_", alnum, 10, 250),
    ("rk_test_", alnum, 10, 250),
    ("whsec_", alnum, 24, 250),
    // Google
    ("AIza", word, 35, 35),
    ("GOCSPX-", word, 28, 28),
    // Anthropic, OpenAI and Hugging Face
    ("sk-ant-", word, 80, 250),
    ("sk-proj-", word, 40, 250),
    ("sk-svcacct-", word, 40, 250),
    ("sk-admin-", word, 40, 250),
    ("hf_", alnum, 34, 34),
    // npm and PyPI
    ("npm_", alnum, 36, 36),
    ("pypi-AgEIcHlwaS5vcmc", word, 50, 1000),
    // SendGrid, DigitalOcean, Shopify, Linear, Notion, Databricks, Vault, Doppler, 1Password,
    // age and Postman
    ("SG.", dotted, 66, 66),
    ("dop_v1_", hex, 64, 64),
    ("shpat_", hex, 32, 32),
    ("lin_api_", alnum, 40, 40),
    ("ntn_", alnum, 46, 46),
    ("dapi", hex, 32, 32),
    ("hvs.", word, 90, 120),
    ("dp.pt.", alnum, 43, 43),
    ("ops_eyJ", base64, 250, 4000),
    ("AGE-SECRET-KEY-1", capital, 58, 58),
    ("PMAK-", word, 59, 59),
];

/// Says whether there is a secret in a text, and what can be told about it.
pub fn find(text: &str) -> Option<Secret> {
    let t = text.trim();
    if t.len() < 12 || t.len() > MOST {
        return None;
    }
    if is_card(t) {
        return Some(Secret { sort: Sort::Card, tail: Some(t[t.len() - 4..].into()), lines: None });
    }
    // The secret, and whether its end may be shown.
    let (found, tail) = private_key(t)
        .or_else(|| one_time_code(t))
        .map(|s| (s, false))
        .or_else(|| key(t).map(|s| (s, true)))
        .or_else(|| words(t).find(|w| is_session(w)).map(|s| (s, true)))
        .or_else(|| words(t).find(|w| has_password(w)).map(|s| (s, false)))?;
    let whole = found.len() == t.len();
    let tail = (whole && tail && t.len() >= 20).then(|| t[t.len() - 4..].into());
    let lines = (!whole).then(|| t.lines().count() as u32);
    Some(Secret { sort: Sort::Key, tail, lines })
}

/// Keys are never written with spaces or with what programs put around them.
fn words(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| c.is_whitespace() || "\"'`,;()<>=".contains(c))
}

fn key(text: &str) -> Option<&str> {
    let t = text.as_bytes();
    (0..t.len()).filter(|i| *i == 0 || !alnum(t[i - 1]) && t[i - 1] != b'_').find_map(|i| {
        KEYS.iter().find_map(|(begins, set, least, most)| {
            let rest = t[i..].strip_prefix(begins.as_bytes())?;
            let n = rest.iter().take_while(|b| set(**b)).count();
            let ends = rest.get(n).is_none_or(|b| !word(*b));
            let is = ends && (*least..=*most).contains(&n) && !is_made_up(&rest[..n]);
            // Both ends are next to a letter that takes one byte.
            is.then(|| &text[i..i + begins.len() + n])
        })
    })
}

/// As in manuals: AKIAIOSFODNN7EXAMPLE, ghp_xxxxxxxx.
fn is_made_up(key: &[u8]) -> bool {
    let mut seen = [false; 256];
    let different = key.iter().filter(|b| !std::mem::replace(&mut seen[usize::from(**b)], true)).count();
    different < 8 || key.windows(7).any(|w| w.eq_ignore_ascii_case(b"example"))
}

/// A certificate may come first, in the same text. The first line alone is in the code of
/// whatever reads keys, so what is under it has to be one.
fn private_key(t: &str) -> Option<&str> {
    const BEGIN: &str = "-----BEGIN ";
    t.match_indices(BEGIN).find_map(|(at, _)| {
        let (name, rest) = t[at + BEGIN.len()..].split_once("-----")?;
        if !name.contains("PRIVATE KEY") || name.len() > 40 {
            return None;
        }
        let Some((body, last)) = rest.split_once("-----END ") else {
            // Copied without its last line, nothing else may come after it.
            return is_key_body(rest, false).then(|| &t[at..]);
        };
        let left = last.split_once("-----").map_or("", |(_, left)| left);
        is_key_body(body, true).then(|| &t[at..t.len() - left.len()])
    })
}

/// Lines of base64, as many as the shortest key has, which is one of Ed25519. An encrypted
/// one says how before them. In code and in JSON the lines may be in quotes, with `\n` at the end.
/// Only a key with an end may have them all on one, with spaces: words are base64 too.
fn is_key_body(body: &str, ends: bool) -> bool {
    let body = body.replace("\\n", "\n").replace("\\r", "\n");
    let lines = body.split(|c: char| if ends { c.is_whitespace() } else { c == '\n' });
    let lines = lines.map(|l| l.trim_matches(|c: char| c.is_whitespace() || "\"'`,;\\>#|".contains(c)));
    let is_base64 = |l: &str| l.bytes().all(base64);
    let mut lines = lines.filter(|l| !l.is_empty()).skip_while(|l| l.len() < 16 || !is_base64(l));
    lines.try_fold(0, |n, l| is_base64(l).then_some(n + l.len())).is_some_and(|n| n >= 64)
}

/// What the QR code of a second factor says. It ends with the quote it begins with, or
/// with a space.
fn one_time_code(t: &str) -> Option<&str> {
    t.match_indices("otpauth").find_map(|(at, _)| {
        let quote = t[..at].chars().next_back().filter(|c| "\"'`".contains(*c));
        let w = t[at..].split(|c: char| c.is_whitespace() || Some(c) == quote).next()?;
        let name = if w.starts_with("otpauth://") {
            "secret="
        } else if w.starts_with("otpauth-migration://") {
            "data="
        } else {
            return None;
        };
        // In the code of an app that makes them the value is not there.
        let mut values = w.split(['?', '&']).skip(1).filter_map(|p| p.strip_prefix(name));
        values.any(|v| v.bytes().take_while(|b| base64(*b) || *b == b'%').count() >= 8).then_some(w)
    })
}

/// Three parts, the first two being JSON.
fn is_session(w: &str) -> bool {
    let parts: Vec<&str> = w.split('.').collect();
    let [head, body, sign] = parts[..] else { return false };
    [head, body].iter().all(|p| p.len() >= 17 && p.starts_with("eyJ"))
        && sign.len() >= 20
        && parts.iter().all(|p| p.bytes().all(word))
}

/// scheme://user:password@host
fn has_password(w: &str) -> bool {
    let Some((scheme, rest)) = w.split_once("://") else { return false };
    if scheme.is_empty() || !scheme.bytes().all(|b| alnum(b) || b"+-.".contains(&b)) {
        return false;
    }
    let address = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let Some((user, host)) = address.rsplit_once('@') else { return false };
    let Some((name, password)) = user.split_once(':') else { return false };
    // Those of examples.
    let usual = ["password", "pass", "secret", "changeme"].iter().any(|p| password.eq_ignore_ascii_case(p));
    password.len() >= 4
        && !host.is_empty()
        && !usual
        && password != name
        && !password.contains(['$', '{', '<', '*', '%'])
}

/// The whole text, with the digits together or in groups as they are on the card.
fn is_card(t: &str) -> bool {
    if t.len() > 19 || !t.bytes().all(|b| b.is_ascii_digit() || b == b' ' || b == b'-') {
        return false;
    }
    let groups: Vec<usize> = t.split([' ', '-']).map(str::len).collect();
    let digits: Vec<u32> = t.bytes().filter(u8::is_ascii_digit).map(|b| u32::from(b - b'0')).collect();
    if digits.len() < 14 {
        return false;
    }
    let first = |n: usize| digits[..n].iter().fold(0, |all, d| all * 10 + d);
    let issued = match digits.len() {
        16 => {
            first(1) == 4
                || matches!(first(2), 51..=55 | 65)
                || matches!(first(3), 644..=649)
                || matches!(first(4), 2221..=2720 | 6011 | 3528..=3589)
        }
        15 => matches!(first(2), 34 | 37),
        14 => matches!(first(2), 36 | 38) || matches!(first(3), 300..=305),
        _ => false,
    };
    let shape = groups.len() == 1 || matches!(groups[..], [4, 4, 4, 4] | [4, 6, 5] | [4, 6, 4]);
    let double = |d: u32| if d > 4 { 2 * d - 9 } else { 2 * d };
    let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 0 { *d } else { double(*d) }).sum();
    issued && shape && sum.is_multiple_of(10) && digits[4..].iter().any(|d| *d != digits[4])
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    const HEX: &[u8] = b"0123456789abcdef";
    const CAPITALS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

    /// Made up here, and never whole in this file: those who look for keys left in the code
    /// would take them for real ones.
    fn random(n: usize, from: &[u8]) -> String {
        let mut x = 88_172_645_463_325_252_u64 ^ (n as u64) << 32 ^ from.len() as u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as usize
        };
        (0..n).map(|_| from[next() % from.len()] as char).collect()
    }

    fn sort(t: &str) -> Option<Sort> {
        find(t).map(|s| s.sort)
    }

    #[test]
    fn each_sort_of_key_is_recognized() {
        for (begins, set, least, _) in KEYS {
            let from = LETTERS.iter().copied().filter(|b| set(*b)).collect::<Vec<u8>>();
            let key = format!("{begins}{}", random(*least, &from));
            let found = find(&key).unwrap_or_else(|| panic!("{begins}"));
            assert_eq!((found.sort, found.lines), (Sort::Key, None), "{begins}");
            assert_eq!(found.tail.as_deref(), (key.len() >= 20).then(|| &key[key.len() - 4..]), "{begins}");
            assert_eq!(find(&format!("  {key}\n")), Some(found), "{begins}");
            // One less is something else.
            assert_eq!(find(&key[..key.len() - 1]), None, "{begins}");
        }
    }

    #[test]
    fn keys_inside_a_text_are_recognized() {
        let github = format!("ghp_{}", random(36, LETTERS));
        let part = |t: &str| find(t).map(|s| (s.sort, s.tail, s.lines));
        for (text, lines) in [
            (format!("export GITHUB_TOKEN={github}"), 1),
            (format!("api_key: \"sk_live_{}\"", random(24, LETTERS)), 1),
            (format!("curl -H 'Authorization: Bearer sk-ant-api03-{}' https://a.example", random(95, LETTERS)), 1),
            (format!("//registry.npmjs.org/:_authToken=npm_{}", random(36, LETTERS)), 1),
            (format!("# città\nname = uno\ntoken = {github}\n"), 3),
            (format!("db: postgres://app:{}@db.example.com/shop", random(16, LETTERS)), 1),
        ] {
            assert_eq!(part(&text), Some((Sort::Key, None, Some(lines))), "{text}");
        }
    }

    #[test]
    fn other_secrets_are_recognized() {
        let pem = |name: &str| format!("-----BEGIN {name}-----\n{}\n-----END {name}-----", random(300, LETTERS));
        let whole = Some(Secret { sort: Sort::Key, tail: None, lines: None });
        assert_eq!(find(&pem("OPENSSH PRIVATE KEY")), whole);
        assert_eq!(find(&pem("CERTIFICATE")), None);
        // Certificate and key are often in the same file.
        let both = format!("{}\n{}", pem("CERTIFICATE"), pem("PRIVATE KEY"));
        assert_eq!(find(&both).unwrap().lines, Some(6));

        assert_eq!(find(&format!("otpauth://totp/Example:me?secret={}", random(32, CAPITALS))), whole);
        // The end could be a part of the password.
        assert_eq!(find(&format!("ftp://someone:{}@h", random(16, LETTERS))), whole);
        let jwt = format!("eyJ{}.eyJ{}.{}", random(30, LETTERS), random(60, LETTERS), random(43, LETTERS));
        assert_eq!(find(&jwt).unwrap().tail.as_deref(), Some(&jwt[jwt.len() - 4..]));
    }

    #[test]
    fn a_second_factor_is_found_wherever_its_address_is() {
        let address = format!("otpauth://totp/Me:it's%20mine?secret={}&issuer=Me", random(32, CAPITALS));
        assert_eq!(find(&address).unwrap().lines, None);
        for text in [
            format!("OTP_URI=\"{}\"", address.replace('\'', "")),
            format!("OTP_URI={address}"),
            format!("uri: '{}'", address.replace('\'', "")),
            format!("{{\"uri\":\"{address}\",\"n\":1}}"),
            format!("url=(otpauth-migration://offline?data={})", random(40, LETTERS)),
        ] {
            assert_eq!(find(&text).map(|s| (s.sort, s.tail, s.lines)), Some((Sort::Key, None, Some(1))), "{text}");
        }
        for code in [
            "URI=\"otpauth://totp/Me\" # and then secret=x",
            "const u = \"otpauth://totp/account?secret=\" + userInput;",
            "const u = \"otpauth-migration://offline?metadata=none-of-them\";",
        ] {
            assert_eq!(find(code), None, "{code}");
        }
    }

    #[test]
    fn a_private_key_needs_its_body() {
        let (begin, end) = ("-----BEGIN PRIVATE KEY-----", "-----END PRIVATE KEY-----");
        let body = |n: usize| {
            let all = random(n, LETTERS);
            all.as_bytes().chunks(64).map(|l| str::from_utf8(l).unwrap()).collect::<Vec<_>>().join("\n")
        };
        let words = "// PrivateKeyParser accepts both encrypted and unencrypted keys in this format";
        assert_eq!(find(&format!("const START = \"{begin}\";\n{words}")), None);
        // On one line, as in a variable.
        assert!(find(&format!("KEY=\"{begin} {} {end}\"", body(128).replace('\n', " "))).is_some());
        let code =
            "fn is_pem(text: &str) -> bool {\n    text.trim().starts_with(BEGIN) && text.len() > 64\n}\n".repeat(3);
        for text in [
            format!("const BEGIN: &str = \"{begin}\";\n{code}"),
            format!("const BEGIN: &str = \"{begin}\";\nconst END: &str = \"{end}\";\n{code}"),
            format!("const BEGIN: &str = \"{begin}\";\n{code}const END: &str = \"{end}\";\n"),
            format!("{begin}\n{}\n{end}", body(60)),
            format!("{begin}\n{}\nand so on, for many more lines than these.", body(200)),
            format!("{begin}\n...\n{end}\n{code}"),
        ] {
            assert_eq!(find(&text), None, "{text}");
        }
        let encrypted = "Proc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,0123456789ABCDEF0123456789ABCDEF\n\n";
        for text in [
            // The shortest there is: Ed25519.
            format!("{begin}\n{}\n{end}", body(64)),
            format!("{begin}\r\n{}\r\n{end}", body(1600).replace('\n', "\r\n")),
            // Copied without its end.
            format!("{begin}\n{}", body(200)),
            // In a JSON file, in code, in YAML, and out of a web page.
            format!("{{\"private_key\": \"{begin}\\n{}\\n{end}\\n\"}}", body(1600).replace('\n', "\\n")),
            format!("k = \"{begin}\\n\" +\n  \"{}\\n\" +\n  \"{end}\"", body(300).replace('\n', "\\n\" +\n  \"")),
            format!("key: |\n  {begin}\n  {}\n  {end}\nother: 1", body(300).replace('\n', "\n  ")),
            format!("{begin} {} {end}", body(300).replace('\n', " ")),
            format!("-----BEGIN RSA PRIVATE KEY-----\n{encrypted}{}\n-----END RSA PRIVATE KEY-----", body(600)),
            format!("const BEGIN: &str = \"{begin}\";\n{code}\n{begin}\n{}\n{end}\n{code}", body(300)),
        ] {
            assert_eq!(sort(&text), Some(Sort::Key), "{text}");
        }
    }

    #[test]
    fn cards_are_recognized_alone() {
        for card in ["4539 1488 0343 6467", "3782 822463 10005", "5555555555554444", "4539-1488-0343-6467\n"] {
            let found = find(card).unwrap_or_else(|| panic!("{card}"));
            assert_eq!((found.sort, found.lines), (Sort::Card, None));
            assert_eq!(found.tail.as_deref(), Some(&card.trim()[card.trim().len() - 4..]));
        }
        for number in ["Card 4539 1488 0343 6467", "4539 1488 0343 6468", "1234 5678 9012 3456", "4000 0000 0000 0000"]
        {
            assert_eq!(sort(number), None, "{number}");
        }
    }

    #[test]
    fn ordinary_texts_are_left_alone() {
        let long = |n, from| random(n, from);
        let mut all: Vec<String> = [
            "AKIAIOSFODNN7EXAMPLE",
            "ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            "IT60X0542811101000000123456",
            "RSSMRA85T10A562S",
            "+39 333 123 4567",
            "978-3-16-148410-0",
            "9783161484100",
            "490154203237518",
            "356938035643809",
            "1Z999AA10123456784",
            "00340434161094042557",
            "4006381333931",
            "80380000301234567890",
            "123-4567890-1234567",
            "550e8400-e29b-41d4-a716-446655440000",
            "2026-12-24 18:30",
            "483920",
            "https://example.com/reset?token=abc",
            "https://example.com:8080/a@b",
            "https://medium.example/@someone/a-story",
            "mailto:a@b.example",
            "https://me@example.com/",
            "postgres://user:password@localhost/db",
            "postgres://postgres:postgres@localhost:5432/db",
            "postgres://user:${DB_PASS}@host/db",
            "-----BEGIN CERTIFICATE-----\nMIIB",
            "-----BEGIN PUBLIC KEY-----\nMIIB",
            "The line -----BEGIN PRIVATE KEY----- comes first",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl me",
            "skill-based-matching-for-everybody-and-everything-else",
            "sk-learn-pipeline",
            "The key AKIA is used by AWS",
            "hf_hub_download",
            "npm_config_registry",
            "xoxo-from-all-of-us-here-at-the-office",
            "192.168.178.24:8080",
            "dapixel",
            "eyJhbGciOiJIUzI1NiJ9",
            "Perché no? Più tardi, a metà città 😀",
        ]
        .map(String::from)
        .into();
        all.extend([
            long(40, HEX),
            long(64, HEX),
            long(32, HEX),
            format!("sha256:{}", long(64, HEX)),
            format!("sha512-{}==", long(86, LETTERS)),
            format!("data:image/png;base64,{}", long(400, LETTERS)),
        ]);
        for text in all {
            assert_eq!(find(&text), None, "{text}");
        }
    }

    #[test]
    fn a_document_is_not_looked_at() {
        let key = format!("ghp_{}", random(36, LETTERS));
        let text = |n: usize| format!("{key}\n{}", "a ".repeat(n / 2));
        assert!(find(&text(1000)).is_some());
        assert_eq!(find(&text(MOST)), None);
    }

    #[test]
    fn letters_of_more_bytes_do_no_harm() {
        let key = format!("ghp_{}", random(36, LETTERS));
        assert_eq!(find(&format!("è{key}è")).unwrap().lines, Some(1));
        assert_eq!(find("àèìòù àèìòù àèìòù"), None);
    }
}
