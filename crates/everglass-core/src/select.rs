//! Selecting text across a whole screen, and the links in it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use accesskit::Role;
use kurbo::{Point, Rect};
use parley::{Affinity, Cursor, Selection};

use crate::app::{App, Effect};
use crate::el::Cut;
use crate::el::Kind;
use crate::runtime::{Drive, Node, NodeInfo, Runtime, pressable};

/// A place in the text of the screen.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    id: u64,
    byte: usize,
    /// The list it is in, and which row.
    row: Option<(u64, usize)>,
}

/// An element, and its line when it has lines.
type Spot = (usize, usize);
/// Two spots, each with how far into its text.
type Ends = ((Spot, usize), (Spot, usize));

/// How much of the text at a spot, which is `len` long, is between the ends of a selection.
fn part((a, b): Ends, at: Spot, len: usize) -> Option<Range<usize>> {
    let from = if at == a.0 { a.1.min(len) } else { 0 };
    let to = if at == b.0 { b.1.min(len) } else { len };
    (a.0 <= at && at <= b.0).then_some(from..to.max(from))
}

/// The text the user selected, from one element to another.
#[derive(Clone, Debug)]
pub(crate) struct Selected {
    from: Place,
    to: Place,
    pub dragging: bool,
    /// It began with this word, which stays in it.
    word: Option<(Place, Place)>,
}

/// A link inside a text.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub id: u64,
    words: String,
    pub url: String,
    bytes: Range<usize>,
    pub boxes: Vec<Rect>,
}

/// More rows than this are not kept for a selection.
const MOST_ROWS: usize = 5000;

impl Selected {
    /// The rows a list has to build so the selection is all there.
    pub fn widen(&self, list: u64, first: usize, last: usize, count: usize) -> (usize, usize) {
        let row = |p: &Place| p.row.filter(|(l, _)| *l == list).map(|(_, r)| r.min(count.saturating_sub(1)));
        match (row(&self.from), row(&self.to)) {
            (Some(a), Some(b)) if a.abs_diff(b) < MOST_ROWS => (first.min(a).min(b), last.max(a + 1).max(b + 1).min(count)),
            _ => (first, last),
        }
    }
}

impl<A: App> Runtime<A> {
    /// Whether the text of a node can be selected.
    pub(crate) fn selectable(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        if !matches!(n.el.kind, Kind::Text(_)) || n.secret || n.el.passive || n.short && n.el.look.cut != Some(Cut::End) {
            return false;
        }
        self.can_select_in(i)
    }

    fn can_select_in(&self, i: usize) -> bool {
        let said = self.up(i, |n| n.el.selectable.is_some()).and_then(|k| self.nodes[k].el.selectable);
        said.unwrap_or_else(|| {
            self.up(i, |n| pressable(n) || n.disabled || n.popup_of.is_some() || n.el.on_drag.is_some() || n.el.carries.is_some()).is_none()
        })
    }

    fn words_of(&self, i: usize) -> String {
        match &self.nodes[i].el.kind {
            Kind::Text(spans) => spans.iter().map(|s| s.text.as_str()).collect(),
            _ => String::new(),
        }
    }

    fn said_of(&self, i: usize, bytes: std::ops::Range<usize>) -> String {
        match &self.nodes[i].el.kind {
            Kind::Text(spans) => crate::el::said_in(spans, bytes),
            _ => String::new(),
        }
    }

    fn cursor_at(&self, i: usize, p: Point) -> Option<Cursor> {
        let o = self.text_origin(i);
        Some(Cursor::from_point(self.nodes[i].shown.as_ref()?, (p.x - o.x) as f32, (p.y - o.y) as f32))
    }

    fn place_of(&self, i: usize, byte: usize) -> Place {
        let mut at = Some(i);
        let mut row = None;
        while let Some(k) = at {
            let p = self.nodes[k].parent;
            if let Some(p) = p
                && let Some(r) = self.nodes[k].row
            {
                row = Some((self.nodes[p].id, r));
                break;
            }
            at = p;
        }
        Place { id: self.nodes[i].id, byte, row }
    }

    pub(crate) fn start_selecting(&mut self, at: Point, clicks: u8) {
        let Some(i) = self.hit(at).filter(|i| self.selectable(*i)).or_else(|| self.nearest(at)) else { return };
        let Some(layout) = self.nodes[i].shown.clone() else { return };
        let o = self.text_origin(i);
        let (x, y) = ((at.x - o.x) as f32, (at.y - o.y) as f32);
        let r = match clicks {
            2 if self.nodes[i].rect.contains(at) => Selection::word_from_point(&layout, x, y).text_range(),
            3.. => 0..self.words_of(i).len(),
            _ => {
                let b = Cursor::from_point(&layout, x, y).index();
                b..b
            }
        };
        let (from, to) = (self.place_of(i, r.start), self.place_of(i, r.end));
        let word = (clicks == 2).then(|| (from.clone(), to.clone()));
        self.selected = Some(Selected { from, to, dragging: clicks <= 2, word });
    }

    /// The text closest to a point, in the same layer.
    fn nearest(&self, at: Point) -> Option<usize> {
        let layer = self.front().or(Some(0))?;
        let id = self.nodes[layer].id;
        let far = |r: Rect| {
            let dy = (r.y0 - at.y).max(at.y - r.y1).max(0.0);
            let dx = (r.x0 - at.x).max(at.x - r.x1).max(0.0);
            dy * 1000.0 + dx
        };
        (0..self.nodes.len())
            .filter(|i| self.selectable(*i) && self.up(*i, |n| n.id == id).is_some())
            .filter(|i| self.nodes[*i].rect.intersect(self.nodes[*i].clip).area() > 0.0)
            .min_by(|a, b| far(self.nodes[*a].rect).total_cmp(&far(self.nodes[*b].rect)))
    }

    pub(crate) fn extend_selection(&mut self, at: Point) {
        if !self.selected.as_ref().is_some_and(|s| s.dragging) {
            return;
        }
        let Some(i) = self.hit(at).filter(|i| self.selectable(*i)).or_else(|| self.nearest(at)) else { return };
        let Some(c) = self.cursor_at(i, at) else { return };
        let to = self.place_of(i, c.index());
        if let Some((start, end)) = self.selected.as_ref().and_then(|s| s.word.clone()) {
            // It grows by whole words.
            let o = self.text_origin(i);
            let there = self.nodes[i].shown.as_ref().map(|l| Selection::word_from_point(l, (at.x - o.x) as f32, (at.y - o.y) as f32));
            let r = there.map_or(to.byte..to.byte, |w| w.text_range());
            let order = |p: &Place| (self.spot(p), p.byte);
            let (from, to) = match () {
                () if order(&to) > order(&end) => (start, self.place_of(i, r.end.max(to.byte))),
                () if order(&to) < order(&start) => (end, self.place_of(i, r.start.min(to.byte))),
                () => (start, end),
            };
            if let Some(s) = &mut self.selected {
                (s.from, s.to) = (from, to);
            }
            self.redraw = true;
            return;
        }
        if let Some(s) = &mut self.selected
            && s.to != to
        {
            s.to = to;
            self.redraw = true;
        }
    }

    /// Selects everything, or everything in one element.
    pub(crate) fn select_all(&mut self, inside: Option<usize>) {
        let within = |i: usize| inside.is_none_or(|t| self.up(i, |n| n.id == self.nodes[t].id).is_some());
        let all: Vec<usize> = (0..self.nodes.len()).filter(|i| self.selectable(*i) && within(*i)).collect();
        if let (Some(a), Some(b)) = (all.first(), all.last()) {
            let (mut from, mut to) = (self.place_of(*a, 0), self.place_of(*b, self.words_of(*b).len()));
            // All lines, not only those in sight.
            for (p, end) in [(&mut from, false), (&mut to, true)] {
                if let Some(l) = p.row.as_ref().and_then(|(l, _)| self.index(*l)).filter(|l| self.nodes[*l].el.lines.is_some())
                    && let Kind::List { count, .. } = self.nodes[l].el.kind
                {
                    p.row = Some((self.nodes[l].id, if end { count.saturating_sub(1) } else { 0 }));
                    p.byte = if end { usize::MAX } else { 0 };
                }
            }
            self.selected = Some(Selected { from, to, dragging: false, word: None });
            self.redraw = true;
        }
    }

    /// Where a place comes in the order of the screen. A line of text has one also while it isn't laid out.
    fn spot(&self, p: &Place) -> Option<Spot> {
        if let Some((list, row)) = p.row
            && let Some(l) = self.index(list).filter(|l| self.nodes[*l].el.lines.is_some())
        {
            return Some((l, row));
        }
        Some((self.index(p.id)?, 0))
    }

    fn spot_of(&self, i: usize) -> Spot {
        let lines = self.nodes[i].parent.filter(|p| self.nodes[*p].el.lines.is_some());
        lines.zip(self.nodes[i].row).unwrap_or((i, 0))
    }

    /// Both ends of the selection, the one that comes first on screen first.
    fn ends(&self) -> Option<Ends> {
        let s = self.selected.as_ref()?;
        let a = (self.spot(&s.from)?, s.from.byte);
        let b = (self.spot(&s.to)?, s.to.byte);
        (a != b).then(|| if a <= b { (a, b) } else { (b, a) })
    }

    fn selected_bytes(&self, i: usize) -> Option<Range<usize>> {
        let ends = self.ends()?;
        self.selectable(i).then(|| part(ends, self.spot_of(i), self.words_of(i).len()))?
    }

    pub(crate) fn selection_in(&self, i: usize) -> Option<Selection> {
        let r = self.selected_bytes(i)?;
        let l = self.nodes[i].shown.as_ref()?;
        let at = |b| Cursor::from_byte_index(l, b, Affinity::Downstream);
        Some(Selection::new(at(r.start), at(r.end)))
    }

    /// The selected text: what is on one line stays on one, and everything else goes below.
    pub(crate) fn selected_text(&self) -> String {
        let mut out = String::new();
        let mut last: Option<Rect> = None;
        let Some(ends) = self.ends() else { return out };
        for i in 0..self.nodes.len() {
            let part = if self.nodes[i].el.lines.is_some() {
                self.selected_lines(i, ends)
            } else if self.nodes[i].parent.is_some_and(|p| self.nodes[p].el.lines.is_some()) {
                continue;
            } else {
                self.selected_bytes(i).map(|r| self.said_of(i, r))
            };
            let Some(part) = part.filter(|p| !p.is_empty()) else { continue };
            let here = self.nodes[i].rect;
            if let Some(l) = last {
                let beside = here.y0 < l.y1 - 1.0 && l.y0 < here.y1 - 1.0;
                out.push(if beside { ' ' } else { '\n' });
            }
            out.push_str(&part);
            last = Some(here);
        }
        out
    }

    /// The selected part of an element with lines, those that aren't laid out too. The spaces that fill a line up are left
    /// out, and one that goes on in the next is not broken.
    fn selected_lines(&self, i: usize, ends: Ends) -> Option<String> {
        let n = &self.nodes[i];
        let (Kind::List { count, .. }, Some(lines)) = (&n.el.kind, &n.el.lines) else { return None };
        if n.secret || !self.can_select_in(i) || *count == 0 {
            return None;
        }
        let (first, last) = (ends.0.0.max((i, 0)), ends.1.0.min((i, count - 1)));
        if first.0 != i || last.0 != i {
            return None;
        }
        let mut out = String::new();
        for row in first.1..=last.1 {
            let spans = (lines.words)(row);
            let long = spans.iter().map(|s| s.text.len()).sum();
            let words = part(ends, (i, row), long).map(|r| crate::el::said_in(&spans, r)).unwrap_or_default();
            let goes_on = lines.goes_on.as_ref().is_some_and(|f| f(row));
            out.push_str(if goes_on { &words } else { words.trim_end() });
            if !goes_on && row < last.1 {
                out.push('\n');
            }
        }
        Some(out)
    }

    /// The box to scroll, and how fast, while a selection is dragged past its edge.
    fn past_edge(&self) -> Option<(usize, f64)> {
        let s = self.selected.as_ref().filter(|s| s.dragging)?;
        let at = self.pointer?;
        let i = self.index(s.to.id).or_else(|| self.index(s.to.row?.0))?;
        let b = self.up(i, |n| n.el.scroll)?;
        let r = self.nodes[b].rect;
        let by = if at.y < r.y0 { at.y - r.y0 } else { (at.y - r.y1).max(0.0) };
        let (y, most) = self.scroll_of(b)?;
        (by < 0.0 && y > 0.0 || by > 0.0 && y < most).then_some((b, by * 12.0))
    }

    pub(crate) fn selecting_past_edge(&self) -> bool {
        self.past_edge().is_some()
    }

    pub(crate) fn scroll_while_selecting(&mut self, dt: f64) {
        if let Some((i, by)) = self.code_past_edge() {
            let (x, y) = (self.scroll_x_of(i).map_or(0.0, |s| s.0), self.scroll_of(i).map_or(0.0, |s| s.0));
            self.scroll_to(i, y + by.y * dt);
            if by.x != 0.0 {
                self.scroll_x_to(i, x + by.x * dt);
            }
            self.refresh();
            if let Some(p) = self.pointer {
                self.drag_code(i, p);
            }
            return;
        }
        if let Some((b, speed)) = self.past_edge()
            && let Some((y, _)) = self.scroll_of(b)
        {
            self.scroll_to(b, y + speed * dt);
            self.refresh();
            if let Some(p) = self.pointer {
                self.extend_selection(p);
            }
        }
    }

    pub(crate) fn find_links(&mut self) {
        for i in self.special.clone() {
            let n = &self.nodes[i];
            let Kind::Text(spans) = &n.el.kind else { continue };
            if n.secret || !spans.iter().any(|s| s.link.is_some()) {
                continue;
            }
            let Some(layout) = n.shown.clone() else { continue };
            let o = self.text_origin(i).to_vec2();
            let mut links: Vec<Link> = Vec::new();
            let mut at = 0;
            for ((k, s), nth) in spans.iter().enumerate().zip(crate::el::links(spans)) {
                let bytes = at..at + s.text.len();
                at = bytes.end;
                let (Some(url), Some(nth)) = (s.link.clone(), nth) else { continue };
                if let Some(l) = links.get_mut(nth) {
                    l.bytes.end = bytes.end;
                    l.words.push_str(&crate::el::said(std::slice::from_ref(s)));
                    continue;
                }
                let mut h = DefaultHasher::new();
                (n.id, "link", k).hash(&mut h);
                links.push(Link { id: h.finish(), words: crate::el::said(std::slice::from_ref(s)), url, bytes, boxes: Vec::new() });
            }
            for l in &mut links {
                let c = |b| Cursor::from_byte_index(&layout, b, Affinity::Downstream);
                let boxes = Selection::new(c(l.bytes.start), c(l.bytes.end)).geometry(&layout);
                l.boxes = boxes.into_iter().map(|(b, _)| Rect::new(b.x0, b.y0, b.x1, b.y1) + o).collect();
            }
            self.nodes[i].links = links;
        }
    }

    pub(crate) fn link(&self, id: u64) -> Option<(usize, &Link)> {
        self.nodes.iter().enumerate().find_map(|(i, n)| Some((i, n.links.iter().find(|l| l.id == id)?)))
    }

    pub(crate) fn link_at(&self, p: Point) -> Option<u64> {
        let i = self.hit(p)?;
        self.nodes[i].links.iter().find(|l| l.boxes.iter().any(|b| b.contains(p))).map(|l| l.id)
    }

    /// Which link of this text the pointer is over, when one of them looks different then.
    pub(crate) fn link_over(&self, n: &Node<A::Msg>) -> Option<usize> {
        if n.links.is_empty() || n.disabled || self.hover != Some(n.id) || self.pressed.is_some() {
            return None;
        }
        let Kind::Text(spans) = &n.el.kind else { return None };
        let (at, _) = (self.pointer?, spans.iter().find(|s| s.hover_underline_color.is_some())?);
        let link = n.links.iter().position(|l| l.boxes.iter().any(|b| b.contains(at)))?;
        self.link_down.is_none_or(|id| id == n.links[link].id).then_some(link)
    }

    pub(crate) fn follow_link(&mut self, id: u64) {
        let Some((i, url)) = self.link(id).map(|(i, l)| (i, l.url.clone())) else { return };
        if self.up(i, |n| n.disabled).is_some() {
            return;
        }
        match self.up(i, |n| n.el.on_link.is_some()).and_then(|k| self.nodes[k].el.on_link.clone()) {
            Some(f) => self.emit(i, f(url)),
            None => {
                self.shared.borrow_mut().effects.push(Effect::Open(url));
                self.redraw = true;
            }
        }
    }

    /// The links of a text as elements of their own.
    pub(crate) fn link_infos(&self, i: usize) -> Vec<NodeInfo> {
        let n = &self.nodes[i];
        let of = |l: &Link| {
            let rect = l.boxes.first().copied().unwrap_or(Rect::ZERO);
            NodeInfo {
                id: l.id,
                parent: Some(n.id),
                key: None,
                role: Role::Link,
                name: l.words.trim().to_owned(),
                value: None,
                rect,
                visible: rect.intersect(n.clip).intersect(Rect::from_origin_size((0.0, 0.0), Drive::env(self).size)),
                source: n.el.source,
                unfinished: false,
                waits: false,
                pressable: true,
                middle: false,
                double: false,
                takes_text: false,
                live: false,
                sorted: None,
                level: None,
                expanded: None,
                carries: false,
                takes: false,
                carried: false,
                focused: self.focused == Some(l.id),
                disabled: self.up(i, |n| n.disabled).is_some(),
                checked: None,
                scroll: None,
                range: None,
                lines: None,
                hint: None,
                misspelled: Vec::new(),
                link: Some(l.url.clone()),
            }
        };
        n.links.iter().map(of).collect()
    }
}
