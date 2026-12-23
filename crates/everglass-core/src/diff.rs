//! What changed between two texts, line by line.

use std::ops::Range;
use std::sync::Arc;

use peniko::Color;

use crate::app::Env;
use crate::el::{Align, El, Span, code, col, feed, rich, row, text};
use crate::theme::Theme;

/// More changes than this are not looked at one by one: what is between the first and the last is then shown as replaced.
const MOST: usize = 1500;

/// What a line of a [`Diff`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// It is in both texts.
    Same,
    /// Only the new text has it.
    Added,
    /// Only the old text has it.
    Removed,
    /// So many lines that are in both were left out here.
    Skipped(usize),
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    how: Changed,
    /// Its numbers in the old and in the new text, from 1.
    old: usize,
    new: usize,
    /// Where it is in the text that is shown, without its sign.
    at: Range<usize>,
    /// The part that is unlike the line it took the place of, in bytes of the line.
    part: Range<usize>,
}

/// The difference between two texts. Making one takes time when they are long, so keep it. Cheap to clone.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    /// As it is shown and copied: each line after a sign and a space.
    shown: Arc<str>,
    lines: Arc<[Line]>,
    /// Which lines stand beside each other: of the old text and of the new.
    pairs: Arc<[[Option<usize>; 2]]>,
}

/// The colour of what was added or removed.
fn color(t: &Theme, how: Changed) -> Option<Color> {
    match how {
        Changed::Added if t.dark => Some(Color::from_rgb8(63, 185, 80)),
        Changed::Added => Some(Color::from_rgb8(26, 127, 55)),
        Changed::Removed => Some(t.danger),
        _ => None,
    }
}

impl Diff {
    /// Compares two texts. Only the lines that changed and `around` before and after each are kept, or all with `None`.
    pub fn new(old: &str, new: &str, around: Option<usize>) -> Self {
        let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let mut all: Vec<(Changed, usize, usize)> = Vec::new();
        let (mut i, mut j) = (0, 0);
        for (x, y) in same(&a, &b).into_iter().chain([(a.len(), b.len())]) {
            // What was removed comes before what took its place.
            all.extend((i..x).map(|i| (Changed::Removed, i, j)));
            all.extend((j..y).map(|j| (Changed::Added, x, j)));
            if x < a.len() && y < b.len() {
                all.push((Changed::Same, x, y));
            }
            (i, j) = (x + 1, y + 1);
        }
        if let Some(around) = around {
            all = near(&all, around);
        }
        let mut shown = String::new();
        let mut lines: Vec<Line> = Vec::new();
        for (how, old, new) in all {
            if !lines.is_empty() {
                shown.push('\n');
            }
            let (sign, words) = match how {
                Changed::Same => ("  ", b[new]),
                Changed::Added => ("+ ", b[new]),
                Changed::Removed => ("- ", a[old]),
                Changed::Skipped(n) => ("⋯ ", &*n.to_string()),
            };
            shown.push_str(sign);
            let start = shown.len();
            shown.push_str(words);
            lines.push(Line { how, old: old + 1, new: new + 1, at: start..shown.len(), part: 0..0 });
        }
        parts(&shown, &mut lines);
        let pairs = beside(&lines).into();
        Self { shown: shown.into(), lines: lines.into(), pairs }
    }

    /// What each line is, and its words.
    pub fn lines(&self) -> impl ExactSizeIterator<Item = (Changed, &str)> + '_ {
        self.lines.iter().map(|l| (l.how, &self.shown[l.at.clone()]))
    }
    /// How many lines were added and how many removed.
    pub fn count(&self) -> (usize, usize) {
        let of = |how| self.lines.iter().filter(|l| l.how == how).count();
        (of(Changed::Added), of(Changed::Removed))
    }

    /// Both texts in one, with the numbers of their lines, a sign before each that changed, and the part of it that did in
    /// a stronger colour. It can be selected and copied, and scrolls in the room it is given.
    #[track_caller]
    pub fn view<M: 'static>(&self, env: &Env, label: impl Into<String>) -> El<M> {
        let t = env.theme;
        let color = move |how| color(&t, how);
        let wide = self.lines.last().map_or(1, |l| l.old.max(l.new)).to_string().len();
        let (numbers, fills, words) = (self.lines.clone(), self.lines.clone(), self.lines.clone());
        code(self.shown.clone())
            .label(label)
            .numbered(wide * 2 + 1, move |i| {
                let l = &numbers[i];
                let old = if matches!(l.how, Changed::Same | Changed::Removed) { l.old.to_string() } else { String::new() };
                let new = if matches!(l.how, Changed::Same | Changed::Added) { l.new.to_string() } else { String::new() };
                format!("{old:>wide$} {new:>wide$}")
            })
            .line_fill(move |i| Some(color(fills[i].how)?.with_alpha(0.12)))
            .highlight(move |i, line| {
                let l = &words[i];
                // The sign and the space after it.
                let sign = line.len() - l.at.len();
                let part = l.part.start + sign..l.part.end + sign;
                let (before, rest) = line.split_at(part.start);
                let (changed, after) = rest.split_at(part.len());
                match color(l.how) {
                    Some(c) if !part.is_empty() => {
                        vec![Span::new(before), Span::new(changed).behind(c.with_alpha(0.25)), Span::new(after)]
                    }
                    None if l.how != Changed::Same => vec![Span::new(line).color(t.muted)],
                    _ => vec![Span::new(line)],
                }
            })
    }

    /// The old text at the start and the new one beside it, each line next to the one that took its place. Long lines wrap,
    /// and both scroll as one in the room they are given. Where that is narrow, [`view`](Self::view) is easier to read.
    #[track_caller]
    pub fn side_by_side<M: 'static>(&self, env: &Env, label: impl Into<String>) -> El<M> {
        let (t, diff) = (env.theme, self.clone());
        let wide = self.lines.last().map_or(1, |l| l.old.max(l.new)).to_string().len();
        let size = 13.0;
        feed(self.pairs.len(), size * 1.5 * env.text_scale, move |i| {
            let pair = diff.pairs[i];
            if let [Some(at), _] = pair
                && matches!(diff.lines[at].how, Changed::Skipped(_))
            {
                return row().w_full().px(10.0).child(
                    text(&diff.shown[diff.lines[at].at.start - "⋯ ".len()..diff.lines[at].at.end]).mono().font_size(size).color(t.muted),
                );
            }
            let half = |side: usize| {
                let half = row().share(1.0).align(Align::Stretch).px(10.0).gap(8.0);
                // Where the other text has a line and this one has none.
                let Some(at) = pair[side] else { return half.fill(t.text.with_alpha(0.04)) };
                let l = &diff.lines[at];
                let (number, sign) = match l.how {
                    Changed::Removed => (l.old, '-'),
                    Changed::Added => (l.new, '+'),
                    _ => (if side == 0 { l.old } else { l.new }, ' '),
                };
                let words = &diff.shown[l.at.clone()];
                let (before, rest) = words.split_at(l.part.start);
                let (changed, after) = rest.split_at(l.part.len());
                let color = color(&t, l.how);
                let spans = match color {
                    Some(c) if !changed.is_empty() => {
                        vec![Span::new(before), Span::new(changed).behind(c.with_alpha(0.25)), Span::new(after)]
                    }
                    _ => vec![Span::new(words)],
                };
                let number = text(format!("{number:>wide$} {sign}")).mono().font_size(size).fixed().no_wrap().color(t.muted);
                let half = half.child(number).child(rich(spans).mono().font_size(size).grow());
                match color {
                    Some(c) => half.fill(c.with_alpha(0.12)),
                    None => half,
                }
            };
            row().w_full().align(Align::Stretch).child(half(0)).child(col().fixed().w(1.0).fill(t.border)).child(half(1))
        })
        .label(label)
    }
}

/// Puts the lines of the old text beside those of the new one.
fn beside(lines: &[Line]) -> Vec<[Option<usize>; 2]> {
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let run = |from: usize, how| lines[from..].iter().take_while(|l| l.how == how).count();
        let removed = run(i, Changed::Removed);
        let added = run(i + removed, Changed::Added);
        if removed + added == 0 {
            out.push([Some(i), Some(i)]);
        }
        out.extend((0..removed.max(added)).map(|k| [(k < removed).then_some(i + k), (k < added).then_some(i + removed + k)]));
        i += (removed + added).max(1);
    }
    out
}

/// The pairs of lines that both have, in order: the most there can be, after E. Myers, "An O(ND) Difference Algorithm and
/// Its Variations", 1986.
fn same(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (mid_a, mid_b) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let mut out: Vec<(usize, usize)> = (0..start).map(|i| (i, i)).collect();
    out.extend(middle(mid_a, mid_b).into_iter().map(|(i, j)| (i + start, j + start)));
    out.extend((0..end).map(|i| (a.len() - end + i, b.len() - end + i)));
    out
}

fn middle(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    if n == 0 || m == 0 {
        return Vec::new();
    }
    // How far each diagonal got, after each number of changes. Diagonal k of step d is at k + d.
    let mut steps: Vec<Vec<isize>> = Vec::new();
    let reach = |last: &[isize], d: isize, k: isize| {
        // The step before has the diagonals from 1 - d to d - 1.
        let of = |k: isize| last.get((k + d - 1) as usize).copied().filter(|_| k + d > 0).unwrap_or(-1);
        if d == 0 { 0 } else { (of(k - 1) + 1).max(of(k + 1)) }
    };
    'found: for d in 0..=(n + m) {
        if d as usize > MOST {
            return Vec::new();
        }
        let mut now = Vec::with_capacity(2 * d as usize + 1);
        for k in -d..=d {
            let mut x = if (k + d) % 2 == 0 { reach(steps.last().map_or(&[], Vec::as_slice), d, k) } else { -1 };
            if x > n || x - k > m || x - k < 0 {
                x = -1;
            }
            while x >= 0 && x < n && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            now.push(x);
            if x == n && x - k == m {
                steps.push(now);
                break 'found;
            }
        }
        steps.push(now);
    }
    // Back from the end, over the lines that are the same.
    let mut out = Vec::new();
    let (mut x, mut k) = (n, n - m);
    for d in (0..steps.len() as isize).rev() {
        let last: &[isize] = if d == 0 { &[] } else { &steps[d as usize - 1] };
        let from = reach(last, d, k);
        while x > from {
            x -= 1;
            out.push((x as usize, (x - k) as usize));
        }
        if d > 0 {
            let right = k + d - 2 >= 0 && last.get((k + d - 2) as usize).is_some_and(|v| *v >= 0 && v + 1 == from);
            (x, k) = if right { (from - 1, k - 1) } else { (from, k + 1) };
        }
    }
    out.reverse();
    out
}

/// Only what is near a change.
fn near(all: &[(Changed, usize, usize)], around: usize) -> Vec<(Changed, usize, usize)> {
    let mut keep = vec![false; all.len()];
    let mut until = 0;
    for (i, _) in all.iter().enumerate().filter(|(_, l)| l.0 != Changed::Same) {
        let to = (i + around + 1).min(all.len());
        keep[i.saturating_sub(around).max(until)..to].fill(true);
        until = to;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let run = keep[i..].iter().take_while(|k| **k == keep[i]).count();
        // A single line is as short as saying that one was left out.
        if keep[i] || run == 1 {
            out.extend_from_slice(&all[i..i + run]);
        } else {
            out.push((Changed::Skipped(run), all[i].1, all[i].2));
        }
        i += run;
    }
    out
}

/// Finds what differs inside of lines that took the place of others.
fn parts(shown: &str, lines: &mut [Line]) {
    let mut i = 0;
    while i < lines.len() {
        let run = |from: usize, how| lines[from..].iter().take_while(|l| l.how == how).count();
        let removed = run(i, Changed::Removed);
        let added = run(i + removed, Changed::Added);
        if removed == added {
            for k in i..i + removed {
                let (a, b) = (&shown[lines[k].at.clone()], &shown[lines[k + removed].at.clone()]);
                let start: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
                let ends = a[start..].chars().rev().zip(b[start..].chars().rev());
                let end: usize = ends.take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
                // Lines with little in common are other lines.
                if (start + end) * 3 >= a.len().max(b.len()) {
                    let (a, b) = (start..a.len() - end, start..b.len() - end);
                    (lines[k].part, lines[k + removed].part) = (a, b);
                }
            }
        }
        i += (removed + added).max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_texts_can_be_read_from_their_difference_and_nothing_shorter_would_do() {
        // Numbers that look random and are the same each time.
        let mut seed = 7_u32;
        let mut next = move |most: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % most
        };
        for round in 0..2000 {
            let mut text = || (0..next(12)).map(|_| ["a", "b", "c", "d"][next(4) as usize]).collect::<Vec<_>>();
            let (a, b) = (text(), text());
            let diff = Diff::new(&a.join("\n"), &b.join("\n"), None);
            let without = |how| diff.lines().filter(|l| l.0 != how).map(|l| l.1).collect::<Vec<_>>();
            assert_eq!(without(Changed::Added), a, "round {round}: {a:?} {b:?}");
            assert_eq!(without(Changed::Removed), b, "round {round}: {a:?} {b:?}");
            // The most lines that both can share, counted the slow way.
            let mut best = vec![vec![0; b.len() + 1]; a.len() + 1];
            for (i, x) in a.iter().enumerate() {
                for (j, y) in b.iter().enumerate() {
                    best[i + 1][j + 1] = if x == y { best[i][j] + 1 } else { best[i][j + 1].max(best[i + 1][j]) };
                }
            }
            let shared = diff.lines().filter(|l| l.0 == Changed::Same).count();
            assert_eq!(shared, best[a.len()][b.len()], "round {round}: {a:?} {b:?}");
        }
    }

    #[test]
    fn what_didnt_change_is_left_out_and_long_texts_dont_take_long() {
        let old: Vec<String> = (0..100).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[50] = "line fifty".into();
        let diff = Diff::new(&old.join("\n"), &new.join("\n"), Some(2));
        let how: Vec<Changed> = diff.lines().map(|l| l.0).collect();
        use Changed::*;
        assert_eq!(how, [Skipped(48), Same, Same, Removed, Added, Same, Same, Skipped(47)]);
        assert_eq!(diff.count(), (1, 1));
        let part = |i: usize| &diff.lines().nth(i).unwrap().1[diff.lines[i].part.clone()];
        assert_eq!((part(3), part(4)), ("50", "fifty"));
        let other = |word: &str| (0..20_000).map(|i| format!("{word} {i}\n")).collect::<String>();
        assert_eq!(Diff::new(&other("a"), &other("b"), Some(3)).count(), (20_000, 20_000));
    }
}
