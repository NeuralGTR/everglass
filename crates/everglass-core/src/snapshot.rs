use accesskit::Role;
use kurbo::Rect;

use crate::app::App;
use crate::el::Kind;
use crate::runtime::{Node, NodeInfo, Runtime, pressable, takes_text};

/// What is different about an element between two moments.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// It is new.
    Added(NodeInfo),
    /// It is gone.
    Removed(NodeInfo),
    /// It is somewhere else now.
    Moved {
        /// The element, as it is now.
        node: NodeInfo,
        /// What it was before.
        from: Rect,
    },
    /// It is called something else now.
    Renamed {
        /// The element, as it is now.
        node: NodeInfo,
        /// What it was before.
        from: String,
    },
    /// It holds another value now.
    Value {
        /// The element, as it is now.
        node: NodeInfo,
        /// What it was before.
        from: Option<String>,
    },
    /// It is ticked, disabled, focused or open now, or isn't any more.
    State {
        /// The element, as it is now.
        node: NodeInfo,
        /// What it is now, in words.
        what: String,
    },
}

pub(crate) const HIDDEN: &str = "[secret]";

/// A text longer than this is not told as a whole.
const LONG: usize = 1000;

impl Change {
    /// What changed from `old` to `new`, in the order it is on screen.
    pub fn between(old: &[NodeInfo], new: &[NodeInfo]) -> Vec<Change> {
        let mut out = Vec::new();
        // What came or went with something that already says its name needs no line of its own.
        let told = |n: &NodeInfo, side: &[NodeInfo], other: &[NodeInfo]| {
            let mut at = n.parent;
            while let Some(p) = at.and_then(|p| side.iter().find(|n| n.id == p)).filter(|p| !other.iter().any(|o| o.id == p.id)) {
                if !p.name.is_empty() {
                    return true;
                }
                at = p.parent;
            }
            // A box that only arranges is told by what is in it.
            n.name.is_empty() && n.value.is_none() && n.key.is_none() && n.role == accesskit::Role::GenericContainer
        };
        for n in new {
            let Some(o) = old.iter().find(|o| o.id == n.id) else {
                if !told(n, new, old) {
                    out.push(Change::Added(n.clone()));
                }
                continue;
            };
            if o.name != n.name {
                out.push(Change::Renamed { node: n.clone(), from: o.name.clone() });
            }
            if o.range != n.range {
                let was = o.range.map_or_else(String::new, |r| r.value.to_string());
                out.push(Change::Value { node: n.clone(), from: Some(was) });
            }
            if o.value != n.value {
                out.push(Change::Value { node: n.clone(), from: o.value.clone() });
            }
            let mut what = Vec::new();
            for (was, is, yes, no) in [
                (o.carried, n.carried, "carried", "put down"),
                (o.focused, n.focused, "focused", "not focused"),
                (o.disabled, n.disabled, "disabled", "enabled"),
                (o.expanded == Some(true), n.expanded == Some(true), "open", "closed"),
                (o.checked == Some(true), n.checked == Some(true), "on", "off"),
            ] {
                if was != is {
                    what.push(if is { yes } else { no }.to_owned());
                }
            }
            if let (Some(a), Some(b)) = (o.scroll, n.scroll)
                && (a.0 - b.0).abs() > 0.5
            {
                what.push(format!("scrolled {:.0} to {:.0} of {:.0}", a.0, b.0, b.1));
            }
            if !what.is_empty() {
                out.push(Change::State { node: n.clone(), what: what.join(", ") });
            }
            // Moved on its own, not along with what it is in.
            let shift = |a: &NodeInfo, b: &NodeInfo| (b.rect.origin() - a.rect.origin(), b.rect.size() - a.rect.size());
            let parents = n.parent.and_then(|p| Some((old.iter().find(|o| o.id == p)?, new.iter().find(|o| o.id == p)?)));
            let (by, grown) = shift(o, n);
            let along = parents.is_some_and(|(a, b)| {
                let scrolled = b.scroll.map_or(0.0, |s| s.0) - a.scroll.map_or(0.0, |s| s.0);
                let v = shift(a, b).0 - by;
                v.x.abs() < 0.5 && (v.y - scrolled).abs() < 0.5
            });
            if (by.hypot() > 0.5 && !along) || grown.to_vec2().hypot() > 0.5 {
                out.push(Change::Moved { node: n.clone(), from: o.rect });
            }
        }
        for o in old.iter().filter(|o| !new.iter().any(|n| n.id == o.id)) {
            if !told(o, old, new) {
                out.push(Change::Removed(o.clone()));
            }
        }
        out
    }
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let who = |n: &NodeInfo| n.to_string();
        let r = |r: &Rect| format!("{:.0},{:.0} {:.0}x{:.0}", r.x0, r.y0, r.width(), r.height());
        match self {
            Change::Added(n) => write!(f, "+ {}", who(n)),
            Change::Removed(n) => write!(f, "- {}", who(n)),
            Change::Moved { node, from } => write!(f, "~ {} moved from {}", who(node), r(from)),
            Change::Renamed { node, from } => write!(f, "~ {} was {from:?}", who(node)),
            Change::Value { node, from } => {
                let from = from.as_deref().unwrap_or("");
                match from.chars().count() {
                    n if n > LONG => write!(f, "~ {} had {n} letters", who(node)),
                    _ => write!(f, "~ {} had {from:?}", who(node)),
                }
            }
            Change::State { node, what } => write!(f, "~ {} is now {what}", who(node)),
        }
    }
}

/// One line: what it is, its name, how to refer to it, where it is and what state it is in.
impl std::fmt::Display for NodeInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", role_name(self.role))?;
        if !self.name.is_empty() {
            write!(f, " {:?}", self.name)?;
        }
        match (&self.value, self.lines) {
            // Of a long text, what a person would see.
            (Some(v), Some((first, last, of))) if v.len() > LONG => {
                let seen: Vec<&str> = v.split('\n').skip(first - 1).take(last + 1 - first).collect();
                write!(f, " = lines {first} to {last} of {of}: {:?}", seen.join("\n"))?;
            }
            (Some(v), _) => write!(f, " = {v:?}")?,
            (None, _) => {}
        }
        if let Some(r) = self.range {
            write!(f, " = {} of {} to {}", r.value, r.min, r.max)?;
        }
        if let Some(u) = &self.link {
            write!(f, " to {u}")?;
        }
        write!(f, " {}", self.reference())?;
        if let Some(k) = &self.key {
            write!(f, " #{k}")?;
        }
        let r = self.rect;
        write!(f, " {:.0},{:.0} {:.0}x{:.0}", r.x0, r.y0, r.width(), r.height())?;
        let mut marks = Vec::new();
        if self.takes_text && self.value.is_none() {
            marks.push("takes keys".to_owned());
        }
        if self.live {
            marks.push("picture of another program: click-at reaches what is in it".to_owned());
        }
        if self.carried {
            marks.push("carried".to_owned());
        } else if self.carries {
            marks.push("can be carried".to_owned());
        }
        if self.takes {
            marks.push("takes what is carried".to_owned());
        }
        if self.middle {
            marks.push("takes a middle-click".to_owned());
        }
        if self.double {
            marks.push("takes a double-click".to_owned());
        }
        if self.unfinished {
            marks.push("not entered yet".to_owned());
        }
        if self.waits {
            marks.push("seen when the pointer is near".to_owned());
        }
        if !self.misspelled.is_empty() {
            marks.push(format!("misspelled: {}", self.misspelled.join(", ")));
        }
        if self.focused {
            marks.push("focused".to_owned());
        }
        if self.disabled {
            marks.push("disabled".to_owned());
        }
        if let Some(up) = self.sorted {
            marks.push(if up { "sorted up" } else { "sorted down" }.to_owned());
        }
        if let Some(open) = self.expanded {
            marks.push(if open { "open" } else { "closed" }.to_owned());
        }
        if let Some((first, last, of)) = self.lines.filter(|l| self.value.is_none() && l.1 - l.0 + 1 < l.2) {
            marks.push(format!("rows {first} to {last} of {of}"));
        }
        if let Some(c) = self.checked {
            marks.push(if c { "on" } else { "off" }.to_owned());
        }
        if self.visible.area() <= 0.0 && r.area() > 0.0 {
            marks.push("out of sight".to_owned());
        }
        if let Some((y, most)) = self.scroll.filter(|s| s.1 > 0.0) {
            marks.push(format!("scrolled {y:.0} of {most:.0}"));
        }
        if !marks.is_empty() {
            write!(f, " [{}]", marks.join(", "))?;
        }
        Ok(())
    }
}

/// `TextInput` as `text-input`.
pub(crate) fn role_name(r: Role) -> String {
    let mut out = String::new();
    for (i, c) in format!("{r:?}").chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('-');
        }
        out.extend(c.to_lowercase());
    }
    out
}

pub(crate) fn role<M>(n: &Node<M>) -> Role {
    if let Some(r) = n.el.role {
        return r;
    }
    match &n.el.kind {
        _ if n.el.dismiss.is_some() => Role::Dialog,
        _ if pressable(n) => Role::Button,
        Kind::Text(_) => Role::Label,
        Kind::Input { .. } if n.el.secret => Role::PasswordInput,
        Kind::Input { multiline: true, .. } => Role::MultilineTextInput,
        Kind::Input { .. } => Role::TextInput,
        Kind::Code { .. } => Role::MultilineTextInput,
        Kind::List { .. } => Role::List,
        Kind::Image { .. } | Kind::Canvas(_) | Kind::Icon { .. } => Role::Image,
        Kind::Web(_) => Role::WebView,
        Kind::Live(_) => Role::Application,
        Kind::Box if n.el.carries.is_some() => Role::ListItem,
        Kind::Box if n.el.scroll => Role::ScrollView,
        Kind::Box => Role::GenericContainer,
    }
}

impl<A: App> Runtime<A> {
    fn words(&self, i: usize, out: &mut Vec<String>) {
        let n = &self.nodes[i];
        if let Kind::Text(spans) = &n.el.kind {
            out.push(if n.secret { HIDDEN.to_owned() } else { crate::el::said(spans) });
        }
        for c in &n.children {
            self.words(*c, out);
        }
    }

    pub(crate) fn name(&self, i: usize) -> String {
        let n = &self.nodes[i];
        if let Some(l) = &n.el.label {
            return l.clone();
        }
        if let Kind::Input { placeholder, .. } = &n.el.kind {
            return placeholder.clone();
        }
        if pressable(n)
            || n.el.carries.is_some()
            || matches!(n.el.kind, Kind::Text(_))
            || matches!(n.el.role, Some(Role::MenuItem | Role::Tab | Role::ListBoxOption))
        {
            let mut words = Vec::new();
            self.words(i, &mut words);
            return words.join(" ");
        }
        String::new()
    }

    pub(crate) fn info(&self, i: usize) -> NodeInfo {
        let n = &self.nodes[i];
        let value = match &n.el.kind {
            Kind::Input { value, .. } if n.secret && !value.is_empty() => Some(HIDDEN.to_owned()),
            Kind::Input { value, .. } => Some(value.clone()),
            Kind::Code { .. } if n.secret => Some(HIDDEN.to_owned()),
            Kind::Code { value, .. } => Some(value.to_string()),
            Kind::Web(_) => self.web_address(i),
            Kind::Live(_) if n.secret => Some(HIDDEN.to_owned()),
            Kind::Live(_) => self.live_said(i),
            _ if n.el.more.is_some() && n.el.video.is_some() => self.video_said(i),
            // Nothing of what goes into it may be told.
            _ if n.secret && n.el.on_text.is_some() => Some(HIDDEN.to_owned()),
            _ => None,
        };
        let visible = n.rect.intersect(n.clip).intersect(Rect::from_origin_size((0.0, 0.0), self.env.size));
        NodeInfo {
            id: n.id,
            parent: n.parent.map(|p| self.nodes[p].id),
            key: n.el.key.clone(),
            role: role(n),
            name: self.name(i),
            value,
            rect: n.rect,
            visible,
            source: n.el.source,
            pressable: pressable(n),
            middle: n.el.middle.is_some(),
            double: n.el.double.is_some(),
            unfinished: self.unfinished(n.id),
            waits: self.away(i),
            takes_text: takes_text(n),
            live: matches!(n.el.kind, Kind::Live(_)),
            carries: n.el.carries.is_some(),
            takes: n.el.takes.is_some(),
            carried: self.carry.as_ref().is_some_and(|c| c.held && c.id == n.id),
            focused: self.focused == Some(n.id),
            disabled: n.disabled,
            checked: n.el.checked,
            scroll: self.scroll_of(i),
            range: n.el.range,
            sorted: n.el.sorted,
            level: n.el.level,
            expanded: n.el.expanded,
            lines: match &n.el.kind {
                Kind::List { count, .. } => self.rows_in_sight(i).map(|(a, b)| (a + 1, b + 1, *count)),
                _ => self.lines_in_sight(i).zip(self.code(i)).map(|((a, b), c)| (a + 1, b + 1, c.count())),
            },
            hint: n.el.tooltip.clone(),
            link: None,
            misspelled: match &n.el.kind {
                Kind::Input { value, .. } => n.wrong.iter().map(|w| value[w.clone()].to_owned()).collect(),
                _ => Vec::new(),
            },
        }
    }
}
