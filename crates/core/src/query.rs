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
    /// Accepts the keywords of every language of the interface, and quotes for
    /// names with spaces: `app:"Google Chrome" tipo:immagini fattura`.
    pub fn parse(input: &str) -> Query {
        let mut q = Query::default();
        for word in split(input) {
            // The second one is what Chinese and Japanese keyboards type.
            if let Some((key, value)) = word.split_once([':', '：']) {
                let value = fold(value.trim_matches('"'));
                match fold(key).as_str() {
                    "app" => {
                        q.app = (!value.is_empty()).then_some(value);
                        continue;
                    }
                    k if TYPE.contains(&k) => {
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

/// Keywords are written the way `fold` leaves them: lowercase, no accents.
const TYPE: [&str; 6] = ["type", "tipo", "typ", "soort", "種類", "类型"];
#[rustfmt::skip]
const TEXT: [&str; 13] = [
    "text", "texts", "testo", "testi", "texte", "textes", "texto", "textos", "tekst", "teksten", "teksty",
    "テキスト", "文本",
];
const LINK: [&str; 10] = ["link", "links", "url", "enlace", "enlaces", "lien", "liens", "linki", "リンク", "链接"];
#[rustfmt::skip]
const IMAGE: [&str; 17] = [
    "image", "images", "img", "immagine", "immagini", "bild", "bilder", "imagen", "imagenes", "imagem", "imagens",
    "afbeelding", "afbeeldingen", "obraz", "obrazy", "画像", "图片",
];
#[rustfmt::skip]
const FILE: [&str; 16] = [
    "file", "files", "datei", "dateien", "archivo", "archivos", "fichier", "fichiers", "bestand", "bestanden",
    "plik", "pliki", "arquivo", "arquivos", "ファイル", "文件",
];

fn kind_named(value: &str) -> Option<Kind> {
    let all = [(Kind::Text, &TEXT[..]), (Kind::Link, &LINK), (Kind::Image, &IMAGE), (Kind::File, &FILE)];
    all.into_iter().find(|(_, names)| names.contains(&value)).map(|(kind, _)| kind)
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
    fn keywords_are_folded() {
        for k in TYPE.iter().chain(&TEXT).chain(&LINK).chain(&IMAGE).chain(&FILE) {
            assert_eq!(fold(k), *k);
        }
    }

    #[test]
    fn filters_in_every_language() {
        for (q, kind) in [
            ("typ:Bilder", Kind::Image),
            ("tipo:imágenes", Kind::Image),
            ("type:fichiers", Kind::File),
            ("soort:tekst", Kind::Text),
            ("typ:linki", Kind::Link),
            ("種類：画像", Kind::Image),
            ("类型：文件", Kind::File),
        ] {
            assert_eq!(Query::parse(q), Query { kind: Some(kind), ..Default::default() }, "{q}");
        }
        assert_eq!(Query::parse("app：Safari").app.as_deref(), Some("safari"));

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
