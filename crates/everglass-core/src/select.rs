//! Selecting text across a whole screen, and the links in it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use accesskit::Role;
use kurbo::{Point, Rect};
use parley::{Affinity, Cursor, Selection};

use crate::app::{App, Effect};
use crate::el::Kind;
use crate::runtime::{Drive, NodeInfo, Runtime, pressable};

/// A place in the text of the screen.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    id: u64,
    byte: usize,
    /// The list it is in, and which row.
    row: Option<(u64, usize)>,
}

/// The text the user selected, from one element to another.
#[derive(Clone, Debug)]
pub(crate) struct Selected {
    from: Place,
    to: Place,
    pub dragging: bool,
}

/// A link inside a text.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub id: u64,
    words: String,
    url: String,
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
        if !matches!(n.el.kind, Kind::Text(_)) || n.secret || n.el.passive {
            return false;
        }
        let said = self.up(i, |n| n.el.selectable.is_some()).and_then(|k| self.nodes[k].el.selectable);
        said.unwrap_or_else(|| self.up(i, |n| pressable(n) || n.disabled || n.popup_of.is_some() || n.el.on_drag.is_some()).is_none())
    }

    fn words_of(&self, i: usize) -> String {
        match &self.nodes[i].el.kind {
            Kind::Text(spans) => spans.iter().map(|s| s.text.as_str()).collect(),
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
                && matches!(self.nodes[p].el.kind, Kind::List { .. })
                && let Some(nth) = self.nodes[p].children.iter().position(|c| *c == k)
            {
                row = Some((self.nodes[p].id, self.first_row(p) + nth));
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
        self.selected = Some(Selected { from: self.place_of(i, r.start), to: self.place_of(i, r.end), dragging: clicks == 1 });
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
        if let Some(s) = &mut self.selected
            && s.to != to
        {
            s.to = to;
            self.redraw = true;
        }
    }

    pub(crate) fn select_all(&mut self) {
        let all: Vec<usize> = (0..self.nodes.len()).filter(|i| self.selectable(*i)).collect();
        if let (Some(a), Some(b)) = (all.first(), all.last()) {
            let (from, to) = (self.place_of(*a, 0), self.place_of(*b, self.words_of(*b).len()));
            self.selected = Some(Selected { from, to, dragging: false });
            self.redraw = true;
        }
    }

    /// Both ends of the selection, the one that comes first on screen first.
    fn ends(&self) -> Option<((usize, usize), (usize, usize))> {
        let s = self.selected.as_ref()?;
        let a = (self.index(s.from.id)?, s.from.byte);
        let b = (self.index(s.to.id)?, s.to.byte);
        (a != b).then(|| if a <= b { (a, b) } else { (b, a) })
    }

    fn selected_bytes(&self, i: usize) -> Option<Range<usize>> {
        let (a, b) = self.ends()?;
        if i < a.0 || i > b.0 || !self.selectable(i) {
            return None;
        }
        Some(if i == a.0 { a.1 } else { 0 }..if i == b.0 { b.1 } else { self.words_of(i).len() })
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
        for i in 0..self.nodes.len() {
            let Some(r) = self.selected_bytes(i) else { continue };
            let words = self.words_of(i);
            let Some(part) = words.get(r.start.min(words.len())..r.end.min(words.len())).filter(|p| !p.is_empty()) else { continue };
            let here = self.nodes[i].rect;
            if let Some(l) = last {
                let beside = here.y0 < l.y1 - 1.0 && l.y0 < here.y1 - 1.0;
                out.push(if beside { ' ' } else { '\n' });
            }
            out.push_str(part);
            last = Some(here);
        }
        out
    }

    /// The box to scroll, and how fast, while a selection is dragged past its edge.
    fn past_edge(&self) -> Option<(usize, f64)> {
        let s = self.selected.as_ref().filter(|s| s.dragging)?;
        let at = self.pointer?;
        let i = self.index(s.to.id)?;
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
        for i in 0..self.nodes.len() {
            let n = &self.nodes[i];
            let Kind::Text(spans) = &n.el.kind else { continue };
            if n.secret || !spans.iter().any(|s| s.link.is_some()) {
                continue;
            }
            let Some(layout) = n.shown.clone() else { continue };
            let o = self.text_origin(i).to_vec2();
            let mut links: Vec<Link> = Vec::new();
            let mut at = 0;
            for (k, s) in spans.iter().enumerate() {
                let bytes = at..at + s.text.len();
                at = bytes.end;
                let Some(url) = s.link.clone().filter(|_| !s.text.is_empty()) else { continue };
                // Parts of one link that look different are still one link.
                if let Some(l) = links.last_mut().filter(|l| l.url == url && l.bytes.end == bytes.start) {
                    l.bytes.end = bytes.end;
                    l.words.push_str(&s.text);
                    continue;
                }
                let mut h = DefaultHasher::new();
                (n.id, "link", k).hash(&mut h);
                links.push(Link { id: h.finish(), words: s.text.clone(), url, bytes, boxes: Vec::new() });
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
                pressable: true,
                takes_text: false,
                focused: self.focused == Some(l.id),
                disabled: self.up(i, |n| n.disabled).is_some(),
                checked: None,
                scroll: None,
                range: None,
                hint: None,
                link: Some(l.url.clone()),
            }
        };
        n.links.iter().map(of).collect()
    }
}
