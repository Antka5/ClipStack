//! Several clips used together, as if they were a single copy.

use crate::{Kind, Representation};

/// What several clips add up to, known without reading what is in them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sum {
    /// Texts and links.
    pub texts: usize,
    /// Images and files.
    pub files: usize,
    pub pinned: usize,
    pub bytes: u64,
}

/// How several clips go on the pasteboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Together {
    /// Texts and links: a single text.
    Text,
    /// Images and files: files, as if they had been copied together in Finder.
    Files,
    /// Some of both do not go. Many apps take only the first thing they find, or only
    /// the texts, and what is missing would go unnoticed.
    Mixed,
    TooLarge,
}

impl Sum {
    pub fn add(&mut self, kind: Kind, pinned: bool, bytes: u64) {
        match kind {
            Kind::Text | Kind::Link => self.texts += 1,
            Kind::Image | Kind::File => self.files += 1,
        }
        self.pinned += usize::from(pinned);
        self.bytes += bytes;
    }

    pub fn count(&self) -> usize {
        self.texts + self.files
    }

    pub fn all_pinned(&self) -> bool {
        self.pinned == self.count()
    }

    pub fn together(&self, max_bytes: u64) -> Together {
        match (self.texts, self.files) {
            (1.., 1..) => Together::Mixed,
            _ if self.bytes > max_bytes => Together::TooLarge,
            (_, 0) => Together::Text,
            _ => Together::Files,
        }
    }
}

/// Puts a text under the others. One that was copied with the end of its last line
/// leaves no empty line behind.
pub fn add_text(all: &mut String, text: &str) {
    if !all.is_empty() && !all.ends_with('\n') {
        all.push('\n');
    }
    all.push_str(text);
}

/// Adds the items of a clip after those of the others.
pub fn add_items(all: &mut Vec<Representation>, clip: Vec<Representation>) {
    let first = all.last().map_or(0, |r| r.item + 1);
    all.extend(clip.into_iter().map(|r| Representation { item: first + r.item, ..r }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uti;

    #[test]
    fn only_clips_of_the_same_sort_go_together() {
        let sum = |kinds: &[Kind]| {
            let mut sum = Sum::default();
            kinds.iter().for_each(|k| sum.add(*k, false, 10));
            sum
        };
        use Kind::{File, Image, Link, Text};
        assert_eq!(sum(&[Text, Link, Text]).together(100), Together::Text);
        assert_eq!(sum(&[Image, File]).together(100), Together::Files);
        assert_eq!(sum(&[Text, Image]).together(100), Together::Mixed);
        assert_eq!(sum(&[File, Link]).together(100), Together::Mixed);
        assert_eq!(sum(&[Text, Text]).together(20), Together::Text);
        assert_eq!(sum(&[Text, Text]).together(19), Together::TooLarge);
        // Fewer clips would not help.
        assert_eq!(sum(&[Text, Image]).together(1), Together::Mixed);
    }

    #[test]
    fn pinned_means_all_of_them() {
        let mut sum = Sum::default();
        sum.add(Kind::Text, true, 1);
        assert!(sum.all_pinned());
        sum.add(Kind::File, false, 1);
        assert!(!sum.all_pinned());
        assert_eq!((sum.count(), sum.bytes), (2, 2));
    }

    #[test]
    fn texts_go_one_under_the_other() {
        let join = |texts: &[&str]| {
            let mut all = String::new();
            texts.iter().for_each(|t| add_text(&mut all, t));
            all
        };
        assert_eq!(join(&["uno", "due", "tre"]), "uno\ndue\ntre");
        assert_eq!(join(&["uno\n", "  due\r\n", "tre\n"]), "uno\n  due\r\ntre\n");
        assert_eq!(join(&["uno\n\n", "due"]), "uno\n\ndue", "an empty line that was copied stays");
    }

    #[test]
    fn items_keep_their_order() {
        let rep = |item, data: &str| Representation { item, uti: uti::FILE_URL.into(), data: data.into() };
        let mut all = Vec::new();
        add_items(&mut all, vec![rep(0, "a"), rep(1, "b")]);
        add_items(&mut all, vec![rep(0, "c"), rep(0, "d")]);
        add_items(&mut all, vec![rep(0, "e")]);
        assert_eq!(all, [rep(0, "a"), rep(1, "b"), rep(2, "c"), rep(2, "d"), rep(3, "e")]);
    }
}
