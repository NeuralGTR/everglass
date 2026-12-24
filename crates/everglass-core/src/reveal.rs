//! Scrolling to where the app wants something to be.

use crate::app::Reveal;
use crate::motion::{Offset, Spring};
use crate::runtime::{Runtime, inner};
use crate::{App, Rect};
use rustc_hash::FxHashSet as HashSet;

/// What is brought into sight.
#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Node(u64),
    Row(usize),
}

/// Where in its box it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Start,
    Middle,
    End,
}

impl At {
    /// Where it goes when it lies from `a` to `b` in a box from `start` to `end`. None when it can stay.
    fn of(middle: bool, (a, b): (f64, f64), (start, end): (f64, f64)) -> Option<Self> {
        match () {
            () if middle => Some(Self::Middle),
            () if a < start => Some(Self::Start),
            () if b > end => Some(Self::End),
            () => None,
        }
    }

    /// How far the box has to go for that.
    fn by(self, (a, b): (f64, f64), (start, end): (f64, f64), air: f64) -> f64 {
        match self {
            Self::Start => a - start - air,
            // What is larger than the box is read from its start.
            Self::Middle => ((a + b) / 2.0 - (start + end) / 2.0).min(a - start),
            Self::End => (b - end + air).min(a - start),
        }
    }
}

/// A box that scrolls by itself. Where it goes is looked up in every frame, as rows get their height on the way.
pub(crate) struct Glide {
    /// The box.
    id: u64,
    across: bool,
    what: What,
    at: At,
    speed: f64,
}

impl<A: App> Runtime<A> {
    /// The element, or a link in one, and the innermost box around it that scrolls and wasn't seen yet.
    fn box_around(&self, id: u64, seen: &HashSet<u64>) -> Option<(usize, Rect)> {
        let (mut at, r) = match self.index(id) {
            Some(i) => (self.nodes[i].parent, self.nodes[i].rect),
            None => self.link(id).map(|(i, l)| (Some(i), l.boxes.first().copied().unwrap_or(self.nodes[i].rect)))?,
        };
        while let Some(p) = at {
            let n = &self.nodes[p];
            if (n.el.scroll || n.el.scroll_x) && !seen.contains(&n.id) {
                return Some((p, r));
            }
            at = n.parent;
        }
        None
    }

    /// Scrolls whatever it is in.
    pub(crate) fn reveal_node(&mut self, id: u64, how: Reveal) {
        let mut seen = HashSet::default();
        let mut went = Vec::new();
        // From the inside out, as each box that scrolls moves the ones in it.
        while let Some((p, r)) = self.box_around(id, &seen) {
            let (own, b) = (self.nodes[p].id, self.nodes[p].rect);
            seen.insert(own);
            if let (Some((y, _)), Some(at)) = (self.scroll_of(p), At::of(how.down, (r.y0, r.y1), (b.y0, b.y1))) {
                self.scroll_to(p, y + at.by((r.y0, r.y1), (b.y0, b.y1), 8.0));
                went.push((y, Glide { id: own, across: false, what: What::Node(id), at, speed: 0.0 }));
            }
            if let (Some((x, _)), Some(at)) = (self.scroll_x_of(p), At::of(how.across, (r.x0, r.x1), (b.x0, b.x1))) {
                self.scroll_x_to(p, x + at.by((r.x0, r.x1), (b.x0, b.x1), 8.0));
                went.push((x, Glide { id: own, across: true, what: What::Node(id), at, speed: 0.0 }));
            }
            self.refresh();
        }
        self.set_off(went, how);
    }

    /// Scrolls a list, whether the row was built before or not.
    pub(crate) fn reveal_row_as(&mut self, list: u64, row: usize, how: Reveal) {
        let Some(i) = self.index(list) else { return };
        let (Some((y, _)), Some((top, tall, fitted))) = (self.scroll_of(i), self.row_at(i, row)) else { return };
        let at = match At::of(how.down, (top, top + tall), (y, y + inner(&self.nodes[i]).height())) {
            // Rows of unknown height below it would push it away from the end, but not from the start.
            Some(At::End) if fitted => At::Start,
            Some(at) => at,
            None => return,
        };
        let glide = Glide { id: list, across: false, what: What::Row(row), at, speed: 0.0 };
        if how.glide && !self.env.reduced_motion {
            return self.set_off(vec![(y, glide)], how);
        }
        // Rows around it get their height once they are in sight, which moves it.
        for _ in 0..8 {
            let Some((i, _, to)) = self.aim(&glide).filter(|(_, now, to)| (now - to).abs() > 0.5) else { return };
            self.scroll_to(i, to);
            self.refresh();
        }
    }

    /// Goes back to where these boxes were, and lets them go from there.
    fn set_off(&mut self, went: Vec<(f64, Glide)>, how: Reveal) {
        if !how.glide || self.env.reduced_motion {
            return;
        }
        for (from, g) in went {
            let Some(i) = self.index(g.id) else { continue };
            if g.across {
                self.scroll_x_to(i, from);
            } else {
                self.scroll_to(i, from);
            }
            self.refresh();
            self.glides.push(g);
        }
    }

    /// The box, where it is, and where it should be now.
    fn aim(&self, g: &Glide) -> Option<(usize, f64, f64)> {
        let i = self.index(g.id)?;
        let b = self.nodes[i].rect;
        let (now, most) = if g.across { self.scroll_x_of(i) } else { self.scroll_of(i) }?;
        let to = match g.what {
            What::Row(row) => {
                let (top, tall, _) = self.row_at(i, row)?;
                now + g.at.by((top, top + tall), (now, now + inner(&self.nodes[i]).height()), 0.0)
            }
            What::Node(id) => {
                let r = match self.index(id) {
                    Some(k) => self.nodes[k].rect,
                    None => *self.link(id)?.1.boxes.first()?,
                };
                let (part, room) = if g.across { ((r.x0, r.x1), (b.x0, b.x1)) } else { ((r.y0, r.y1), (b.y0, b.y1)) };
                now + g.at.by(part, room, 8.0)
            }
        };
        Some((i, now, to.clamp(0.0, most)))
    }

    /// Lets the boxes that scroll by themselves go on.
    pub(crate) fn glide(&mut self, dt: f64) {
        for mut g in std::mem::take(&mut self.glides) {
            let Some((i, now, to)) = self.aim(&g) else { continue };
            let mut left = Offset { x: now - to, v: g.speed };
            left.step(Spring::smooth(), dt);
            let there = left.settled(0.5);
            let next = if there { to } else { to + left.x };
            if g.across {
                self.put_scroll_x(i, next);
            } else {
                self.put_scroll(i, next);
            }
            self.refresh();
            if !there {
                g.speed = left.v;
                self.glides.push(g);
            }
        }
    }

    /// Someone else scrolls this box.
    pub(crate) fn stop_glide(&mut self, i: usize, across: bool) {
        let id = self.nodes[i].id;
        self.glides.retain(|g| g.id != id || g.across != across);
    }
}
