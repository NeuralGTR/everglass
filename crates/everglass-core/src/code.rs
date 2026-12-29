//! Editing code: text of many lines, of which only those in sight are laid out.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use kurbo::{Point, Rect, Vec2};
use parley::{Affinity, Cursor, Selection};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Effect};
use crate::draw::{Drawing, PaintMode, Words};
use crate::el::{Kind, Span};
use crate::input::{Key, Mods};
use crate::runtime::{Node, Runtime, fill_with, inner};
use crate::text::{Ask, TAB, TextLayout};

/// How an editor looks and behaves, besides its text.
#[derive(Clone)]
pub struct CodeLook {
    pub(crate) numbers: bool,
    /// What is there instead of the numbers, and how many letters that has at most.
    pub(crate) numbered: Option<(usize, Numbered)>,
    pub(crate) indent: Rc<str>,
    pub(crate) highlight: Option<Highlight>,
    pub(crate) line_fill: Option<LineFill>,
}

type Highlight = Rc<dyn Fn(usize, &str) -> Vec<Span>>;
type Numbered = Rc<dyn Fn(usize) -> String>;
type LineFill = Rc<dyn Fn(usize) -> Option<peniko::Color>>;

impl Default for CodeLook {
    fn default() -> Self {
        Self { numbers: false, numbered: None, indent: "    ".into(), highlight: None, line_fill: None }
    }
}

/// One change, and how to take it back.
#[derive(Clone, Debug)]
struct Edit {
    at: usize,
    was: String,
    new: String,
    /// Where the selection was before, and where it went.
    from: (usize, usize),
    to: (usize, usize),
}

/// What the runtime keeps of an editor. The text itself belongs to the app.
#[derive(Debug, Default)]
pub(crate) struct Code {
    pub text: Arc<str>,
    /// Where each line starts.
    starts: Vec<usize>,
    /// How many columns the widest line has.
    columns: usize,
    /// The selection, from where it started to where the caret is.
    pub anchor: usize,
    pub caret: usize,
    /// Where the caret wants to be sideways while it goes up and down.
    goal: Option<f32>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// The last change was typing, which one undo takes back as a whole.
    typing: bool,
    /// What an input method is writing at the caret.
    pub composing: String,
    /// How tall a line and how wide a column is.
    pub line: f64,
    pub cell: f64,
    /// Escape was pressed: Tab goes to the next element, so that no one is stuck in here.
    pub leaving: bool,
    /// Scroll to the caret once it is laid out.
    pub follow: bool,
}

pub(crate) enum Did {
    Ignored,
    Moved,
    Changed,
    Copy(String),
    Cut(String),
    WantsPaste,
}

const HISTORY: usize = 1000;

fn columns(line: &str) -> usize {
    if line.is_ascii() && !line.contains('\t') {
        return line.len();
    }
    line.split('\t').fold(0, |at, part| if at == 0 { part.width() } else { (at / TAB + 1) * TAB + part.width() })
}

impl Code {
    /// Shows this text. When it isn't what was written here, the app changed it, and there is nothing to undo.
    pub fn show(&mut self, text: &Arc<str>) {
        if self.starts.is_empty() || !Arc::ptr_eq(text, &self.text) && *text != self.text {
            self.undo.clear();
            self.redo.clear();
            self.typing = false;
            self.set(text.clone());
            (self.anchor, self.caret) = (self.near(self.anchor), self.near(self.caret));
        }
    }

    fn set(&mut self, text: Arc<str>) {
        self.text = text;
        self.starts.clear();
        self.starts.push(0);
        self.starts.extend(self.text.match_indices('\n').map(|(i, _)| i + 1));
        self.columns = (0..self.starts.len()).map(|l| columns(self.words(l))).max().unwrap_or(0);
    }

    fn near(&self, at: usize) -> usize {
        self.text.floor_char_boundary(at)
    }

    pub fn count(&self) -> usize {
        self.starts.len().max(1)
    }

    /// The bytes of a line, without what ends it.
    fn bytes(&self, line: usize) -> Range<usize> {
        let start = self.starts.get(line).copied().unwrap_or(self.text.len());
        let end = self.starts.get(line + 1).map_or(self.text.len(), |e| e - 1);
        start..end.max(start)
    }

    pub fn words(&self, line: usize) -> &str {
        &self.text[self.bytes(line)]
    }

    pub fn line_at(&self, at: usize) -> usize {
        self.starts.partition_point(|s| *s <= at).saturating_sub(1)
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    /// The lines that are touched by the selection. One it only reaches the start of isn't.
    fn touched(&self) -> Range<usize> {
        let r = self.range();
        let (first, mut last) = (self.line_at(r.start), self.line_at(r.end));
        if last > first && self.starts[last] == r.end {
            last -= 1;
        }
        first..last + 1
    }

    /// Room for the line numbers.
    pub fn gutter(&self, look: &CodeLook) -> f64 {
        match &look.numbered {
            _ if !look.numbers => 0.0,
            Some((wide, _)) => (wide + 2) as f64 * self.cell,
            None => (self.count().to_string().len().max(2) + 2) as f64 * self.cell,
        }
    }

    pub fn size(&self, look: &CodeLook) -> (f64, f64) {
        // One more column, for the caret at the end.
        (self.gutter(look) + (self.columns + 1) as f64 * self.cell, self.count() as f64 * self.line)
    }

    fn go(&mut self, to: usize, extend: bool) -> Did {
        self.caret = self.near(to);
        if !extend {
            self.anchor = self.caret;
        }
        (self.typing, self.goal, self.follow) = (false, None, true);
        Did::Moved
    }

    /// Puts `new` where `r` is, and the selection where it says.
    fn put(&mut self, r: Range<usize>, new: &str, to: (usize, usize), typed: bool) -> Did {
        let was = self.text[r.clone()].to_owned();
        let edit = Edit { at: r.start, was, new: new.to_owned(), from: (self.anchor, self.caret), to };
        match self.undo.last_mut().filter(|e| typed && self.typing && e.at + e.new.len() == r.start && r.is_empty()) {
            Some(e) => {
                e.new.push_str(new);
                e.to = to;
            }
            None => self.undo.push(edit),
        }
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing = typed;
        self.swap(r, new, to);
        Did::Changed
    }

    fn swap(&mut self, r: Range<usize>, new: &str, to: (usize, usize)) {
        let text = format!("{}{new}{}", &self.text[..r.start], &self.text[r.end..]);
        self.set(text.into());
        (self.anchor, self.caret) = to;
        (self.goal, self.follow) = (None, true);
        self.composing.clear();
    }

    pub fn insert(&mut self, new: &str, typed: bool) {
        let r = self.range();
        let end = r.start + new.len();
        // A space or a new line starts a new step to undo.
        self.put(r, new, (end, end), typed && !new.contains(char::is_whitespace));
    }

    fn step_back(&mut self, again: bool) -> Did {
        let Some(e) = (if again { self.redo.pop() } else { self.undo.pop() }) else { return Did::Moved };
        self.typing = false;
        if again {
            self.swap(e.at..e.at + e.was.len(), &e.new, e.to);
            self.undo.push(e);
        } else {
            self.swap(e.at..e.at + e.new.len(), &e.was, e.from);
            self.redo.push(e);
        }
        Did::Changed
    }

    /// Changes every line that is touched, as one step.
    fn each_line(&mut self, change: impl Fn(&str) -> String) -> Did {
        let lines = self.touched();
        let whole = self.bytes(lines.start).start..self.bytes(lines.end - 1).end;
        let old: Vec<&str> = lines.clone().map(|l| self.words(l)).collect();
        let new: Vec<String> = old.iter().map(|l| change(l)).collect();
        if old == new {
            return Did::Moved;
        }
        // Each end keeps its place among the letters of its line.
        let moved = |at: usize| {
            let line = self.line_at(at).min(lines.end - 1);
            let k = line - lines.start;
            let before: isize = (0..k).map(|k| new[k].len() as isize - old[k].len() as isize).sum();
            let here = at - self.starts[line];
            let by = new[k].len() as isize - old[k].len() as isize;
            let beyond = here > old[k].len();
            let here = if here == 0 && !beyond { 0 } else { (here as isize + by).max(0) };
            (self.starts[line] as isize + before + here).max(0) as usize
        };
        let to = (moved(self.anchor), moved(self.caret));
        self.put(whole, &new.join("\n"), to, false)
    }

    /// Swaps the touched lines with the one above or below.
    fn move_lines(&mut self, down: bool) -> Did {
        let lines = self.touched();
        if down && lines.end >= self.count() || !down && lines.start == 0 {
            return Did::Moved;
        }
        let own = self.bytes(lines.start).start..self.bytes(lines.end - 1).end;
        let other = self.bytes(if down { lines.end } else { lines.start - 1 });
        let (a, b) = (self.text[own.clone()].to_owned(), self.text[other.clone()].to_owned());
        let by = other.len() + 1;
        let shift = |at: usize| if down { at + by } else { at - by };
        let to = (shift(self.anchor), shift(self.caret));
        let (whole, new) = if down { (own.start..other.end, format!("{b}\n{a}")) } else { (other.start..own.end, format!("{a}\n{b}")) };
        // The end of the last line has no line after it to stay on.
        let most = self.text.len();
        self.put(whole, &new, (to.0.min(most), to.1.min(most)), false)
    }

    fn enter(&mut self, indent: &str) -> Did {
        let r = self.range();
        let start = self.starts[self.line_at(r.start)];
        let before = &self.text[start..r.start];
        let lead: String = before.chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
        let opens = before.trim_end().chars().next_back().filter(|c| matches!(c, '{' | '[' | '('));
        let closes = opens.map(|c| {
            if c == '{' {
                '}'
            } else if c == '[' {
                ']'
            } else {
                ')'
            }
        });
        let (mut new, mut caret) = (format!("\n{lead}"), r.start + 1 + lead.len());
        if opens.is_some() {
            new.push_str(indent);
            caret += indent.len();
            if self.text[r.end..].chars().next() == closes {
                new.push_str(&format!("\n{lead}"));
            }
        }
        self.put(r, &new, (caret, caret), false)
    }

    /// `lay` lays a line out. `page` is how many lines are in sight. `fixed` text can be read and copied only.
    pub fn key(
        &mut self,
        key: &Key,
        m: Mods,
        (indent, page, fixed): (&str, usize, bool),
        lay: &mut dyn FnMut(&Code, usize) -> Rc<TextLayout>,
    ) -> Did {
        let apple = cfg!(any(target_os = "macos", target_os = "ios"));
        let (edge, line) = (m.primary(), self.line_at(self.caret));
        let (start, end) = (self.bytes(line).start, self.bytes(line).end);
        let leaving = std::mem::take(&mut self.leaving);
        let across = |me: &Self, forward: bool, word: bool, lay: &mut dyn FnMut(&Code, usize) -> Rc<TextLayout>| {
            if !forward && me.caret == start {
                return start.saturating_sub(1);
            }
            if forward && me.caret == end {
                return (end + 1).min(me.text.len());
            }
            let l = lay(me, line);
            let c = Cursor::from_byte_index(&l, me.caret - start, Affinity::Downstream);
            let to = match (forward, word) {
                (true, true) => c.next_visual_word(&l),
                (true, false) => c.next_visual(&l),
                (false, true) => c.previous_visual_word(&l),
                (false, false) => c.previous_visual(&l),
            };
            start + to.index().min(end - start)
        };
        match key {
            Key::Escape => {
                self.leaving = true;
                Did::Ignored
            }
            Key::Up | Key::Down if m.alt && !m.ctrl && !m.meta && !fixed => self.move_lines(*key == Key::Down),
            Key::Up if edge => self.go(0, m.shift),
            Key::Down if edge => self.go(self.text.len(), m.shift),
            Key::Home if edge => self.go(0, m.shift),
            Key::End if edge => self.go(self.text.len(), m.shift),
            Key::Home | Key::Left if *key == Key::Home || apple && edge => {
                // To the first letter, and from there to the edge.
                let first = start + self.words(line).len() - self.words(line).trim_start().len();
                self.go(if self.caret == first { start } else { first }, m.shift)
            }
            Key::End | Key::Right if *key == Key::End || apple && edge => self.go(end, m.shift),
            Key::Left | Key::Right if !m.shift && !m.word() && self.anchor != self.caret => {
                let r = self.range();
                self.go(if *key == Key::Left { r.start } else { r.end }, false)
            }
            Key::Left | Key::Right => {
                let to = across(self, *key == Key::Right, m.word(), lay);
                self.go(to, m.shift)
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                let by = if matches!(key, Key::Up | Key::Down) { 1 } else { page.max(2) - 1 };
                let down = matches!(key, Key::Down | Key::PageDown);
                let to = if down { (line + by).min(self.count() - 1) } else { line.saturating_sub(by) };
                let l = lay(self, line);
                let here = Cursor::from_byte_index(&l, self.caret - start, Affinity::Downstream).geometry(&l, 0.0).x0 as f32;
                let goal = self.goal.unwrap_or(here);
                if to == line {
                    return self.go(if down { end } else { start }, m.shift);
                }
                let l = lay(self, to);
                let at = Cursor::from_point(&l, goal, self.line as f32 / 2.0).index().min(self.words(to).len());
                self.go(self.starts[to] + at, m.shift);
                self.goal = Some(goal);
                Did::Moved
            }
            Key::Char('a') if edge => {
                (self.anchor, self.caret, self.typing) = (0, self.text.len(), false);
                Did::Moved
            }
            Key::Char('c') if edge => Did::Copy(self.text[self.range()].to_owned()),
            Key::Tab if leaving || m.ctrl || m.meta || m.alt || fixed => Did::Ignored,
            _ if fixed => Did::Ignored,
            Key::Tab if m.shift => self.each_line(|l| {
                let cut = l.strip_prefix('\t').or_else(|| l.strip_prefix(indent));
                cut.unwrap_or_else(|| l.trim_start_matches(' ')).to_owned()
            }),
            Key::Tab if self.touched().len() > 1 => self.each_line(|l| if l.is_empty() { String::new() } else { format!("{indent}{l}") }),
            Key::Tab => {
                let r = self.range();
                let at = columns(&self.text[self.starts[self.line_at(r.start)]..r.start]);
                // Spaces go to the next stop.
                let wide = indent.len().max(1);
                let new = if indent.contains('\t') { indent.to_owned() } else { " ".repeat(wide - at % wide) };
                self.insert(&new, false);
                Did::Changed
            }
            Key::Enter => self.enter(indent),
            Key::Backspace | Key::Delete => {
                let mut r = self.range();
                if r.is_empty() {
                    let back = *key == Key::Backspace;
                    let before = &self.text[start..self.caret];
                    let to = match () {
                        () if back && apple && m.meta => start,
                        // Spaces at the start of a line go as they came.
                        () if back && !m.word() && !before.is_empty() && before.bytes().all(|b| b == b' ') => {
                            self.caret - ((before.len() - 1) % indent.len().max(1) + 1)
                        }
                        () => across(self, !back, m.word(), lay),
                    };
                    r = r.start.min(to)..r.end.max(to);
                }
                if r.is_empty() { Did::Moved } else { self.put(r.clone(), "", (r.start, r.start), false) }
            }
            Key::Char('x') if edge => {
                let r = self.range();
                if r.is_empty() {
                    return Did::Moved;
                }
                let taken = self.text[r.clone()].to_owned();
                self.put(r.clone(), "", (r.start, r.start), false);
                Did::Cut(taken)
            }
            Key::Char('v') if edge => Did::WantsPaste,
            Key::Char('z') if edge => self.step_back(m.shift),
            Key::Char('y') if edge && !apple => self.step_back(true),
            _ => Did::Ignored,
        }
    }
}

/// The text of an editor with what an input method is writing in it, line by line.
impl<A: App> Runtime<A> {
    pub(crate) fn code(&self, i: usize) -> Option<&Code> {
        matches!(self.nodes[i].el.kind, Kind::Code { .. }).then(|| self.states.get(&self.nodes[i].id))?.map(|s| &*s.code)
    }

    fn code_look(&self, i: usize) -> Option<&CodeLook> {
        if let Kind::Code { look, .. } = &self.nodes[i].el.kind { Some(look) } else { None }
    }

    /// Where the first letter of the first line is.
    fn code_origin(&self, i: usize) -> Point {
        let n = &self.nodes[i];
        let (s, gutter) = (&self.states[&n.id], self.code_look(i).map_or(0.0, |l| self.states[&n.id].code.gutter(l)));
        inner(n).origin() + Vec2::new(gutter - s.scroll_x, -s.scroll)
    }

    fn lay_code_line(&self, n: &Node<A::Msg>, code: &Code, line: usize) -> Rc<TextLayout> {
        let words = code.words(line);
        let composing = !code.composing.is_empty() && line == code.line_at(code.caret);
        let spans = if composing {
            let (a, b) = words.split_at(code.caret - code.starts[line]);
            vec![Span::new(a), Span::new(&code.composing).underline(), Span::new(b)]
        } else {
            let made = match &n.el.kind {
                Kind::Code { look, .. } => look.highlight.as_ref().map(|f| f(line, words)),
                _ => None,
            };
            // Colours that belong to other words would put the caret in the wrong place.
            let fits = |s: &Vec<Span>| {
                let mut rest = words;
                s.iter().all(|s| rest.strip_prefix(s.text.as_str()).inspect(|r| rest = r).is_some()) && rest.is_empty()
            };
            made.filter(fits).unwrap_or_else(|| vec![Span::new(words)])
        };
        let ask = Ask {
            spans: spans.into(),
            look: &n.el.look,
            color: n.color,
            scale: self.env.text_scale,
            link: self.env.theme.accent,
            right: false,
        };
        self.shared.borrow_mut().text.layout(&ask, None)
    }

    /// The place in the text at a point of the window, and the text and layout of its line.
    fn code_at(&self, i: usize, p: Point) -> Option<(usize, usize, Rc<TextLayout>, Vec2)> {
        let code = self.code(i)?;
        let by = p - self.code_origin(i);
        let line = ((by.y / code.line.max(1.0)).floor().max(0.0) as usize).min(code.count() - 1);
        let layout = self.lay_code_line(&self.nodes[i], code, line);
        let at = Cursor::from_point(&layout, by.x as f32, code.line as f32 / 2.0).index().min(code.words(line).len());
        Some((code.starts[line] + at, line, layout, by))
    }

    pub(crate) fn press_code(&mut self, i: usize, at: Point, clicks: u8, shift: bool) {
        let Some((to, line, layout, by)) = self.code_at(i, at) else { return };
        let Some(s) = self.states.get_mut(&self.nodes[i].id) else { return };
        let c = &mut s.code;
        let bytes = c.bytes(line);
        match clicks {
            2 => {
                let w = Selection::word_from_point(&layout, by.x as f32, c.line as f32 / 2.0).text_range();
                (c.anchor, c.caret) = (bytes.start + w.start.min(bytes.len()), bytes.start + w.end.min(bytes.len()));
            }
            3.. => (c.anchor, c.caret) = (bytes.start, (bytes.end + 1).min(c.text.len())),
            _ => drop(c.go(to, shift)),
        }
        (c.typing, c.follow, c.leaving) = (false, false, false);
    }

    pub(crate) fn drag_code(&mut self, i: usize, at: Point) {
        let Some((to, ..)) = self.code_at(i, at) else { return };
        if let Some(s) = self.states.get_mut(&self.nodes[i].id)
            && s.code.caret != to
        {
            s.code.caret = to;
            self.redraw = true;
        }
    }

    /// The box of the caret in the window.
    pub(crate) fn code_caret(&self, i: usize) -> Option<Rect> {
        let c = self.code(i)?;
        let line = c.line_at(c.caret);
        let layout = self.lay_code_line(&self.nodes[i], c, line);
        let at = c.caret - c.starts[line] + c.composing.len();
        let x = Cursor::from_byte_index(&layout, at, Affinity::Downstream).geometry(&layout, 1.5).x0;
        Some(Rect::from_origin_size(self.code_origin(i) + Vec2::new(x, line as f64 * c.line), (1.5, c.line)))
    }

    /// Scrolls editors whose caret moved until it can be seen.
    pub(crate) fn follow_carets(&mut self) {
        for i in self.special.clone() {
            if !self.code(i).is_some_and(|c| c.follow) {
                continue;
            }
            let id = self.nodes[i].id;
            if let Some(s) = self.states.get_mut(&id) {
                s.code.follow = false;
            }
            let (Some(caret), room) = (self.code_caret(i), inner(&self.nodes[i])) else { continue };
            let gutter = self.code_look(i).zip(self.code(i)).map_or(0.0, |(l, c)| c.gutter(l));
            let out = |a: f64, b: f64, from: f64, to: f64| if a < from { a - from } else { (b - to).max(0.0) };
            let (dx, dy) = (
                out(caret.x0, caret.x1 + self.states[&id].code.cell, room.x0 + gutter, room.x1),
                out(caret.y0, caret.y1, room.y0, room.y1),
            );
            if dy != 0.0
                && let Some((y, _)) = self.scroll_of(i)
            {
                self.scroll_to(i, y + dy);
            }
            if dx != 0.0
                && let Some((x, _)) = self.scroll_x_of(i)
            {
                self.scroll_x_to(i, x + dx);
            }
        }
    }

    /// The editor whose text is being selected past its edge, and how fast to scroll it.
    pub(crate) fn code_past_edge(&self) -> Option<(usize, Vec2)> {
        let i = self.pressed.and_then(|id| self.index(id)).filter(|i| self.code(*i).is_some())?;
        let (r, p) = (inner(&self.nodes[i]), self.pointer?);
        let by = |v: f64, a: f64, b: f64| if v < a { v - a } else { (v - b).max(0.0) };
        let mut by = Vec2::new(by(p.x, r.x0, r.x1), by(p.y, r.y0, r.y1)) * 12.0;
        let stops = |at: Option<(f64, f64)>, v: f64| at.is_none_or(|(at, most)| if v < 0.0 { at <= 0.0 } else { at >= most });
        if stops(self.scroll_x_of(i), by.x) {
            by.x = 0.0;
        }
        if stops(self.scroll_of(i), by.y) {
            by.y = 0.0;
        }
        (by != Vec2::ZERO).then_some((i, by))
    }

    /// Gives the app the text of an editor after it was changed here.
    pub(crate) fn code_changed(&mut self, i: usize) {
        self.redraw = true;
        if let (Some(c), Some(f)) = (self.code(i), self.nodes[i].el.input.clone()) {
            let m = f(c.text.to_string());
            self.send(m);
        }
    }

    pub(crate) fn write_code(&mut self, i: usize, new: &str, typed: bool) {
        let clean: String = new.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        if clean.is_empty() || self.nodes[i].el.input.is_none() || self.nodes[i].disabled {
            return;
        }
        if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
            s.code.insert(&clean, typed);
        }
        self.code_changed(i);
    }

    /// True when the editor took the key.
    pub(crate) fn key_in_code(&mut self, i: usize, key: &Key, mods: Mods) -> bool {
        let n = &self.nodes[i];
        let id = n.id;
        if *key == Key::Enter && mods.primary() {
            return n.el.submit.clone().inspect(|m| self.emit(i, m.clone())).is_some();
        }
        let (Kind::Code { look, .. }, Some(mut code)) = (&n.el.kind, self.states.get_mut(&id).map(|s| std::mem::take(&mut s.code))) else {
            return false;
        };
        let page = (inner(n).height() / code.line.max(1.0)) as usize;
        let how = (&*look.indent, page, n.el.input.is_none());
        let did = code.key(key, mods, how, &mut |c, line| self.lay_code_line(n, c, line));
        if let Some(s) = self.states.get_mut(&id) {
            s.code = code;
        }
        self.redraw |= !matches!(did, Did::Ignored);
        match did {
            Did::Ignored => return false,
            Did::Moved => self.follow_carets(),
            Did::Changed => self.code_changed(i),
            Did::Copy(_) | Did::Cut(_) if self.nodes[i].secret => {}
            Did::Copy(t) => {
                if !t.is_empty() {
                    self.effect(Effect::Copy(t));
                }
            }
            Did::Cut(t) => {
                self.effect(Effect::Copy(t));
                self.code_changed(i);
            }
            Did::WantsPaste => self.effect(Effect::Paste),
        }
        true
    }

    /// The first and last line in sight.
    pub(crate) fn lines_in_sight(&self, i: usize) -> Option<(usize, usize)> {
        let c = self.code(i)?;
        let seen = self.nodes[i].rect.intersect(self.nodes[i].clip);
        let top = self.code_origin(i).y;
        let at = |y: f64| (((y - top) / c.line.max(1.0)).floor().max(0.0) as usize).min(c.count() - 1);
        Some((at(seen.y0), at((seen.y1 - 0.5).max(seen.y0))))
    }

    pub(crate) fn paint_code(&self, i: usize, moved: Vec2, c: &mut Drawing, mode: PaintMode) {
        let n = &self.nodes[i];
        let (Some(code), Some(look), Some((first, last))) = (self.code(i), self.code_look(i), self.lines_in_sight(i)) else { return };
        let (theme, room, whole) = (&self.env.theme, inner(n) + moved, n.rect + moved);
        if n.secret && mode == PaintMode::Shared {
            return fill_with(c, room, 3.0, theme.muted);
        }
        let origin = self.code_origin(i) + moved;
        let gutter = code.gutter(look);
        let focused = self.focused == Some(n.id);
        let (sel, now) = (code.range(), code.line_at(code.caret));
        let y = |line: usize| origin.y + line as f64 * code.line;
        let strip = |line: usize| Rect::new(whole.x0, y(line), whole.x1, y(line) + code.line);
        for line in first..=last {
            if let Some(f) = look.line_fill.as_ref().and_then(|f| f(line)) {
                fill_with(c, strip(line), 0.0, f);
            }
        }
        if focused && sel.is_empty() && n.el.input.is_some() {
            fill_with(c, strip(now), 0.0, theme.text.with_alpha(0.05));
        }
        for line in first..=last {
            if look.numbers {
                let spans = vec![Span::new(look.numbered.as_ref().map_or_else(|| (line + 1).to_string(), |(_, f)| f(line)))];
                let color = if focused && line == now { n.color } else { theme.muted };
                let ask = Ask { spans: spans.into(), look: &n.el.look, color, scale: self.env.text_scale, link: color, right: false };
                let layout = self.shared.borrow_mut().text.layout(&ask, None);
                let x = room.x0 + gutter - code.cell * 1.5 - f64::from(layout.width());
                Words { layout, light: None, link: None, at: Point::new(x, y(line)) }.paint(c);
            }
        }
        // Text that is scrolled sideways goes under the numbers.
        c.push(crate::draw::Op::PushClip { rect: Rect::new(room.x0 + gutter, whole.y0, room.x1, whole.y1), radius: 0.0.into() });
        for line in first..=last {
            let layout = self.lay_code_line(n, code, line);
            let bytes = code.bytes(line);
            let at = Point::new(origin.x, y(line));
            if sel.start <= bytes.end && sel.end > bytes.start && !sel.is_empty() {
                let on = |b: usize| Cursor::from_byte_index(&layout, b.clamp(bytes.start, bytes.end) - bytes.start, Affinity::Downstream);
                for (b, _) in Selection::new(on(sel.start), on(sel.end)).geometry(&layout) {
                    fill_with(c, Rect::new(b.x0, 0.0, b.x1, code.line) + at.to_vec2(), 0.0, theme.selection);
                }
                if sel.end > bytes.end {
                    // The end of the line is selected too.
                    let x = f64::from(layout.full_width());
                    fill_with(c, Rect::new(x, 0.0, x + code.cell * 0.5, code.line) + at.to_vec2(), 0.0, theme.selection);
                }
            }
            Words { layout, light: None, link: None, at }.paint(c);
        }
        if let Some(b) = self.code_caret(i).filter(|_| focused && (n.el.input.is_some() || self.focus_shown)) {
            fill_with(c, b + moved, 0.0, theme.accent);
        }
        c.push(crate::draw::Op::Pop);
    }
}
