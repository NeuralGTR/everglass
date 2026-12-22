use std::collections::HashMap;

use peniko::Color;

use crate::el::{Kind, Source};
use crate::runtime::{App, Runtime, focusable, inner, reference};
use crate::theme::{contrast, over};

/// Something that is wrong with a screen whatever the app is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Text is cut off by its own box.
    CutText,
    /// An element sticks out of the window, and nothing scrolls to it.
    OffScreen,
    /// Text is too close in colour to what is behind it (WCAG AA).
    Contrast,
    /// Too small to press: under 44 with a finger, 24 with a mouse.
    SmallTarget,
    /// Something to press or type in that has no name.
    NoName,
    /// Two things to press lie over each other.
    Overlap,
    /// Siblings with one key: they would share their state.
    SameKey,
}

/// A problem an [audit](crate::Drive::audit) found, and where it comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub rule: Rule,
    pub id: u64,
    pub element: String,
    pub detail: String,
    pub source: Source,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {} ({}) at {}: {}", self.rule, self.element, reference(self.id), self.source, self.detail)
    }
}

impl<A: App> Runtime<A> {
    pub(crate) fn find_problems(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        let window = kurbo::Rect::from_origin_size((0.0, 0.0), self.env.size);
        for (i, n) in self.nodes.iter().enumerate() {
            let info = self.info(i);
            let mut say = |rule: Rule, detail: String| {
                let mut at = Some(i);
                while let Some(k) = at {
                    if self.nodes[k].el.allow.iter().any(|(r, _)| *r == rule) {
                        return;
                    }
                    at = self.nodes[k].parent;
                }
                let name = if info.name.is_empty() { String::new() } else { format!(" {:?}", shorten(&info.name)) };
                let element = format!("{}{name}", crate::snapshot::role_name(info.role));
                out.push(Finding { rule, id: n.id, element, detail, source: n.el.source });
            };
            let r = n.rect;
            let inside = |k: usize| self.nodes[k].el.scroll;
            let mut scrolls = false;
            let mut at = n.parent;
            while let Some(k) = at {
                scrolls |= inside(k);
                at = self.nodes[k].parent;
            }
            if let (Kind::Text(_), Some(l)) = (&n.el.kind, &n.shown) {
                let room = inner(n);
                let (wide, tall) = (f64::from(l.width()), f64::from(l.height()));
                // Text wraps to its box, so a box too short, or a word too wide, is what cuts it.
                if tall > room.height() + 1.0 || wide > room.width() + 1.0 {
                    say(Rule::CutText, format!("needs {wide:.0}x{tall:.0}, has {:.0}x{:.0}", room.width(), room.height()));
                }
                let behind = self.behind(i);
                let ratio = contrast(over(n.color, behind), behind);
                let size = n.el.look.size * self.env.text_scale;
                let large = size >= 24.0 || size >= 18.66 && n.el.look.weight >= 650.0;
                let least = if large { 3.0 } else { 4.5 };
                if ratio < least && !n.disabled && !info.name.trim().is_empty() {
                    say(Rule::Contrast, format!("{ratio:.1} to 1, needs {least}"));
                }
            }
            let shows = matches!(n.el.kind, Kind::Text(_) | Kind::Input { .. }) || n.el.press.is_some();
            let out_by = [window.x0 - r.x0, r.x1 - window.x1, window.y0 - r.y0, r.y1 - window.y1];
            let worst = if scrolls { out_by[0].max(out_by[1]) } else { out_by.into_iter().fold(0.0, f64::max) };
            if shows && r.area() > 0.0 && worst > 1.0 {
                say(Rule::OffScreen, format!("{worst:.0} outside the window"));
            }
            if !focusable(n) {
                continue;
            }
            let least = if self.env.touch { 44.0 } else { 24.0 };
            if r.width() < least || r.height() < least {
                say(Rule::SmallTarget, format!("{:.0}x{:.0}, needs {least}x{least}", r.width(), r.height()));
            }
            if info.name.trim().is_empty() {
                say(Rule::NoName, "give it a label".into());
            }
            for (j, o) in self.nodes.iter().enumerate().skip(i + 1).filter(|(_, o)| focusable(o)) {
                // One inside the other is a button on a card; one in a layer is meant to be in front.
                if self.related(i, j) || self.layer_of(i) != self.layer_of(j) {
                    continue;
                }
                let both = r.intersect(n.clip).intersect(o.rect.intersect(o.clip));
                if both.width() > 1.0 && both.height() > 1.0 {
                    say(Rule::Overlap, format!("{:.0}x{:.0} under {:?}", both.width(), both.height(), shorten(&self.name(j))));
                }
            }
        }
        let mut keys: HashMap<(Option<usize>, &str), usize> = HashMap::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(k) = &n.el.key else { continue };
            if keys.insert((n.parent, k), i).is_some() {
                let element = format!("#{k}");
                out.push(Finding { rule: Rule::SameKey, id: n.id, element, detail: "a sibling has this key".into(), source: n.el.source });
            }
        }
        out
    }

    /// The colour behind an element.
    fn behind(&self, i: usize) -> Color {
        let mut fills = Vec::new();
        let mut at = Some(i);
        while let Some(k) = at {
            fills.extend(self.nodes[k].el.look.fill);
            at = self.nodes[k].parent;
        }
        fills.into_iter().rev().fold(self.env.theme.background, |under, top| over(top, under))
    }

    fn related(&self, a: usize, b: usize) -> bool {
        let above = |top: usize, mut i: usize| loop {
            match self.nodes[i].parent {
                Some(p) if p == top => return true,
                Some(p) => i = p,
                None => return false,
            }
        };
        above(a, b) || above(b, a)
    }

    fn layer_of(&self, mut i: usize) -> usize {
        while !self.nodes[i].el.layer {
            let Some(p) = self.nodes[i].parent else { return i };
            i = p;
        }
        i
    }
}

fn shorten(s: &str) -> String {
    if s.chars().count() <= 48 { s.to_owned() } else { format!("{}…", s.chars().take(47).collect::<String>()) }
}
