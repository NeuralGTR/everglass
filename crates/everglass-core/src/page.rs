//! The text of a field: each paragraph is laid out on its own, so a letter that is typed shapes one of them again and not
//! the whole text. Places in it are bytes of the whole text.

use std::ops::Range;
use std::rc::Rc;

use kurbo::{Point, Rect};
use parley::{Affinity, BoundingBox, Cursor, Line, Selection};

use crate::text::{Ink, TextLayout};

pub(crate) struct Paragraph {
    pub layout: Rc<TextLayout>,
    /// Where it is in the text, without the end of its last line.
    pub bytes: Range<usize>,
    /// How far down it starts.
    pub y: f32,
}

/// A text of several paragraphs, one below the other. There is always one.
pub(crate) struct Page {
    pub paragraphs: Vec<Paragraph>,
}

/// A place between two letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub index: usize,
    /// Which of the letters beside it the place belongs to, where a line is broken between them.
    affinity: Affinity,
}

impl Default for Place {
    fn default() -> Self {
        Self::at(0)
    }
}

impl Place {
    pub fn at(index: usize) -> Self {
        Self { index, affinity: Affinity::Downstream }
    }
}

/// What a selection grows by when it is dragged further.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Grain {
    #[default]
    Letter,
    Word(Place, Place),
    Line(Place, Place),
}

/// What is selected in a field, from where it started to where the caret is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Selected {
    pub anchor: Place,
    pub focus: Place,
    grain: Grain,
    /// Where the caret wants to be sideways while it goes up and down.
    goal: Option<f32>,
}

impl From<Place> for Selected {
    fn from(p: Place) -> Self {
        Self::new(p, p)
    }
}

/// How the caret goes on in one paragraph.
type Step = fn(&Cursor, &TextLayout) -> Cursor;

impl Page {
    /// One below the other, each with the bytes of the text it has.
    pub fn new(parts: impl IntoIterator<Item = (Rc<TextLayout>, Range<usize>)>) -> Self {
        let mut y = 0.0;
        let place = |(layout, bytes): (Rc<TextLayout>, Range<usize>)| {
            let top = y;
            y += layout.height();
            Paragraph { layout, bytes, y: top }
        };
        Self { paragraphs: parts.into_iter().map(place).collect() }
    }

    pub fn height(&self) -> f32 {
        self.paragraphs.last().map_or(0.0, |p| p.y + p.layout.height())
    }

    pub fn full_width(&self) -> f32 {
        self.paragraphs.iter().map(|p| p.layout.full_width()).fold(0.0, f32::max)
    }

    pub fn end(&self) -> usize {
        self.paragraphs.last().map_or(0, |p| p.bytes.end)
    }

    /// The paragraph a byte is in. The end of its last line belongs to it.
    fn with(&self, index: usize) -> usize {
        self.paragraphs.partition_point(|p| p.bytes.start <= index).saturating_sub(1)
    }

    fn below(&self, y: f32) -> usize {
        self.paragraphs.partition_point(|p| p.y <= y).saturating_sub(1)
    }

    fn cursor(&self, k: usize, p: Place) -> Cursor {
        let part = &self.paragraphs[k];
        let at = p.index.clamp(part.bytes.start, part.bytes.end) - part.bytes.start;
        Cursor::from_byte_index(&part.layout, at, p.affinity)
    }

    fn place(&self, k: usize, c: Cursor) -> Place {
        let bytes = &self.paragraphs[k].bytes;
        Place { index: (bytes.start + c.index()).min(bytes.end), affinity: c.affinity() }
    }

    /// The nearest place there really is, such as none in the middle of a letter.
    pub fn fit(&self, p: Place) -> Place {
        let k = self.with(p.index);
        self.place(k, self.cursor(k, p))
    }

    pub fn last(&self) -> Place {
        self.fit(Place::at(self.end()))
    }

    pub fn at_point(&self, x: f32, y: f32) -> Place {
        let k = self.below(y);
        let part = &self.paragraphs[k];
        self.place(k, Cursor::from_point(&part.layout, x, y - part.y))
    }

    /// Where the caret is drawn.
    pub fn caret(&self, p: Place, width: f32) -> Rect {
        let k = self.with(p.index);
        let part = &self.paragraphs[k];
        down(self.cursor(k, p).geometry(&part.layout, width), part.y)
    }

    /// The start of the next paragraph, or the end of the one before.
    fn over(&self, k: usize, on: bool) -> Option<Place> {
        if on {
            Some(Place::at(self.paragraphs.get(k + 1)?.bytes.start))
        } else {
            let before = k.checked_sub(1)?;
            Some(self.fit(Place { index: self.paragraphs[before].bytes.end, affinity: Affinity::Upstream }))
        }
    }

    /// A step to the left or right, over the end of a paragraph too.
    fn walk(&self, from: Place, step: Step, right: bool) -> Place {
        let k = self.with(from.index);
        let part = &self.paragraphs[k];
        let old = self.cursor(k, from);
        let new = step(&old, &part.layout);
        if new != old {
            return self.place(k, new);
        }
        // At its edge: which end that is depends on how it is read.
        let on = match old.index() {
            _ if part.bytes.is_empty() => right != part.layout.is_rtl(),
            0 => false,
            i if i == part.bytes.len() => true,
            _ => right != part.layout.is_rtl(),
        };
        self.over(k, on).unwrap_or_else(|| self.place(k, new))
    }
}

fn down(b: BoundingBox, y: f32) -> Rect {
    Rect::new(b.x0, b.y0 + f64::from(y), b.x1, b.y1 + f64::from(y))
}

impl Selected {
    pub fn new(anchor: Place, focus: Place) -> Self {
        Self { anchor, focus, grain: Grain::Letter, goal: None }
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor.index == self.focus.index
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.index.min(self.focus.index)..self.anchor.index.max(self.focus.index)
    }

    /// The same places in a text that may have changed.
    pub fn refresh(&self, page: &Page) -> Self {
        let (anchor, focus) = (page.fit(self.anchor), page.fit(self.focus));
        if (anchor, focus) == (self.anchor, self.focus) { *self } else { Self::new(anchor, focus) }
    }

    fn to(&self, focus: Place, extend: bool) -> Self {
        Self::new(if extend { self.anchor } else { focus }, focus)
    }

    fn walk(&self, page: &Page, extend: bool, right: bool, step: Step) -> Self {
        // Without Shift, a selection is left at the side the arrow points to.
        if !extend && !self.is_collapsed() {
            let far = |p| {
                let b = page.caret(p, 0.0);
                (b.y0, b.x0)
            };
            let side = if right == (far(self.anchor) > far(self.focus)) { self.anchor } else { self.focus };
            return side.into();
        }
        self.to(page.walk(self.focus, step, right), extend)
    }

    pub fn left(&self, page: &Page, extend: bool) -> Self {
        self.walk(page, extend, false, |c, l| c.previous_visual(l))
    }

    pub fn right(&self, page: &Page, extend: bool) -> Self {
        self.walk(page, extend, true, |c, l| c.next_visual(l))
    }

    pub fn word_left(&self, page: &Page, extend: bool) -> Self {
        self.to(page.walk(self.focus, |c, l| c.previous_visual_word(l), false), extend)
    }

    pub fn word_right(&self, page: &Page, extend: bool) -> Self {
        self.to(page.walk(self.focus, |c, l| c.next_visual_word(l), true), extend)
    }

    /// The start or the end of the line the caret is on.
    pub fn line_edge(&self, page: &Page, end: bool, extend: bool) -> Self {
        let k = page.with(self.focus.index);
        let part = &page.paragraphs[k];
        let s = Selection::from(page.cursor(k, self.focus));
        let s = if end { s.line_end(&part.layout, false) } else { s.line_start(&part.layout, false) };
        self.to(page.place(k, s.focus()), extend)
    }

    /// One line up or down. From the first and the last line it goes to their ends.
    pub fn line(&self, page: &Page, down: bool, extend: bool) -> Self {
        let caret = page.caret(self.focus, 0.0);
        let goal = self.goal.unwrap_or(caret.x0 as f32);
        let k = page.with(self.focus.index);
        let part = &page.paragraphs[k];
        let lines = part.layout.len();
        let y = caret.center().y as f32 - part.y;
        let at = part.layout.lines().position(|l| y < l.metrics().block_max_coord).unwrap_or(lines.saturating_sub(1));
        let next = match (down, at) {
            (true, at) if at + 1 < lines => Some((k, at + 1)),
            (true, _) => page.paragraphs.get(k + 1).map(|_| (k + 1, 0)),
            (false, 0) => k.checked_sub(1).map(|k| (k, page.paragraphs[k].layout.len().saturating_sub(1))),
            (false, at) => Some((k, at - 1)),
        };
        let Some((k, line)) = next else { return self.line_edge(page, down, extend) };
        let part = &page.paragraphs[k];
        let y = part.layout.get(line).map_or(0.0, |l| (l.metrics().block_min_coord + l.metrics().block_max_coord) / 2.0);
        let focus = page.place(k, Cursor::from_point(&part.layout, goal, y));
        Self { goal: Some(goal), ..self.to(focus, extend) }
    }

    fn unit(page: &Page, x: f32, y: f32, line: bool) -> (Place, Place) {
        let k = page.below(y);
        let part = &page.paragraphs[k];
        let find = if line { Selection::line_from_point } else { Selection::word_from_point };
        let s = find(&part.layout, x, y - part.y);
        (page.place(k, s.anchor()), page.place(k, s.focus()))
    }

    pub fn word_at(page: &Page, x: f32, y: f32) -> Self {
        let (a, b) = Self::unit(page, x, y, false);
        Self { grain: Grain::Word(a, b), ..Self::new(a, b) }
    }

    pub fn line_at(page: &Page, x: f32, y: f32) -> Self {
        let (a, b) = Self::unit(page, x, y, true);
        Self { grain: Grain::Line(a, b), ..Self::new(a, b) }
    }

    /// Goes on to a point, by whole words or lines when it started with one.
    pub fn drag_to(&self, page: &Page, x: f32, y: f32) -> Self {
        let (from, to, line) = match self.grain {
            Grain::Letter => return Self::new(self.anchor, page.at_point(x, y)),
            Grain::Word(a, b) => (a, b, false),
            Grain::Line(a, b) => (a, b, true),
        };
        let (a, b) = Self::unit(page, x, y, line);
        let (anchor, focus) = if a.index < from.index { (to, a) } else { (from, if b.index > to.index { b } else { to }) };
        Self { grain: self.grain, ..Self::new(anchor, focus) }
    }

    /// Goes on to where Shift was held for a press.
    pub fn press_to(&self, page: &Page, x: f32, y: f32) -> Self {
        let focus = page.at_point(x, y);
        let anchor = match self.grain {
            Grain::Letter => self.anchor,
            Grain::Word(a, b) | Grain::Line(a, b) => {
                if focus.index < a.index {
                    b
                } else {
                    a
                }
            }
        };
        Self { grain: self.grain, ..Self::new(anchor, focus) }
    }

    /// The boxes to paint behind what is selected, of paragraphs between two heights.
    pub fn boxes(&self, page: &Page, seen: Range<f32>) -> Vec<Rect> {
        let r = self.range();
        let mut out = Vec::new();
        if r.is_empty() {
            return out;
        }
        for k in page.with(r.start)..=page.with(r.end) {
            let part = &page.paragraphs[k];
            if part.y > seen.end || part.y + part.layout.height() < seen.start {
                continue;
            }
            let at = |i| page.cursor(k, Place::at(i));
            out.extend(Selection::new(at(r.start), at(r.end)).geometry(&part.layout).into_iter().map(|(b, _)| down(b, part.y)));
            // The end of the paragraph is selected too: that shows, also when there is nothing else in it.
            if r.end > part.bytes.end && r.start <= part.bytes.end {
                let end = down(page.cursor(k, Place::at(part.bytes.end)).geometry(&part.layout, 0.0), part.y);
                out.push(Rect { x1: end.x0 + end.height() * 0.25, ..end });
            }
        }
        out
    }
}

impl Page {
    /// Its lines, the bytes of each with what ends it, and how far down its paragraph is.
    pub fn lines(&self) -> impl Iterator<Item = (Line<'_, Ink>, Range<usize>, f32)> {
        self.paragraphs.iter().enumerate().flat_map(|(k, p)| {
            let next = self.paragraphs.get(k + 1).map_or(p.bytes.end, |n| n.bytes.start);
            let last = p.layout.len().saturating_sub(1);
            p.layout.lines().enumerate().map(move |(i, line)| {
                let r = line.text_range();
                let end = if i == last { next } else { p.bytes.start + r.end };
                (line, p.bytes.start + r.start..end, p.y)
            })
        })
    }

    /// Its paragraphs that show between two heights, and where each is.
    pub fn between(&self, seen: Range<f32>) -> impl Iterator<Item = (&Rc<TextLayout>, Point)> {
        let first = self.below(seen.start);
        let there = self.paragraphs[first.min(self.paragraphs.len())..].iter().take_while(move |p| p.y <= seen.end);
        there.map(|p| (&p.layout, Point::new(0.0, f64::from(p.y))))
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use kurbo::Rect;
    use parley::{BoundingBox, Selection};

    use super::{Page, Place, Selected};
    use crate::Fonts;
    use crate::el::Span;
    use crate::text::{Ask, TextEngine, TextLayout};
    use peniko::Color;

    type Ours = fn(&Selected, &Page) -> Selected;
    type Whole = fn(&Selection, &TextLayout) -> Selection;

    const STEPS: [(&str, Ours, Whole); 14] = [
        ("left", |s, p| s.left(p, false), |s, l| s.previous_visual(l, false)),
        ("right", |s, p| s.right(p, false), |s, l| s.next_visual(l, false)),
        ("select left", |s, p| s.left(p, true), |s, l| s.previous_visual(l, true)),
        ("select right", |s, p| s.right(p, true), |s, l| s.next_visual(l, true)),
        ("word left", |s, p| s.word_left(p, false), |s, l| s.previous_visual_word(l, false)),
        ("word right", |s, p| s.word_right(p, false), |s, l| s.next_visual_word(l, false)),
        ("up", |s, p| s.line(p, false, false), |s, l| s.previous_line(l, false)),
        ("down", |s, p| s.line(p, true, false), |s, l| s.next_line(l, false)),
        ("select up", |s, p| s.line(p, false, true), |s, l| s.previous_line(l, true)),
        ("select down", |s, p| s.line(p, true, true), |s, l| s.next_line(l, true)),
        ("start", |s, p| s.line_edge(p, false, false), |s, l| s.line_start(l, false)),
        ("end", |s, p| s.line_edge(p, true, false), |s, l| s.line_end(l, false)),
        ("select start", |s, p| s.line_edge(p, false, true), |s, l| s.line_start(l, true)),
        ("select end", |s, p| s.line_edge(p, true, true), |s, l| s.line_end(l, true)),
    ];

    fn same(a: Rect, b: BoundingBox) -> bool {
        [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1].iter().all(|d| d.abs() < 0.6)
    }

    /// Whatever the user does, a text in paragraphs does what the same text laid out as a whole does.
    #[test]
    fn paragraphs_do_what_one_layout_does() {
        let look = crate::el::text::<()>("").font_size(15.0).look.clone();
        let mut engine = TextEngine::new(Fonts::Bundled);
        let texts = [
            "One line",
            "First\nsecond, which is so long that it goes on in another line\n\nafter an empty one",
            "ends with a line end\n",
            "\n\nstarts with two",
            "e\u{301}te\u{301} and 👩‍👩‍👧 too\nnext one, with fi and ffi in it",
        ];
        let mut seed = 7_u64;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % n
        };
        for text in texts {
            let ask = Ask {
                spans: Cow::Owned(vec![Span::new(text)]),
                look: &look,
                color: Color::BLACK,
                scale: 1.0,
                link: Color::BLACK,
                right: false,
            };
            let whole = engine.layout(&ask, Some(120.0));
            let page = engine.page(ask.key(), || Cow::Borrowed(&ask), Some(120.0));
            assert!((page.height() - whole.height()).abs() < 0.6, "{text:?}: {} and {}", page.height(), whole.height());
            assert_eq!(
                page.lines().map(|l| l.1).collect::<Vec<_>>(),
                whole.lines().map(|l| l.text_range()).collect::<Vec<_>>(),
                "{text:?}"
            );
            let (mut ours, mut one) = (Selected::default(), Selection::default());
            let mut did = Vec::new();
            for _ in 0..1500 {
                let (x, y) = (random(130) as f32, random(whole.height() as usize + 10) as f32);
                let what = random(STEPS.len() + 5);
                // Beside the end of a line, one layout takes the line's end for a word, and paragraphs take the last word.
                // On an empty last line, one layout forgets that it was a double press.
                let word = Selection::word_from_point(&whole, x, y).text_range();
                if matches!(what, 1 | 3) && (word.is_empty() || text[word].contains('\n')) {
                    continue;
                }
                did.push(
                    ["press", "press a word", "press a line", "drag", "press with Shift"]
                        .get(what)
                        .map_or_else(|| STEPS[what - 5].0, |w| *w),
                );
                match what {
                    0 => (ours, one) = (page.at_point(x, y).into(), Selection::from_point(&whole, x, y)),
                    1 => (ours, one) = (Selected::word_at(&page, x, y), Selection::word_from_point(&whole, x, y)),
                    2 => (ours, one) = (Selected::line_at(&page, x, y), Selection::line_from_point(&whole, x, y)),
                    3 => (ours, one) = (ours.drag_to(&page, x, y), one.extend_to_point(&whole, x, y)),
                    4 => (ours, one) = (ours.press_to(&page, x, y), one.shift_click_extension(&whole, x, y)),
                    k => (ours, one) = (STEPS[k - 5].1(&ours, &page), STEPS[k - 5].2(&one, &whole)),
                }
                let last = &did[did.len().saturating_sub(8)..];
                assert_eq!(
                    (ours.anchor.index, ours.focus.index),
                    (one.anchor().index(), one.focus().index()),
                    "{text:?} at {x} {y} after {last:?}"
                );
                let (a, b) = (page.caret(ours.focus, 1.5), one.focus().geometry(&whole, 1.5));
                assert!(same(a, b), "{text:?}: the caret at {} is at {a:?} and {b:?} after {last:?}", ours.focus.index);
            }
        }
    }

    /// A letter typed in one paragraph leaves the others as they were shaped.
    #[test]
    fn only_the_paragraph_that_changed_is_shaped() {
        let look = crate::el::text::<()>("").font_size(15.0).look.clone();
        let mut engine = TextEngine::new(Fonts::Bundled);
        let mut page = |text: &str| {
            let ask = Ask {
                spans: Cow::Owned(vec![Span::new(text)]),
                look: &look,
                color: Color::BLACK,
                scale: 1.0,
                link: Color::BLACK,
                right: false,
            };
            engine.page(ask.key(), || Cow::Borrowed(&ask), Some(120.0))
        };
        let (a, b) = (page("one\r\ntwo\nthree"), page("one\r\ntwo!\nthree"));
        let kept: Vec<bool> = a.paragraphs.iter().zip(&b.paragraphs).map(|(a, b)| std::rc::Rc::ptr_eq(&a.layout, &b.layout)).collect();
        assert_eq!(kept, [true, false, true]);
        assert_eq!(b.paragraphs.iter().map(|p| p.bytes.clone()).collect::<Vec<_>>(), [0..3, 5..9, 10..15]);
        // Never between the two letters that end a line.
        assert_eq!(b.fit(Place::at(4)).index, 3);
    }
}
