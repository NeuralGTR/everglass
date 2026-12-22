use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use parley::style::{FontStyle, FontWeight};
use parley::{Alignment, AlignmentOptions, FontContext, FontFamily, Layout, LayoutContext, LineHeight, StyleProperty};
use peniko::Color;
use unicode_width::UnicodeWidthStr;

use crate::app::{FontUse, Fonts};
use crate::el::{Cut, Look, Span};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ink {
    pub color: [u8; 4],
    /// The box behind it.
    pub chip: Option<InkChip>,
    /// What is painted behind it, as tall as the line.
    pub behind: Option<[u8; 4]>,
    /// The line under it.
    pub wavy: Option<[u8; 4]>,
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

pub(crate) type TextLayout = Layout<Ink>;

fn bytes(c: Color) -> [u8; 4] {
    let c = c.to_rgba8();
    [c.r, c.g, c.b, c.a]
}

pub(crate) fn ink(c: Color) -> Ink {
    Ink { color: bytes(c), chip: None, behind: None, wavy: None }
}

/// Everything needed to lay out a piece of text, apart from how wide it may be.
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

/// Shapes text, and keeps what it shaped for the next frame.
pub(crate) struct TextEngine {
    fonts: FontContext,
    layouts: LayoutContext<Ink>,
    cache: HashMap<u64, (Rc<TextLayout>, u64)>,
    frame: u64,
    sans: String,
    mono: String,
}

impl TextEngine {
    pub fn new(which: Fonts) -> Self {
        let mut fonts = FontContext::new();
        let (sans, mono) = match which {
            Fonts::System => ("system-ui, sans-serif", "ui-monospace, SF Mono, Menlo, Cascadia Mono, Consolas, monospace"),
            Fonts::Bundled => {
                fonts.collection =
                    parley::fontique::Collection::new(parley::fontique::CollectionOptions { system_fonts: false, ..Default::default() });
                for data in [epaint_default_fonts::UBUNTU_LIGHT, epaint_default_fonts::HACK_REGULAR] {
                    fonts.collection.register_fonts(peniko::Blob::from(data.to_vec()), None);
                }
                ("Ubuntu, Hack", "Hack")
            }
        };
        Self { fonts, layouts: LayoutContext::new(), cache: HashMap::new(), frame: 0, sans: sans.into(), mono: mono.into() }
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
        if self.cache.len() > 2000 {
            let old = self.frame.saturating_sub(120);
            self.cache.retain(|_, (_, used)| *used > old);
        }
    }

    pub fn layout(&mut self, ask: &Ask<'_>, width: Option<f32>) -> Rc<TextLayout> {
        let width = width.map(|w| w.max(0.0));
        let mut h = DefaultHasher::new();
        for s in ask.spans.iter() {
            s.text.hash(&mut h);
            (
                s.bold,
                s.italic,
                s.mono,
                s.underline,
                s.strike,
                s.color.map(bytes),
                s.chip.map(|c| (bytes(c.fill), c.edge.map(bytes), [c.radius, c.pad.0, c.pad.1, c.size].map(f32::to_bits))),
                s.link.is_some(),
                (s.behind.map(bytes), s.wavy.map(bytes)),
            )
                .hash(&mut h);
        }
        let l = ask.look;
        (ask.right, l.size.to_bits(), l.weight.to_bits(), l.line_height.to_bits(), l.mono, l.cells, l.center_text).hash(&mut h);
        (bytes(ask.color), bytes(ask.link), ask.scale.to_bits(), width.map(f32::to_bits)).hash(&mut h);
        let key = h.finish();
        if let Some((layout, used)) = self.cache.get_mut(&key) {
            *used = self.frame;
            return layout.clone();
        }
        let layout = Rc::new(self.shape(ask, width));
        self.cache.insert(key, (layout.clone(), self.frame));
        layout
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

    /// `more` is the room that parts of the text take besides their own.
    fn shape_with(&mut self, ask: &Ask<'_>, all: &str, width: Option<f32>, more: &[(Range<usize>, f32)]) -> TextLayout {
        let mut b = self.layouts.ranged_builder(&mut self.fonts, all, 1.0, false);
        let family = if ask.look.mono { self.mono.as_str() } else { self.sans.as_str() };
        b.push_default(FontFamily::Source(family.into()));
        b.push_default(StyleProperty::FontSize(ask.look.size * ask.scale));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(ask.look.weight)));
        b.push_default(LineHeight::FontSizeRelative(ask.look.line_height));
        b.push_default(StyleProperty::Brush(ink(ask.color)));
        // Code is read letter by letter: `--` and `=>` stay two.
        let apart = || StyleProperty::FontFeatures(parley::FontFeatures::Source("\"liga\" 0, \"calt\" 0".into()));
        if ask.look.mono {
            b.push_default(apart());
        }
        b.push_default(StyleProperty::OverflowWrap(parley::OverflowWrap::Anywhere));
        let mut at = 0;
        for s in ask.spans.iter() {
            let range = at..at + s.text.len();
            at = range.end;
            if range.is_empty() {
                continue;
            }
            if s.bold {
                b.push(StyleProperty::FontWeight(FontWeight::new(ask.look.weight.max(650.0))), range.clone());
            }
            if s.italic {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            }
            if s.mono {
                b.push(FontFamily::Source(self.mono.as_str().into()), range.clone());
                b.push(apart(), range.clone());
            }
            if s.underline || s.link.is_some() {
                b.push(StyleProperty::Underline(true), range.clone());
            }
            if s.strike {
                b.push(StyleProperty::Strikethrough(true), range.clone());
            }
            let color = s.color.or(s.link.as_ref().map(|_| ask.link));
            if let Some(chip) = s.chip {
                let like = InkChip { fill: bytes(chip.fill), edge: chip.edge.map(bytes), radius: chip.radius, pad: chip.pad };
                let wavy = s.wavy.map(bytes);
                b.push(StyleProperty::Brush(Ink { chip: Some(like), wavy, ..ink(color.unwrap_or(ask.color)) }), range.clone());
                b.push(StyleProperty::FontSize(ask.look.size * ask.scale * chip.size), range.clone());
                // The box needs room on both sides: the letter before it and its own last one take more.
                let last = range.end - s.text.chars().next_back().map_or(0, char::len_utf8);
                b.push(StyleProperty::LetterSpacing(chip.pad.0), last..range.end);
                if let Some(before) = all[..range.start].chars().next_back().filter(|c| *c != '\n') {
                    b.push(StyleProperty::LetterSpacing(chip.pad.0), range.start - before.len_utf8()..range.start);
                }
            } else if color.is_some() || s.behind.is_some() || s.wavy.is_some() {
                let (behind, wavy) = (s.behind.map(bytes), s.wavy.map(bytes));
                b.push(StyleProperty::Brush(Ink { behind, wavy, ..ink(color.unwrap_or(ask.color)) }), range);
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
        layout.break_all_lines(width);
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
        self.layout(&cut(ask, lo, total), None)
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
    for s in ask.spans.iter() {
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
            spans.push(Span { text: kept, ..s.clone() });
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
        let look = crate::el::text::<()>("").mono().when(cells, |t| t.cells()).look;
        let spans = vec![Span::new(text)];
        let l = engine
            .layout(&Ask { spans: spans.into(), look: &look, color: Color::BLACK, scale: 1.0, link: Color::BLACK, right: false }, None);
        let at = |i| Cursor::from_byte_index(&l, i, Affinity::Downstream).geometry(&l, 1.0).x0 as f32;
        text.match_indices('|').map(|(i, _)| at(i)).collect()
    }

    #[test]
    fn letters_of_any_font_keep_to_their_columns() {
        let (wide, plain) = ("|日本語| 🙂 |e\u{301}|", "|123456| 12 |e|");
        assert_eq!(bars(plain, false), bars(plain, true));
        let off = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off(&bars(wide, false), &bars(plain, false)) > 1.0, "the fonts would do it by themselves");
        assert!(off(&bars(wide, true), &bars(plain, true)) < 0.1, "{:?} {:?}", bars(wide, true), bars(plain, true));
    }
}
