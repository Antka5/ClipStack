//! The search language: free words plus `app:` and `type:` filters.

use crate::{Kind, text::fold};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Folded words. A clip must contain all of them.
    pub terms: Vec<String>,
    /// Folded part of the source app name.
    pub app: Option<String>,
    pub kind: Option<Kind>,
}

impl Query {
    /// Accepts English and Italian keywords, and quotes for names with spaces:
    /// `app:"Google Chrome" tipo:immagini fattura`.
    pub fn parse(input: &str) -> Query {
        let mut q = Query::default();
        for word in split(input) {
            if let Some((key, value)) = word.split_once(':') {
                let value = fold(value.trim_matches('"'));
                match fold(key).as_str() {
                    "app" => {
                        q.app = (!value.is_empty()).then_some(value);
                        continue;
                    }
                    "type" | "tipo" => {
                        if let Some(kind) = kind_named(&value) {
                            q.kind = Some(kind);
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            let term = fold(word.trim_matches('"'));
            if !term.is_empty() {
                q.terms.push(term);
            }
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        *self == Query::default()
    }
}

fn kind_named(value: &str) -> Option<Kind> {
    Some(match value {
        "text" | "testo" | "testi" => Kind::Text,
        "link" | "links" | "url" => Kind::Link,
        "image" | "images" | "img" | "immagine" | "immagini" => Kind::Image,
        "file" | "files" => Kind::File,
        _ => return None,
    })
}

fn split(input: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in input.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            words.push(String::new());
        } else if let Some(w) = words.last_mut() {
            w.push(c);
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_words() {
        let q = Query::parse("  Fattura   Marzo ");
        assert_eq!(q.terms, ["fattura", "marzo"]);
        assert_eq!((q.app, q.kind), (None, None));
    }

    #[test]
    fn filters_in_both_languages() {
        let q = Query::parse("app:Safari tipo:immagini gatto");
        assert_eq!(q.app.as_deref(), Some("safari"));
        assert_eq!(q.kind, Some(Kind::Image));
        assert_eq!(q.terms, ["gatto"]);
        assert_eq!(Query::parse("type:link").kind, Some(Kind::Link));
    }

    #[test]
    fn quotes_keep_spaces() {
        let q = Query::parse("app:\"Google Chrome\" \"due parole\"");
        assert_eq!(q.app.as_deref(), Some("google chrome"));
        assert_eq!(q.terms, ["due parole"]);
    }

    #[test]
    fn unknown_filters_are_plain_text() {
        let q = Query::parse("https://example.com type:boh 12:30");
        assert_eq!(q.terms, ["https://example.com", "type:boh", "12:30"]);
        assert_eq!(q.kind, None);
    }

    #[test]
    fn unfinished_input_matches_everything() {
        assert!(Query::parse("").is_empty());
        assert!(Query::parse("app:").is_empty());
        assert!(Query::parse("\"").is_empty());
    }
}
