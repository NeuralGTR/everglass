use rustc_hash::{FxHashMap as HashMap, FxHasher};
use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use parley::style::{FontStyle, FontWeight};
use parley::{Alignment, AlignmentOptions, FontContext, FontFamily, Layout, LayoutContext, LineHeight, StyleProperty};
use peniko::Color;
use unicode_width::UnicodeWidthStr;

use crate::app::{FontUse, Fonts};
use crate::el::{Cut, Look, Span, links};
use crate::page::Page;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ink {
    pub color: [u8; 4],
    /// The box behind it.
    pub chip: Option<InkChip>,
    /// What is painted behind it, as tall as the line.
    pub behind: Option<[u8; 4]>,
    /// The line under it.
    pub wavy: Option<[u8; 4]>,
    /// The colour of the straight line under it, when it isn't that of the letters.
    pub line: Option<[u8; 4]>,
    /// The same while the pointer is over its link, and which link of the text that is.
    pub lit: Option<([u8; 4], usize)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct InkChip {
    pub fill: [u8; 4],
    pub edge: Option<[u8; 4]>,
    pub radius: f32,
    pub pad: (f32, f32),
}

/// How many columns a tab goes on to the next multiple of.
pub(crate) const TAB: usize = 4;

/// Text that was laid out.
#[derive(Clone)]
pub(crate) struct TextLayout {
    layout: Layout<Ink>,
    /// Something is drawn behind or under a part of it, besides its letters.
    pub marked: bool,
    /// Where its chips begin, and the room each has on its sides.
    chips: Vec<(usize, f32)>,
}

impl TextLayout {
    /// Breaks its lines. A chip gets its room from the letter before it, and a line that begins with one starts that much
    /// further in.
    fn break_lines(&mut self, width: Option<f32>) {
        self.layout.break_all_lines(width);
        if self.chips.is_empty() || self.layout.is_rtl() {
            return;
        }
        let width = width.unwrap_or(f32::MAX);
        let mut rooms = Vec::new();
        loop {
            let room = |at| self.chips.iter().find(|c| c.0 == at).map_or(0.0, |c| c.1);
            let wanted: Vec<f32> = self.layout.lines().map(|l| room(l.text_range().start)).collect();
            // Where a line begins only depends on those before it, so each time at least one more is right.
            if wanted == rooms || rooms.is_empty() && wanted.iter().all(|r| *r == 0.0) {
                return;
            }
            rooms = wanted;
            let mut lines = self.layout.break_lines();
            lines.state_mut().set_layout_max_advance(width);
            for nth in 0.. {
                let room = rooms.get(nth).copied().unwrap_or(0.0);
                lines.state_mut().set_line_x(room);
                lines.state_mut().set_line_max_advance((width - room).max(0.0));
                if lines.break_next().is_none() {
                    break;
                }
            }
            lines.finish();
        }
    }
}

impl std::ops::Deref for TextLayout {
    type Target = Layout<Ink>;
    fn deref(&self) -> &Layout<Ink> {
        &self.layout
    }
}

fn bytes_of(c: Color) -> [u8; 4] {
    let c = c.to_rgba8();
    [c.r, c.g, c.b, c.a]
}

pub(crate) fn ink(c: Color) -> Ink {
    Ink { color: bytes_of(c), chip: None, behind: None, wavy: None, line: None, lit: None }
}

/// Everything needed to lay out a piece of text, apart from how wide it may be.
#[derive(Clone)]
pub(crate) struct Ask<'a> {
    pub spans: Cow<'a, [Span]>,
    pub look: &'a Look,
    pub color: Color,
    pub scale: f32,
    /// The colour of links that have none of their own.
    pub link: Color,
    /// Lines start on the right, whatever they are written in.
    pub right: bool,
}

fn system_fonts() -> &'static FontContext {
    static FOUND: std::sync::OnceLock<FontContext> = std::sync::OnceLock::new();
    FOUND.get_or_init(FontContext::new)
}

/// Looks for the system's fonts, which takes a while the first time. On another thread it can be done while a window opens.
pub fn find_fonts() {
    system_fonts();
}

/// Text with more letters than this is long.
const LONG: usize = 2000;

/// A word longer than this is shaped in parts.
const PIECE: usize = 512;

fn mix(a: u64, b: u64) -> u64 {
    let mut h = FxHasher::default();
    (a, b).hash(&mut h);
    h.finish()
}

impl Ask<'_> {
    /// A number for how it looks before its lines are broken: the same number, the same look.
    pub fn key(&self) -> u64 {
        self.key_of(0..usize::MAX)
    }

    /// The number of a part of it.
    fn key_of(&self, bytes: Range<usize>) -> u64 {
        let mut h = FxHasher::default();
        for (text, s) in self.within(bytes) {
            text.hash(&mut h);
            (
                s.bold,
                s.italic,
                s.mono,
                (s.underline, s.underline_color.map(bytes_of), s.hover_underline_color.map(bytes_of)),
                s.strike,
                s.color.map(bytes_of),
                s.chip.map(|c| (bytes_of(c.fill), c.edge.map(bytes_of), [c.radius, c.pad.0, c.pad.1, c.size].map(f32::to_bits))),
                s.link.is_some(),
                (s.behind.map(bytes_of), s.wavy.map(bytes_of), s.weight.map(f32::to_bits)),
                s.in_line().map(|d| ([d.size.width, d.size.height, d.depth].map(f64::to_bits), d.nth)),
            )
                .hash(&mut h);
        }
        if self.spans.iter().any(|s| s.hover_underline_color.is_some()) {
            links(&self.spans).hash(&mut h);
        }
        let l = self.look;
        (
            self.right,
            l.size.to_bits(),
            l.weight.to_bits(),
            l.line_height.to_bits(),
            l.spacing.to_bits(),
            l.mono,
            l.cells,
            l.center_text,
            l.even,
        )
            .hash(&mut h);
        (bytes_of(self.color), bytes_of(self.link), self.scale.to_bits()).hash(&mut h);
        h.finish()
    }

    /// What there is between two bytes, with its look.
    fn within(&self, bytes: Range<usize>) -> impl Iterator<Item = (&str, &Span)> {
        let mut at = 0;
        self.spans.iter().filter_map(move |s| {
            let from = bytes.start.max(at) - at;
            let to = bytes.end.min(at + s.text.len()).checked_sub(at)?;
            at += s.text.len();
            // One without letters still says how tall a line is.
            (from < to || s.text.is_empty()).then(|| (&s.text[from.min(to)..to], s))
        })
    }

    /// Its paragraphs, without what ends them. A text of one line has only one.
    fn paragraphs(&self, many: bool) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let (mut start, mut at, mut before) = (0, 0, 0);
        for s in self.spans.iter() {
            for (i, _) in s.text.match_indices('\n').filter(|_| many) {
                let end = at + i;
                let returns = if i > 0 { s.text.as_bytes()[i - 1] } else { before } == b'\r';
                out.push(start..if returns { (end - 1).max(start) } else { end });
                start = end + 1;
            }
            before = s.text.as_bytes().last().copied().unwrap_or(before);
            at += s.text.len();
        }
        out.push(start..at);
        out
    }
}

/// Shapes text, and keeps what it shaped for the next frame.
pub(crate) struct TextEngine {
    fonts: FontContext,
    layouts: LayoutContext<Ink>,
    cache: HashMap<u64, (Rc<TextLayout>, u64)>,
    /// The long ones in it.
    long: Vec<u64>,
    /// The texts of fields, and when they and their paragraphs were used last.
    pages: HashMap<u64, (Rc<Page>, u64, u64)>,
    frame: u64,
    sans: String,
    mono: String,
}

impl TextEngine {
    pub fn new(which: Fonts) -> Self {
        let mut fonts = match which {
            Fonts::System => system_fonts().clone(),
            Fonts::Bundled => {
                let options = parley::fontique::CollectionOptions { system_fonts: false, ..Default::default() };
                FontContext { collection: parley::fontique::Collection::new(options), source_cache: Default::default() }
            }
        };
        let (sans, mono) = match which {
            Fonts::System => ("system-ui, sans-serif", "ui-monospace, SF Mono, Menlo, Cascadia Mono, Consolas, monospace"),
            Fonts::Bundled => {
                for data in [epaint_default_fonts::UBUNTU_LIGHT, epaint_default_fonts::HACK_REGULAR] {
                    fonts.collection.register_fonts(peniko::Blob::from(data.to_vec()), None);
                }
                ("Ubuntu, Hack", "Hack")
            }
        };
        Self {
            fonts,
            layouts: LayoutContext::new(),
            cache: HashMap::default(),
            long: Vec::new(),
            pages: HashMap::default(),
            frame: 0,
            sans: sans.into(),
            mono: mono.into(),
        }
    }

    /// Adds a font of the app's own, before the others.
    pub fn add_font(&mut self, what: FontUse, data: Vec<u8>) {
        self.fonts.collection.register_fonts(peniko::Blob::from(data), None);
        match what {
            FontUse::Text(name) => self.sans = format!("{name}, {}", self.sans),
            FontUse::Mono(name) => self.mono = format!("{name}, {}", self.mono),
        }
    }

    /// Forgets text that wasn't used lately.
    pub fn next_frame(&mut self) {
        self.frame += 1;
        // Every letter typed into a long text makes another long text: only the last ones are worth keeping.
        let (frame, cache) = (self.frame, &mut self.cache);
        self.long.retain(|k| match cache.get(k) {
            Some((_, used)) if *used + 4 < frame => cache.remove(k).is_none(),
            found => found.is_some(),
        });
        self.pages.retain(|_, (_, used, _)| *used + 4 >= frame);
        if self.cache.len() > 2000 {
            let old = self.frame.saturating_sub(120);
            self.cache.retain(|_, (_, used)| *used > old);
        }
    }

    pub fn layout(&mut self, ask: &Ask<'_>, width: Option<f32>) -> Rc<TextLayout> {
        self.layout_known(ask.key(), || Cow::Borrowed(ask), width)
    }

    /// Like `layout`, for text whose [`Ask::key`] is known. It is only asked for when it has to be shaped.
    pub fn layout_known<'a>(&mut self, key: u64, ask: impl FnOnce() -> Cow<'a, Ask<'a>>, width: Option<f32>) -> Rc<TextLayout> {
        let width = width.map(|w| w.max(0.0));
        let key = mix(key, width.map_or(u64::MAX, |w| u64::from(w.to_bits())));
        if let Some((layout, used)) = self.cache.get_mut(&key) {
            *used = self.frame;
            return layout.clone();
        }
        let ask = ask();
        let layout = if width.is_some() && !ask.look.cells {
            // Its letters stay what they are: only its lines break elsewhere.
            let whole = self.layout(&ask, None);
            if width.is_some_and(|w| whole.full_width() <= w) && !ask.right && !whole.is_rtl() && !ask.look.center_text {
                // It has room, so nothing about it is different.
                whole
            } else {
                let mut layout = (*whole).clone();
                layout.break_lines(width);
                Rc::new(layout)
            }
        } else {
            Rc::new(self.shape(&ask, width))
        };
        self.keep(key, &ask, &layout);
        layout
    }

    /// The text of a field, in paragraphs when it has several lines. Only those that changed are shaped.
    pub fn page<'a>(&mut self, key: u64, ask: impl FnOnce() -> Cow<'a, Ask<'a>>, width: Option<f32>) -> Rc<Page> {
        let whole = mix(key, width.map_or(u64::MAX, |w| u64::from(w.to_bits())));
        let frame = self.frame;
        // Now and then its paragraphs are asked for all the same, so that they aren't forgotten.
        if let Some((page, used, _)) = self.pages.get_mut(&whole).filter(|p| p.2 + 60 > frame) {
            *used = frame;
            return page.clone();
        }
        let ask = ask();
        let parts = ask.paragraphs(width.is_some());
        let page = Page::new(parts.into_iter().map(|r| {
            let part = || {
                let spans = ask.within(r.clone()).map(|(text, s)| Span { text: text.into(), ..s.clone() }).collect();
                Cow::Owned(Ask { spans: Cow::Owned(spans), ..*ask })
            };
            let layout = self.layout_known(ask.key_of(r.clone()), part, width);
            (layout, r)
        }));
        let page = Rc::new(page);
        self.pages.insert(whole, (page.clone(), frame, frame));
        page
    }

    fn keep(&mut self, key: u64, ask: &Ask<'_>, layout: &Rc<TextLayout>) {
        if ask.spans.iter().map(|s| s.text.len()).sum::<usize>() > LONG {
            self.long.push(key);
        }
        self.cache.insert(key, (layout.clone(), self.frame));
    }

    fn shape(&mut self, ask: &Ask<'_>, width: Option<f32>) -> TextLayout {
        let all: String = ask.spans.iter().map(|s| s.text.as_str()).collect();
        let free = self.shape_with(ask, &all, width, &[]);
        if !ask.look.cells || all.is_empty() {
            return free;
        }
        let one = self.letter(ask.look, ask.scale).0 as f32;
        let more = off_columns(&free, &all, one);
        if more.is_empty() { free } else { self.shape_with(ask, &all, width, &more) }
    }

    /// Where an unbroken word is so long that its lines would take ages. A line that begins inside of a word has the rest
    /// of its run shaped again, so a very long word is made of many runs. A feature that no font has does that.
    fn pieces(all: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut word = 0;
        let ends = all.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, c)| (i, i + c.len_utf8()));
        for (end, next) in ends.chain([(all.len(), all.len())]) {
            let (mut at, mut odd) = (word, false);
            while end - at > PIECE {
                // Only before a letter that doesn't belong to the one before it.
                let from = all.ceil_char_boundary(at + PIECE);
                let alone = |c: char| c.is_ascii() || c.is_uppercase() || c.is_lowercase();
                let to = all[from..end].char_indices().find(|(_, c)| alone(*c)).map_or(end, |(i, _)| from + i);
                if odd {
                    out.push(at..to);
                }
                (at, odd) = (to, !odd);
            }
            if odd && at < end {
                out.push(at..end);
            }
            word = next;
        }
        out
    }

    /// `more` is the room that parts of the text take besides their own.
    fn shape_with(&mut self, ask: &Ask<'_>, all: &str, width: Option<f32>, more: &[(Range<usize>, f32)]) -> TextLayout {
        let mut b = self.layouts.ranged_builder(&mut self.fonts, all, 1.0, false);
        let family = if ask.look.mono { self.mono.as_str() } else { self.sans.as_str() };
        b.push_default(FontFamily::Source(family.into()));
        b.push_default(StyleProperty::FontSize(ask.look.size * ask.scale));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(ask.look.weight)));
        b.push_default(LineHeight::FontSizeRelative(ask.look.line_height));
        b.push_default(StyleProperty::Brush(ink(ask.color)));
        let spacing = if ask.look.cells { 0.0 } else { ask.look.spacing * ask.scale };
        b.push_default(StyleProperty::LetterSpacing(spacing));
        // One replaces the other, so they are asked for together.
        let features = |mono: bool, piece: bool| {
            // Code is read letter by letter: `--` and `=>` stay two.
            let wanted = [("\"liga\" 0, \"calt\" 0", mono), ("\"tnum\" 1", ask.look.even), ("\"zzzz\" 1", piece)];
            let wanted: Vec<&str> = wanted.into_iter().filter(|w| w.1).map(|w| w.0).collect();
            StyleProperty::FontFeatures(parley::FontFeatures::Source(wanted.join(", ").into()))
        };
        if ask.look.mono || ask.look.even {
            b.push_default(features(ask.look.mono, false));
        }
        b.push_default(StyleProperty::OverflowWrap(parley::OverflowWrap::Anywhere));
        let mut at = 0;
        let mut chips = Vec::new();
        let links = links(&ask.spans);
        for (nth, s) in ask.spans.iter().enumerate() {
            let range = at..at + s.text.len();
            at = range.end;
            if range.is_empty() {
                continue;
            }
            if let Some(d) = s.in_line() {
                let by = |v: f64| v.max(0.0) as f32 * ask.scale;
                b.push_inline_box(parley::InlineBox {
                    id: d.nth.unwrap_or(nth) as u64,
                    index: range.start,
                    width: by(d.size.width),
                    height: by(d.size.height),
                    baseline: Some(by(d.size.height) - d.depth as f32 * ask.scale),
                    vertical_align: Default::default(),
                });
            }
            if let Some(weight) = s.weight.or(s.bold.then_some(ask.look.weight.max(650.0))) {
                b.push(StyleProperty::FontWeight(FontWeight::new(weight)), range.clone());
            }
            if s.italic {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            }
            if s.mono {
                b.push(FontFamily::Source(self.mono.as_str().into()), range.clone());
                b.push(features(true, false), range.clone());
            }
            if s.underline || s.link.is_some() {
                b.push(StyleProperty::Underline(true), range.clone());
            }
            if s.strike {
                b.push(StyleProperty::Strikethrough(true), range.clone());
            }
            let color = s.color.or(s.link.as_ref().map(|_| ask.link));
            let line = s.underline_color.map(bytes_of);
            let lit = s.hover_underline_color.map(bytes_of).zip(links[nth]);
            if let Some(chip) = s.chip {
                let like = InkChip { fill: bytes_of(chip.fill), edge: chip.edge.map(bytes_of), radius: chip.radius, pad: chip.pad };
                let wavy = s.wavy.map(bytes_of);
                b.push(StyleProperty::Brush(Ink { chip: Some(like), wavy, line, lit, ..ink(color.unwrap_or(ask.color)) }), range.clone());
                b.push(StyleProperty::FontSize(ask.look.size * ask.scale * chip.size), range.clone());
                // The box needs room on both sides: the letter before it and its own last one take more.
                chips.push((range.start, chip.pad.0));
                let last = range.end - s.text.chars().next_back().map_or(0, char::len_utf8);
                b.push(StyleProperty::LetterSpacing(chip.pad.0 + spacing), last..range.end);
                if let Some(before) = all[..range.start].chars().next_back().filter(|c| *c != '\n') {
                    b.push(StyleProperty::LetterSpacing(chip.pad.0 + spacing), range.start - before.len_utf8()..range.start);
                }
            } else if color.is_some() || line.is_some() || s.behind.is_some() || s.wavy.is_some() {
                let (behind, wavy) = (s.behind.map(bytes_of), s.wavy.map(bytes_of));
                b.push(StyleProperty::Brush(Ink { behind, wavy, line, lit, ..ink(color.unwrap_or(ask.color)) }), range);
            }
        }
        for piece in Self::pieces(all) {
            let mut at = 0;
            for s in ask.spans.iter() {
                let range = at.max(piece.start)..(at + s.text.len()).min(piece.end);
                at += s.text.len();
                if !range.is_empty() {
                    b.push(features(ask.look.mono || s.mono, true), range);
                }
            }
        }
        for (range, by) in more {
            b.push(StyleProperty::LetterSpacing(*by), range.clone());
        }
        let mut layout = b.build(all);
        let alignment = match () {
            () if ask.look.center_text => Alignment::Center,
            () if ask.right => Alignment::Right,
            () => Alignment::Start,
        };
        // First: lines are placed as they are broken.
        layout.set_alignment(alignment, AlignmentOptions::default());
        let marked = ask.spans.iter().any(|s| s.chip.is_some() || s.behind.is_some() || s.wavy.is_some());
        let mut layout = TextLayout { layout, marked, chips };
        layout.break_lines(width);
        layout
    }

    /// How wide a letter and how tall a line is, for a font whose letters are all as wide.
    pub fn letter(&mut self, look: &Look, scale: f32) -> (f64, f64) {
        const MANY: usize = 64;
        let spans = Cow::Owned(vec![Span::new("0".repeat(MANY))]);
        // Its own letters say how wide a column is.
        let look = &Look { cells: false, ..look.clone() };
        let row = self.layout(&Ask { spans, look, color: Color::BLACK, scale, link: Color::BLACK, right: false }, None);
        (f64::from(row.full_width()) / MANY as f64, f64::from(row.height()))
    }

    /// One line with an ellipsis for what is left out when it is wider than `width`.
    pub fn truncated(&mut self, ask: &Ask<'_>, width: f32) -> Rc<TextLayout> {
        let whole = self.layout(ask, None);
        if whole.full_width() <= width + 0.5 {
            return whole;
        }
        let key = mix(mix(ask.key(), u64::from(width.to_bits())), 1);
        if let Some((layout, used)) = self.cache.get_mut(&key) {
            *used = self.frame;
            return layout.clone();
        }
        let total: usize = ask.spans.iter().map(|s| s.text.chars().count()).sum();
        let (mut lo, mut hi) = (0, total);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.layout(&cut(ask, mid, total), None).full_width() <= width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let layout = self.layout(&cut(ask, lo, total), None);
        self.keep(key, ask, &layout);
        layout
    }
}

/// The letters that aren't as wide as their columns, such as those another font had to help out with, and by how much.
fn off_columns(layout: &TextLayout, text: &str, one: f32) -> Vec<(Range<usize>, f32)> {
    let mut out: Vec<(Range<usize>, f32)> = Vec::new();
    let mut at = 0;
    for item in layout.lines().flat_map(|l| l.runs().collect::<Vec<_>>()) {
        for c in item.clusters() {
            let range = c.text_range();
            let columns = match text.get(range.clone()) {
                Some("\t") => TAB - at % TAB,
                Some(t) if t.chars().all(char::is_control) => 0,
                Some(t) => t.width(),
                None => 1,
            };
            at += columns;
            let by = columns as f32 * one - c.advance();
            if by.abs() < 0.01 || columns == 0 {
                continue;
            }
            match out.last_mut() {
                Some((r, last)) if r.end == range.start && (*last - by).abs() < 0.01 => r.end = range.end,
                _ => out.push((range, by)),
            }
        }
    }
    out
}

/// As much of a text as so many of its letters, with an ellipsis for the others.
fn cut<'a>(ask: &Ask<'a>, chars: usize, total: usize) -> Ask<'a> {
    // How many are kept at the start and at the end.
    let (head, tail) = match ask.look.cut.unwrap_or(Cut::End) {
        Cut::End => (chars, 0),
        Cut::Start => (0, chars),
        // The end of a path says more than its start.
        Cut::Middle => (chars / 2, chars - chars / 2),
    };
    let (mut at, mut told) = (0, false);
    let mut spans: Vec<Span> = Vec::new();
    for (nth, s) in ask.spans.iter().enumerate() {
        let mut kept = String::new();
        for c in s.text.chars() {
            if at < head || at >= total - tail {
                kept.push(c);
            } else if !told {
                told = true;
                if kept.trim_end().is_empty()
                    && let Some(last) = spans.last_mut()
                {
                    last.text.truncate(last.text.trim_end().len());
                }
                kept.truncate(kept.trim_end().len());
                kept.push('…');
            }
            at += 1;
        }
        if !kept.is_empty() {
            let drawn = s.drawn.clone().map(|d| crate::el::Drawn { nth: Some(nth), ..d });
            spans.push(Span { text: kept, drawn, ..s.clone() });
        }
    }
    Ask { spans: Cow::Owned(spans), look: ask.look, color: ask.color, scale: ask.scale, link: ask.link, right: ask.right }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parley::{Affinity, Cursor};

    /// Where each `|` of a text starts.
    fn bars(text: &str, cells: bool) -> Vec<f32> {
        let mut engine = TextEngine::new(Fonts::Bundled);
        let look = crate::el::text::<()>("").mono().when(cells, |t| t.cells()).look.clone();
        let spans = vec![Span::new(text)];
        let l = engine
            .layout(&Ask { spans: spans.into(), look: &look, color: Color::BLACK, scale: 1.0, link: Color::BLACK, right: false }, None);
        let at = |i| Cursor::from_byte_index(&l, i, Affinity::Downstream).geometry(&l, 1.0).x0 as f32;
        text.match_indices('|').map(|(i, _)| at(i)).collect()
    }

    #[test]
    fn chips_have_room_on_both_sides_wherever_a_line_begins() {
        let mut engine = TextEngine::new(Fonts::Bundled);
        let look = crate::el::text::<()>("").look.clone();
        let chip = |t: &str| Span::new(t).mono().chip(Color::WHITE, Color::BLACK);
        let spans = vec![
            chip("total()"),
            Span::new(" is what the "),
            chip("sum"),
            Span::new(" of ("),
            chip("all"),
            Span::new(")\n"),
            chip("last()"),
        ];
        let ask = Ask { spans: spans.into(), look: &look, color: Color::BLACK, scale: 1.0, link: Color::BLACK, right: false };
        for width in (90..400).step_by(3) {
            let layout = engine.layout(&ask, Some(width as f32));
            let words = crate::draw::Words { layout: layout.clone(), light: None, link: None, at: kurbo::Point::ZERO };
            let chips = words.chips();
            assert_eq!(chips.len(), 4, "at {width}");
            for (b, like) in &chips {
                assert!(b.x0 > -0.01, "{b:?} is out of the text at {width}");
                assert!(b.x1 < f64::from(width) + 0.6, "{b:?} is out of the text at {width}");
                // Its first letter is inside, as far from the edge as asked.
                let letter = layout.lines().flat_map(|l| l.items().collect::<Vec<_>>()).any(|i| {
                    let parley::PositionedLayoutItem::GlyphRun(g) = i else { return false };
                    g.style().brush.chip.is_some() && (f64::from(g.offset()) - b.x0 - f64::from(like.pad.0)).abs() < 0.01
                });
                assert!(letter, "{b:?} at {width}");
            }
        }
    }

    #[test]
    fn letters_can_be_closer_together() {
        let mut engine = TextEngine::new(Fonts::Bundled);
        let mut wide = |by: f32, scale: f32| {
            let look = crate::el::text::<()>("").font_size(24.0).letter_spacing(by).look.clone();
            let spans = vec![Span::new("What should we work on in notes?")];
            let ask = Ask { spans: spans.into(), look: &look, color: Color::BLACK, scale, link: Color::BLACK, right: false };
            f64::from(engine.layout(&ask, None).full_width())
        };
        // 32 letters.
        assert!((wide(0.0, 1.0) - wide(-0.6, 1.0) - 19.2).abs() < 0.1);
        assert!((wide(0.0, 2.0) - wide(-0.6, 2.0) - 38.4).abs() < 0.2);
    }

    #[test]
    fn a_word_can_be_a_little_heavier() {
        let mut engine = TextEngine::new(Fonts::Bundled);
        let look = crate::el::text::<()>("").look.clone();
        // What the first letters ask their font for. The bundled one has a single weight, so they look the same with it.
        let mut weight = |first: Span| {
            let spans = vec![first, Span::new(" Drinks green tea")];
            let ask = Ask { spans: spans.into(), look: &look, color: Color::BLACK, scale: 1.0, link: Color::BLACK, right: false };
            let layout = engine.layout(&ask, None);
            layout.lines().find_map(|l| l.runs().next().map(|r| r.font_attrs().weight.value()))
        };
        let saved = || Span::new("Saved:");
        assert_eq!(weight(saved()), Some(400.0));
        assert_eq!(weight(saved().weight(500.0)), Some(500.0), "another weight is another text");
        assert_eq!(weight(saved().weight(600.0)), Some(600.0));
        assert_eq!(weight(saved().bold()), Some(650.0));
        assert_eq!(weight(saved().bold().weight(500.0)), Some(500.0));
    }

    #[test]
    fn letters_of_any_font_keep_to_their_columns() {
        let (wide, plain) = ("|日本語| 🙂 |e\u{301}|", "|123456| 12 |e|");
        assert_eq!(bars(plain, false), bars(plain, true));
        let off = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off(&bars(wide, false), &bars(plain, false)) > 1.0, "the fonts would do it by themselves");
        assert!(off(&bars(wide, true), &bars(plain, true)) < 0.1, "{:?} {:?}", bars(wide, true), bars(plain, true));
    }

    #[test]
    fn typing_into_a_long_text_does_not_fill_the_memory() {
        let mut engine = TextEngine::new(Fonts::Bundled);
        let look = crate::el::text::<()>("").look.clone();
        for n in 0..50 {
            engine.next_frame();
            let spans = vec![Span::new("a long text ".repeat(300) + &"a".repeat(n))];
            let ask = Ask { spans: spans.into(), look: &look, color: Color::BLACK, scale: 1.0, link: Color::BLACK, right: false };
            engine.layout(&ask, Some(500.0));
        }
        assert!(engine.cache.len() < 15, "{} are kept", engine.cache.len());
    }
}
