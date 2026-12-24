//! Puts together the text of a picture that was read in pieces.
//!
//! macOS shrinks a picture before it looks for text, so in a large one it misses
//! small letters, or all of them. Pieces of a thousand pixels are read well. A
//! reading of the whole picture adds the texts that are too large for a piece.

/// The longest side that is read well in one go, in pixels.
const SIDE: f64 = 1000.0;
/// How far a piece goes into the ones around it, so that what is between two of them
/// is whole in one.
const SHARED: f64 = 100.0;

/// A rectangle, in pixels from the top left corner of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    fn middle(&self) -> (f64, f64) {
        ((self.left + self.right) / 2.0, (self.top + self.bottom) / 2.0)
    }

    fn holds(&self, (x, y): (f64, f64)) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    /// Whether they are mostly in the same place.
    fn covers(&self, other: &Area) -> bool {
        let width = self.right.min(other.right) - self.left.max(other.left);
        let height = self.bottom.min(other.bottom) - self.top.max(other.top);
        let least = (self.width() * self.height()).min(other.width() * other.height());
        width > 0.0 && height > 0.0 && width * height > least / 2.0
    }

    /// Whether two lines are at the same height.
    fn beside(&self, other: &Area) -> bool {
        (self.middle().1 - other.middle().1).abs() < self.height().min(other.height()) / 2.0
    }
}

/// A line of text and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub area: Area,
}

/// A part of a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// What to read.
    pub area: Area,
    /// Only what has its middle here counts, or it would be there twice.
    own: Area,
    row: u32,
    column: u32,
}

/// The pieces to read besides the whole picture, row by row. None if it is small.
pub fn pieces(width: u32, height: u32) -> Vec<Piece> {
    let (w, h) = (f64::from(width), f64::from(height));
    if w <= SIDE && h <= SIDE {
        return Vec::new();
    }
    let count = |side: f64| if side <= SIDE { 1 } else { (side / (SIDE - 2.0 * SHARED)).ceil() as u32 };
    let (columns, rows) = (count(w), count(h));
    let cut = |side: f64, at: u32, of: u32| side * f64::from(at) / f64::from(of);
    let piece = |row, column| {
        let own = Area {
            left: cut(w, column, columns),
            top: cut(h, row, rows),
            right: cut(w, column + 1, columns),
            bottom: cut(h, row + 1, rows),
        };
        let area = Area {
            left: (own.left - SHARED).max(0.0),
            top: (own.top - SHARED).max(0.0),
            right: (own.right + SHARED).min(w),
            bottom: (own.bottom + SHARED).min(h),
        };
        Piece { area, own, row, column }
    };
    (0..rows).flat_map(|r| (0..columns).map(move |c| (r, c))).map(|(r, c)| piece(r, c)).collect()
}

/// All the lines, each one once, from the top. `parts` are in the order of `pieces`.
pub fn merge(whole: Vec<Line>, parts: Vec<(Piece, Vec<Line>)>) -> Vec<Line> {
    if parts.is_empty() {
        return whole;
    }
    // Each with the last piece it was seen in.
    let mut lines: Vec<(Line, Piece)> = Vec::new();
    for (piece, found) in parts {
        for line in found.into_iter().filter(|l| piece.own.holds(l.area.middle())) {
            let goes_on = |(before, p): &(Line, Piece)| {
                (p.row, p.column + 1) == (piece.row, piece.column)
                    && before.area.beside(&line.area)
                    // The letter on the edge is cut, and may be missing.
                    && before.area.right > p.area.right - before.area.height()
                    && line.area.left < piece.area.left + line.area.height()
            };
            let before = lines.iter_mut().find(|l| goes_on(l));
            match before.and_then(|b| Some((join(&b.0.text, &line.text)?, b))) {
                Some((text, before)) => {
                    let (a, b) = (before.0.area, line.area);
                    let area =
                        Area { left: a.left, top: a.top.min(b.top), right: b.right, bottom: a.bottom.max(b.bottom) };
                    *before = (Line { text, area }, piece);
                }
                None => lines.push((line, piece)),
            }
        }
    }

    // A piece sees letters better, unless they are so large that it cuts them.
    let mut taken = vec![false; whole.len()];
    let mut out: Vec<Line> = Vec::new();
    for (line, _) in lines {
        let same: Vec<usize> = (0..whole.len()).filter(|i| whole[*i].area.covers(&line.area)).collect();
        let wide: f64 = same.iter().map(|i| whole[*i].area.width()).sum();
        let tall = same.iter().map(|i| whole[*i].area.height()).fold(0.0, f64::max);
        if line.area.width() >= wide * 0.9 && line.area.height() >= tall * 0.5 {
            same.iter().for_each(|i| taken[*i] = true);
            out.push(line);
        }
    }
    out.extend(whole.into_iter().zip(taken).filter(|(_, taken)| !taken).map(|(line, _)| line));
    in_reading_order(out)
}

/// From the top, and from the left where several are side by side.
fn in_reading_order(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by(|a, b| a.area.middle().1.total_cmp(&b.area.middle().1));
    let mut start = 0;
    while start < lines.len() {
        let first = lines[start].area;
        let end = lines[start..].iter().position(|l| !l.area.beside(&first)).map_or(lines.len(), |n| start + n);
        lines[start..end].sort_by(|a, b| a.area.left.total_cmp(&b.area.left));
        start = end;
    }
    lines
}

/// Two parts of a line that share some of it: "one two thr" and "wo three" make
/// "one two three". Nothing if they share too little to tell.
fn join(before: &str, after: &str) -> Option<String> {
    /// More letters than there are in what two pieces share.
    const LOOK: usize = 60;
    const LEAST: usize = 3;
    let (before, after): (Vec<char>, Vec<char>) = (before.chars().collect(), after.chars().collect());
    let from = before.len().saturating_sub(LOOK);
    let (tail, head) = (&before[from..], &after[..after.len().min(LOOK)]);
    let shared = |a: usize, b: usize| tail[a..].iter().zip(&head[b..]).take_while(|(x, y)| x == y).count();
    let starts = (0..tail.len()).flat_map(|a| (0..head.len()).map(move |b| (a, b)));
    // The longest, and of these the one closest to where the second part begins.
    let (_, a, b) = starts
        .map(|(a, b)| (shared(a, b), a, b))
        .max_by_key(|(length, _, b)| (*length, std::cmp::Reverse(*b)))
        .filter(|(length, ..)| *length >= LEAST.min(tail.len()).min(head.len()))?;
    Some(before[..from + a].iter().chain(&after[b..]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, left: f64, top: f64, right: f64, bottom: f64) -> Line {
        Line { text: text.into(), area: Area { left, top, right, bottom } }
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn small_pictures_are_read_in_one_go() {
        assert!(pieces(1000, 1000).is_empty());
        assert!(merge(vec![], vec![]).is_empty());
        let as_found = vec![line("b", 0.0, 50.0, 9.0, 60.0), line("a", 0.0, 0.0, 9.0, 10.0)];
        assert_eq!(merge(as_found.clone(), vec![]), as_found);
    }

    #[test]
    fn pieces_cover_the_picture_and_are_never_too_large() {
        for (w, h) in [(1001, 20), (2560, 1440), (900, 12_000), (6016, 3384), (1, 5000)] {
            let all = pieces(w, h);
            let own: f64 = all.iter().map(|p| p.own.width() * p.own.height()).sum();
            assert!((own - f64::from(w) * f64::from(h)).abs() < 1.0, "{w} × {h}");
            let inside =
                |a: &Area| a.left >= 0.0 && a.top >= 0.0 && a.right <= f64::from(w) && a.bottom <= f64::from(h);
            assert!(all.iter().all(|p| inside(&p.area) && p.area.width() <= SIDE && p.area.height() <= SIDE));
        }
        assert_eq!(pieces(2560, 1440).len(), 8);
        assert_eq!(pieces(900, 12_000).len(), 15);
    }

    #[test]
    fn parts_of_a_line_are_joined() {
        assert_eq!(join("one two thr", "wo three").as_deref(), Some("one two three"));
        // The letters on the edges are cut, and read as something else.
        assert_eq!(join("lampada 12 finest|", "ı2 finestra e treno").as_deref(), Some("lampada 12 finestra e treno"));
        assert_eq!(join("会議は木曜日の午", "日の午後三時に").as_deref(), Some("会議は木曜日の午後三時に"));
        assert_eq!(join("abc", "xyz"), None);
        assert_eq!((join("", "abc"), join("abc", "")), (None, None));
    }

    #[test]
    fn a_line_over_three_pieces_is_there_once() {
        let all = pieces(2400, 600);
        assert_eq!(all.len(), 3);
        let parts = vec![
            (all[0], vec![line("alpha beta gam", 300.0, 100.0, 895.0, 120.0), line("left", 10.0, 300.0, 60.0, 320.0)]),
            (all[1], vec![line("ta gamma delta eps", 702.0, 101.0, 1698.0, 121.0)]),
            // The end of the one on the left is only in what is shared.
            (
                all[2],
                vec![line("lta epsilon", 1502.0, 100.0, 1800.0, 120.0), line("dge", 1500.0, 300.0, 1560.0, 320.0)],
            ),
        ];
        assert_eq!(texts(&merge(vec![], parts)), ["alpha beta gamma delta epsilon", "left"]);
    }

    #[test]
    fn what_cannot_be_joined_is_kept() {
        let all = pieces(1600, 600);
        let parts = vec![
            (all[0], vec![line("1111", 500.0, 100.0, 898.0, 120.0)]),
            (all[1], vec![line("2222", 702.0, 100.0, 1100.0, 120.0)]),
        ];
        assert_eq!(texts(&merge(vec![], parts)), ["1111", "2222"]);
    }

    #[test]
    fn large_texts_come_from_the_whole_picture_and_small_ones_from_the_pieces() {
        let all = pieces(1600, 1600);
        let whole = vec![
            line("SALE", 100.0, 100.0, 1500.0, 600.0),
            line("smoll text", 100.0, 1000.0, 300.0, 1015.0),
            line("only here", 100.0, 1200.0, 300.0, 1215.0),
        ];
        let parts = vec![
            (all[0], vec![line("SAI", 100.0, 100.0, 895.0, 500.0)]),
            (
                all[2],
                vec![line("small text", 101.0, 1001.0, 299.0, 1014.0), line("tiny", 100.0, 1300.0, 140.0, 1309.0)],
            ),
        ];
        assert_eq!(texts(&merge(whole, parts)), ["SALE", "small text", "only here", "tiny"]);
    }

    #[test]
    fn lines_side_by_side_go_from_the_left() {
        let all = pieces(1600, 600);
        let parts = vec![
            (all[0], vec![line("below", 10.0, 140.0, 90.0, 160.0), line("left", 10.0, 102.0, 90.0, 122.0)]),
            (all[1], vec![line("right", 1200.0, 100.0, 1290.0, 120.0)]),
        ];
        assert_eq!(texts(&merge(vec![], parts)), ["left", "right", "below"]);
    }
}
