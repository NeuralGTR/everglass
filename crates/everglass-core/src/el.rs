use rustc_hash::{FxHashMap as HashMap, FxHasher};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::panic::Location;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use accesskit::Role;
use kurbo::{BezPath, Point, RoundedRectRadii, Vec2};
use peniko::Color;
use taffy::prelude::*;

use crate::carry::Carried;
use crate::code::CodeLook;
use crate::draw::Paint;
use crate::film::Film;
use crate::image::Image;
use crate::input::{Key, Mods, Pasted};
use crate::motion::Spring;
use crate::pen::Pen;
use crate::video::{Video, VideoEvent};

/// The place in the app's code that made an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    /// The file, as the compiler names it.
    pub file: &'static str,
    /// The line, counted from 1.
    pub line: u32,
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The same on every system: Windows' compiler writes the path its own way.
        write!(f, "{}:{}", self.file.replace('\\', "/"), self.line)
    }
}

/// A run of text with its own look, for [`rich`].
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// The words.
    pub text: String,
    /// In bold letters.
    pub bold: bool,
    /// How heavy its letters are, instead of those of the text around it.
    pub weight: Option<f32>,
    /// In italic letters.
    pub italic: bool,
    /// In letters that are all as wide.
    pub mono: bool,
    /// With a line under it.
    pub underline: bool,
    /// The colour of the line under it, instead of that of its letters.
    pub underline_color: Option<Color>,
    /// The same while the pointer is over the link it is in.
    pub hover_underline_color: Option<Color>,
    /// With a line through it.
    pub strike: bool,
    /// Its colour, instead of that of the text around it.
    pub color: Option<Color>,
    /// A small box behind it, as code in a sentence has.
    pub chip: Option<Chip>,
    /// What is painted behind it, as tall as the line.
    pub behind: Option<Color>,
    /// A wavy line under it: a mistake.
    pub wavy: Option<Color>,
    /// Where pressing it leads.
    pub link: Option<String>,
    /// What stands in the line instead of words, from [`Span::drawn`].
    pub drawn: Option<Drawn>,
}

/// A drawing that stands in a line of text, made with [`Span::drawn`].
#[derive(Clone)]
pub struct Drawn {
    pub(crate) label: String,
    pub(crate) size: kurbo::Size,
    pub(crate) depth: f64,
    pub(crate) draw: Arc<dyn Fn(&mut Pen<'_>) + Send + Sync>,
    /// Which of the text's spans it was, once a part of the text is left out.
    pub(crate) nth: Option<usize>,
}

impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        // What it draws can't be compared.
        (&self.label, self.size, self.depth) == (&o.label, o.size, o.depth)
    }
}

impl std::fmt::Debug for Drawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Drawn({:?}, {}x{}, {} deep)", self.label, self.size.width, self.size.height, self.depth)
    }
}

/// The one letter that a drawing is in its text.
const OBJECT: &str = "\u{fffc}";

/// What a text says to who can't see it, and to who copies it: drawings say their label.
pub(crate) fn said(spans: &[Span]) -> String {
    said_in(spans, 0..usize::MAX)
}

/// What a part of a text says.
pub(crate) fn said_in(spans: &[Span], bytes: std::ops::Range<usize>) -> String {
    let (mut out, mut at) = (String::new(), 0);
    for s in spans {
        let (from, to) = (bytes.start.max(at) - at, bytes.end.min(at + s.text.len()).saturating_sub(at));
        at += s.text.len();
        if let Some(part) = s.text.get(from..to).filter(|p| !p.is_empty()) {
            out.push_str(s.in_line().map_or(part, |d| &d.label));
        }
    }
    out
}

/// A small box behind some words of a text. It is as tall as they are, not as their line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chip {
    /// What the box is filled with.
    pub fill: Color,
    /// A line around the box.
    pub edge: Option<Color>,
    /// How round the corners of the box are.
    pub radius: f32,
    /// How far it reaches past the words, sideways and up and down.
    pub pad: (f32, f32),
    /// How large the words in it are next to the others.
    pub size: f32,
}

impl Chip {
    /// A box of this colour, a little rounded, with room on both sides.
    pub fn new(fill: Color) -> Self {
        Self { fill, edge: None, radius: 5.0, pad: (5.0, 1.5), size: 1.0 }
    }
}

type Parts = Rc<dyn Fn(&str) -> Vec<Span>>;

/// Where a line that doesn't fit is cut. All of it is still its name, and shown when the pointer rests on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cut {
    /// `A long na…`
    End,
    /// `/home/…/notes.md`: both ends say something.
    Middle,
    /// `…/last/notes.md`
    Start,
}

impl Span {
    /// Words that look like the text around them.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: false,
            weight: None,
            italic: false,
            mono: false,
            underline: false,
            underline_color: None,
            hover_underline_color: None,
            strike: false,
            color: None,
            chip: None,
            behind: None,
            wavy: None,
            link: None,
            drawn: None,
        }
    }
    /// A drawing in the line, such as a formula or a small picture. It breaks into lines with the words, as one letter.
    ///
    /// `depth` is how much of its height is below the line that letters stand on. `label` is what it says: it is read out,
    /// copied and found by agents. The [`Pen`] draws as in a [`canvas`]. It grows with the user's text size by itself, so
    /// draw as if that was 1. [`Pen::color`] is the colour of the words around it.
    ///
    /// ```
    /// use everglass_core::{Rect, Size, Span};
    /// let square = Span::drawn("a square", Size::new(12.0, 12.0), 2.0, |pen| {
    ///     pen.stroke(&Rect::new(1.0, 1.0, 11.0, 11.0), 1.0, pen.color);
    /// });
    /// # let _ = square;
    /// ```
    pub fn drawn(label: impl Into<String>, size: kurbo::Size, depth: f64, draw: impl Fn(&mut Pen<'_>) + Send + Sync + 'static) -> Self {
        let drawn = Drawn { label: label.into(), size, depth, draw: Arc::new(draw), nth: None };
        Self { drawn: Some(drawn), ..Self::new(OBJECT) }
    }
    /// The drawing, unless its text was made something else.
    pub(crate) fn in_line(&self) -> Option<&Drawn> {
        self.drawn.as_ref().filter(|_| self.text == OBJECT)
    }
    /// In bold letters.
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    /// How heavy its letters are: 400 is usual, 700 is bold. It goes before [`bold`](Self::bold).
    pub fn weight(mut self, w: f32) -> Self {
        self.weight = Some(w);
        self
    }
    /// In italic letters.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    /// In letters that are all as wide, for code.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// With a line under it.
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    /// The line under it in this colour, when it has one: a link always does.
    pub fn underline_color(mut self, c: Color) -> Self {
        self.underline_color = Some(c);
        self
    }
    /// The line under a [`link`](Self::link) in this colour while the pointer is over that link, on all its lines. Parts with one
    /// address, one after the other, are one link, so give it to each of them.
    pub fn hover_underline_color(mut self, c: Color) -> Self {
        self.hover_underline_color = Some(c);
        self
    }
    /// With a line through it.
    pub fn strike(mut self) -> Self {
        self.strike = true;
        self
    }
    /// In this colour.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// Puts a small box behind it, and makes it a little smaller, as code in a sentence is shown.
    pub fn chip(self, fill: Color, edge: Color) -> Self {
        self.chip_like(Chip { edge: Some(edge), size: 0.875, ..Chip::new(fill) })
    }
    /// Puts a small box behind it that looks like this.
    pub fn chip_like(mut self, chip: Chip) -> Self {
        self.chip = Some(chip);
        self
    }
    /// Paints this behind it, as tall as its line: a marker, or the cursor of a terminal.
    pub fn behind(mut self, c: Color) -> Self {
        self.behind = Some(c);
        self
    }
    /// Draws a wavy line of this colour under it: a mistake, a word to look at.
    pub fn wavy(mut self, c: Color) -> Self {
        self.wavy = Some(c);
        self
    }
    /// Opens this web address in the browser, unless the text has an [`El::on_link`].
    pub fn link(mut self, url: impl Into<String>) -> Self {
        self.link = Some(url.into());
        self
    }
}

/// Which link each span is in, counted from the first. Parts of one link that look different are still one link.
pub(crate) fn links(spans: &[Span]) -> Vec<Option<usize>> {
    let (mut last, mut count) = (None, 0);
    let each = spans.iter().map(|s| {
        if s.text.is_empty() {
            return None;
        }
        if s.link.is_some() && s.link.as_ref() != last {
            count += 1;
        }
        last = s.link.as_ref();
        last.map(|_| count - 1)
    });
    each.collect()
}

/// What an element is.
pub enum Kind<M> {
    /// A box with children.
    Box,
    /// Text, in one or more parts.
    Text(Vec<Span>),
    /// A field to type in.
    Input {
        /// What is in it.
        value: String,
        /// What it shows while it is empty.
        placeholder: String,
        /// Whether it has several lines.
        multiline: bool,
    },
    /// Text of many lines to edit, of which only those in sight are laid out.
    Code {
        /// The text.
        value: Arc<str>,
        /// What it looks like.
        look: Box<CodeLook>,
    },
    /// Rows made only while they can be seen.
    List {
        /// How many rows there are.
        count: usize,
        /// How tall a row is, or about how tall when they differ.
        row_height: f32,
        /// Makes a row.
        row: Rc<dyn Fn(usize) -> El<M>>,
        /// Rows are as tall as what is in them, and `row_height` is only a first guess.
        fitted: bool,
    },
    /// A picture.
    Image {
        /// The picture.
        image: Image,
        /// What happens when its box has another shape.
        fit: Fit,
    },
    /// Drawn by the app.
    Canvas(Draws),
    /// A web page, shown by the system.
    Web(Box<crate::Web>),
    /// The picture of another program.
    Live(crate::Live),
    /// A shape in one colour.
    Icon {
        /// The shape.
        path: Arc<BezPath>,
        /// The square the path was drawn in.
        view: f64,
        /// Drawn as a line this wide in that square, or filled.
        line: Option<f64>,
    },
}

pub(crate) type Suggests<M> = Rc<dyn Fn() -> Option<El<M>>>;

pub(crate) type OnLive<M> = Rc<dyn Fn(crate::LiveEvent) -> Option<M>>;

type Draws = Rc<dyn Fn(&mut Pen<'_>)>;

/// How a picture fills a box of another shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// All of it shows, with room left over.
    Contain,
    /// It fills the box, and what sticks out is cut.
    Cover,
}

/// What the mouse pointer looks like over an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    /// The usual one.
    #[default]
    Arrow,
    /// For what can be pressed.
    Hand,
    /// For text.
    Text,
    /// For what can be picked up.
    Grab,
    /// While something is carried.
    Grabbing,
    /// For an edge that moves sideways.
    ResizeX,
    /// For an edge that moves up and down.
    ResizeY,
    /// For placing something exactly.
    Cross,
    /// For what can't be done here.
    No,
}

/// Where a popup or tooltip goes, next to what it belongs to. It moves to the other side when there is no room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Under it.
    Below,
    /// Over it.
    Above,
    /// After it in the direction of reading: on the right in English.
    After,
    /// Before it in the direction of reading: on the left in English.
    Before,
}

/// A press that moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    /// Whether it starts, goes on or ends.
    pub phase: Phase,
    /// Where the pointer is in the window.
    pub at: Point,
    /// How far it went since the last one.
    pub by: Vec2,
    /// Where it is across the element, 0 to 1 when inside it, from the side reading starts.
    pub part: Vec2,
}

/// Where a drag is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The pointer went down and began to move.
    Start,
    /// The pointer moved on.
    Move,
    /// The pointer was let go.
    End,
}

/// A number in a range, as a slider or a progress bar shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    /// Where it is now.
    pub value: f64,
    /// The least it can be.
    pub min: f64,
    /// The most it can be.
    pub max: f64,
}

/// What a [`lines`] element knows about its lines without laying them out.
#[derive(Clone)]
pub(crate) struct Lines {
    pub words: Rc<dyn Fn(usize) -> Vec<Span>>,
    pub goes_on: Option<Rc<dyn Fn(usize) -> bool>>,
}

/// The look of one of its lines: its letters, and nothing of its box.
pub(crate) fn line_of(l: &Look, line_height: f32) -> Look {
    let plain = make::<()>(Kind::Box, FlexDirection::Row).look.clone();
    Look { size: l.size, weight: l.weight, line_height, mono: l.mono, cells: l.cells, even: l.even, spacing: l.spacing, ..plain }
}

type OnSelect<M> = Rc<dyn Fn(std::ops::Range<usize>) -> M>;
type OnPoint<M> = Rc<dyn Fn(Option<(Point, kurbo::Size)>) -> M>;

type OnRows<M> = Rc<dyn Fn(std::ops::Range<usize>) -> M>;
type Takes<M> = Rc<dyn Fn(&Carried) -> Option<M>>;
type OnCarry<M> = Rc<dyn Fn(Option<&Carried>) -> M>;
type OnKey<M> = Rc<dyn Fn(&Key, Mods) -> Option<M>>;

pub(crate) struct Popup<M> {
    pub side: Side,
    /// The key of the box around its owner that it opens beside, instead of the owner itself.
    pub beside: Option<String>,
    /// How far away it is, and how far in from the edge it is in line with.
    pub room: Option<(f64, f64)>,
    /// Its end is where the end of its owner is.
    pub end: bool,
    /// It is no taller than there is room beside its owner.
    pub fits: bool,
    /// Opened with the other mouse button, at the pointer.
    pub context: bool,
    pub make: Rc<dyn Fn() -> El<M>>,
}

/// Where a layer is, when its layout doesn't say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    /// Next to its owner; with true their ends line up, not their starts.
    Side(Side, bool),
    At(Point),
}

/// Where an element comes from the first time it appears, or goes to when it leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enter {
    /// How opaque it is at first, from 0 to 1.
    pub opacity: f64,
    /// How far from its place it is at first.
    pub from: Vec2,
    /// How large it is at first; 1 is its own size.
    pub scale: f64,
}

impl Enter {
    /// Only fades.
    pub fn fade() -> Self {
        Self { opacity: 0.0, from: Vec2::ZERO, scale: 1.0 }
    }
    /// Fades in while growing from this much of its size.
    pub fn scale(scale: f64) -> Self {
        Self { opacity: 0.0, from: Vec2::ZERO, scale }
    }
    /// Fades in while moving from this far away.
    pub fn from(x: f64, y: f64) -> Self {
        Self { opacity: 0.0, from: Vec2::new(x, y), scale: 1.0 }
    }
}

/// Where children go across the direction they are laid out in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// At the start.
    Start,
    /// In the middle.
    Center,
    /// At the end.
    End,
    /// As large as the box.
    Stretch,
}

/// Where children go along the direction they are laid out in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    /// At the start.
    Start,
    /// In the middle.
    Center,
    /// At the end.
    End,
    /// As far apart as the box allows, the first and last at its edges.
    Between,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub fill: Option<Color>,
    /// Painted over the fill.
    pub paint: Option<Paint>,
    /// How much what is behind is blurred.
    pub glass: Option<f64>,
    /// The fill over the desktop, where that is seen.
    pub desktop_fill: Option<Color>,
    pub hover_fill: Option<Color>,
    /// The fill while the pointer is over its group.
    pub group_hover_fill: Option<Color>,
    pub press_fill: Option<Color>,
    /// The colour of its text while the pointer is over it, and while it is over its group.
    pub hover_color: Option<Color>,
    pub group_hover_color: Option<Color>,
    pub border: Option<(f32, Color)>,
    /// The colour of the border while the keyboard is in it.
    pub focus_border: Option<Color>,
    /// The colour of a field's placeholder.
    pub hint: Option<Color>,
    /// Shows how far it is scrolled.
    pub bar: bool,
    /// How long the pieces of the border are, and the gaps between them.
    pub dash: Option<(f64, f64)>,
    pub radius: f64,
    /// Its own for each corner, from the upper one at the start of a line, going round.
    pub corners: Option<[f64; 4]>,
    pub edges: Vec<(Side, f32, Color)>,
    pub shadow: Option<(f64, f64, Color)>,
    pub opacity: f32,
    pub color: Option<Color>,
    pub size: f32,
    pub weight: f32,
    pub line_height: f32,
    /// Added between letters, in logical pixels.
    pub spacing: f32,
    pub mono: bool,
    /// Its figures are all as wide.
    pub even: bool,
    /// Every letter in a column of its own.
    pub cells: bool,
    /// Lines end only where the text says so.
    pub no_wrap: bool,
    /// Takes all the width it may have once it has more than one line.
    pub wrap_wide: bool,
    pub center_text: bool,
    pub cut: Option<Cut>,
}

impl Look {
    pub fn radii(&self, right_to_left: bool) -> RoundedRectRadii {
        match self.corners {
            Some([a, b, c, d]) if right_to_left => RoundedRectRadii::new(b, a, d, c),
            Some([a, b, c, d]) => RoundedRectRadii::new(a, b, c, d),
            None => self.radius.into(),
        }
    }
}

/// What the system's own menus do to a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Cut,
    Copy,
    Paste,
    All,
    /// Puts the nth of what may have been meant in the place of the selected word.
    Instead(usize),
    /// Tells the dictionary that the word is right.
    Learn,
    /// Shows the selected text in the system's dictionary.
    LookUp,
    /// Opens the link that the menu is for, or copies its address.
    OpenLink,
    CopyLink,
    /// A menu item that isn't the app's.
    Does(crate::menu::Does),
}

/// Two fingers that move apart or together, or a wheel turned with Command or Control held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// How many times larger: under 1 is smaller.
    pub by: f64,
    /// Around where, from 0 to 1 across and down the element.
    pub part: Vec2,
}

/// One element of a view: a box, some text, a text field or a list.
///
/// Every element remembers the line of code that made it, so a tool can lead from a pixel back to the source.
pub struct El<M>(Box<Made<M>>);

impl<M> std::ops::Deref for El<M> {
    type Target = Made<M>;
    fn deref(&self) -> &Made<M> {
        &self.0
    }
}

impl<M> std::ops::DerefMut for El<M> {
    fn deref_mut(&mut self) -> &mut Made<M> {
        &mut self.0
    }
}

/// What an element is made of. It has a place of its own, so that handing an element on costs nothing.
#[doc(hidden)]
pub struct Made<M> {
    pub(crate) kind: Kind<M>,
    pub(crate) source: Source,
    pub(crate) key: Option<String>,
    pub(crate) style: Style,
    pub(crate) look: Look,
    pub(crate) role: Option<Role>,
    pub(crate) label: Option<String>,
    pub(crate) press: Option<M>,
    pub(crate) many: bool,
    pub(crate) input: Option<Rc<dyn Fn(String) -> M>>,
    /// It is what a field suggests: it is in front, and leaves the keyboard where it is.
    pub(crate) beside: bool,
    pub(crate) shy: bool,
    pub(crate) group: bool,
    pub(crate) paused: bool,
    pub(crate) live: bool,
    pub(crate) baseline: bool,
    pub(crate) pointer: Option<Pointer>,
    pub(crate) selectable: Option<bool>,
    pub(crate) stays_open: bool,
    pub(crate) passive: bool,
    pub(crate) target: bool,
    pub(crate) moves_window: bool,
    pub(crate) scroll_x: bool,
    pub(crate) clip: bool,
    pub(crate) is_stack: bool,
    pub(crate) disabled: bool,
    pub(crate) checked: Option<bool>,
    pub(crate) secret: bool,
    pub(crate) scroll: bool,
    pub(crate) stick_to_end: bool,
    pub(crate) layer: bool,
    pub(crate) autofocus: bool,
    pub(crate) children: Vec<El<M>>,
    /// The number of what it was made of, for one that [`El::keep`] made.
    pub(crate) kept: Option<u64>,
    /// Instead of an element: where the one from last time is, and how many are in it.
    pub(crate) again: Option<Again<M>>,
    /// It was built before, so what a build changes about it is changed already.
    pub(crate) built: bool,
    /// What few elements have. It is only there when something in it was set.
    pub(crate) more: Option<Box<More<M>>>,
}

impl<M> std::ops::Deref for Made<M> {
    type Target = More<M>;
    fn deref(&self) -> &More<M> {
        self.more.as_deref().unwrap_or(const { &More::NONE })
    }
}

impl<M> std::ops::DerefMut for Made<M> {
    fn deref_mut(&mut self) -> &mut More<M> {
        self.more.get_or_insert_with(|| Box::new(More::NONE))
    }
}

impl<M> More<M> {
    const NONE: Self = Self {
        press_with: None,
        submit: None,
        commit: None,
        suggests: None,
        active: None,
        step: None,
        parts: None,
        spelled: None,
        film: None,
        video: None,
        volume: 1.0,
        repeats: false,
        on_video: None,
        act: None,
        on_zoom: None,
        dismiss: None,
        popup: None,
        tooltip: None,
        on_link: None,
        on_hover: None,
        on_point: None,
        outside: None,
        middle: None,
        double: None,
        stays: false,
        on_drag: None,
        on_drop: None,
        on_rows: None,
        follow: None,
        kept_rows: Vec::new(),
        focus: None,
        sorted: None,
        level: None,
        expanded: None,
        carries: None,
        takes: None,
        on_carry: None,
        on_files_over: None,
        on_paste: None,
        on_web: None,
        on_live: None,
        on_text: None,
        on_letters: None,
        on_select: None,
        whole: Vec::new(),
        on_key: None,
        range: None,
        on_set: None,
        pulse: None,
        shimmer: None,
        anchor: None,
        exit: None,
        enter: None,
        motion: None,
        lines: None,
        allow: Vec::new(),
    };
}

/// Stands for an element that is the same as last time.
pub(crate) struct Again<M> {
    /// Where it was among all elements, and how many there are with those in it.
    pub at: (usize, usize),
    /// In debug builds it is made all the same, to see whether it really is the same.
    pub new: Option<El<M>>,
}

/// The elements of the last build that can be kept.
#[derive(Default)]
pub(crate) struct Known {
    /// By the number of what they were made of: where it was, and how many elements with those in it.
    at: HashMap<u64, (usize, usize)>,
    /// Whether some are in others.
    nested: bool,
    /// Those that are kept, from where to where.
    taken: BTreeMap<usize, usize>,
}

impl Known {
    pub fn new(at: HashMap<u64, (usize, usize)>, nested: bool) -> Self {
        Self { at, nested, taken: BTreeMap::new() }
    }

    /// Each can be there once, on its own or in another one that is kept.
    fn take(&mut self, number: u64) -> Option<(usize, usize)> {
        let (from, many) = self.at.remove(&number)?;
        if !self.nested {
            return Some((from, many));
        }
        let before = self.taken.range(..=from).next_back().is_some_and(|(_, end)| *end > from);
        let inside = self.taken.range(from..).next().is_some_and(|(start, _)| *start < from + many);
        if before || inside {
            return None;
        }
        self.taken.insert(from, from + many);
        Some((from, many))
    }
}

thread_local! {
    /// What the window that is being built can keep.
    pub(crate) static KNOWN: RefCell<Known> = RefCell::default();
}

/// What few elements have, kept apart so that the others stay small.
#[doc(hidden)]
pub struct More<M> {
    pub(crate) press_with: Option<Rc<dyn Fn(Mods) -> M>>,
    pub(crate) submit: Option<M>,
    pub(crate) commit: Option<Rc<dyn Fn(String) -> M>>,
    pub(crate) suggests: Option<Suggests<M>>,
    /// The key of the part the keyboard is on.
    pub(crate) active: Option<String>,
    pub(crate) step: Option<f64>,
    pub(crate) parts: Option<Parts>,
    /// The language its spelling is checked in; empty for the app's.
    pub(crate) spelled: Option<String>,
    /// The frames, for a picture that moves, and whether it stands still.
    pub(crate) film: Option<Film>,
    pub(crate) video: Option<Video>,
    /// How loud its video is, from 0 to 1.
    pub(crate) volume: f32,
    pub(crate) repeats: bool,
    pub(crate) on_video: Option<Rc<dyn Fn(VideoEvent) -> M>>,
    pub(crate) act: Option<Act>,
    pub(crate) on_zoom: Option<Rc<dyn Fn(Zoom) -> M>>,
    pub(crate) dismiss: Option<M>,
    pub(crate) popup: Option<Popup<M>>,
    pub(crate) tooltip: Option<String>,
    pub(crate) on_link: Option<Rc<dyn Fn(String) -> M>>,
    pub(crate) on_hover: Option<Rc<dyn Fn(bool) -> M>>,
    pub(crate) on_point: Option<OnPoint<M>>,
    pub(crate) outside: Option<M>,
    /// The middle mouse button.
    pub(crate) middle: Option<M>,
    /// Two presses close after each other.
    pub(crate) double: Option<M>,
    /// It stays in sight while what it is in scrolls sideways.
    pub(crate) stays: bool,
    pub(crate) on_drag: Option<Rc<dyn Fn(Drag) -> M>>,
    pub(crate) on_drop: Option<Rc<dyn Fn(Vec<PathBuf>) -> M>>,
    pub(crate) on_rows: Option<OnRows<M>>,
    /// The row of a list that is kept in sight.
    pub(crate) follow: Option<usize>,
    /// The rows of a list that are built out of sight too.
    pub(crate) kept_rows: Vec<usize>,
    pub(crate) focus: Option<bool>,
    pub(crate) sorted: Option<bool>,
    pub(crate) level: Option<usize>,
    pub(crate) expanded: Option<bool>,
    pub(crate) carries: Option<String>,
    pub(crate) takes: Option<Takes<M>>,
    pub(crate) on_carry: Option<OnCarry<M>>,
    pub(crate) on_files_over: Option<Rc<dyn Fn(bool) -> M>>,
    pub(crate) on_paste: Option<Rc<dyn Fn(Pasted) -> M>>,
    pub(crate) on_web: Option<Rc<dyn Fn(crate::WebEvent) -> M>>,
    pub(crate) on_live: Option<OnLive<M>>,
    pub(crate) on_text: Option<Rc<dyn Fn(String) -> M>>,
    pub(crate) on_letters: Option<Rc<dyn Fn(usize, usize) -> M>>,
    pub(crate) on_select: Option<OnSelect<M>>,
    /// Words of a field that Backspace takes as one.
    pub(crate) whole: Vec<String>,
    pub(crate) on_key: Option<OnKey<M>>,
    pub(crate) range: Option<Range>,
    pub(crate) on_set: Option<Rc<dyn Fn(f64) -> M>>,
    /// Seconds a wave takes, and how far into it this starts.
    pub(crate) pulse: Option<(f64, f64)>,
    /// The light over its letters, and how many seconds it takes.
    pub(crate) shimmer: Option<(Color, f64)>,
    pub(crate) anchor: Option<Anchor>,
    pub(crate) exit: Option<Enter>,
    /// Its rows are lines of text in its own font, and whether one goes on in the next.
    pub(crate) lines: Option<Lines>,
    pub(crate) motion: Option<Spring>,
    pub(crate) enter: Option<Enter>,
    pub(crate) allow: Vec<(crate::Rule, &'static str)>,
}

#[track_caller]
fn make<M>(kind: Kind<M>, direction: FlexDirection) -> El<M> {
    let at = Location::caller();
    El(Box::new(Made {
        kind,
        source: Source { file: at.file(), line: at.line() },
        key: None,
        style: Style { display: Display::Flex, position: Position::Relative, flex_direction: direction, ..Default::default() },
        look: Look {
            fill: None,
            paint: None,
            glass: None,
            desktop_fill: None,
            hover_fill: None,
            group_hover_fill: None,
            focus_border: None,
            hint: None,
            bar: true,
            press_fill: None,
            hover_color: None,
            group_hover_color: None,
            border: None,
            dash: None,
            radius: 0.0,
            corners: None,
            edges: Vec::new(),
            shadow: None,
            opacity: 1.0,
            color: None,
            size: 14.0,
            weight: 400.0,
            line_height: 1.45,
            spacing: 0.0,
            mono: false,
            even: false,
            cells: false,
            no_wrap: false,
            wrap_wide: false,
            center_text: false,
            cut: None,
        },
        role: None,
        label: None,
        press: None,
        many: false,
        input: None,
        beside: false,
        shy: false,
        group: false,
        paused: false,
        live: false,
        baseline: false,
        pointer: None,
        selectable: None,
        stays_open: false,
        passive: false,
        target: false,
        moves_window: false,
        scroll_x: false,
        clip: false,
        is_stack: false,
        disabled: false,
        checked: None,
        secret: false,
        scroll: false,
        stick_to_end: false,
        layer: false,
        autofocus: false,
        kept: None,
        again: None,
        built: false,
        more: None,
        children: Vec::new(),
    }))
}

/// Children side by side.
#[track_caller]
pub fn row<M>() -> El<M> {
    make(Kind::Box, FlexDirection::Row).align(Align::Center)
}

/// Children one below the other.
#[track_caller]
pub fn col<M>() -> El<M> {
    make(Kind::Box, FlexDirection::Column)
}

/// Children on top of each other, the last one in front.
#[track_caller]
pub fn stack<M>() -> El<M> {
    let mut el = make(Kind::Box, FlexDirection::Row);
    el.style.display = Display::Grid;
    el.is_stack = true;
    el
}

/// Children in this many columns of one width, row after row.
#[track_caller]
pub fn grid<M>(columns: usize) -> El<M> {
    let mut el = make(Kind::Box, FlexDirection::Row);
    el.style.display = Display::Grid;
    el.style.grid_template_columns = vec![minmax(length(0.0_f32), fr(1.0_f32)); columns.max(1)];
    el
}

/// How wide a column of a [`grid_of`] is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    /// This many pixels.
    Px(f32),
    /// This part of what is left: a column with 2 gets twice as much as one with 1.
    Share(f32),
    /// As wide as the widest thing in it.
    Fit,
}

/// Children in columns of these widths, row after row.
#[track_caller]
pub fn grid_of<M>(columns: &[Track]) -> El<M> {
    let mut el = make(Kind::Box, FlexDirection::Row);
    el.style.display = Display::Grid;
    el.style.grid_template_columns = columns
        .iter()
        .map(|c| match c {
            Track::Px(px) => length(*px),
            Track::Share(part) => minmax(length(0.0_f32), fr(*part)),
            Track::Fit => auto(),
        })
        .collect();
    el
}

/// A picture. It is as large as its pixels unless it is given a size.
#[track_caller]
pub fn image<M>(image: &Image) -> El<M> {
    make(Kind::Image { image: image.clone(), fit: Fit::Contain }, FlexDirection::Row).role(Role::Image)
}

/// A shape from SVG path data, in the colour of the text around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    path: Arc<BezPath>,
    view: f64,
    line: Option<f64>,
}

impl Icon {
    /// Drawn as lines `line` wide, in a square of `view` by `view`. None when the data can't be read.
    pub fn lines(svg: &str, view: f64, line: f64) -> Option<Self> {
        Some(Self { path: Arc::new(BezPath::from_svg(svg).ok()?), view, line: Some(line) })
    }
    /// Filled, in a square of `view` by `view`.
    pub fn filled(svg: &str, view: f64) -> Option<Self> {
        Some(Self { path: Arc::new(BezPath::from_svg(svg).ok()?), view, line: None })
    }
}

/// An icon, `size` wide and tall.
#[track_caller]
pub fn icon<M>(i: &Icon, size: f32) -> El<M> {
    make(Kind::Icon { path: i.path.clone(), view: i.view, line: i.line }, FlexDirection::Row).size(size, size)
}

/// A picture that moves. It stands still where the user asked for less motion, or with [`El::paused`]: let them stop
/// one that goes on for more than a few seconds.
#[track_caller]
pub fn film<M>(f: &Film) -> El<M> {
    let mut el = image(f.at(0.0));
    el.film = Some(f.clone());
    el
}

/// A video. It plays for as long as it is there and isn't [`paused`](El::paused), also where it is scrolled out of sight. Give
/// it a key, so that it stays the same one and [`Cx::seek`](crate::Cx::seek) finds it, and a label that says what it shows.
///
/// How to play, stop and go elsewhere is the app's to draw, from what [`on_video`](El::on_video) tells. Don't start one with
/// sound by itself, and don't start one at all where [`Env::reduced_motion`](crate::Env::reduced_motion) is on.
#[track_caller]
pub fn video<M>(v: &Video) -> El<M> {
    let mut el = image(v.first()).role(Role::Video);
    el.video = Some(v.clone());
    el
}

/// Drawn by the app: lines, shapes, words and pictures. It has the size it is given or grows to. Give it a label that says
/// what it shows, and [`on_drag`](El::on_drag) to draw with the pointer.
///
/// What it draws should come from the app's state alone, so that it is the same in a window and in a picture.
#[track_caller]
pub fn canvas<M>(draw: impl Fn(&mut Pen<'_>) + 'static) -> El<M> {
    make(Kind::Canvas(Rc::new(draw)), FlexDirection::Row)
}

/// A web page inside the window, in the system's own web view. Give it a key, so that it stays the same view, and a label.
///
/// It needs the `web` feature. The page is on top of everything the app draws, so it goes away for as long as something of
/// the app is in front of it. Screen readers read it as part of the window. Agents and pictures get its label and address,
/// not what is on the page.
#[track_caller]
pub fn web<M>(web: crate::Web) -> El<M> {
    make(Kind::Web(Box::new(web)), FlexDirection::Row)
}

/// The picture of another program, or of another part of this one, with the mouse and the keyboard going back to it. It has
/// the size it is given or grows to. Give it a key, a label that says what it is, and [`on_live`](El::on_live).
///
/// The picture is drawn pixel for pixel from the upper left corner. While its size changes, what is too large is cut and what
/// is missing stays empty, until a picture in the new size comes. The app's own things can be in front of it.
///
/// It keeps Tab and Escape for itself, so give people another key to leave it with, in [`on_key`](El::on_key).
#[track_caller]
pub fn live_view<M>(live: &crate::Live) -> El<M> {
    make(Kind::Live(live.clone()), FlexDirection::Row)
}

/// Takes the space that is left.
#[track_caller]
pub fn spacer<M>() -> El<M> {
    make(Kind::Box, FlexDirection::Row).grow()
}

/// Words. They break into lines where there is no more room.
#[track_caller]
pub fn text<M>(s: impl Into<String>) -> El<M> {
    make(Kind::Text(vec![Span::new(s)]), FlexDirection::Row)
}

/// Text whose parts look different.
#[track_caller]
pub fn rich<M>(spans: Vec<Span>) -> El<M> {
    make(Kind::Text(spans), FlexDirection::Row)
}

/// A text field showing `value`. The app owns the text: take the new one with [`El::on_input`].
#[track_caller]
pub fn input<M>(value: impl Into<String>) -> El<M> {
    make(Kind::Input { value: value.into(), placeholder: String::new(), multiline: false }, FlexDirection::Row)
}

/// An editor for code: text of any number of lines, not wrapped, in a box that scrolls both ways. The app owns the text:
/// take the new one with [`El::on_input`]. Without that it can only be read, selected and copied.
///
/// Tab indents. Escape and then Tab goes on to the next element. Enter goes under the line before it, Alt with Up or Down
/// moves lines, and Command or Control with Enter is [`El::on_submit`].
#[track_caller]
pub fn code<M>(value: impl Into<Arc<str>>) -> El<M> {
    let mut el = make(Kind::Code { value: value.into(), look: Box::default() }, FlexDirection::Row).scroll().scroll_x().cells();
    el.look.line_height = 1.5;
    el.look.size = 13.0;
    el
}

/// `count` rows of one height, in a box that scrolls. Only the rows in sight are built, so it can hold a million.
#[track_caller]
pub fn list<M: 'static>(count: usize, row_height: f32, row: impl Fn(usize) -> El<M> + 'static) -> El<M> {
    make(Kind::List { count, row_height, row: Rc::new(row), fitted: false }, FlexDirection::Column).scroll()
}

/// Like [`list`], with rows as tall as what is in them. `guess` is about how tall one is.
#[track_caller]
pub fn feed<M: 'static>(count: usize, guess: f32, row: impl Fn(usize) -> El<M> + 'static) -> El<M> {
    make(Kind::List { count, row_height: guess, row: Rc::new(row), fitted: true }, FlexDirection::Column).align(Align::Stretch).scroll()
}

/// `count` lines of letters in columns, in a box that scrolls: a terminal with everything it said before, a log. Only the
/// lines in sight are laid out. All of them can be selected and copied.
///
/// The lines have the font size and line height of the element, and are never wrapped. Use [`Span::behind`] for a cursor
/// and [`El::on_letters`] to learn how many letters fit.
#[track_caller]
pub fn lines<M: 'static>(count: usize, line: impl Fn(usize) -> Vec<Span> + 'static) -> El<M> {
    let words: Rc<dyn Fn(usize) -> Vec<Span>> = Rc::new(line);
    let each = words.clone();
    let row = Rc::new(move |i| rich(each(i)));
    let mut el = make(Kind::List { count, row_height: 0.0, row, fitted: false }, FlexDirection::Column).scroll().cells();
    el.look.line_height = 1.3;
    el.lines = Some(Lines { words, goes_on: None });
    el
}

impl<M> El<M> {
    /// Names the element among its siblings, so it keeps its state, focus and motion when they change.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }
    /// Puts one element in it, after those it has.
    #[track_caller]
    pub fn child(mut self, el: El<M>) -> Self {
        // In a stack every child shares the one cell.
        self.children.push(el);
        self
    }
    /// Puts several elements in it, after those it has.
    pub fn children(mut self, els: impl IntoIterator<Item = El<M>>) -> Self {
        self.children.extend(els);
        self
    }
    /// Puts an element in it that is only made again when `of` changed: for rows and cards of which there are many.
    ///
    /// `of` is everything `make` uses besides the [`Env`](crate::Env), such as `(name, unread)`. What it leaves out
    /// isn't seen when it changes; debug builds make the element anyway and panic when it shows something else. `key`
    /// has to be another one for each element that this line of code makes.
    ///
    /// It can hold text, pictures, drawings and boxes, also ones that are pressed. One with a field, a list, a menu or a
    /// tooltip in it is made every time, as without `keep`.
    ///
    /// ```
    /// use everglass_core::{El, col, text};
    /// let names = ["Ada", "Grace"];
    /// let page: El<()> = names.iter().fold(col(), |page, name| page.keep(*name, name, || text(*name)));
    /// ```
    #[track_caller]
    pub fn keep(mut self, key: impl Into<String>, of: impl Hash, make: impl FnOnce() -> El<M>) -> Self {
        let at = Location::caller();
        let key = key.into();
        let mut h = FxHasher::default();
        (at.file(), at.line(), at.column(), &key).hash(&mut h);
        of.hash(&mut h);
        let number = h.finish();
        let known = KNOWN.with_borrow_mut(|k| k.take(number));
        let mut el = match known {
            Some(at) => {
                let mut el = self::make(Kind::Box, FlexDirection::Row);
                el.again = Some(Again { at, new: cfg!(debug_assertions).then(make) });
                el
            }
            None => make(),
        };
        el.kept = Some(number);
        el.key = Some(key);
        self.children.push(el);
        self
    }
    /// Adds the child only when there is one.
    pub fn maybe(self, el: Option<El<M>>) -> Self {
        self.children(el)
    }
    /// Changes the element with `f` when `yes`.
    pub fn when(self, yes: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if yes { f(self) } else { self }
    }

    /// This wide.
    pub fn w(mut self, px: f32) -> Self {
        self.style.size.width = length(px);
        self
    }
    /// This tall.
    pub fn h(mut self, px: f32) -> Self {
        self.style.size.height = length(px);
        self
    }
    /// This wide and this tall.
    pub fn size(self, w: f32, h: f32) -> Self {
        self.w(w).h(h).fixed()
    }
    /// As wide as what it is in.
    pub fn w_full(mut self) -> Self {
        self.style.size.width = percent(1.0_f32);
        self
    }
    /// As tall as what it is in.
    pub fn h_full(mut self) -> Self {
        self.style.size.height = percent(1.0_f32);
        self
    }
    /// Never narrower than this.
    pub fn min_w(mut self, px: f32) -> Self {
        self.style.min_size.width = length(px);
        self
    }
    /// Never lower than this.
    pub fn min_h(mut self, px: f32) -> Self {
        self.style.min_size.height = length(px);
        self
    }
    /// Never wider than this.
    pub fn max_w(mut self, px: f32) -> Self {
        self.style.max_size.width = length(px);
        self
    }
    /// Never taller than this.
    pub fn max_h(mut self, px: f32) -> Self {
        self.style.max_size.height = length(px);
        self
    }
    /// Takes the space that is left, and may be made smaller than its content, but not than its [`min_w`](Self::min_w) and
    /// [`min_h`](Self::min_h).
    pub fn grow(mut self) -> Self {
        self.style.flex_grow = 1.0;
        self.style.flex_basis = length(0.0_f32);
        let min = &mut self.style.min_size;
        for side in [&mut min.width, &mut min.height] {
            if side.is_auto() {
                *side = length(0.0_f32);
            }
        }
        self
    }
    /// Takes this part of the room that is left, next to others that do: with 1 and 2, the second gets twice as much. It is
    /// never smaller than its [`min_w`](Self::min_w).
    pub fn share(mut self, part: f32) -> Self {
        self.style.flex_grow = part;
        self.style.flex_basis = length(0.0_f32);
        self
    }
    /// How much of what is missing it gives up, next to others that get smaller: 1 is usual, and one with 100 gives way long
    /// before one with 1. It is never smaller than its [`min_w`](Self::min_w). As in CSS, a row whose weights are less than 1
    /// together doesn't give up all that is missing, so make one larger instead of the others smaller.
    pub fn shrink(mut self, part: f32) -> Self {
        self.style.flex_shrink = part.max(0.0);
        self
    }
    /// Never made smaller than it asks to be.
    pub fn fixed(mut self) -> Self {
        self.style.flex_shrink = 0.0;
        self
    }
    /// Children that don't fit go on in the next line.
    pub fn wrap(mut self) -> Self {
        self.style.flex_wrap = FlexWrap::Wrap;
        self
    }
    /// Room inside, on every side.
    pub fn p(self, px: f32) -> Self {
        self.px(px).py(px)
    }
    /// Room inside, on the left and the right.
    pub fn px(mut self, px: f32) -> Self {
        self.style.padding.left = length(px);
        self.style.padding.right = length(px);
        self
    }
    /// Room inside, above and below.
    pub fn py(mut self, px: f32) -> Self {
        self.style.padding.top = length(px);
        self.style.padding.bottom = length(px);
        self
    }
    /// Room inside, above.
    pub fn pt(mut self, px: f32) -> Self {
        self.style.padding.top = length(px);
        self
    }
    /// Room inside, below.
    pub fn pb(mut self, px: f32) -> Self {
        self.style.padding.bottom = length(px);
        self
    }
    /// Room inside it on the side where reading starts: the left, or the right in a language written that way.
    pub fn ps(mut self, px: f32) -> Self {
        self.style.padding.left = length(px);
        self
    }
    /// Room inside it on the side where reading ends.
    pub fn pe(mut self, px: f32) -> Self {
        self.style.padding.right = length(px);
        self
    }
    /// Room around it: above, on the side where reading ends, below, and where it starts. Less than nothing moves it over
    /// what is next to it.
    pub fn margin(mut self, top: f32, end: f32, bottom: f32, start: f32) -> Self {
        self.style.margin = Rect { top: length(top), right: length(end), bottom: length(bottom), left: length(start) };
        self
    }
    /// As wide as this part of what it is in: 0.5 is half.
    pub fn w_part(mut self, part: f32) -> Self {
        self.style.size.width = percent(part);
        self
    }
    /// As wide as its widest child needs, and never narrower than what it is in. In a box that
    /// [scrolls sideways](Self::scroll_x), what fills its lines then reaches the end of the longest.
    pub fn w_content(mut self) -> Self {
        self.style.flex_shrink = 0.0;
        self.style.min_size.width = percent(1.0_f32);
        self.align_self(Align::Start)
    }
    /// As tall as this part of what it is in. That has to have a height of its own.
    pub fn h_part(mut self, part: f32) -> Self {
        self.style.size.height = percent(part);
        self
    }
    /// Room between its children.
    pub fn gap(mut self, px: f32) -> Self {
        self.style.gap = Size { width: length(px), height: length(px) };
        self
    }
    /// Places children across the direction they run in.
    pub fn align(mut self, a: Align) -> Self {
        self.style.align_items = match a {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Stretch => AlignItems::STRETCH,
        };
        self
    }
    /// Places this element across its parent, whatever the parent says.
    pub fn align_self(mut self, a: Align) -> Self {
        self.style.align_self = Some(match a {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Stretch => AlignItems::STRETCH,
        });
        self
    }
    /// Places children along the direction they run in.
    pub fn justify(mut self, j: Justify) -> Self {
        self.style.justify_content = match j {
            Justify::Start => JustifyContent::START,
            Justify::Center => JustifyContent::CENTER,
            Justify::End => JustifyContent::END,
            Justify::Between => JustifyContent::SPACE_BETWEEN,
        };
        self
    }
    /// Its children are in the middle, both ways.
    pub fn center(self) -> Self {
        self.align(Align::Center).justify(Justify::Center)
    }
    /// Taken out of the flow and placed at these distances from its parent's edges.
    pub fn absolute(mut self, top: Option<f32>, right: Option<f32>, bottom: Option<f32>, left: Option<f32>) -> Self {
        let side = |v: Option<f32>| v.map_or(auto(), length);
        self.style.position = Position::Absolute;
        self.style.inset = Rect { top: side(top), right: side(right), bottom: side(bottom), left: side(left) };
        self
    }

    /// Its colour behind everything in it.
    pub fn fill(mut self, c: Color) -> Self {
        self.look.fill = Some(c);
        self
    }
    /// Lets the desktop behind the window show through here, in the system's own material, with this colour over it: for a
    /// sidebar. It takes the place of its [`fill`](Self::fill) where [`Env::desktop`](crate::Env::desktop) says that the desktop
    /// is seen, which needs [`App::shows_desktop`](crate::App::shows_desktop). Give it a fill all the same, for everywhere else.
    /// Nothing that is behind it in the app is seen there.
    pub fn desktop_fill(mut self, c: Color) -> Self {
        self.look.desktop_fill = Some(c);
        self
    }
    /// Its colour while the pointer is over it.
    pub fn hover_fill(mut self, c: Color) -> Self {
        self.look.hover_fill = Some(c);
        self
    }
    /// Its colour while the pointer is anywhere over the [`group`](Self::group) it is in, or without one over what it is
    /// directly in: the cells of a row that have colours of their own. Its own `hover_fill` and `press_fill` go before it.
    pub fn group_hover_fill(mut self, c: Color) -> Self {
        self.look.group_hover_fill = Some(c);
        self
    }
    /// Its colour while it is pressed.
    pub fn press_fill(mut self, c: Color) -> Self {
        self.look.press_fill = Some(c);
        self
    }
    /// A line around it, inside its edge.
    pub fn border(mut self, width: f32, c: Color) -> Self {
        self.look.border = Some((width, c));
        self.style.border = Rect::length(width);
        self
    }
    /// The colour of its [`border`](Self::border) while the keyboard is in it: in a field, or in anything inside a box around
    /// one. Without a border it is a line one pixel wide that takes no room. The ring that people who use the keyboard see
    /// stays.
    pub fn focus_border(mut self, c: Color) -> Self {
        self.look.focus_border = Some(c);
        self
    }
    /// Makes its [`border`](Self::border) one of pieces this long with gaps this long, as around a place to drop files. They
    /// are made to fit, so that the line closes evenly.
    pub fn dashed(mut self, piece: f64, gap: f64) -> Self {
        self.look.dash = Some((piece, gap));
        self
    }
    /// How round its corners are.
    pub fn radius(mut self, r: f64) -> Self {
        self.look.radius = r;
        self
    }
    /// Its own for each corner: the upper one where reading starts, and on from there, going round.
    pub fn corners(mut self, top_start: f64, top_end: f64, bottom_end: f64, bottom_start: f64) -> Self {
        self.look.corners = Some([top_start, top_end, bottom_end, bottom_start]);
        self
    }
    /// A line along one side, inside the box. It takes no room.
    pub fn edge(mut self, side: Side, width: f32, c: Color) -> Self {
        self.look.edges.push((side, width, c));
        self
    }
    /// The first lines of text in the parts of a row stand on one line, whatever their sizes.
    pub fn baseline(mut self) -> Self {
        self.baseline = true;
        self.align(Align::Start)
    }
    /// A shadow so far below it, blurred so far.
    pub fn shadow(mut self, down: f64, blur: f64, c: Color) -> Self {
        self.look.shadow = Some((down, blur, c));
        self
    }
    /// How opaque it is with everything in it, from 0 to 1.
    pub fn opacity(mut self, o: f32) -> Self {
        self.look.opacity = o;
        self
    }
    /// The colour of its text.
    pub fn color(mut self, c: Color) -> Self {
        self.look.color = Some(c);
        self
    }
    /// The colour of its text and icons while the pointer is over it. As with [`color`](Self::color), it is also that of
    /// everything in it that has no colour of its own.
    pub fn hover_color(mut self, c: Color) -> Self {
        self.look.hover_color = Some(c);
        self
    }
    /// The colour of its text and icons while the pointer is anywhere over the [`group`](Self::group) it is in, or without one
    /// over what it is directly in: a muted icon that stands out with its row. Its own `hover_color` goes before it.
    pub fn group_hover_color(mut self, c: Color) -> Self {
        self.look.group_hover_color = Some(c);
        self
    }
    /// The size of its letters; 14 unless said otherwise. The user's own text size multiplies it.
    pub fn font_size(mut self, px: f32) -> Self {
        self.look.size = px;
        self
    }
    /// How heavy its letters are: 400 is usual, 700 is bold.
    pub fn weight(mut self, w: f32) -> Self {
        self.look.weight = w;
        self
    }
    /// In bold letters.
    pub fn bold(self) -> Self {
        self.weight(650.0)
    }
    /// In letters that are all as wide, for code.
    pub fn mono(mut self) -> Self {
        self.look.mono = true;
        self
    }
    /// Its figures are all as wide, so that numbers under each other stand in columns, and one that counts doesn't jump. A font
    /// that only has figures of one kind keeps them. Those for code are as wide anyway.
    pub fn even_figures(mut self) -> Self {
        self.look.even = true;
        self
    }
    /// Every letter in a column of its own, and wide ones in two, whatever font they come from. The font is that for code.
    pub fn cells(mut self) -> Self {
        self.look.cells = true;
        self.mono()
    }
    /// Which of its [`lines`] go on in the next one, because they were too long: those are copied as one.
    pub fn goes_on(mut self, f: impl Fn(usize) -> bool + 'static) -> Self {
        if let Some(l) = &mut self.lines {
            l.goes_on = Some(Rc::new(f));
        }
        self
    }
    /// Sets letters this many logical pixels further apart, or closer together when it is less than nothing, as large headings
    /// often are. It grows with the user's text size, and is left out where letters stand in columns.
    pub fn letter_spacing(mut self, by: f32) -> Self {
        self.look.spacing = by;
        self
    }
    /// How far apart its lines are, as a part of the size of its letters.
    pub fn line_height(mut self, times: f32) -> Self {
        self.look.line_height = times;
        self
    }
    /// Its lines are in the middle.
    pub fn text_center(mut self) -> Self {
        self.look.center_text = true;
        self
    }
    /// Its lines end only where the text has a new line, and none is cut: put it in something that scrolls sideways when it
    /// can be too long.
    pub fn no_wrap(mut self) -> Self {
        self.look.no_wrap = true;
        self
    }
    /// Text that goes on in a second line takes all the width it may have, as in CSS. Without it, in a column that doesn't
    /// stretch it, it is as wide as its longest line, so that a bubble around it leaves no empty room at the end.
    pub fn wrap_wide(mut self) -> Self {
        self.look.wrap_wide = true;
        self
    }
    /// One line, cut with an ellipsis when it doesn't fit.
    pub fn truncate(mut self) -> Self {
        self.look.cut = Some(Cut::End);
        self.style.min_size.width = length(0.0_f32);
        self
    }
    /// One line, cut here with an ellipsis when it doesn't fit: paths say most at their end.
    pub fn cut(mut self, at: Cut) -> Self {
        self = self.truncate();
        self.look.cut = Some(at);
        self
    }

    /// What it is to assistive technology and agents. Pressable elements are buttons unless this says otherwise.
    pub fn role(mut self, r: Role) -> Self {
        self.role = Some(r);
        self
    }
    /// Its name to assistive technology and agents, when its own text isn't one.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// On or off, for a switch, a checkbox or a selected row.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    /// It can't be used, nor can anything in it, and screen readers say so.
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }
    /// Covers the content in pictures and trees made for agents, tests and bug reports. A field also hides what is
    /// typed on screen.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// Pressing it sends this message, also with the keyboard and by screen readers.
    pub fn on_press(mut self, m: M) -> Self {
        self.press = Some(m);
        self
    }
    /// Like [`on_press`](Self::on_press), for what depends on the keys that are held, such as choosing one more.
    pub fn on_press_with(mut self, f: impl Fn(Mods) -> M + 'static) -> Self {
        self.press_with = Some(Rc::new(f));
        self
    }
    /// More than one of the things in it can be chosen, which screen readers say.
    pub fn many(mut self) -> Self {
        self.many = true;
        self
    }
    /// What to send when its text changes. The app keeps the new text and shows it in the next view.
    pub fn on_input(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.input = Some(Rc::new(f));
        self
    }
    /// Takes what was typed in a field when Enter is pressed or the keyboard leaves it, instead of every letter. Until then
    /// the field keeps it, and Escape brings back what was there.
    pub fn on_commit(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.commit = Some(Rc::new(f));
        self
    }
    /// Shown next to a field while the keyboard is in it, such as what it could be completed to. The keyboard stays in the
    /// field: Up and Down go through what can be pressed in here, Enter or a press takes it, and Escape hides it.
    pub fn suggests(mut self, make: impl Fn() -> Option<El<M>> + 'static) -> Self {
        self.suggests = Some(Rc::new(make));
        self
    }
    /// The key of the part of this that the arrow keys are on, for something that has the keyboard for all its parts, such as a calendar.
    pub fn active(mut self, key: impl Into<String>) -> Self {
        self.active = Some(key.into());
        self
    }
    /// A heading, 1 being the highest. Screen readers go from one to the next.
    pub fn heading(self, level: usize) -> Self {
        self.role(Role::Heading).level(level)
    }
    /// Screen readers say what changes in here by themselves: a result, a warning. [`toast`](crate::ui::toast) has it.
    pub fn live(mut self) -> Self {
        self.live = true;
        self
    }
    /// Two fingers move apart or together on it, or the wheel turns with Command or Control held.
    pub fn on_zoom(mut self, f: impl Fn(Zoom) -> M + 'static) -> Self {
        self.on_zoom = Some(Rc::new(f));
        self
    }
    /// Stops a [`film`] or a [`video`] where it is, and lets it go on from there.
    pub fn paused(mut self, yes: bool) -> Self {
        self.paused = yes;
        self
    }
    /// How loud a [`video`] is, from 0 to 1.
    pub fn volume(mut self, volume: f32) -> Self {
        self.volume = volume.clamp(0.0, 1.0);
        self
    }
    /// A [`video`] starts over at its end.
    pub fn repeats(mut self) -> Self {
        self.repeats = true;
        self
    }
    /// What happens in a [`video`]: where it is, that it is over, or that it can't go on.
    pub fn on_video(mut self, f: impl Fn(VideoEvent) -> M + 'static) -> Self {
        self.on_video = Some(Rc::new(f));
        self
    }
    /// How much a screen reader changes the number of [`range`](Self::range) at a time.
    pub fn step(mut self, by: f64) -> Self {
        self.step = Some(by);
        self
    }
    /// Enter in a field (with Shift it makes a new line in one that has lines), or on what has the keyboard.
    pub fn on_submit(mut self, m: M) -> Self {
        self.submit = Some(m);
        self
    }
    /// Escape, or a press outside it. For layers: menus and dialogs.
    pub fn on_dismiss(mut self, m: M) -> Self {
        self.dismiss = Some(m);
        self
    }
    /// What a field shows while it is empty. It is not a label: give it one too.
    pub fn placeholder(mut self, s: impl Into<String>) -> Self {
        if let Kind::Input { placeholder, .. } = &mut self.kind {
            *placeholder = s.into();
        }
        self
    }
    /// The colour of its [`placeholder`](Self::placeholder), instead of the theme's muted one.
    pub fn placeholder_color(mut self, c: Color) -> Self {
        self.look.hint = Some(c);
        self
    }
    /// A field with several lines, where Enter starts a new one.
    pub fn multiline(mut self) -> Self {
        if let Kind::Input { multiline, .. } = &mut self.kind {
            *multiline = true;
        }
        self
    }
    fn code_look(mut self, change: impl FnOnce(&mut CodeLook)) -> Self {
        if let Kind::Code { look, .. } = &mut self.kind {
            change(look);
        }
        self
    }
    /// Numbers the lines of [`code`].
    pub fn numbers(self) -> Self {
        self.code_look(|l| l.numbers = true)
    }
    /// Writes something else than its number before each line of [`code`], at most `wide` letters long.
    pub fn numbered(self, wide: usize, f: impl Fn(usize) -> String + 'static) -> Self {
        self.code_look(|l| {
            l.numbers = true;
            l.numbered = Some((wide, Rc::new(f)));
        })
    }
    /// What Tab writes in [`code`]: four spaces, unless this says otherwise.
    pub fn indent(self, with: &str) -> Self {
        self.code_look(|l| l.indent = with.into())
    }
    /// The colours of a line of [`code`], from its number, starting at 0, and its text. It is asked for lines in sight only.
    /// The parts together have to be the text of the line; when they aren't, it is shown plain.
    pub fn highlight(self, f: impl Fn(usize, &str) -> Vec<Span> + 'static) -> Self {
        self.code_look(|l| l.highlight = Some(Rc::new(f)))
    }
    /// What is painted behind whole lines of [`code`]: those that were added, one with a mistake.
    pub fn line_fill(self, f: impl Fn(usize) -> Option<Color> + 'static) -> Self {
        self.code_look(|l| l.line_fill = Some(Rc::new(f)))
    }
    /// What is selected in a field or in [`code`], in bytes of its text, whenever that changes. An empty range is the caret.
    pub fn on_select(mut self, f: impl Fn(std::ops::Range<usize>) -> M + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }
    /// Focused when it first appears.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Scrolls up and down when its content is taller than it is.
    pub fn scroll(mut self) -> Self {
        self.scroll = true;
        self.style.overflow.y = taffy::Overflow::Scroll;
        self.style.min_size.height = length(0.0_f32);
        self
    }
    /// A scrolling box that stays at its end as content is added, until the user scrolls away: a chat, a log.
    pub fn stick_to_end(mut self) -> Self {
        self.stick_to_end = true;
        self
    }
    /// Drawn above everything else and not cut off by its parents: menus, dialogs, tooltips.
    pub fn layer(mut self) -> Self {
        self.layer = true;
        self
    }

    /// Scrolls sideways when its content is wider than it is.
    pub fn scroll_x(mut self) -> Self {
        self.scroll_x = true;
        self.style.overflow.x = taffy::Overflow::Scroll;
        self.style.min_size.width = length(0.0_f32);
        self
    }
    /// Stays in sight at the start of the nearest box with [`scroll_x`](Self::scroll_x) around it, while what is beside it
    /// goes by behind it: the names or numbers of rows. It doesn't leave what it is directly in, so that has to be as wide
    /// as the whole row. Give it a fill, or what goes by is seen through it.
    pub fn stays_at_start(mut self) -> Self {
        self.stays = true;
        self
    }
    /// Shows no bar for how far it is scrolled, such as for a row of suggestions that a finger moves. Let something else
    /// show that there is more: a part that is cut off at the edge.
    pub fn no_bar(mut self) -> Self {
        self.look.bar = false;
        self
    }
    /// Cuts off what sticks out of it, along its round corners.
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }

    /// Colours along a line, over the fill. The angle is in degrees: 0 runs to the right, 90 down.
    pub fn gradient(mut self, angle: f64, stops: impl IntoIterator<Item = (f32, Color)>) -> Self {
        self.look.paint = Some(Paint::Linear { angle, stops: stops.into_iter().collect() });
        self
    }
    /// Blurs what is behind it, like frosted glass. Give it a fill that can be seen through. On [`ui::dialog`](crate::ui::dialog)
    /// it blurs the whole app behind the dialog. Twice the number that `blur()` has in CSS looks the same.
    pub fn glass(mut self, blur: f64) -> Self {
        self.look.glass = Some(blur);
        self
    }
    /// How a picture fills its box.
    pub fn fit(mut self, to: Fit) -> Self {
        if let Kind::Image { fit, .. } = &mut self.kind {
            *fit = to;
        }
        self
    }
    /// As wide as `ratio` times its height.
    pub fn ratio(mut self, ratio: f32) -> Self {
        self.style.aspect_ratio = Some(ratio);
        self
    }
    /// Takes this many columns of a [`grid`].
    pub fn span(mut self, columns: u16) -> Self {
        self.style.grid_column = taffy::prelude::span(columns);
        self
    }
    /// What the mouse pointer looks like over it.
    pub fn pointer(mut self, p: Pointer) -> Self {
        self.pointer = Some(p);
        self
    }
    /// Whether its text can be selected and copied. It can, unless it is in something to press.
    pub fn selectable(mut self, yes: bool) -> Self {
        self.selectable = Some(yes);
        self
    }

    /// Opens this next to it when it is pressed: a menu, a picker, a small form. It closes with Escape, with a press
    /// outside it, and when something in it sends a message. The app keeps no state for it.
    pub fn popup(mut self, side: Side, make: impl Fn() -> El<M> + 'static) -> Self {
        self.popup = Some(Popup { side, beside: None, room: None, end: false, fits: false, context: false, make: Rc::new(make) });
        self
    }
    /// Its [`popup`](Self::popup) opens beside the box with this key, which this element is in, such as a card beside a
    /// whole field that a button inside of it opens. Without such a box it opens beside the element.
    pub fn popup_beside(mut self, key: impl Into<String>) -> Self {
        if let Some(p) = &mut self.popup {
            p.beside = Some(key.into());
        }
        self
    }
    /// How far away its [`popup`](Self::popup) is, instead of 6 pixels above or below and 3 at the side, and how far in from
    /// the edge it is in line with.
    pub fn popup_room(mut self, away: f64, inwards: f64) -> Self {
        if let Some(p) = &mut self.popup {
            p.room = Some((away, inwards));
        }
        self
    }
    /// The end of its [`popup`](Self::popup) is where its own end is: for a menu under a button at the end of a row.
    pub fn popup_at_end(mut self) -> Self {
        if let Some(p) = &mut self.popup {
            p.end = true;
        }
        self
    }
    /// Its [`popup`](Self::popup) is never taller than the room above or below, whichever is more, so it doesn't cover what
    /// it belongs to. What [`scroll`](Self::scroll)s in it gives way, or the popup itself when that scrolls.
    pub fn popup_fits(mut self) -> Self {
        if let Some(p) = &mut self.popup {
            p.fits = true;
        }
        self
    }
    /// Seen only while the pointer is over the [`group`](Self::group) it is in, or the keyboard goes through that, or a
    /// popup in it is open: the buttons of a row. It keeps its room, the keyboard and screen readers always find it, and
    /// it is always seen on a touch screen.
    pub fn on_approach(mut self) -> Self {
        self.shy = true;
        self
    }
    /// What the parts with [`on_approach`](Self::on_approach) and [`group_hover_fill`](Self::group_hover_fill) in it go by. Without one it is what they are directly in.
    pub fn group(mut self) -> Self {
        self.group = true;
        self
    }
    /// Shows the text of a field in parts that look different: names marked, a word underlined. It is asked for the
    /// parts of what the field holds, and shown plain when they aren't that together. A secret field stays plain.
    pub fn parts(mut self, f: impl Fn(&str) -> Vec<Span> + 'static) -> Self {
        self.parts = Some(Rc::new(f));
        self
    }
    /// Marks misspelled words in a field, once nothing was typed for a moment. The menu of the other mouse button offers
    /// others instead. The language is the app's, [`Env::language`](crate::Env::language), and the dictionary the
    /// system's. A secret field is never looked at.
    pub fn spelled(self) -> Self {
        self.spelled_in("")
    }
    /// Like [`spelled`](Self::spelled), for a text in another language than the app's, such as `de` or `pt-BR`.
    pub fn spelled_in(mut self, language: impl Into<String>) -> Self {
        self.spelled = Some(language.into());
        self
    }
    /// Opens this at the pointer when it is pressed with the other mouse button.
    pub fn context_menu(mut self, make: impl Fn() -> El<M> + 'static) -> Self {
        self.popup =
            Some(Popup { side: Side::Below, beside: None, room: None, end: false, fits: false, context: true, make: Rc::new(make) });
        self
    }
    /// Messages from inside it don't close the popup it is in.
    pub fn stays_open(mut self) -> Self {
        self.stays_open = true;
        self
    }
    /// A few words shown when the pointer rests on it or the keyboard reaches it, and read out by screen readers.
    pub fn tooltip(mut self, words: impl Into<String>) -> Self {
        self.tooltip = Some(words.into());
        self
    }
    /// Takes presses on links in this text, instead of the browser.
    pub fn on_link(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.on_link = Some(Rc::new(f));
        self
    }
    /// The pointer came (true) or left (false).
    pub fn on_hover(mut self, f: impl Fn(bool) -> M + 'static) -> Self {
        self.on_hover = Some(Rc::new(f));
        self
    }
    /// Where the pointer is over it as it moves, and `None` once it left. In logical pixels from the upper left corner
    /// inside its padding, which are the places a [`canvas`] draws at. For what a chart shows about the bar under the
    /// pointer. Not everyone has a pointer: say the same in its label, or beside it.
    pub fn on_point(self, f: impl Fn(Option<Point>) -> M + 'static) -> Self {
        self.on_point_in(move |at| f(at.map(|(p, _)| p)))
    }
    /// The same with how large it is inside its padding, for a chart that has to know which part of it is meant.
    pub fn on_point_in(mut self, f: impl Fn(Option<(Point, kurbo::Size)>) -> M + 'static) -> Self {
        self.on_point = Some(Rc::new(f));
        self
    }
    /// A press that is neither in it nor in what it opened. The press still does what it would, and the keyboard stays
    /// where it is: for something beside a field that goes away by itself. For menus and dialogs use
    /// [`on_dismiss`](Self::on_dismiss). Put it around the button that opens it too, or that button closes it and opens it again.
    pub fn on_press_outside(mut self, m: M) -> Self {
        self.outside = Some(m);
        self
    }
    /// Pressed with the middle mouse button, which is usually the wheel: closing a tab, opening a link beside this one. There
    /// is no such button on a touch screen, on most trackpads and on the keyboard, so give another way too.
    pub fn on_middle_press(mut self, m: M) -> Self {
        self.middle = Some(m);
        self
    }
    /// Pressed twice, one close after the other: giving a file or a chat another name. The first press does what
    /// [`on_press`](Self::on_press) says, the second only this. There is nothing like it on a touch screen or the keyboard,
    /// so give another way too.
    pub fn on_double_press(mut self, m: M) -> Self {
        self.double = Some(m);
        self
    }
    /// Dragging it moves the window, for the top edge of an app with [`App::merged_title_bar`](crate::App::merged_title_bar).
    /// What can be pressed inside it still is.
    pub fn moves_window(mut self) -> Self {
        self.moves_window = true;
        self
    }
    /// It is pressed and moved: sliders, handles, things to drag.
    pub fn on_drag(mut self, f: impl Fn(Drag) -> M + 'static) -> Self {
        self.on_drag = Some(Rc::new(f));
        self
    }
    /// Which rows of a [`list`], [`feed`] or [`lines`] can be seen, when it first appears and whenever that changes: to
    /// load more near its end, or to remember where the reader was.
    pub fn on_rows(mut self, f: impl Fn(std::ops::Range<usize>) -> M + 'static) -> Self {
        self.on_rows = Some(Rc::new(f));
        self
    }
    /// Scrolls a [`list`], [`feed`] or [`lines`] to this row when the number changes: the row that is chosen. To go to a
    /// row once, use [`Cx::reveal_row`](crate::Cx::reveal_row).
    pub fn follow_row(mut self, row: Option<usize>) -> Self {
        self.follow = row;
        self
    }
    /// Rows of a [`list`], [`feed`] or [`lines`] that stay built while they are out of sight, by their numbers: one with a
    /// [`web`] page or a [`live_view`] in it, which would end and begin anew. The rows between aren't built. Each one costs
    /// as much as a row in sight, so name only those that need it.
    pub fn keep_rows(mut self, rows: impl IntoIterator<Item = usize>) -> Self {
        self.kept_rows = rows.into_iter().collect();
        self
    }
    /// Whether the keyboard can go to it. It can when there is something to press, type or set. Say yes for something that
    /// only has [`on_key`](Self::on_key), and no for the rows of something that handles the keys for all of them: a press on
    /// one then gives the keyboard to what it is in.
    pub fn focusable(mut self, yes: bool) -> Self {
        self.focus = Some(yes);
        self
    }
    /// The rows below this heading are in its order: true when the smallest comes first.
    pub fn sorted(mut self, up: Option<bool>) -> Self {
        self.sorted = up;
        self
    }
    /// How deep it is in a tree, or which level a heading has. The first is 1.
    pub fn level(mut self, level: usize) -> Self {
        self.level = Some(level);
        self
    }
    /// What belongs to it is shown (true) or folded away (false).
    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }
    /// It can be picked up and let go on an element that [`takes`](Self::takes) it, which gets these words: the card's or
    /// the file's id. A finger rests on it first. On the keyboard Space picks it up, the arrows and Tab go to where it can
    /// go, Enter or Space lets it go and Escape puts it back.
    pub fn carries(mut self, what: impl Into<String>) -> Self {
        self.carries = Some(what.into());
        self
    }
    /// What to do with something let go on it; None when it doesn't take that. It is asked while something is held over it
    /// too, so it only says what would be done.
    pub fn takes(mut self, f: impl Fn(&Carried) -> Option<M> + 'static) -> Self {
        self.takes = Some(Rc::new(f));
        self
    }
    /// What it [`takes`](Self::takes) is held over it, or no longer is. For showing where it would go; without this a line
    /// is drawn around the element.
    pub fn on_carry(mut self, f: impl Fn(Option<&Carried>) -> M + 'static) -> Self {
        self.on_carry = Some(Rc::new(f));
        self
    }
    /// Files were dropped on it.
    pub fn on_drop(mut self, f: impl Fn(Vec<PathBuf>) -> M + 'static) -> Self {
        self.on_drop = Some(Rc::new(f));
        self
    }
    /// Files are held over it (true), or were let go or taken away (false). For an element with [`on_drop`](Self::on_drop),
    /// or one around it, to show where they would go.
    pub fn on_files_over(mut self, f: impl Fn(bool) -> M + 'static) -> Self {
        self.on_files_over = Some(Rc::new(f));
        self
    }
    /// Files or a picture were pasted while the keyboard is on it or in it. Text still goes to the field.
    pub fn on_paste(mut self, f: impl Fn(Pasted) -> M + 'static) -> Self {
        self.on_paste = Some(Rc::new(f));
        self
    }
    /// What happens in a [`web`] view: where it is, its title, what it wanted and was refused.
    pub fn on_web(mut self, f: impl Fn(crate::WebEvent) -> M + 'static) -> Self {
        self.on_web = Some(Rc::new(f));
        self
    }
    /// What a [`live_view`] has to pass on to the program whose picture it shows. Pass it on right here and give None, and the
    /// view isn't made again for every move of the mouse. A message is for what the app itself wants to know.
    pub fn on_live(mut self, f: impl Fn(crate::LiveEvent) -> Option<M> + 'static) -> Self {
        self.on_live = Some(Rc::new(f));
        self
    }
    /// Takes the keyboard, and what is typed and pasted, for something that isn't a field: a terminal, a game. Keys that
    /// write nothing go to [`on_key`](Self::on_key).
    pub fn on_text(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.on_text = Some(Rc::new(f));
        self
    }
    /// How many letters of its own font fit in it, side by side and line under line: when it first appears and whenever
    /// that changes. For fonts whose letters are all as wide.
    pub fn on_letters(mut self, f: impl Fn(usize, usize) -> M + 'static) -> Self {
        self.on_letters = Some(Rc::new(f));
        self
    }
    /// Words of a field that Backspace takes away as one, with the space after them: a person's or a file's name.
    pub fn whole_words(mut self, words: impl IntoIterator<Item = String>) -> Self {
        self.whole = words.into_iter().collect();
        self
    }
    /// Keys, while the keyboard is on it or in it. None lets the key go on to do what it does.
    pub fn on_key(mut self, f: impl Fn(&Key, Mods) -> Option<M> + 'static) -> Self {
        self.on_key = Some(Rc::new(f));
        self
    }
    /// Shows a number, for screen readers and agents.
    pub fn range(mut self, value: f64, min: f64, max: f64) -> Self {
        self.range = Some(Range { value, min, max });
        self
    }
    /// Lets screen readers and agents set the number of its [`range`](Self::range).
    pub fn on_set(mut self, f: impl Fn(f64) -> M + 'static) -> Self {
        self.on_set = Some(Rc::new(f));
        self
    }
    /// At least 44 by 44 on a touch screen, so a finger can hit it. The ready-made controls all have it.
    pub fn target(mut self) -> Self {
        self.target = true;
        self
    }
    /// Fades to and fro for as long as it is shown, once every `seconds`, starting `late` seconds into it. It stands still
    /// for people who asked for less motion.
    pub fn pulse(mut self, seconds: f64, late: f64) -> Self {
        self.pulse = Some((seconds.max(0.1), late));
        self
    }
    /// A light of this colour that sweeps over the letters of a text from left to right, once every `seconds`, for as long as it
    /// is shown: for a line that says what is being waited for. Between two sweeps, and for people who asked for less motion,
    /// the letters have their own colour. Text in several lines is swept as one box.
    pub fn shimmer(mut self, light: Color, seconds: f64) -> Self {
        self.shimmer = Some((light, seconds.max(0.1)));
        self
    }
    /// How it leaves when it is gone from the view. Needs [`motion`](Self::motion).
    pub fn exit(mut self, e: Enter) -> Self {
        self.exit = Some(e);
        self
    }

    /// Moves to a new place or colour with a spring instead of jumping.
    pub fn motion(mut self, s: Spring) -> Self {
        self.motion = Some(s);
        self
    }
    /// How it first appears. Needs [`motion`](Self::motion).
    pub fn enter(mut self, e: Enter) -> Self {
        self.enter = Some(e);
        self
    }

    /// Tells [audits](crate::Finding) that breaking this rule here is on purpose, and why.
    pub fn allow(mut self, rule: crate::Rule, why: &'static str) -> Self {
        self.allow.push((rule, why));
        self
    }

    /// Turns the element's messages into another type, to use a part of the app inside another.
    pub fn map<N: 'static>(self, f: impl Fn(M) -> N + Clone + 'static) -> El<N>
    where
        M: 'static,
    {
        let made = *self.0;
        let kind = match made.kind {
            Kind::Box => Kind::Box,
            Kind::Text(s) => Kind::Text(s),
            Kind::Code { value, look } => Kind::Code { value, look },
            Kind::Input { value, placeholder, multiline } => Kind::Input { value, placeholder, multiline },
            Kind::List { count, row_height, row, fitted } => {
                let f = f.clone();
                Kind::List { count, row_height, row: Rc::new(move |i| row(i).map(f.clone())), fitted }
            }
            Kind::Image { image, fit } => Kind::Image { image, fit },
            Kind::Canvas(draw) => Kind::Canvas(draw),
            Kind::Web(w) => Kind::Web(w),
            Kind::Live(l) => Kind::Live(l),
            Kind::Icon { path, view, line } => Kind::Icon { path, view, line },
        };
        let on_input = made.input.map(|g| {
            let f = f.clone();
            Rc::new(move |s| f(g(s))) as Rc<dyn Fn(String) -> N>
        });
        let more = made.more.map(|more| {
            let m = *more;
            let commit = m.commit.map(|g| {
                let f = f.clone();
                Rc::new(move |s| f(g(s))) as Rc<dyn Fn(String) -> N>
            });
            let suggests = m.suggests.map(|g| {
                let f = f.clone();
                Rc::new(move || g().map(|el| el.map(f.clone()))) as Suggests<N>
            });
            let on_zoom = m.on_zoom.map(|g| {
                let f = f.clone();
                Rc::new(move |z| f(g(z))) as Rc<dyn Fn(Zoom) -> N>
            });
            let on_link = m.on_link.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(String) -> N>
            });
            let on_hover = m.on_hover.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(bool) -> N>
            });
            let on_point = m.on_point.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as OnPoint<N>
            });
            let on_drag = m.on_drag.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(Drag) -> N>
            });
            let on_drop = m.on_drop.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(Vec<PathBuf>) -> N>
            });
            let on_rows = m.on_rows.map(|g| {
                let f = f.clone();
                Rc::new(move |r| f(g(r))) as OnRows<N>
            });
            let takes = m.takes.map(|g| {
                let f = f.clone();
                Rc::new(move |c: &Carried| g(c).map(&f)) as Takes<N>
            });
            let on_carry = m.on_carry.map(|g| {
                let f = f.clone();
                Rc::new(move |c: Option<&Carried>| f(g(c))) as OnCarry<N>
            });
            let on_files_over = m.on_files_over.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(bool) -> N>
            });
            let on_paste = m.on_paste.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(Pasted) -> N>
            });
            let on_web = m.on_web.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(crate::WebEvent) -> N>
            });
            let on_live = m.on_live.map(|g| {
                let f = f.clone();
                Rc::new(move |e| g(e).map(&f)) as OnLive<N>
            });
            let on_text = m.on_text.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(String) -> N>
            });
            let on_letters = m.on_letters.map(|g| {
                let f = f.clone();
                Rc::new(move |x, y| f(g(x, y))) as Rc<dyn Fn(usize, usize) -> N>
            });
            let on_select = m.on_select.map(|g| {
                let f = f.clone();
                Rc::new(move |r| f(g(r))) as OnSelect<N>
            });
            let on_set = m.on_set.map(|g| {
                let f = f.clone();
                Rc::new(move |v| f(g(v))) as Rc<dyn Fn(f64) -> N>
            });
            let on_key = m.on_key.map(|g| {
                let f = f.clone();
                Rc::new(move |k: &Key, m| g(k, m).map(&f)) as OnKey<N>
            });
            let popup = m.popup.map(|p| {
                let f = f.clone();
                Popup {
                    side: p.side,
                    beside: p.beside,
                    room: p.room,
                    end: p.end,
                    fits: p.fits,
                    context: p.context,
                    make: Rc::new(move || (p.make)().map(f.clone())) as Rc<dyn Fn() -> El<N>>,
                }
            });
            Box::new(More {
                press_with: m.press_with.map(|g| {
                    let f = f.clone();
                    Rc::new(move |held| f(g(held))) as _
                }),
                submit: m.submit.map(&f),
                commit,
                suggests,
                active: m.active,
                step: m.step,
                parts: m.parts,
                spelled: m.spelled,
                film: m.film,
                video: m.video,
                volume: m.volume,
                repeats: m.repeats,
                on_video: m.on_video.map(|g| {
                    let f = f.clone();
                    Rc::new(move |v| f(g(v))) as Rc<dyn Fn(VideoEvent) -> N>
                }),
                act: m.act,
                on_zoom,
                dismiss: m.dismiss.map(&f),
                popup,
                tooltip: m.tooltip,
                on_link,
                on_hover,
                on_point,
                outside: m.outside.map(&f),
                middle: m.middle.map(&f),
                double: m.double.map(&f),
                stays: m.stays,
                on_drag,
                on_drop,
                on_rows,
                follow: m.follow,
                kept_rows: m.kept_rows,
                focus: m.focus,
                sorted: m.sorted,
                level: m.level,
                expanded: m.expanded,
                carries: m.carries,
                takes,
                on_carry,
                on_files_over,
                on_paste,
                on_live,
                on_web,
                on_text,
                on_letters,
                on_select,
                whole: m.whole,
                on_key,
                range: m.range,
                on_set,
                pulse: m.pulse,
                shimmer: m.shimmer,
                anchor: m.anchor,
                exit: m.exit,
                enter: m.enter,
                motion: m.motion,
                lines: m.lines,
                allow: m.allow,
            })
        });
        El(Box::new(Made {
            more,
            kept: made.kept,
            again: made.again.map(|a| Again { at: a.at, new: a.new.map(|el| el.map(f.clone())) }),
            built: made.built,
            kind,
            moves_window: made.moves_window,
            pointer: made.pointer,
            selectable: made.selectable,
            stays_open: made.stays_open,
            passive: made.passive,
            target: made.target,
            scroll_x: made.scroll_x,
            clip: made.clip,
            is_stack: made.is_stack,
            source: made.source,
            key: made.key,
            style: made.style,
            look: made.look,
            role: made.role,
            label: made.label,
            press: made.press.map(&f),
            many: made.many,
            input: on_input,
            beside: made.beside,
            shy: made.shy,
            group: made.group,
            paused: made.paused,
            live: made.live,
            baseline: made.baseline,
            disabled: made.disabled,
            checked: made.checked,
            secret: made.secret,
            scroll: made.scroll,
            stick_to_end: made.stick_to_end,
            layer: made.layer,
            autofocus: made.autofocus,
            children: made.children.into_iter().map(|c| c.map(f.clone())).collect(),
        }))
    }
}
