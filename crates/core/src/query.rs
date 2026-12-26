//! The search language: free words plus `app:`, `type:` and `date:` filters.

use crate::{Kind, text::fold};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Folded words, each once. A clip must contain all of them.
    pub terms: Vec<String>,
    /// Folded part of the source app name.
    pub app: Option<String>,
    pub kind: Option<Kind>,
    pub days: Option<Days>,
}

/// Some days of the calendar, where the Mac is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Days {
    /// The one that many days ago.
    Ago(u32),
    /// Today and that many days before it.
    Last(u32),
    /// A date with some parts left open, the way `LIKE` wants it: `2026-12-__`.
    On(String),
}

impl Query {
    /// Accepts the keywords of every language of the interface, and quotes for
    /// names with spaces: `app:"Google Chrome" tipo:immagini fattura`.
    pub fn parse(input: &str) -> Query {
        Query::parse_dated(input, false)
    }

    /// The same, where people may write the month before the day.
    pub fn parse_dated(input: &str, month_first: bool) -> Query {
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
                    k if DATE.contains(&k) => {
                        if let Some(days) = days_named(&value).or_else(|| date(&value, month_first)) {
                            q.days = Some(days);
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
        // A pasted page has the same ones hundreds of times, and each is work for every row.
        let mut seen = HashSet::new();
        q.terms.retain(|t| seen.insert(t.clone()));
        q
    }

    /// What was typed, with this date in place of the one it may already have.
    pub fn redated(input: &str, date: &str) -> String {
        let mut words = vec![date.to_string()];
        words.extend(split(input).into_iter().filter(|w| Query::parse(w).days.is_none()));
        words.join(" ")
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

const DATE: [&str; 6] = ["date", "data", "datum", "fecha", "日付", "日期"];
#[rustfmt::skip]
const TODAY: [&str; 12] = [
    "today", "oggi", "heute", "hoy", "aujourd'hui", "aujourd’hui", "vandaag", "dzisiaj", "dzis", "hoje", "今日", "今天",
];
#[rustfmt::skip]
const YESTERDAY: [&str; 10] = [
    "yesterday", "ieri", "gestern", "ayer", "hier", "gisteren", "wczoraj", "ontem", "昨日", "昨天",
];
const WEEK: [&str; 8] = ["week", "settimana", "woche", "semana", "semaine", "tydzien", "週", "周"];
const MONTH: [&str; 8] = ["month", "mese", "monat", "mes", "mois", "maand", "miesiac", "月"];

fn days_named(value: &str) -> Option<Days> {
    let all =
        [(Days::Ago(0), &TODAY[..]), (Days::Ago(1), &YESTERDAY), (Days::Last(7), &WEEK), (Days::Last(30), &MONTH)];
    all.into_iter().find(|(_, names)| names.contains(&value)).map(|(days, _)| days)
}

/// A date as people write it, also in part: `24/12`, `24.12.26`, `2026-12`, `24`.
fn date(value: &str, month_first: bool) -> Option<Days> {
    const BETWEEN: [char; 7] = ['/', '-', '.', '年', '月', '日', '号'];
    let numbers: Option<Vec<u32>> = value.trim_end_matches(BETWEEN).split(BETWEEN).map(|p| p.parse().ok()).collect();
    let is_year = |n: u32| n > 31;
    // Whichever cannot be a month is the day.
    let pair = |a, b| if a > 12 || b <= 12 && !month_first { (b, a) } else { (a, b) };
    // Zero is a part left open.
    let (year, (month, day)) = match numbers?[..] {
        [y] if is_year(y) => (y, (0, 0)),
        [d] => (0, (0, d)),
        [y, m] | [m, y] if is_year(y) => (y, (m, 0)),
        [a, b] => (0, pair(a, b)),
        [y, m, d] if is_year(y) => (y, (m, d)),
        [a, b, y] => (if y < 100 { 2000 + y } else { y }, pair(a, b)),
        _ => return None,
    };
    let part = |n: u32, digits: usize| if n == 0 { "_".repeat(digits) } else { format!("{n:0digits$}") };
    let known = (year == 0 || (1970..=9999).contains(&year)) && month <= 12 && day <= 31;
    known.then(|| Days::On([part(year, 4), part(month, 2), part(day, 2)].join("-")))
}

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
    fn a_word_counts_once() {
        assert_eq!(Query::parse("Perché no perche NO \"no\"").terms, ["perche", "no"]);
        assert_eq!(Query::parse(&"a ".repeat(5_000)).terms, ["a"]);
    }

    #[test]
    fn keywords_are_folded() {
        let types = TYPE.iter().chain(&TEXT).chain(&LINK).chain(&IMAGE).chain(&FILE);
        for k in types.chain(&DATE).chain(&TODAY).chain(&YESTERDAY).chain(&WEEK).chain(&MONTH) {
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
    fn days_in_every_language() {
        for (q, days) in [
            ("date:today", Days::Ago(0)),
            ("date:Aujourd’hui", Days::Ago(0)),
            ("data:ieri", Days::Ago(1)),
            ("Datum:Woche", Days::Last(7)),
            ("data:tydzień", Days::Last(7)),
            ("data:mês", Days::Last(30)),
            ("日付：昨日", Days::Ago(1)),
        ] {
            assert_eq!(Query::parse(q), Query { days: Some(days), ..Default::default() }, "{q}");
        }
    }

    #[test]
    fn dates_as_people_write_them() {
        let days = |value: &str, month_first| match Query::parse_dated(&format!("data:{value}"), month_first).days {
            Some(Days::On(days)) => days,
            other => format!("{other:?}"),
        };
        for (value, expected) in [
            ("24/12", "____-12-24"),
            ("24.12.", "____-12-24"),
            ("12/24", "____-12-24"),
            ("24/12/26", "2026-12-24"),
            ("24-12-2026", "2026-12-24"),
            ("2026-12-24", "2026-12-24"),
            ("2026年12月24日", "2026-12-24"),
            ("2026-12", "2026-12-__"),
            ("12/2026", "2026-12-__"),
            ("2026", "2026-__-__"),
            ("24", "____-__-24"),
        ] {
            assert_eq!([days(value, false), days(value, true)], [expected; 2], "{value}");
        }
        // Only the habits of the place can tell.
        assert_eq!([days("3/4", false), days("3/4", true)], ["____-04-03", "____-03-04"]);
        assert_eq!([days("3/4/26", false), days("3/4/26", true)], ["2026-04-03", "2026-03-04"]);
        for value in ["", "24/13/2026", "32/12", "202", "1/2/3/4", "image/png;base64", "\"24 dicembre\"", "1e3"] {
            assert_eq!(Query::parse(&format!("data:{value}")).days, None, "{value}");
        }
    }

    #[test]
    fn a_new_date_takes_the_place_of_the_old_one() {
        assert_eq!(Query::redated("", "data:ieri"), "data:ieri");
        assert_eq!(Query::redated("app:\"Google Chrome\" data:3/4 fattura", "data:ieri"), {
            "data:ieri app:\"Google Chrome\" fattura"
        });
    }

    #[test]
    fn quotes_keep_spaces() {
        let q = Query::parse("app:\"Google Chrome\" \"due parole\"");
        assert_eq!(q.app.as_deref(), Some("google chrome"));
        assert_eq!(q.terms, ["due parole"]);
    }

    #[test]
    fn unknown_filters_are_plain_text() {
        let q = Query::parse("https://example.com type:boh 12:30 data:image/png");
        assert_eq!(q.terms, ["https://example.com", "type:boh", "12:30", "data:image/png"]);
        assert_eq!((q.kind, q.days), (None, None));
    }

    #[test]
    fn unfinished_input_matches_everything() {
        for q in ["", "app:", "\""] {
            assert_eq!(Query::parse(q), Query::default(), "{q}");
        }
    }
}
