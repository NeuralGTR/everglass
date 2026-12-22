use std::ops::Range;

use parley::{Affinity, Cursor, Selection};

use crate::input::{Key, Mods};
use crate::text::TextLayout;

/// The caret, selection and history of a text field. The text itself belongs to the app.
#[derive(Clone, Debug, Default)]
pub(crate) struct Edit {
    pub selection: Selection,
    /// Text an input method is composing, and the part of the value it will replace.
    pub composing: Option<(Range<usize>, String)>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// Whether the last change was typing, which one undo takes back as a whole.
    typing: bool,
    /// The field shows a dot for every character.
    pub masked: bool,
    /// Words that Backspace takes as one.
    pub whole: Vec<String>,
    /// It was laid out before. A field that comes with text starts with its caret at the end.
    settled: bool,
    /// Where the text ended when it was laid out last.
    end: usize,
    /// Where the caret goes once the new text is laid out.
    pub pending: Option<Range<usize>>,
}

pub(crate) const DOT: &str = "•";

pub(crate) enum Outcome {
    Ignored,
    Moved,
    /// The new text and where the caret goes in it.
    Changed(String, usize),
    Copy(String),
    Cut(String, String, usize),
    WantsPaste,
}

const HISTORY: usize = 200;

impl Edit {
    /// A place in what is shown, as a byte of the value.
    fn in_value(&self, value: &str, shown: usize) -> usize {
        if self.masked {
            value.char_indices().nth(shown / DOT.len()).map_or(value.len(), |(i, _)| i)
        } else {
            let mut i = shown.min(value.len());
            while !value.is_char_boundary(i) {
                i -= 1;
            }
            i
        }
    }

    fn in_shown(&self, value: &str, at: usize) -> usize {
        if self.masked { value[..at].chars().count() * DOT.len() } else { at }
    }

    pub fn caret(&self, value: &str) -> usize {
        self.in_value(value, self.selection.focus().index())
    }

    pub fn range(&self, value: &str) -> Range<usize> {
        if let Some((r, _)) = &self.composing {
            return r.clone();
        }
        let r = self.selection.text_range();
        self.in_value(value, r.start)..self.in_value(value, r.end)
    }

    /// Fits the caret to the text as it is laid out now.
    pub fn settle(&mut self, value: &str, layout: &TextLayout) {
        let at = |i: usize| Cursor::from_byte_index(layout, i, Affinity::Downstream);
        let end = at(usize::MAX).index();
        if let Some((r, text)) = &self.composing {
            self.selection = at(r.start + text.len()).into();
            return;
        }
        if !std::mem::replace(&mut self.settled, true) && self.pending.is_none() {
            self.pending = Some(value.len()..value.len());
        }
        self.selection = match self.pending.take() {
            Some(r) => {
                let shown = |i| self.in_shown(value, self.in_value_clamped(value, i));
                Selection::new(at(shown(r.start)), at(shown(r.end)))
            }
            // The app wrote something else, such as a choice that was taken: a caret at the end stays at the end.
            None if self.end != end && self.selection.is_collapsed() && self.selection.focus().index() == self.end => at(end).into(),
            None => self.selection.refresh(layout),
        };
        self.end = end;
    }

    /// Shows what an input method is composing; empty when it stops.
    pub fn compose(&mut self, value: &str, text: String) {
        let r = self.range(value);
        self.composing = (!text.is_empty()).then(|| (r.clone(), text));
        self.pending = Some(r);
    }

    fn in_value_clamped(&self, value: &str, at: usize) -> usize {
        let mut i = at.min(value.len());
        while !value.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn remember(&mut self, value: &str, typing: bool) {
        if !(typing && self.typing) {
            self.undo.push((value.to_owned(), self.caret(value)));
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.typing = typing;
    }

    /// Replaces the selection.
    pub fn insert(&mut self, value: &str, new: &str, typed: bool) -> (String, usize) {
        let r = self.range(value);
        // A space or a new line starts a new step to undo.
        self.remember(value, typed && r.is_empty() && !new.contains(char::is_whitespace));
        self.composing = None;
        let caret = r.start + new.len();
        (format!("{}{}{}", &value[..r.start], new, &value[r.end..]), caret)
    }

    fn delete(&mut self, value: &str, to: Selection) -> Outcome {
        let mut r = self.range(value);
        if r.is_empty() {
            let other = self.in_value(value, to.focus().index());
            r = r.start.min(other)..r.end.max(other);
        }
        if r.is_empty() {
            return Outcome::Moved;
        }
        self.remember(value, false);
        Outcome::Changed(format!("{}{}", &value[..r.start], &value[r.end..]), r.start)
    }

    /// Where one of the words that go as one starts, when it, or the space after it, ends at the caret.
    fn whole_before(&self, value: &str) -> Option<usize> {
        let at = self.caret(value);
        let before = &value[..at];
        let ends = !value[at..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-'));
        let starts = |head: &str| head.is_empty() || head.ends_with(|c: char| c.is_whitespace() || c == '(');
        let in_front = |text: &str| {
            let heads = self.whole.iter().filter_map(|w| text.strip_suffix(w.as_str()));
            heads.filter(|h| h.len() < text.len() && starts(h)).map(str::len).min()
        };
        in_front(before).filter(|_| ends).or_else(|| in_front(before.strip_suffix(' ')?))
    }

    pub fn key(&mut self, value: &str, layout: &TextLayout, multiline: bool, key: &Key, m: Mods) -> Outcome {
        let s = self.selection;
        let shown = self.in_shown(value, value.len());
        let apple = cfg!(any(target_os = "macos", target_os = "ios"));
        let line = apple && m.meta;
        let moved = match key {
            Key::Left if line => s.line_start(layout, m.shift),
            Key::Right if line => s.line_end(layout, m.shift),
            Key::Up if line => Selection::new(if m.shift { s.anchor() } else { start(layout) }, start(layout)),
            Key::Down if line => Selection::new(if m.shift { s.anchor() } else { end(layout, shown) }, end(layout, shown)),
            Key::Left if m.word() => s.previous_visual_word(layout, m.shift),
            Key::Right if m.word() => s.next_visual_word(layout, m.shift),
            Key::Left => s.previous_visual(layout, m.shift),
            Key::Right => s.next_visual(layout, m.shift),
            Key::Up if multiline => s.previous_line(layout, m.shift),
            Key::Down if multiline => s.next_line(layout, m.shift),
            Key::Up => s.line_start(layout, m.shift),
            Key::Down => s.line_end(layout, m.shift),
            Key::Home => s.line_start(layout, m.shift),
            Key::End => s.line_end(layout, m.shift),
            Key::Backspace if s.is_collapsed() && !line && !m.word() && self.whole_before(value).is_some() => {
                let (from, to) = (self.whole_before(value).unwrap_or_default(), self.caret(value));
                self.remember(value, false);
                return Outcome::Changed(format!("{}{}", &value[..from], &value[to..]), from);
            }
            Key::Backspace => {
                let to = match () {
                    () if line => s.line_start(layout, true),
                    () if m.word() => s.previous_visual_word(layout, true),
                    () => {
                        // By character, so a letter with accents goes as a whole.
                        let c = s.focus().previous_visual(layout);
                        Selection::from(c)
                    }
                };
                return self.delete(value, to);
            }
            Key::Delete => {
                let to = if m.word() { s.next_visual_word(layout, true) } else { Selection::from(s.focus().next_visual(layout)) };
                return self.delete(value, to);
            }
            Key::Char(c) if m.primary() => match c {
                'a' => Selection::new(start(layout), end(layout, shown)),
                'c' | 'x' if self.masked => return Outcome::Moved,
                'c' => return Outcome::Copy(value[self.range(value)].to_owned()),
                'x' => {
                    let r = self.range(value);
                    if r.is_empty() {
                        return Outcome::Moved;
                    }
                    let taken = value[r].to_owned();
                    let (text, caret) = self.insert(value, "", false);
                    return Outcome::Cut(taken, text, caret);
                }
                'v' => return Outcome::WantsPaste,
                'z' => {
                    let at = self.caret(value);
                    let (from, to) = if m.shift { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
                    let Some((text, caret)) = from.pop() else { return Outcome::Moved };
                    to.push((value.to_owned(), at));
                    self.typing = false;
                    return Outcome::Changed(text, caret);
                }
                _ => return Outcome::Ignored,
            },
            _ => return Outcome::Ignored,
        };
        self.typing = false;
        self.selection = moved;
        Outcome::Moved
    }
}

fn start(layout: &TextLayout) -> Cursor {
    Cursor::from_byte_index(layout, 0, Affinity::Downstream)
}

fn end(layout: &TextLayout, len: usize) -> Cursor {
    Cursor::from_byte_index(layout, len, Affinity::Upstream)
}
