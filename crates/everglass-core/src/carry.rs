//! Picking something up and letting it go somewhere else in the window, with a mouse, a finger or the keyboard.

use kurbo::{Affine, Point, Rect, Vec2};

use crate::app::App;
use crate::draw::{Drawing, Op, PaintMode};
use crate::input::Key;
use crate::runtime::{Drive, Runtime};

/// Something held over an element, or let go there.
#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    /// What the element it was picked up from [`carries`](crate::El::carries).
    pub what: String,
    /// Where in the element it is, 0 to 1 from the side reading starts and from the top. In a list, less than half way
    /// down means before this row, and more means after it. The arrow keys follow that too.
    pub part: Vec2,
}

pub(crate) struct Carry {
    pub id: u64,
    key: Option<String>,
    what: String,
    /// Its place when it was picked up.
    place: Rect,
    /// Where it was taken, and where it is.
    from: Point,
    at: Point,
    /// It is up. Before that it is only pressed.
    pub held: bool,
    by_key: bool,
    /// What it would be let go on, and where in it for the keyboard.
    pub over: Option<u64>,
    part: Vec2,
    screen: Drawing,
    shared: Drawing,
}

/// How far a press may slip before it picks up.
const SLIP: f64 = 5.0;
/// How near the edge of a box that scrolls makes it scroll.
const EDGE: f64 = 36.0;

impl<A: App> Runtime<A> {
    /// Something that can be picked up was pressed.
    pub(crate) fn press_carrier(&mut self, hit: usize, at: Point) {
        let Some(i) = self.up(hit, |n| n.el.carries.is_some()).filter(|i| !self.nodes[*i].disabled) else { return };
        let n = &self.nodes[i];
        self.carry = n.el.carries.clone().map(|what| Carry {
            id: n.id,
            key: n.el.key.clone(),
            what,
            place: n.rect,
            from: at,
            at,
            held: false,
            by_key: false,
            over: None,
            part: Vec2::new(0.5, 0.5),
            screen: Vec::new(),
            shared: Vec::new(),
        });
    }

    fn pick_up(&mut self) {
        let Some(i) = self.carry.as_ref().and_then(|c| self.index(c.id)) else { return self.carry = None };
        let draw = |mode| {
            let (mut ops, mut front) = (Vec::new(), Vec::new());
            self.paint_node(i, Vec2::ZERO, &mut ops, mode, &mut front);
            ops
        };
        let (screen, shared) = (draw(PaintMode::Screen), draw(PaintMode::Shared));
        if let Some(c) = &mut self.carry {
            (c.held, c.screen, c.shared) = (true, screen, shared);
        }
        // It was not a press after all.
        (self.pressed, self.selected, self.tip) = (None, None, None);
        self.dirty = true;
        self.redraw = true;
    }

    /// Picks up what the keyboard is on.
    pub(crate) fn pick_up_by_key(&mut self, i: usize) {
        self.press_carrier(i, self.nodes[i].rect.center());
        if let Some(c) = &mut self.carry {
            c.by_key = true;
            self.pick_up();
        }
    }

    /// The pointer moved. True when it carries something.
    pub(crate) fn carry_to(&mut self, at: Point) -> bool {
        let Some(c) = &mut self.carry else { return false };
        if c.by_key {
            return false;
        }
        c.at = at;
        if !c.held {
            if (at - c.from).hypot() < SLIP {
                return false;
            }
            self.pick_up();
        }
        self.redraw = true;
        let over = self.takes_here(at);
        self.hold_carried(over);
        true
    }

    /// What an element is told is over it.
    fn carried(&self, part: Vec2) -> Option<Carried> {
        Some(Carried { what: self.carry.as_ref()?.what.clone(), part })
    }

    /// Whether an element takes what is carried. Nothing is let go on itself or on something in it.
    fn takes(&self, i: usize, part: Vec2) -> bool {
        let Some(c) = &self.carry else { return false };
        let n = &self.nodes[i];
        !n.disabled
            && self.up(i, |n| n.id == c.id).is_none()
            && n.el.takes.as_ref().zip(self.carried(part)).is_some_and(|(f, what)| f(&what).is_some())
    }

    fn part_of(&self, i: usize, at: Point) -> Vec2 {
        let r = self.nodes[i].rect;
        let across = (at.x - r.x0) / r.width().max(1.0);
        Vec2::new(if self.env.right_to_left { 1.0 - across } else { across }, (at.y - r.y0) / r.height().max(1.0))
    }

    fn takes_here(&self, at: Point) -> Option<(usize, Vec2)> {
        let mut next = self.hit(at);
        while let Some(i) = next {
            let part = self.part_of(i, at);
            if self.takes(i, part) {
                return Some((i, part));
            }
            next = self.nodes[i].parent;
        }
        None
    }

    fn hold_carried(&mut self, over: Option<(usize, Vec2)>) {
        let now = over.map(|(i, _)| self.nodes[i].id);
        let part = over.map_or(Vec2::new(0.5, 0.5), |o| o.1);
        let Some(c) = &mut self.carry else { return };
        if c.over == now && c.part == part {
            return;
        }
        let was = std::mem::replace(&mut c.over, now);
        c.part = part;
        self.redraw = true;
        let mut told = Vec::new();
        if was != now
            && let Some(f) = was.and_then(|id| self.index(id)).and_then(|i| self.nodes[i].el.on_carry.as_ref())
        {
            told.push(f(None));
        }
        if let Some((i, part)) = over
            && let (Some(f), Some(what)) = (&self.nodes[i].el.on_carry, self.carried(part))
        {
            told.push(f(Some(&what)));
        }
        told.into_iter().for_each(|m| self.send(m));
    }

    /// Lets go of what is carried. True when something was.
    pub(crate) fn let_go(&mut self) -> bool {
        if self.carry.as_ref().is_none_or(|c| !c.held) {
            self.carry = None;
            return false;
        }
        let Some((over, part)) = self.carry.as_ref().map(|c| (c.over, c.part)) else { return false };
        let m = over.and_then(|id| self.index(id)).and_then(|i| (self.nodes[i].el.takes.as_ref()?)(&self.carried(part)?));
        let c = self.put_back();
        if let Some(m) = m {
            // In its new place it is another element, and the keyboard goes along.
            self.want_focus = c.filter(|c| c.by_key).and_then(|c| c.key);
            self.send(m);
        }
        true
    }

    /// Lets it go on this element, as a screen reader asks.
    pub(crate) fn let_go_on(&mut self, i: usize) {
        let part = Vec2::new(0.5, 0.5);
        if self.takes(i, part) {
            self.hold_carried(Some((i, part)));
            self.let_go();
        }
    }

    /// Stops carrying, and leaves things as they were.
    pub(crate) fn put_back(&mut self) -> Option<Carry> {
        self.hold_carried(None);
        self.dirty = true;
        self.redraw = true;
        self.carry.take()
    }

    /// Every key goes to what is carried, while something is.
    pub(crate) fn key_in_carry(&mut self, key: &Key, shift: bool) -> bool {
        let Some(c) = self.carry.as_ref().filter(|c| c.held) else { return false };
        let by_key = c.by_key;
        let way = match key {
            Key::Escape => {
                self.put_back();
                return true;
            }
            Key::Enter | Key::Char(' ') if by_key => {
                self.let_go();
                return true;
            }
            Key::Left => Vec2::new(-1.0, 0.0),
            Key::Right => Vec2::new(1.0, 0.0),
            Key::Up => Vec2::new(0.0, -1.0),
            Key::Down => Vec2::new(0.0, 1.0),
            Key::Tab => Vec2::ZERO,
            _ => return true,
        };
        if by_key {
            self.carry_on(way, shift);
        }
        true
    }

    /// Goes to the next element that takes it, that way, or in the order of the view.
    fn carry_on(&mut self, way: Vec2, back: bool) {
        let on = self.carry.as_ref().and_then(|c| self.index(c.over.unwrap_or(c.id)));
        let from = on.map_or(Point::ZERO, |i| self.nodes[i].rect.center());
        let rtl = self.env.right_to_left;
        // Coming from below means before it, and from above after it.
        let ahead = if way == Vec2::ZERO { !back } else { way.y > 0.0 || (way.x > 0.0) != rtl && way.x != 0.0 };
        let near = if ahead { 0.75 } else { 0.25 };
        let part = if way.x != 0.0 { Vec2::new(near, 0.5) } else { Vec2::new(0.5, near) };
        let front = self.front().map(|f| self.nodes[f].id);
        let all: Vec<usize> = (0..self.nodes.len())
            .filter(|i| Some(*i) != on && self.nodes[*i].rect.area() > 0.0 && self.takes(*i, part))
            .filter(|i| front.is_none_or(|f| self.up(*i, |n| n.id == f).is_some()))
            .collect();
        let next = if way == Vec2::ZERO {
            let at = on.unwrap_or(0);
            if back {
                all.iter().rev().find(|i| **i < at).or(all.last()).copied()
            } else {
                all.iter().find(|i| **i > at).or(all.first()).copied()
            }
        } else {
            let far = |i: &usize| {
                let d = self.nodes[*i].rect.center() - from;
                let (along, across) = (d.dot(way), d.cross(way).abs());
                (along > 1.0).then_some(along + across * 2.0)
            };
            all.into_iter().filter_map(|i| Some((i, far(&i)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
        };
        let Some(id) = next.map(|i| self.nodes[i].id) else { return };
        Drive::reveal(self, id);
        if let Some(i) = self.index(id) {
            self.hold_carried(Some((i, part)));
        }
    }

    /// A box to scroll because something is held near its edge, and how fast.
    fn carry_past_edge(&self) -> Option<(usize, f64)> {
        let c = self.carry.as_ref().filter(|c| c.held && !c.by_key)?;
        let mut next = self.hit(c.at);
        while let Some(i) = next {
            if let Some((y, most)) = self.scroll_of(i) {
                let r = self.nodes[i].rect;
                let edge = EDGE.min(r.height() / 4.0);
                let by = (c.at.y - (r.y1 - edge)).max(0.0) - ((r.y0 + edge) - c.at.y).max(0.0);
                if by > 0.0 && y < most || by < 0.0 && y > 0.0 {
                    return Some((i, by * 15.0));
                }
            }
            next = self.nodes[i].parent;
        }
        None
    }

    pub(crate) fn carrying_past_edge(&self) -> bool {
        self.carry_past_edge().is_some()
    }

    pub(crate) fn scroll_while_carrying(&mut self, dt: f64) {
        if let Some((i, by)) = self.carry_past_edge()
            && let Some((y, _)) = self.scroll_of(i)
        {
            self.scroll_to(i, y + by * dt);
            self.refresh();
            if let Some(at) = self.carry.as_ref().map(|c| c.at) {
                self.carry_to(at);
            }
        }
    }

    pub(crate) fn paint_carried(&self, mode: PaintMode, c: &mut Drawing) {
        let Some(k) = self.carry.as_ref().filter(|k| k.held) else { return };
        let over = k.over.and_then(|id| self.index(id));
        if let Some(n) = over.map(|i| &self.nodes[i]).filter(|n| n.el.on_carry.is_none()) {
            c.push(Op::PushClip { rect: n.clip, radius: 0.0.into() });
            let rect = n.rect.inflate(-1.0, -1.0);
            c.push(Op::Stroke {
                rect,
                radius: n.el.look.radii(self.env.right_to_left),
                width: 2.0,
                color: self.env.theme.accent,
                dash: None,
            });
            c.push(Op::Pop);
        }
        let mut by = k.at - k.from;
        if k.by_key {
            // A little off the place, so that can still be seen.
            by = over.map(|i| self.nodes[i].rect).map_or(Vec2::ZERO, |r| r.origin() - k.place.origin())
                + Vec2::new(12.0, if over.is_some() { (k.part.y - 0.5) * k.place.height() * 1.5 } else { -6.0 });
        }
        c.push(Op::PushMove(Affine::translate(by)));
        c.push(Op::PushOpacity(0.85));
        c.extend_from_slice(if mode == PaintMode::Shared { &k.shared } else { &k.screen });
        c.extend([Op::Pop, Op::Pop]);
    }
}
